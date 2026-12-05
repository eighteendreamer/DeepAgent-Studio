//! Managed detached DAG worktrees. Ownership is recorded in Git metadata;
//! scheduling and final delivery remain in their existing services.
use super::{writes, GitRepository};
use git2::{Error, Oid, Repository, WorktreeLockStatus};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    path::{Component, Path, PathBuf},
    time::{Duration, Instant},
};

mod frozen;
mod integration;
mod recovery;
mod sessions;
mod snapshots;
pub use frozen::FrozenIntegration;
pub use integration::IntegrationCandidate;
pub use recovery::ExecutionLease;
pub use sessions::{
    validate_session_name, SessionRemoval, SessionWorktree, MAX_SESSION_LISTED_FILES,
};
const MARKER: &str = "deepagent-managed.json";
const RUN_LOCK: &str = "DeepAgent active execution";

#[derive(Debug, Clone)]
pub struct ManagedWorktrees {
    root: PathBuf,
    base: PathBuf,
    timeout: Duration,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorktreeBaseline {
    pub branch: Option<String>,
    pub revision: String,
}

#[derive(Serialize, Deserialize)]
struct Ownership {
    version: u8,
    path: PathBuf,
    common: PathBuf,
    initial: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    owner: Option<String>,
}

struct SessionIdentity {
    branch: String,
    owner: Option<String>,
}

struct Operation {
    started: Instant,
    timeout: Duration,
}
impl Operation {
    fn lock(&self, repo: &Repository) -> Result<writes::WriteLock, Error> {
        self.check()?;
        let lock = writes::WriteLock::acquire_wait(
            repo,
            self.timeout.saturating_sub(self.started.elapsed()),
        )?;
        self.check()?;
        Ok(lock)
    }

    fn check(&self) -> Result<(), Error> {
        if self.started.elapsed() >= self.timeout {
            return Err(Error::from_str(
                "worktree operation deadline exceeded; partial workspace retained",
            ));
        }
        Ok(())
    }
}

impl ManagedWorktrees {
    pub fn dag_base(root: &Path) -> PathBuf {
        root.parent()
            .unwrap_or(root)
            .join(".deepagent-worktrees")
            .join(
                root.file_name()
                    .unwrap_or_else(|| std::ffi::OsStr::new("workspace")),
            )
    }
    pub fn new(root: impl Into<PathBuf>, base: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            base: base.into(),
            timeout: Duration::from_secs(30),
        }
    }

    /// Cooperative checkpoints, not an interrupt of a synchronous libgit2 call.
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    fn operation(&self) -> Result<(GitRepository, Operation), Error> {
        let operation = Operation {
            started: Instant::now(),
            timeout: self.timeout,
        };
        operation.check()?;
        let repo = GitRepository::discover(&self.root)?
            .ok_or_else(|| Error::from_str("not a working repository"))?;
        Ok((repo, operation))
    }

    fn path(&self, name: &str) -> Result<PathBuf, Error> {
        if name.is_empty()
            || name.len() > 96
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
        {
            return Err(Error::from_str(
                "worktree name must contain only ASCII letters, digits, '-' or '_'",
            ));
        }
        self.checked_path(name)
    }

    fn checked_path(&self, name: &str) -> Result<PathBuf, Error> {
        if name.is_empty()
            || name.len() > 96
            || name.starts_with('.')
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        {
            return Err(Error::from_str("invalid managed worktree name"));
        }
        let base = if self.base.is_absolute() {
            self.base.clone()
        } else {
            std::env::current_dir().map_err(io)?.join(&self.base)
        };
        if base.components().any(|p| matches!(p, Component::ParentDir)) {
            return Err(Error::from_str(
                "worktree base must not contain parent traversal",
            ));
        }
        let path = base.join(name);
        no_links(&path)?;
        Ok(path)
    }

    pub fn baseline(&self) -> Result<String, Error> {
        self.baseline_state().map(|state| state.revision)
    }

    pub fn baseline_state(&self) -> Result<WorktreeBaseline, Error> {
        let (repository, operation) = self.operation()?;
        let _lock = operation.lock(&repository.repo)?;
        let head = repository.repo.head()?;
        let revision = head.peel_to_commit()?.id().to_string();
        Ok(WorktreeBaseline {
            branch: if head.is_branch() {
                Some(head.name()?.into())
            } else {
                None
            },
            revision,
        })
    }

    pub fn create(&self, name: &str, baseline: &str, inputs: &[String]) -> Result<PathBuf, Error> {
        let path = self.path(name)?;
        let (repository, operation) = self.operation()?;
        let repo = &repository.repo;
        let _lock = operation.lock(repo)?;
        let _mutation = crate::GitContextMutation::all_workspaces();
        if path.exists()
            || repo.find_worktree(name).is_ok()
            || repo.find_reference(&output_ref(name)).is_ok()
        {
            return Err(Error::from_str(
                "worktree path, metadata or published output already exists",
            ));
        }
        let mut revision = repo.find_commit(Oid::from_str(baseline)?)?.id();
        if !inputs.is_empty() {
            writes::ensure_commit_policy(repo)?;
        }
        for input in inputs {
            operation.check()?;
            revision = snapshots::merge(repo, revision, Oid::from_str(input)?).map_err(|e| {
                Error::from_str(&format!(
                    "dependency integration failed; source worktrees retained: {e}"
                ))
            })?;
        }
        self.provision(repo, name, path, revision, None, &operation)
    }

    fn provision(
        &self,
        repo: &Repository,
        name: &str,
        path: PathBuf,
        revision: Oid,
        identity: Option<SessionIdentity>,
        operation: &Operation,
    ) -> Result<PathBuf, Error> {
        writes::ensure_hooks_supported(
            repo,
            &[
                "post-checkout",
                "post-index-change",
                "reference-transaction",
            ],
        )?;
        if path.exists() || repo.find_worktree(name).is_ok() {
            return Err(Error::from_str(
                "managed worktree path or metadata already exists",
            ));
        }
        let commit = repo.find_commit(revision)?;
        snapshots::check_tree(repo, &commit.tree()?, operation)?;
        operation.check()?;
        fs::create_dir_all(path.parent().unwrap()).map_err(io)?;
        no_links(&path)?;
        // git2 0.21 exposes branch-based creation. DAG callers detach and remove
        // their private bridge; ordinary sessions keep their named branch.
        let reference_name = identity
            .as_ref()
            .map(|session| format!("refs/heads/{}", session.branch))
            .unwrap_or_else(|| format!("refs/heads/deepagent-dag/{name}"));
        let reference = repo.reference_matching(
            &reference_name,
            revision,
            false,
            Oid::ZERO_SHA1,
            "DeepAgent provision",
        )?;
        let mut options = git2::WorktreeAddOptions::new();
        options.reference(Some(&reference));
        let worktree = repo.worktree(name, &path, Some(&options)).map_err(|error| {
            Error::from_str(&format!(
                "worktree preparation failed; partial path {} and reference {reference_name} retained: {error}",
                path.display()
            ))
        })?;
        let child = Repository::open(worktree.path())?;
        if identity.is_none() {
            child.set_head_detached(revision)?;
            remove_bridge(repo, &reference_name, revision)?;
        }
        let marker = Ownership {
            version: 1,
            path: path.canonicalize().map_err(io)?,
            common: repo.commondir().canonicalize().map_err(io)?,
            initial: revision.to_string(),
            branch: identity.as_ref().map(|session| session.branch.clone()),
            owner: identity.and_then(|session| session.owner),
        };
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(child.path().join(MARKER))
            .map_err(io)?;
        file.write_all(&serde_json::to_vec(&marker).map_err(|e| Error::from_str(&e.to_string()))?)
            .map_err(io)?;
        file.sync_all().map_err(io)?;
        tracing::info!(worktree = name, revision = %revision, "created native managed workspace");
        Ok(path)
    }

    fn open(
        &self,
        repo: &Repository,
        name: &str,
        expected: Option<&Path>,
    ) -> Result<(Repository, Ownership, git2::Worktree), Error> {
        let result = self.open_managed(repo, name, expected)?;
        if result.1.branch.is_some() {
            return Err(Error::from_str(
                "DAG operation requires a detached workspace",
            ));
        }
        Ok(result)
    }

    fn open_managed(
        &self,
        repo: &Repository,
        name: &str,
        expected: Option<&Path>,
    ) -> Result<(Repository, Ownership, git2::Worktree), Error> {
        let path = self.checked_path(name)?;
        let worktree = repo.find_worktree(name)?;
        worktree.validate()?;
        let canonical = path.canonicalize().map_err(io)?;
        if worktree.path().canonicalize().map_err(io)? != canonical
            || expected.is_some_and(|p| p.canonicalize().ok().as_ref() != Some(&canonical))
        {
            return Err(Error::from_str("worktree does not match its managed path"));
        }
        let child = Repository::open(&path)?;
        let metadata = repo.commondir().join("worktrees").join(name);
        no_links(&metadata)?;
        if child.path().canonicalize().map_err(io)? != metadata.canonicalize().map_err(io)?
            || child.commondir().canonicalize().map_err(io)?
                != repo.commondir().canonicalize().map_err(io)?
        {
            return Err(Error::from_str(
                "worktree Git metadata belongs to another repository",
            ));
        }
        let marker_path = child.path().join(MARKER);
        no_links(&marker_path)?;
        if fs::metadata(&marker_path).map_err(io)?.len() > 16_384 {
            return Err(Error::from_str("invalid worktree ownership marker"));
        }
        let marker: Ownership = serde_json::from_slice(&fs::read(marker_path).map_err(io)?)
            .map_err(|e| Error::from_str(&format!("worktree ownership: {e}")))?;
        let correct_head = match marker.branch.as_deref() {
            None => child.head_detached()?,
            Some(branch) => {
                !child.head_detached()? && child.head()?.name()? == format!("refs/heads/{branch}")
            }
        };
        if marker.version != 1
            || marker.path != canonical
            || marker.common != repo.commondir().canonicalize().map_err(io)?
            || !correct_head
        {
            return Err(Error::from_str(
                "managed worktree ownership or HEAD changed",
            ));
        }
        if child.path().join("index.lock").exists() || child.state() != git2::RepositoryState::Clean
        {
            return Err(Error::from_str("worktree has an active Git operation"));
        }
        Ok((child, marker, worktree))
    }

    pub fn snapshot(&self, name: &str, expected: &Path) -> Result<String, Error> {
        let (repository, operation) = self.operation()?;
        let _lock = operation.lock(&repository.repo)?;
        let _mutation = crate::GitContextMutation::all_workspaces();
        let (child, marker, worktree) = self.open(&repository.repo, name, Some(expected))?;
        unlocked(&worktree)?;
        check_directory(expected, &operation)?;
        snapshots::publish(&child, &marker, name, &operation).map(|id| id.to_string())
    }

    pub fn set_running(&self, name: &str, expected: &Path, running: bool) -> Result<(), Error> {
        let (repository, operation) = self.operation()?;
        let _lock = operation.lock(&repository.repo)?;
        let (_, _, worktree) = self.open(&repository.repo, name, Some(expected))?;
        if running {
            unlocked(&worktree)?;
            worktree.lock(Some(RUN_LOCK))
        } else {
            match worktree.is_locked()? {
                WorktreeLockStatus::Locked(Some(reason)) if reason == RUN_LOCK => worktree.unlock(),
                _ => Err(Error::from_str(
                    "execution lock changed; retaining worktree",
                )),
            }
        }
    }

    /// Delete only data recoverable from its baseline or immutable output.
    /// Published references deliberately survive cleanup.
    pub fn remove(&self, name: &str) -> Result<(), Error> {
        let (repository, operation) = self.operation()?;
        let _lock = operation.lock(&repository.repo)?;
        let _mutation = crate::GitContextMutation::all_workspaces();
        let (child, marker, worktree) = self.open(&repository.repo, name, None)?;
        unlocked(&worktree)?;
        snapshots::check_removal(&child, &marker, name, &operation)?;
        let path = self.path(name)?;
        check_directory(&path, &operation)?;
        operation.check()?;
        drop(child);
        let mut options = git2::WorktreePruneOptions::new();
        options.valid(true).working_tree(true);
        worktree.prune(Some(&mut options))?;
        tracing::info!(
            worktree = name,
            "removed recoverable managed workspace; output reference retained"
        );
        Ok(())
    }
}

fn output_ref(name: &str) -> String {
    format!("refs/deepagent/dag-output/{name}")
}

fn remove_bridge(repo: &Repository, name: &str, expected: Oid) -> Result<(), Error> {
    let mut transaction = repo.transaction()?;
    transaction.lock_ref(name)?;
    if repo.find_reference(name)?.target() != Some(expected) {
        return Err(Error::from_str(
            "worktree bridge reference changed; retaining it",
        ));
    }
    transaction.remove(name)?;
    transaction.commit()
}
fn io(e: std::io::Error) -> Error {
    Error::from_str(&e.to_string())
}
fn unlocked(worktree: &git2::Worktree) -> Result<(), Error> {
    if worktree.is_locked()? != WorktreeLockStatus::Unlocked {
        return Err(Error::from_str(
            "worktree is locked; active execution or user lock retained",
        ));
    }
    Ok(())
}

fn no_links(path: &Path) -> Result<(), Error> {
    for ancestor in path.ancestors() {
        match fs::symlink_metadata(ancestor) {
            Ok(meta) => {
                #[cfg(windows)]
                {
                    use std::os::windows::fs::MetadataExt;
                    if meta.file_attributes() & 0x400 != 0 {
                        return Err(Error::from_str("worktree path crosses a reparse point"));
                    }
                }
                if meta.file_type().is_symlink() {
                    return Err(Error::from_str("worktree path crosses a symlink"));
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(io(e)),
        }
    }
    Ok(())
}

fn check_directory(path: &Path, operation: &Operation) -> Result<(), Error> {
    operation.check()?;
    no_links(path)?;
    for entry in fs::read_dir(path).map_err(io)? {
        let entry = entry.map_err(io)?;
        no_links(&entry.path())?;
        if entry.file_type().map_err(io)?.is_dir() {
            check_directory(&entry.path(), operation)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_worktree_bridge_removal_checks_target_under_reference_lock() {
        let root = tempfile::tempdir().unwrap();
        let repo = Repository::init(root.path()).unwrap();
        let first = repo.blob(b"first").unwrap();
        let other = repo.blob(b"other").unwrap();
        let name = "refs/deepagent/test-bridge";
        repo.reference(name, first, false, "fixture").unwrap();
        assert!(remove_bridge(&repo, name, other).is_err());
        assert_eq!(repo.find_reference(name).unwrap().target(), Some(first));
        remove_bridge(&repo, name, first).unwrap();
        assert!(repo.find_reference(name).is_err());
    }
}
