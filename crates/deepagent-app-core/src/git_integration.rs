//! Durable delivery queue over DocumentStore; run lifecycle remains in RunStore.
use deepagent_core::{
    clock::{Clock, SystemClock},
    error::{CoreError, Result},
};
use deepagent_persistence::{document_store::DocumentStore, Database};
use deepagent_workspace::git_sdk::{
    FrozenIntegration, GitRepository, IntegrationCandidate, ManagedWorktrees,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

const COLLECTION: &str = "git_integration_v1";
const MAX_ROWS: usize = 128;

#[path = "git_integration/validation.rs"]
mod validation;
pub use validation::{IntegrationCheck, IntegrationVerification};

#[cfg(test)]
#[path = "git_integration/p4_tests.rs"]
mod p4_tests;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntegrationEntry {
    pub id: String,
    pub origin_run: String,
    pub inputs: Vec<String>,
    pub state: String,
    pub candidate: Option<IntegrationCandidate>,
    pub error: Option<String>,
    #[serde(default)]
    pub attempts: Vec<String>,
    #[serde(default)]
    pub frozen: Option<FrozenIntegration>,
    #[serde(default)]
    pub verification_required: bool,
    #[serde(default)]
    pub verification: Option<IntegrationVerification>,
    #[serde(default)]
    pub cleanup_state: String,
    #[serde(default)]
    pub history_sequence: u64,
    #[serde(default)]
    pub history: Vec<IntegrationStage>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntegrationStage {
    pub sequence: u64,
    pub at: i64,
    pub phase: String,
    pub revision: Option<String>,
}
impl IntegrationEntry {
    fn record(&mut self, phase: &str) -> Result<()> {
        self.history_sequence = self
            .history_sequence
            .checked_add(1)
            .ok_or_else(|| CoreError::invalid("integration history sequence overflow"))?;
        self.history.push(IntegrationStage {
            sequence: self.history_sequence,
            at: SystemClock.now().as_millis(),
            phase: phase.into(),
            revision: self
                .candidate
                .as_ref()
                .map(|candidate| candidate.revision.clone()),
        });
        if self.history.len() > 64 {
            self.history.remove(0);
        }
        Ok(())
    }
}

pub struct GitIntegrationQueue {
    db: Arc<Database>,
    root: PathBuf,
    base: PathBuf,
}
impl GitIntegrationQueue {
    pub fn for_project(db: Arc<Database>, path: &Path) -> Result<Self> {
        let root = GitRepository::discover(path)
            .map_err(sdk)?
            .ok_or_else(|| CoreError::invalid("not a Git repository"))?
            .root();
        Ok(Self::new(db, &root, ManagedWorktrees::dag_base(&root)))
    }
    pub fn new(db: Arc<Database>, root: impl Into<PathBuf>, base: impl Into<PathBuf>) -> Self {
        Self {
            db,
            root: root.into(),
            base: base.into(),
        }
    }
    fn repository(&self) -> Result<GitRepository> {
        GitRepository::discover(&self.root)
            .map_err(sdk)?
            .ok_or_else(|| CoreError::invalid("not a Git repository"))
    }
    fn manager(&self) -> ManagedWorktrees {
        ManagedWorktrees::new(&self.root, &self.base)
    }
    fn key(&self) -> Result<String> {
        let path = self.repository()?.root().canonicalize().map_err(io)?;
        Ok(format!(
            "{:x}",
            Sha256::digest(path.to_string_lossy().as_bytes())
        ))
    }
    fn lock(&self) -> Result<fs::File> {
        let path = self
            .repository()?
            .common_dir()
            .join("deepagent-integration.lock");
        if fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(CoreError::invalid("integration lock must not be a symlink"));
        }
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .map_err(io)?;
        fs2::FileExt::try_lock_exclusive(&file)
            .map_err(|_| CoreError::other("another integration operation is active"))?;
        Ok(file)
    }
    fn load(&self) -> Result<(Option<String>, Vec<IntegrationEntry>)> {
        let raw =
            DocumentStore::new(&self.db).get_body_bounded(COLLECTION, &self.key()?, 1024 * 1024)?;
        let rows: Vec<IntegrationEntry> = raw
            .as_deref()
            .map(serde_json::from_str)
            .transpose()
            .map_err(|_| CoreError::invalid("invalid integration queue"))?
            .unwrap_or_default();
        if rows.len() > MAX_ROWS {
            return Err(CoreError::invalid("integration queue exceeds its bound"));
        }
        Ok((raw, rows))
    }
    fn save(&self, raw: Option<&str>, rows: &[IntegrationEntry]) -> Result<()> {
        let key = self.key()?;
        let body = serde_json::to_string(rows).map_err(|e| CoreError::other(e.to_string()))?;
        if body.len() > 1024 * 1024 {
            return Err(CoreError::invalid(
                "integration queue exceeds its read budget; archive completed deliveries first",
            ));
        }
        let store = DocumentStore::new(&self.db);
        let saved = match raw {
            Some(raw) => {
                store.replace_body_if_unchanged(COLLECTION, &key, raw, &body, SystemClock.now())?
            }
            None => store.insert_if_absent(COLLECTION, &key, &body, SystemClock.now())?,
        };
        if !saved {
            return Err(CoreError::other(
                "integration queue changed; refresh before retrying",
            ));
        }
        Ok(())
    }
    pub fn list(&self) -> Result<Vec<IntegrationEntry>> {
        self.load().map(|(_, rows)| rows)
    }
    pub fn enqueue(&self, origin_run: &str, inputs: &[String]) -> Result<IntegrationEntry> {
        self.enqueue_for_baseline(
            origin_run,
            inputs,
            &self.manager().baseline_state().map_err(sdk)?,
        )
    }

    pub fn enqueue_for_baseline(
        &self,
        origin_run: &str,
        inputs: &[String],
        target: &deepagent_workspace::git_sdk::WorktreeBaseline,
    ) -> Result<IntegrationEntry> {
        let _lock = self.lock()?;
        if inputs.is_empty()
            || inputs.len() > 128
            || inputs.iter().any(|v| git2::Oid::from_str(v).is_err())
            || origin_run.len() > 128
        {
            return Err(CoreError::invalid("invalid integration inputs"));
        }
        let (raw, mut rows) = self.load()?;
        // A replayed DAG delivery never creates a second queue item.
        if let Some(existing) = rows
            .iter()
            .find(|r| r.origin_run == origin_run && r.inputs == inputs)
        {
            return Ok(existing.clone());
        }
        let mut digest = Sha256::new();
        for value in std::iter::once(self.key()?)
            .chain(std::iter::once(origin_run.to_string()))
            .chain(inputs.iter().cloned())
        {
            digest.update((value.len() as u64).to_le_bytes());
            digest.update(value.as_bytes());
        }
        let id = format!("{:x}", digest.finalize());
        if let Some(body) = DocumentStore::new(&self.db).get_body_bounded(
            "git_integration_archive_v1",
            &id,
            128 * 1024,
        )? {
            return serde_json::from_str(&body)
                .map_err(|_| CoreError::invalid("invalid archived integration"));
        }
        if rows.len() >= MAX_ROWS {
            return Err(CoreError::invalid(
                "integration queue is full; archive finished deliveries before enqueueing",
            ));
        }
        let mut entry = IntegrationEntry {
            frozen: Some(
                self.manager()
                    .freeze_integration_for(&id, inputs, target)
                    .map_err(sdk)?,
            ),
            id,
            origin_run: origin_run.into(),
            inputs: inputs.to_vec(),
            state: "queued".into(),
            candidate: None,
            error: None,
            attempts: Vec::new(),
            verification_required: false,
            verification: None,
            cleanup_state: String::new(),
            history_sequence: 0,
            history: Vec::new(),
        };
        entry.record("queued")?;
        rows.push(entry.clone());
        self.save(raw.as_deref(), &rows)?;
        Ok(entry)
    }
    pub fn prepare(&self, id: &str) -> Result<IntegrationEntry> {
        let _lock = self.lock()?;
        let (raw, mut rows) = self.load()?;
        let index = turn(&rows, id)?;
        if matches!(rows[index].state.as_str(), "merging" | "validating") {
            return Err(CoreError::invalid(
                "reconcile interrupted integration before rebuilding",
            ));
        }
        // Explicit prepare migrates old entries. Never accept an old candidate
        // without freezing and reviewing a new one against its recorded branch.
        if rows[index].frozen.is_none() {
            let target = self.manager().baseline_state().map_err(sdk)?;
            if rows[index]
                .candidate
                .as_ref()
                .is_some_and(|candidate| Some(&candidate.branch) != target.branch.as_ref())
            {
                return Err(CoreError::invalid(
                    "旧候选目标分支已改变，请切回原分支后重新生成",
                ));
            }
            rows[index].frozen = Some(
                self.manager()
                    .freeze_integration_for(&rows[index].id, &rows[index].inputs, &target)
                    .map_err(sdk)?,
            );
        }
        if rows[index].attempts.len() >= 16 {
            return Err(CoreError::invalid(
                "too many retained candidates; dismiss and inspect before requeueing",
            ));
        }
        let name = format!("integration-{}", uuid::Uuid::new_v4().simple());
        rows[index].attempts.push(name.clone());
        rows[index].state = "preparing".into();
        rows[index].verification = None;
        rows[index].record("preparing")?;
        self.save(raw.as_deref(), &rows)?;
        let raw = serde_json::to_string(&rows).map_err(|e| CoreError::other(e.to_string()))?;
        match self
            .manager()
            .prepare_frozen_integration(&name, rows[index].frozen.as_ref().unwrap())
        {
            Ok(candidate) => {
                rows[index].candidate = Some(candidate);
                rows[index].state = "prepared".into();
                rows[index].error = None;
                rows[index].record("prepared")?;
            }
            Err(e) => {
                rows[index].state = "blocked".into();
                rows[index].error = Some(e.to_string());
                rows[index].record("blocked")?;
            }
        }
        self.save(Some(&raw), &rows)?;
        Ok(rows[index].clone())
    }
    /// Explicit human review, distinct from automated test evidence. Models do
    /// not receive a tool that can self-approve this operation.
    pub fn accept(&self, id: &str, reviewed_revision: &str) -> Result<IntegrationEntry> {
        let _lock = self.lock()?;
        let (raw, mut rows) = self.load()?;
        let index = turn(&rows, id)?;
        if rows[index].state != "prepared" {
            return Err(CoreError::invalid(
                "prepare and review the integration first",
            ));
        }
        if rows[index].frozen.is_none() {
            return Err(CoreError::invalid("旧交付需要重新生成并审阅候选后合并"));
        }
        let candidate = rows[index]
            .candidate
            .clone()
            .ok_or_else(|| CoreError::invalid("candidate missing"))?;
        if candidate.revision != reviewed_revision {
            return Err(CoreError::invalid(
                "reviewed revision does not match candidate",
            ));
        }
        if rows[index].verification_required
            && !rows[index].verification.as_ref().is_some_and(|evidence| {
                evidence.status == "passed"
                    && evidence.revision == candidate.revision
                    && evidence.baseline == candidate.baseline
            })
        {
            return Err(CoreError::invalid(
                "当前候选尚未通过组合验证，请重新验证此版本",
            ));
        }
        rows[index].state = "merging".into();
        rows[index].record("merging")?;
        self.save(raw.as_deref(), &rows)?;
        let before = serde_json::to_string(&rows).map_err(|e| CoreError::other(e.to_string()))?;
        match self
            .manager()
            .apply_integration(&candidate, reviewed_revision)
        {
            Ok(()) => {
                rows[index].state = "merged".into();
                rows[index].error = None;
            }
            Err(e) => {
                rows[index].state = if self
                    .repository()?
                    .checkout_recovery()
                    .map_err(sdk)?
                    .is_some()
                {
                    "merging"
                } else {
                    "stale"
                }
                .into();
                rows[index].error = Some(e.to_string());
            }
        }
        let phase = rows[index].state.clone();
        rows[index].record(&phase)?;
        self.save(Some(&before), &rows)?;
        if rows[index].state != "merged" {
            return Err(CoreError::other(
                rows[index].error.clone().unwrap_or_default(),
            ));
        }
        Ok(rows[index].clone())
    }
    pub fn reconcile(&self, id: &str) -> Result<IntegrationEntry> {
        let _lock = self.lock()?;
        let (raw, mut rows) = self.load()?;
        let index = turn(&rows, id)?;
        if matches!(rows[index].state.as_str(), "preparing" | "validating") {
            if rows[index].state == "validating" {
                let candidate = rows[index]
                    .candidate
                    .as_ref()
                    .ok_or_else(|| CoreError::invalid("candidate missing"))?;
                self.manager()
                    .recover_execution(&candidate.name, &candidate.path)
                    .map_err(sdk)?;
                if let Some(evidence) = &mut rows[index].verification {
                    evidence.status = "interrupted".into();
                }
                rows[index].state = "validation_failed".into();
            } else {
                rows[index].state = "blocked".into();
            }
            rows[index].error = Some("交付阶段中断，成果和目录已保留；请重新生成或验证".into());
            rows[index].record("interrupted")?;
            self.save(raw.as_deref(), &rows)?;
            return Ok(rows[index].clone());
        }
        if rows[index].state != "merging" {
            return Err(CoreError::invalid("no interrupted integration"));
        }
        let repo = self.repository()?;
        if repo.checkout_recovery().map_err(sdk)?.is_some() {
            repo.recover_checkout().map_err(sdk)?;
        }
        let candidate = rows[index]
            .candidate
            .as_ref()
            .ok_or_else(|| CoreError::invalid("candidate missing"))?;
        let actual = git2::Repository::discover(&self.root).map_err(sdk)?;
        let branch = actual.find_reference(&candidate.branch).map_err(sdk)?;
        let oid = branch.peel_to_commit().map_err(sdk)?.id();
        let target = git2::Oid::from_str(&candidate.revision).map_err(sdk)?;
        rows[index].state =
            if oid == target || actual.graph_descendant_of(oid, target).map_err(sdk)? {
                "merged"
            } else {
                "stale"
            }
            .into();
        rows[index].error = None;
        let phase = format!("recovered_{}", rows[index].state);
        rows[index].record(&phase)?;
        self.save(raw.as_deref(), &rows)?;
        Ok(rows[index].clone())
    }
    pub fn abandon(&self, id: &str) -> Result<()> {
        let _lock = self.lock()?;
        let (raw, mut rows) = self.load()?;
        let row = rows
            .iter_mut()
            .find(|r| r.id == id)
            .ok_or_else(|| CoreError::not_found("integration item"))?;
        if matches!(row.state.as_str(), "merging" | "validating" | "preparing") {
            return Err(CoreError::invalid(
                "reconcile interrupted integration before dismissing",
            ));
        }
        if row.state == "merged" {
            return Err(CoreError::invalid(
                "merged delivery cannot be undone by dismissing",
            ));
        }
        row.state = "abandoned".into();
        row.record("abandoned")?;
        self.save(raw.as_deref(), &rows)
    }
    pub fn cleanup_candidate(&self, id: &str) -> Result<()> {
        let _lock = self.lock()?;
        let (raw, mut rows) = self.load()?;
        let index = rows
            .iter()
            .position(|r| r.id == id)
            .ok_or_else(|| CoreError::not_found("integration item"))?;
        if !terminal(&rows[index].state) {
            return Err(CoreError::invalid(
                "finish delivery before candidate cleanup",
            ));
        }
        rows[index].cleanup_state = "running".into();
        rows[index].record("cleanup_running")?;
        self.save(raw.as_deref(), &rows)?;
        let raw = serde_json::to_string(&rows)?;
        let cleanup = (|| {
            let repo = git2::Repository::discover(&self.root).map_err(sdk)?;
            for name in &rows[index].attempts {
                if repo.find_worktree(name).is_ok() {
                    self.manager().remove(name).map_err(sdk)?;
                } else if self.base.join(name).exists() {
                    return Err(CoreError::invalid(
                        "partial candidate directory retained; inspect it before archiving",
                    ));
                }
            }
            Ok(())
        })();
        rows[index].cleanup_state = if cleanup.is_ok() { "done" } else { "retained" }.into();
        let phase = format!("cleanup_{}", rows[index].cleanup_state);
        rows[index].record(&phase)?;
        self.save(Some(&raw), &rows)?;
        cleanup
    }
    pub fn archive(&self, id: &str) -> Result<()> {
        use deepagent_persistence::document_store::DocumentBodyChange;
        let _lock = self.lock()?;
        let (raw, mut rows) = self.load()?;
        let Some(index) = rows.iter().position(|r| r.id == id) else {
            let body = DocumentStore::new(&self.db)
                .get_body_bounded("git_integration_archive_v1", id, 128 * 1024)?
                .ok_or_else(|| CoreError::not_found("integration item"))?;
            let archived: IntegrationEntry = serde_json::from_str(&body)
                .map_err(|_| CoreError::invalid("invalid archived integration"))?;
            if let Some(frozen) = archived.frozen {
                self.manager().release_integration(&frozen).map_err(sdk)?;
            }
            return Ok(());
        };
        if !terminal(&rows[index].state) {
            return Err(CoreError::invalid(
                "only finished integrations can be archived",
            ));
        }
        let repo = git2::Repository::discover(&self.root).map_err(sdk)?;
        if rows[index]
            .attempts
            .iter()
            .any(|name| repo.find_worktree(name).is_ok() || self.base.join(name).exists())
        {
            return Err(CoreError::invalid(
                "clean retained candidates before archiving",
            ));
        }
        let mut row = rows.remove(index);
        row.record("archived")?;
        let audit = serde_json::to_string(&row).map_err(|e| CoreError::other(e.to_string()))?;
        let body = serde_json::to_string(&rows).map_err(|e| CoreError::other(e.to_string()))?;
        let key = self.key()?;
        if !DocumentStore::new(&self.db).compare_exchange_bodies(
            &[
                DocumentBodyChange {
                    collection: COLLECTION,
                    id: &key,
                    expected: raw.as_deref(),
                    body: &body,
                },
                DocumentBodyChange {
                    collection: "git_integration_archive_v1",
                    id,
                    expected: None,
                    body: &audit,
                },
            ],
            SystemClock.now(),
        )? {
            return Err(CoreError::other("integration archive changed; refresh"));
        }
        if let Some(frozen) = &row.frozen {
            self.manager().release_integration(frozen).map_err(sdk)?;
        }
        Ok(())
    }
}
fn terminal(state: &str) -> bool {
    matches!(state, "merged" | "abandoned")
}
fn turn(rows: &[IntegrationEntry], id: &str) -> Result<usize> {
    let index = rows
        .iter()
        .position(|r| !terminal(&r.state))
        .ok_or_else(|| CoreError::invalid("no pending integration"))?;
    if rows[index].id != id {
        return Err(CoreError::invalid("finish the preceding integration first"));
    }
    Ok(index)
}
fn sdk(e: git2::Error) -> CoreError {
    CoreError::other(format!("Git integration: {e}"))
}
fn io(e: std::io::Error) -> CoreError {
    CoreError::other(format!("Git integration storage: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use deepagent_workspace::git_sdk::ManagedWorktrees;
    use std::{fs, sync::Arc};

    #[test]
    fn git_p3_queue_freezes_target_and_outputs_and_accepts_concurrent_delivery_only_once() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("repo");
        let repo = git2::Repository::init(&path).unwrap();
        let mut config = repo.config().unwrap();
        config
            .set_str("core.hooksPath", "disabled-fixture-hooks")
            .unwrap();
        config.set_bool("commit.gpgsign", false).unwrap();
        config.set_bool("core.autocrlf", false).unwrap();
        fs::write(path.join("file"), "base\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("file")).unwrap();
        index.write().unwrap();
        let sig = git2::Signature::now("Fixture", "fixture@example.invalid").unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "base", &tree, &[])
            .unwrap();
        let baseline = repo.head().unwrap().target().unwrap();
        let branch = repo.head().unwrap().name().unwrap().to_string();
        let base = root.path().join("worktrees");
        let manager = ManagedWorktrees::new(&path, &base);
        let source = manager
            .create("source", &baseline.to_string(), &[])
            .unwrap();
        fs::write(source.join("file"), "frozen output\n").unwrap();
        let output = manager.snapshot("source", &source).unwrap();
        let db = Arc::new(Database::open(root.path().join("queue.db")).unwrap());
        let queue = Arc::new(GitIntegrationQueue::new(db.clone(), &path, &base));
        assert!(queue
            .enqueue("unpublished", &[baseline.to_string()])
            .is_err());
        let entry = queue.enqueue("run", std::slice::from_ref(&output)).unwrap();
        let frozen = entry.frozen.as_ref().unwrap();
        assert_eq!(frozen.branch, branch);
        repo.find_reference("refs/deepagent/dag-output/source")
            .unwrap()
            .delete()
            .unwrap();
        let other = repo
            .branch("other", &repo.find_commit(baseline).unwrap(), false)
            .unwrap();
        repo.set_head(other.get().name().unwrap()).unwrap();
        let blocked = queue.prepare(&entry.id).unwrap();
        assert_eq!(blocked.state, "blocked");
        assert!(blocked.error.unwrap().contains("branch changed"));
        repo.set_head(&branch).unwrap();
        let prepared = queue.prepare(&entry.id).unwrap();
        let revision = prepared.candidate.unwrap().revision;
        let barrier = Arc::new(std::sync::Barrier::new(2));
        let handles = (0..2)
            .map(|_| {
                let queue = queue.clone();
                let barrier = barrier.clone();
                let id = entry.id.clone();
                let revision = revision.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    queue.accept(&id, &revision)
                })
            })
            .collect::<Vec<_>>();
        assert_eq!(
            handles
                .into_iter()
                .filter_map(|h| h.join().unwrap().ok())
                .count(),
            1
        );
        assert_eq!(repo.head().unwrap().target().unwrap().to_string(), revision);
        assert_eq!(
            fs::read_to_string(path.join("file")).unwrap(),
            "frozen output\n"
        );
        queue.cleanup_candidate(&entry.id).unwrap();
        queue.archive(&entry.id).unwrap();
        assert!(repo
            .references_glob(&format!("refs/deepagent/integration/{}/*", entry.id))
            .unwrap()
            .next()
            .is_none());
    }
    #[test]
    fn git_integration_queue_reopens_preserves_order_and_recovers_published_delivery() {
        if let Some(root) = std::env::var_os("DEEPAGENT_GIT_QUEUE_REOPEN") {
            let root = std::path::PathBuf::from(root);
            let queue = GitIntegrationQueue::new(
                Arc::new(deepagent_persistence::Database::open(root.join("queue.db")).unwrap()),
                root.join("repo"),
                root.join("worktrees"),
            );
            let rows = queue.list().unwrap();
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[0].state, "prepared");
            let candidate = rows[0].candidate.as_ref().unwrap();
            queue.accept(&rows[0].id, &candidate.revision).unwrap();
            std::process::exit(0);
        }
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("repo");
        let repo = git2::Repository::init(&path).unwrap();
        let mut config = repo.config().unwrap();
        config
            .set_str("core.hooksPath", "disabled-fixture-hooks")
            .unwrap();
        config.set_bool("commit.gpgsign", false).unwrap();
        config.set_bool("core.autocrlf", false).unwrap();
        const SHARED: &str = "first\n1\n2\n3\n4\n5\n6\nlast\n";
        fs::write(path.join("file"), SHARED).unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(std::path::Path::new("file")).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let sig = git2::Signature::now("Fixture", "fixture@example.invalid").unwrap();
        repo.commit(Some("HEAD"), &sig, &sig, "base", &tree, &[])
            .unwrap();
        let base = root.path().join("worktrees");
        let manager = ManagedWorktrees::new(&path, &base);
        let source = manager
            .create("source", &manager.baseline().unwrap(), &[])
            .unwrap();
        fs::write(source.join("file"), SHARED.replace("first", "agent-a")).unwrap();
        let output = manager.snapshot("source", &source).unwrap();
        let source_b = manager
            .create("source_b", &manager.baseline().unwrap(), &[])
            .unwrap();
        fs::write(source_b.join("file"), SHARED.replace("last", "agent-b")).unwrap();
        fs::write(source_b.join("other"), "parallel agent\n").unwrap();
        let output_b = manager.snapshot("source_b", &source_b).unwrap();
        let db_path = root.path().join("queue.db");
        let open = || {
            GitIntegrationQueue::new(
                Arc::new(deepagent_persistence::Database::open(&db_path).unwrap()),
                &path,
                &base,
            )
        };
        let queue = open();
        let first = queue
            .enqueue("run-a", std::slice::from_ref(&output))
            .unwrap();
        let second = queue.enqueue("run-b", &[output_b]).unwrap();
        assert!(queue.prepare(&second.id).is_err());
        let prepared = queue.prepare(&first.id).unwrap();
        // Legacy rows must reject a changed target before creating any pins.
        let (raw, mut legacy) = queue.load().unwrap();
        manager
            .release_integration(legacy[0].frozen.as_ref().unwrap())
            .unwrap();
        legacy[0].frozen = None;
        queue.save(raw.as_deref(), &legacy).unwrap();
        let branch = repo.head().unwrap().name().unwrap().to_string();
        repo.branch(
            "legacy-other",
            &repo.head().unwrap().peel_to_commit().unwrap(),
            false,
        )
        .unwrap();
        repo.set_head("refs/heads/legacy-other").unwrap();
        assert!(queue.prepare(&first.id).is_err());
        assert!(repo
            .references_glob(&format!("refs/deepagent/integration/{}/*", first.id))
            .unwrap()
            .next()
            .is_none());
        repo.set_head(&branch).unwrap();
        assert!(queue
            .accept(&first.id, &prepared.candidate.unwrap().revision)
            .is_err());
        let prepared = queue.prepare(&first.id).unwrap();
        assert!(queue.accept(&first.id, "wrong-revision").is_err());
        drop(queue);
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "git_integration::tests::git_integration_queue_reopens_preserves_order_and_recovers_published_delivery"])
            .env("DEEPAGENT_GIT_QUEUE_REOPEN", root.path()).output().unwrap();
        assert!(
            child.status.success(),
            "{}",
            String::from_utf8_lossy(&child.stderr)
        );
        let queue = open();
        assert_eq!(queue.list().unwrap().len(), 2);
        let revision = prepared.candidate.as_ref().unwrap().revision.clone();
        assert!(
            queue.accept(&first.id, &revision).is_err(),
            "already integrated item must not execute twice"
        );
        assert_eq!(
            fs::read_to_string(path.join("file")).unwrap(),
            SHARED.replace("first", "agent-a")
        );
        assert_eq!(queue.list().unwrap()[0].state, "merged");
        let prepared_b = queue.prepare(&second.id).unwrap();
        let (raw, mut rows) = queue.load().unwrap();
        rows[1].state = "merging".into();
        queue.save(raw.as_deref(), &rows).unwrap();
        let candidate = prepared_b.candidate.unwrap();
        manager
            .apply_integration(&candidate, &candidate.revision)
            .unwrap();
        // Reopen after branch update but before the final database CAS.
        drop(queue);
        let queue = open();
        assert_eq!(queue.reconcile(&second.id).unwrap().state, "merged");
        assert_eq!(
            fs::read_to_string(path.join("file")).unwrap(),
            SHARED
                .replace("first", "agent-a")
                .replace("last", "agent-b"),
            "serial three-way delivery preserves both independent edits to the same file"
        );
        assert_eq!(
            fs::read_to_string(path.join("other")).unwrap(),
            "parallel agent\n"
        );
        let conflict = manager
            .create("conflict", &base_revision(&repo), &[])
            .unwrap();
        fs::write(conflict.join("file"), "conflicting reason\n").unwrap();
        let conflicting = manager.snapshot("conflict", &conflict).unwrap();
        let third = queue.enqueue("run-c", &[output, conflicting]).unwrap();
        let blocked = queue.prepare(&third.id).unwrap();
        assert_eq!(blocked.state, "blocked");
        assert!(blocked.error.unwrap().contains("file"));
        assert!(source.exists() && conflict.exists());
        queue.abandon(&third.id).unwrap();
        assert!(queue.archive(&first.id).is_err());
        queue.cleanup_candidate(&first.id).unwrap();
        queue.archive(&first.id).unwrap();
        assert_eq!(queue.list().unwrap().len(), 2);
        assert_eq!(
            queue
                .enqueue("run-a", std::slice::from_ref(&first.inputs[0]))
                .unwrap()
                .state,
            "merged"
        );
        assert_eq!(
            queue.list().unwrap().len(),
            2,
            "replay cannot duplicate an archived delivery"
        );
    }
    fn base_revision(repo: &git2::Repository) -> String {
        let mut walk = repo.revwalk().unwrap();
        walk.push_head().unwrap();
        walk.filter_map(|id| id.ok())
            .find(|id| repo.find_commit(*id).unwrap().parent_count() == 0)
            .unwrap()
            .to_string()
    }
}
