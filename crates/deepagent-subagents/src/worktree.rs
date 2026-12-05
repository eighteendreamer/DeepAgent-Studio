//! Git worktree isolation (开发计划.md Phase 6 §3).
//!
//! Each sub-agent must run in its own workspace so parallel agents do not
//! overwrite each other's code ("Worktree | 0 覆盖"). This module abstracts
//! worktree provisioning behind [`WorktreeProvider`]. The production provider
//! uses the shared Git SDK; tests can use an in-memory provider.

use async_trait::async_trait;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use deepagent_core::error::{CoreError, Result};

/// A handle to an isolated worktree assigned to a sub-agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worktree {
    /// Branch / worktree name.
    pub name: String,
    /// Filesystem path of the worktree.
    pub path: String,
}

/// A retained node workspace and its immutable, Git-addressable output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorktreeOutput {
    pub worktree: Worktree,
    /// None only for a failed publication or a filesystem-free test provider.
    pub revision: Option<String>,
}

/// Provisions and tears down isolated worktrees.
#[async_trait]
pub trait WorktreeProvider: Send + Sync {
    /// Freeze the plan baseline before any scheduling or provisioning starts.
    async fn freeze_baseline(&self) -> Result<()> {
        Ok(())
    }
    /// Create an isolated worktree named `name`. Must fail if a worktree with
    /// that name already exists (prevents two agents sharing one).
    async fn create(&self, name: &str) -> Result<Worktree>;

    /// Provision a node from its dependencies' published outputs. Providers
    /// must not silently replace dependency files with the original HEAD.
    async fn create_from(&self, name: &str, inputs: &[WorktreeOutput]) -> Result<Worktree>;

    /// Publish tracked changes and non-ignored untracked files, without
    /// changing the node's HEAD/index or deleting its workspace.
    async fn snapshot(&self, worktree: &Worktree) -> Result<WorktreeOutput>;

    /// Protect a workspace during execution. A dropped run intentionally leaves
    /// the durable lock for explicit recovery rather than risking deletion.
    async fn set_running(&self, _worktree: &Worktree, _running: bool) -> Result<()> {
        Ok(())
    }

    /// Remove a previously created worktree.
    async fn remove(&self, name: &str) -> Result<()>;
}

/// SDK-backed detached worktrees. The scheduler retains all outputs until
/// explicit, recoverability-checked cleanup.
#[derive(Debug, Clone)]
pub struct GitWorktrees {
    sdk: deepagent_workspace::git_sdk::ManagedWorktrees,
    timeout: Duration,
    baseline: Arc<tokio::sync::OnceCell<deepagent_workspace::git_sdk::WorktreeBaseline>>,
    gate: Arc<tokio::sync::Mutex<()>>,
    leases:
        Arc<Mutex<std::collections::HashMap<String, deepagent_workspace::git_sdk::ExecutionLease>>>,
}

impl GitWorktrees {
    pub fn new(repo_root: impl Into<PathBuf>, base: impl Into<PathBuf>) -> Self {
        Self {
            sdk: deepagent_workspace::git_sdk::ManagedWorktrees::new(repo_root, base),
            timeout: Duration::from_secs(30),
            baseline: Arc::new(tokio::sync::OnceCell::new()),
            gate: Arc::new(tokio::sync::Mutex::new(())),
            leases: Arc::default(),
        }
    }

    /// Queue and cooperative SDK deadline. A running synchronous SDK call is
    /// awaited to completion; it is never misreported as killed on timeout.
    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self.sdk = self.sdk.with_timeout(timeout);
        self
    }

    async fn worker<T, F, E>(&self, operation: F) -> Result<T>
    where
        T: Send + 'static,
        F: FnOnce(deepagent_workspace::git_sdk::ManagedWorktrees) -> std::result::Result<T, E>
            + Send
            + 'static,
        E: std::fmt::Display + Send + 'static,
    {
        static WORKERS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
        let gate = tokio::time::timeout(self.timeout, self.gate.clone().lock_owned())
            .await
            .map_err(|_| CoreError::other("worktree operation queue timed out"))?;
        let permit = tokio::time::timeout(self.timeout, WORKERS.acquire())
            .await
            .map_err(|_| CoreError::other("worktree worker queue timed out"))?
            .map_err(|e| CoreError::other(e.to_string()))?;
        let sdk = self.sdk.clone();
        tokio::task::spawn_blocking(move || {
            let _gate = gate;
            let _permit = permit;
            operation(sdk).map_err(|error| CoreError::other(format!("Git SDK worktree: {error}")))
        })
        .await
        .map_err(|error| CoreError::other(format!("Git SDK worker failed: {error}")))?
    }

    async fn baseline(&self) -> Result<&str> {
        self.baseline_state()
            .await
            .map(|state| state.revision.as_str())
    }

    pub async fn baseline_state(&self) -> Result<&deepagent_workspace::git_sdk::WorktreeBaseline> {
        self.baseline
            .get_or_try_init(|| self.worker(|sdk| sdk.baseline_state()))
            .await
    }
}

#[async_trait]
impl WorktreeProvider for GitWorktrees {
    async fn freeze_baseline(&self) -> Result<()> {
        self.baseline().await.map(|_| ())
    }
    async fn create(&self, name: &str) -> Result<Worktree> {
        self.create_from(name, &[]).await
    }

    async fn create_from(&self, name: &str, inputs: &[WorktreeOutput]) -> Result<Worktree> {
        let name = name.to_string();
        let revisions = inputs
            .iter()
            .map(|input| {
                input.revision.clone().ok_or_else(|| {
                    CoreError::invalid("dependency output has no published Git revision")
                })
            })
            .collect::<Result<Vec<_>>>()?;
        let baseline = self.baseline().await?.to_string();
        let selected = name.clone();
        let path = self
            .worker(move |sdk| sdk.create(&selected, &baseline, &revisions))
            .await?;
        Ok(Worktree {
            name,
            path: path.to_string_lossy().into_owned(),
        })
    }

    async fn snapshot(&self, worktree: &Worktree) -> Result<WorktreeOutput> {
        let selected = worktree.clone();
        let revision = self
            .worker(move |sdk| sdk.snapshot(&selected.name, Path::new(&selected.path)))
            .await?;
        Ok(WorktreeOutput {
            worktree: worktree.clone(),
            revision: Some(revision),
        })
    }

    async fn set_running(&self, worktree: &Worktree, running: bool) -> Result<()> {
        let selected = worktree.clone();
        let leases = self.leases.clone();
        self.worker(move |sdk| {
            let mut leases = leases
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if running {
                let lease = sdk
                    .begin_execution(&selected.name, Path::new(&selected.path))
                    .map_err(|e| CoreError::other(e.to_string()))?;
                leases.insert(selected.name, lease);
            } else {
                if !leases.contains_key(&selected.name) {
                    return Err(git_lease_error());
                }
                sdk.set_running(&selected.name, Path::new(&selected.path), false)
                    .map_err(|e| CoreError::other(e.to_string()))?;
                leases.remove(&selected.name);
            }
            Ok::<_, deepagent_core::CoreError>(())
        })
        .await
    }

    async fn remove(&self, name: &str) -> Result<()> {
        let name = name.to_string();
        self.worker(move |sdk| sdk.remove(&name)).await
    }
}

fn git_lease_error() -> CoreError {
    CoreError::other("execution lease is not owned by this provider")
}

/// An in-memory worktree provider for tests / dry runs. Tracks names and
/// fabricates paths; performs no filesystem or git operations.
#[derive(Debug, Default)]
pub struct InMemoryWorktrees {
    base: String,
    active: Mutex<BTreeSet<String>>,
}

impl InMemoryWorktrees {
    /// Build with a base directory used to fabricate worktree paths.
    pub fn new(base: impl Into<String>) -> Self {
        Self {
            base: base.into(),
            active: Mutex::new(BTreeSet::new()),
        }
    }

    /// Currently active worktree names.
    pub fn active(&self) -> Vec<String> {
        self.active
            .lock()
            .expect("worktrees poisoned")
            .iter()
            .cloned()
            .collect()
    }
}

#[async_trait]
impl WorktreeProvider for InMemoryWorktrees {
    async fn create_from(&self, name: &str, _inputs: &[WorktreeOutput]) -> Result<Worktree> {
        self.create(name).await
    }

    async fn snapshot(&self, worktree: &Worktree) -> Result<WorktreeOutput> {
        Ok(WorktreeOutput {
            worktree: worktree.clone(),
            revision: None,
        })
    }

    async fn create(&self, name: &str) -> Result<Worktree> {
        let mut active = self.active.lock().expect("worktrees poisoned");
        if active.contains(name) {
            return Err(CoreError::invalid(format!(
                "worktree '{name}' already exists"
            )));
        }
        active.insert(name.to_string());
        Ok(Worktree {
            name: name.to_string(),
            path: format!("{}/{}", self.base.trim_end_matches('/'), name),
        })
    }

    async fn remove(&self, name: &str) -> Result<()> {
        let mut active = self.active.lock().expect("worktrees poisoned");
        if !active.remove(name) {
            return Err(CoreError::not_found(format!("worktree '{name}'")));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[tokio::test]
    async fn creates_and_removes_worktree() {
        let provider = InMemoryWorktrees::new("/tmp/wt");
        let wt = provider.create("agent-backend").await.unwrap();
        assert_eq!(wt.path, "/tmp/wt/agent-backend");
        assert_eq!(provider.active(), vec!["agent-backend".to_string()]);
        provider.remove("agent-backend").await.unwrap();
        assert!(provider.active().is_empty());
    }

    #[tokio::test]
    async fn rejects_duplicate_worktree() {
        let provider = InMemoryWorktrees::new("/tmp/wt");
        provider.create("dup").await.unwrap();
        assert!(provider.create("dup").await.is_err());
    }

    #[tokio::test]
    async fn remove_unknown_errors() {
        let provider = InMemoryWorktrees::new("/tmp/wt");
        assert!(provider.remove("ghost").await.is_err());
    }

    #[tokio::test]
    async fn git_provider_rejects_unsafe_names_before_running_git() {
        let provider = GitWorktrees::new(".", ".deepagent/worktrees");
        assert!(provider.create("../escape").await.is_err());
        assert!(provider.remove("nested/path").await.is_err());
    }

    #[tokio::test]
    async fn git_provider_creates_and_removes_real_detached_worktree() {
        if std::process::Command::new("git")
            .arg("--version")
            .output()
            .is_err()
        {
            return;
        }
        let temp = tempfile::tempdir().unwrap();
        let repo = temp.path().join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        run_git(&repo, &["init"]);
        run_git(
            &repo,
            &["config", "user.email", "deepagent@example.invalid"],
        );
        run_git(&repo, &["config", "user.name", "DeepAgent Test"]);
        std::fs::write(repo.join("README.md"), "fixture").unwrap();
        run_git(&repo, &["add", "README.md"]);
        run_git(&repo, &["commit", "-m", "fixture"]);

        let provider = GitWorktrees::new(&repo, temp.path().join("worktrees"));
        let worktree = provider.create("child_1").await.unwrap();
        assert!(Path::new(&worktree.path).join("README.md").is_file());
        provider.remove("child_1").await.unwrap();
        assert!(!Path::new(&worktree.path).exists());
    }

    fn run_git(repo: &Path, args: &[&str]) {
        let output = std::process::Command::new("git")
            .arg("-C")
            .arg(repo)
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
