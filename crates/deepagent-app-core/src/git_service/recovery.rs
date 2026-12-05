use super::*;
use deepagent_workspace::git_sdk::{CheckoutRecovery, GitRepository, ManagedWorktrees};
use serde::Serialize;

#[derive(Serialize)]
pub struct GitRecoveryWorktreeDto {
    pub name: String,
    pub path: String,
    pub revision: String,
    pub managed: bool,
    pub locked: bool,
}
#[derive(Serialize)]
pub struct GitRecoveryStatusDto {
    pub checkout: Option<CheckoutRecovery>,
    pub worktrees: Vec<GitRecoveryWorktreeDto>,
    pub truncated: bool,
    pub outputs: Vec<GitRecoveryOutputDto>,
}
#[derive(Serialize)]
pub struct GitRecoveryOutputDto {
    pub name: String,
    pub revision: String,
    pub source_present: bool,
    pub integrated: bool,
}
impl GitService {
    pub fn integration_queue(
        &self,
        path: &str,
    ) -> Result<crate::git_integration::GitIntegrationQueue> {
        crate::git_integration::GitIntegrationQueue::for_project(
            self.projects.database(),
            Path::new(path),
        )
    }
    pub fn recovery_status(&self, path: &str) -> Result<GitRecoveryStatusDto> {
        let repository = open(path)?;
        let repo = git2::Repository::discover(&repository.root()).map_err(reads::sdk_error)?;
        let base = ManagedWorktrees::dag_base(&repository.root());
        let mut rows = Vec::new();
        let names = repo.worktrees().map_err(reads::sdk_error)?;
        for name in names.iter().take(100) {
            let name = name
                .map_err(reads::sdk_error)?
                .ok_or_else(|| deepagent_core::CoreError::invalid("non UTF-8 worktree name"))?;
            let worktree = repo.find_worktree(name).map_err(reads::sdk_error)?;
            if worktree.path() != base.join(name) {
                continue;
            }
            let child = git2::Repository::open(worktree.path()).map_err(reads::sdk_error)?;
            rows.push(GitRecoveryWorktreeDto {
                name: name.into(),
                path: worktree.path().to_string_lossy().into(),
                revision: child
                    .head()
                    .and_then(|h| h.peel_to_commit())
                    .map_err(reads::sdk_error)?
                    .id()
                    .to_string(),
                managed: child.path().join("deepagent-managed.json").is_file(),
                locked: worktree.is_locked().map_err(reads::sdk_error)?
                    != git2::WorktreeLockStatus::Unlocked,
            });
        }
        let head = repo
            .head()
            .and_then(|h| h.peel_to_commit())
            .ok()
            .map(|c| c.id());
        let mut outputs = Vec::new();
        let mut truncated = names.len() > 100;
        for reference in repo
            .references_glob("refs/deepagent/dag-output/*")
            .map_err(reads::sdk_error)?
            .take(101)
        {
            if outputs.len() == 100 {
                truncated = true;
                break;
            }
            let reference = reference.map_err(reads::sdk_error)?;
            let Some(oid) = reference.target() else {
                continue;
            };
            let name = reference
                .name()
                .map_err(reads::sdk_error)?
                .trim_start_matches("refs/deepagent/dag-output/");
            let integrated = match head {
                Some(head) => {
                    head == oid
                        || repo
                            .graph_descendant_of(head, oid)
                            .map_err(reads::sdk_error)?
                }
                None => false,
            };
            outputs.push(GitRecoveryOutputDto {
                name: name.into(),
                revision: oid.to_string(),
                source_present: repo.find_worktree(name).is_ok(),
                integrated,
            });
        }
        Ok(GitRecoveryStatusDto {
            checkout: repository.checkout_recovery().map_err(reads::sdk_error)?,
            worktrees: rows,
            truncated,
            outputs,
        })
    }
    pub fn recover_git_checkout(&self, path: &str) -> Result<String> {
        open(path)?.recover_checkout().map_err(reads::sdk_error)
    }
    pub fn recover_git_worktree(
        &self,
        path: &str,
        name: &str,
        action: &str,
        revision: &str,
    ) -> Result<()> {
        let root = open(path)?.root();
        let manager = ManagedWorktrees::new(&root, ManagedWorktrees::dag_base(&root));
        let expected = ManagedWorktrees::dag_base(&root).join(name);
        // Store remains the authority for recorded child lifecycle. The SDK's
        // OS lease additionally prevents recovery racing a live executor.
        if deepagent_persistence::subagent_store::SubagentRunStore::new(&self.projects.database())
            .has_active_worktree(&expected.to_string_lossy())?
        {
            return Err(deepagent_core::CoreError::invalid(
                "subagent is still active; finish/cancel it before worktree recovery",
            ));
        }
        match action {
            "unlock" => manager.recover_execution(name, &expected),
            "adopt" => manager.adopt_legacy(name, &expected, revision),
            "collect" => manager.collect_output(name, revision),
            "cleanup" => manager.remove(name),
            _ => {
                return Err(deepagent_core::CoreError::invalid(
                    "unknown worktree recovery action",
                ))
            }
        }
        .map_err(reads::sdk_error)
    }
}
fn open(path: &str) -> Result<GitRepository> {
    GitRepository::discover(Path::new(path))
        .map_err(reads::sdk_error)?
        .ok_or_else(|| deepagent_core::CoreError::invalid("not a Git repository"))
}
