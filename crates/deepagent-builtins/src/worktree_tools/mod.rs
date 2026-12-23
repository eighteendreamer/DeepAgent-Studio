//! Worktree model tools (`enter_worktree` / `exit_worktree`).
//!
//! Aligned with Claude Code's `EnterWorktreeTool` / `ExitWorktreeTool`
//! (restored-src/src/tools/EnterWorktreeTool, ExitWorktreeTool):
//! - `enter_worktree` creates an isolated git worktree on a fresh branch based
//!   on HEAD, and records it as the session's active worktree.
//! - `exit_worktree` ends that session with `action: keep | remove`; `remove`
//!   refuses when uncommitted files or unmerged commits exist unless the model
//!   explicitly passes `discard_changes: true` (CC's sole destructive gate).
//! - Only the worktree bound by `enter_worktree` to this conversation can be
//!   exited. Standalone callers without persistence retain run-local scope.
//!
//! Divergences from CC (documented, architecture-driven):
//! - CC switches the whole session cwd (`process.chdir`) into the worktree.
//!   This runtime roots every tool at the fixed [`WorkspaceRoot`], so instead
//!   the worktree lives *inside* the workspace at `.deepagent/worktrees/<name>`
//!   (CC uses the in-repo `.claude/worktrees/` for the same reason) and the
//!   model works in it via relative paths. Native operations use Git's local
//!   info/exclude; compatibility backends must already ignore the directory.
//! - Main host conversations persist their binding through the existing
//!   DocumentStore. Standalone/remote callers can retain per-run state.

pub use deepagent_workspace::git_sdk::SessionWorktree as ActiveWorktree;
use deepagent_workspace::git_sdk::{
    SessionRemoval, WriteRequest, MAX_SESSION_LISTED_FILES as MAX_LISTED_FILES,
};
use std::sync::Arc;

use async_trait::async_trait;

use deepagent_core::error::Result;
use deepagent_tools::permission::{Permission, PermissionSet, RiskLevel};
use deepagent_tools::{Tool, ToolDescriptor, ToolOutput};

use crate::bash_tool::CommandExecutor;

/// Canonical name of the enter tool.
pub const ENTER_WORKTREE_TOOL_NAME: &str = "enter_worktree";
/// Canonical name of the exit tool.
pub const EXIT_WORKTREE_TOOL_NAME: &str = "exit_worktree";

/// Where managed worktrees live, relative to the workspace root (in-repo,
/// mirroring CC's `.claude/worktrees/`).
const WORKTREE_DIR: &str = ".deepagent/worktrees";
/// Branch prefix for managed worktree branches.
const BRANCH_PREFIX: &str = "wt/";
mod persistence;
pub use persistence::WorktreeSessionPersistence;
/// Shared invocation gate and cache. Persistent host conversations load the
/// authoritative binding journal when invoking a worktree tool.
pub type WorktreeSessionState = Arc<tokio::sync::Mutex<Option<ActiveWorktree>>>;

/// Create a fresh empty session state shared by the enter/exit tool pair.
pub fn worktree_session_state() -> WorktreeSessionState {
    Arc::new(tokio::sync::Mutex::new(None))
}

/// CC `validateWorktreeSlug` equivalent: letters, digits, dots, underscores
/// and dashes per segment; we keep a single flat segment and 64-char cap.
fn validate_worktree_name(name: &str) -> std::result::Result<(), String> {
    deepagent_workspace::git_sdk::validate_session_name(name).map_err(|e| e.to_string())
}

/// Random fallback name when the model omits one (CC generates one too).
fn generated_name() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as u64 ^ (d.as_secs() << 20))
        .unwrap_or(0);
    format!("wt-{nanos:08x}")
}

/// Run a git command via the executor, mapping transport errors to failures.
async fn git<E: CommandExecutor>(
    executor: &E,
    cwd: &str,
    command: &str,
) -> std::result::Result<(i32, String, String), String> {
    match executor.run(command, cwd).await {
        Ok(out) => Ok((
            out.exit_code.unwrap_or(-1),
            out.stdout.trim().to_string(),
            out.stderr.trim().to_string(),
        )),
        Err(e) => Err(format!("failed to run `{command}`: {e}")),
    }
}

/// `enter_worktree`: create an isolated git worktree and record it as the
/// run's active worktree session.
pub struct EnterWorktreeTool<E: CommandExecutor> {
    executor: E,
    cwd: String,
    state: WorktreeSessionState,
    persistence: Option<Arc<WorktreeSessionPersistence>>,
}

impl<E: CommandExecutor> EnterWorktreeTool<E> {
    /// Build rooted at `cwd` (the workspace/repo directory) with the shared
    /// session `state`.
    pub fn new(executor: E, cwd: impl Into<String>, state: WorktreeSessionState) -> Self {
        Self {
            executor,
            cwd: cwd.into(),
            state,
            persistence: None,
        }
    }

    pub(crate) fn with_persistence(
        mut self,
        persistence: Option<Arc<WorktreeSessionPersistence>>,
    ) -> Self {
        self.persistence = persistence;
        self
    }
}

#[async_trait]
impl<E: CommandExecutor> Tool for EnterWorktreeTool<E> {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: ENTER_WORKTREE_TOOL_NAME.into(),
            description: "Create an isolated git worktree (new branch based on HEAD) under \
                          .deepagent/worktrees/ and make it this session's active worktree. Use \
                          ONLY when the user explicitly asks to work in a worktree. Work inside \
                          it via its returned path; finish with exit_worktree. Args: { name?: \
                          string }."
                .into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "name": {
                        "type": "string",
                        "description": "Optional worktree name (letters, digits, dots, underscores, dashes; max 64). Generated if omitted."
                    }
                }
            }),
            risk: RiskLevel::Low,
            required_permissions: PermissionSet::from_iter_perms([Permission::WorkspaceWrite]),
        }
    }

    async fn invoke(&self, args: serde_json::Value) -> Result<ToolOutput> {
        let _git_context = deepagent_workspace::GitContextMutation::all_workspaces();
        let mut slot = self.state.lock().await;
        if self.executor.native_git() {
            if let Some(store) = self.persistence.as_ref() {
                let name = args
                    .get("name")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .map(str::to_owned);
                if let Some(name) = name.as_deref() {
                    if let Err(error) = validate_worktree_name(name) {
                        return Ok(ToolOutput::failure(error));
                    }
                }
                return Ok(match store.enter(&self.executor, name.as_deref()).await {
                    Ok(active) => {
                        let result = entered_output(&active);
                        *slot = Some(active);
                        result
                    }
                    Err(error) => ToolOutput::failure(error),
                });
            }
        }
        if let Some(active) = slot.as_ref() {
            return Ok(ToolOutput::failure(format!(
                "already in a worktree session at {}; call exit_worktree first",
                active.path
            )));
        }

        let name = match args.get("name").and_then(|v| v.as_str()) {
            Some(raw) => {
                let trimmed = raw.trim().to_string();
                if let Err(reason) = validate_worktree_name(&trimmed) {
                    return Ok(ToolOutput::failure(reason));
                }
                trimmed
            }
            None => generated_name(),
        };

        if self.executor.native_git() {
            let request = WriteRequest::EnterWorktree {
                name: name.clone(),
                owner: None,
            };
            let active: ActiveWorktree =
                match native_result(self.executor.write_git(request, &self.cwd).await) {
                    Ok(active) => active,
                    Err(error) => return Ok(ToolOutput::failure(error)),
                };
            let result = entered_output(&active);
            *slot = Some(active);
            return Ok(result);
        }

        // Must be a git repository with at least one commit (branch base).
        match git(
            &self.executor,
            &self.cwd,
            "git rev-parse --is-inside-work-tree",
        )
        .await
        {
            Ok((0, _, _)) => {}
            Ok((_, _, stderr)) => {
                return Ok(ToolOutput::failure(format!(
                    "not a git repository: {stderr}"
                )))
            }
            Err(e) => return Ok(ToolOutput::failure(e)),
        }
        let base_commit = match git(&self.executor, &self.cwd, "git rev-parse HEAD").await {
            Ok((0, stdout, _)) => stdout,
            Ok((_, _, stderr)) => {
                return Ok(ToolOutput::failure(format!(
                    "repository has no commits yet (worktrees need a HEAD): {stderr}"
                )))
            }
            Err(e) => return Ok(ToolOutput::failure(e)),
        };

        // A remote/confined executor must never update the host ignore file.
        match git(&self.executor, &self.cwd, &format!("git check-ignore -q {WORKTREE_DIR}")).await {
            Ok((0, _, _)) => {},
            Ok((1, _, _)) => return Ok(ToolOutput::failure(format!("configure {WORKTREE_DIR}/ as ignored in the selected backend before entering a worktree"))),
            Ok((code, _, stderr)) => return Ok(ToolOutput::failure(format!("cannot inspect target ignore rules (exit {code}): {stderr}"))),
            Err(error) => return Ok(ToolOutput::failure(error)),
        }

        let rel_path = format!("{WORKTREE_DIR}/{name}");
        let branch = format!("{BRANCH_PREFIX}{name}");
        let command = format!("git worktree add \"{rel_path}\" -b \"{branch}\"");
        match git(&self.executor, &self.cwd, &command).await {
            Ok((0, _, _)) => {}
            Ok((code, _, stderr)) => {
                return Ok(ToolOutput::failure(format!(
                    "git worktree add failed (exit {code}): {stderr}"
                )))
            }
            Err(e) => return Ok(ToolOutput::failure(e)),
        }

        let abs_path = if self.executor.is_remote() {
            format!("{}/{}", self.cwd.trim_end_matches('/'), rel_path)
        } else {
            std::path::Path::new(&self.cwd)
                .join(WORKTREE_DIR)
                .join(&name)
                .to_string_lossy()
                .into_owned()
        };
        let active = ActiveWorktree {
            name: name.clone(),
            path: abs_path.clone(),
            branch: branch.clone(),
            base_commit,
            owner: None,
        };
        let result = entered_output(&active);
        *slot = Some(active);
        Ok(result)
    }
}

/// `exit_worktree`: end the active worktree session (`keep` leaves it on
/// disk; `remove` deletes worktree + branch, gated by `discard_changes`).
pub struct ExitWorktreeTool<E: CommandExecutor> {
    executor: E,
    cwd: String,
    state: WorktreeSessionState,
    persistence: Option<Arc<WorktreeSessionPersistence>>,
}

impl<E: CommandExecutor> ExitWorktreeTool<E> {
    /// Build rooted at `cwd` with the shared session `state`.
    pub fn new(executor: E, cwd: impl Into<String>, state: WorktreeSessionState) -> Self {
        Self {
            executor,
            cwd: cwd.into(),
            state,
            persistence: None,
        }
    }

    pub(crate) fn with_persistence(
        mut self,
        persistence: Option<Arc<WorktreeSessionPersistence>>,
    ) -> Self {
        self.persistence = persistence;
        self
    }
}

#[async_trait]
impl<E: CommandExecutor> Tool for ExitWorktreeTool<E> {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: EXIT_WORKTREE_TOOL_NAME.into(),
            description: "End the worktree session created by enter_worktree. Args: { action: \
                          \"keep\" | \"remove\", discard_changes?: bool }. \"keep\" leaves the \
                          worktree and branch on disk; \"remove\" deletes both and refuses when \
                          uncommitted files or unmerged commits exist unless discard_changes is \
                          true."
                .into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "action": {
                        "type": "string",
                        "enum": ["keep", "remove"],
                        "description": "\"keep\" leaves the worktree and branch on disk; \"remove\" deletes both."
                    },
                    "discard_changes": {
                        "type": "boolean",
                        "description": "Required true when action is \"remove\" and the worktree has uncommitted files or unmerged commits."
                    }
                },
                "required": ["action"]
            }),
            risk: RiskLevel::Low,
            required_permissions: PermissionSet::from_iter_perms([Permission::WorkspaceWrite]),
        }
    }

    async fn invoke(&self, args: serde_json::Value) -> Result<ToolOutput> {
        let _git_context = deepagent_workspace::GitContextMutation::all_workspaces();
        let mut slot = self.state.lock().await;
        if self.executor.native_git() {
            if let Some(store) = self.persistence.as_ref() {
                let result = store.exit(&self.executor, &args).await?;
                if result.ok {
                    *slot = None;
                }
                return Ok(result);
            }
        }
        let Some(active) = slot.clone() else {
            return Ok(ToolOutput::failure(
                "no active worktree session; only a worktree created by enter_worktree in this \
                 run can be exited",
            ));
        };
        let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("");
        let result = match action {
            "keep" => Ok(ToolOutput::success(serde_json::json!({
                "action": "keep",
                "worktree_path": active.path,
                "branch": active.branch,
                "message": format!(
                    "Left the worktree session; {} and branch {} remain on disk.",
                    active.path, active.branch
                ),
            }))),
            "remove" => self.remove(active, &args).await,
            other => Ok(ToolOutput::failure(format!(
                "invalid action '{other}': expected \"keep\" or \"remove\""
            ))),
        }?;
        if result.ok {
            *slot = None;
        }
        Ok(result)
    }
}

impl<E: CommandExecutor> ExitWorktreeTool<E> {
    async fn remove(&self, active: ActiveWorktree, args: &serde_json::Value) -> Result<ToolOutput> {
        let discard = args
            .get("discard_changes")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        if self.executor.native_git() {
            let request = WriteRequest::RemoveWorktree {
                active: active.clone(),
                discard,
            };
            let result: SessionRemoval =
                match native_result(self.executor.write_git(request, &self.cwd).await) {
                    Ok(result) => result,
                    Err(error) => return Ok(ToolOutput::failure(error)),
                };
            return Ok(if result.removed {
                removed_output(&active, result)
            } else {
                refused_removal(result)
            });
        }

        // CC gate: refuse `remove` while uncommitted files or unmerged
        // commits exist, unless discard_changes is explicitly true.
        let (_, porcelain, _) = match git(
            &self.executor,
            &active.path,
            "git status --porcelain --untracked-files=all --ignored",
        )
        .await
        {
            Ok(out @ (0, _, _)) => out,
            Ok((code, _, stderr)) => {
                return Ok(ToolOutput::failure(format!(
                    "cannot inspect target worktree status (exit {code}): {stderr}"
                )))
            }
            Err(e) => return Ok(ToolOutput::failure(e)),
        };
        let uncommitted: Vec<&str> = porcelain.lines().filter(|l| !l.trim().is_empty()).collect();

        let unmerged_commits = match git(
            &self.executor,
            &self.cwd,
            &format!(
                "git rev-list --count {}..{}",
                active.base_commit, active.branch
            ),
        )
        .await
        {
            Ok((0, stdout, _)) => {
                let ahead: u64 = match stdout.parse() {
                    Ok(ahead) => ahead,
                    Err(error) => {
                        return Ok(ToolOutput::failure(format!(
                            "invalid target commit count: {error}"
                        )))
                    }
                };
                if ahead == 0 {
                    0
                } else {
                    // Ahead of base: unmerged unless another branch already
                    // contains the worktree branch tip.
                    let containing = match git(
                        &self.executor,
                        &self.cwd,
                        &format!(
                            "git branch --format=%(refname:short) --contains {}",
                            active.branch
                        ),
                    )
                    .await
                    {
                        Ok((0, containing, _)) => containing,
                        Ok((code, _, stderr)) => {
                            return Ok(ToolOutput::failure(format!(
                                "cannot inspect containing branches (exit {code}): {stderr}"
                            )))
                        }
                        Err(error) => return Ok(ToolOutput::failure(error)),
                    };
                    let merged_elsewhere = containing
                        .lines()
                        .map(str::trim)
                        .any(|b| !b.is_empty() && b != active.branch);
                    if merged_elsewhere {
                        0
                    } else {
                        ahead
                    }
                }
            }
            Ok((code, _, stderr)) => {
                return Ok(ToolOutput::failure(format!(
                    "cannot inspect target history (exit {code}): {stderr}"
                )))
            }
            Err(error) => return Ok(ToolOutput::failure(error)),
        };

        if (!uncommitted.is_empty() || unmerged_commits > 0) && !discard {
            let listed: Vec<&str> = uncommitted.iter().take(MAX_LISTED_FILES).copied().collect();
            return Ok(ToolOutput {
                staged_output: None,
                client_metadata: None,
                content: Vec::new(),
                ok: false,
                value: serde_json::json!({
                    "error": "worktree has uncommitted files or unmerged commits; pass discard_changes: true to remove anyway",
                    "uncommitted_files": listed,
                    "uncommitted_count": uncommitted.len(),
                    "unmerged_commits": unmerged_commits,
                }),
                truncated: uncommitted.len() > MAX_LISTED_FILES,
            });
        }

        let remove_cmd = format!("git worktree remove --force \"{}\"", active.path);
        match git(&self.executor, &self.cwd, &remove_cmd).await {
            Ok((0, _, _)) => {}
            Ok((code, _, stderr)) => {
                return Ok(ToolOutput::failure(format!(
                    "git worktree remove failed (exit {code}): {stderr}"
                )))
            }
            Err(e) => return Ok(ToolOutput::failure(e)),
        }
        // The directory is already gone. Report retained branch metadata
        // explicitly rather than hiding a failure or pruning unrelated trees.
        let warning = match git(
            &self.executor,
            &self.cwd,
            &format!("git branch -D \"{}\"", active.branch),
        )
        .await
        {
            Ok((0, _, _)) => None,
            Ok((code, _, stderr)) => Some(format!(
                "worktree removed; branch {} cleanup failed (exit {code}): {stderr}",
                active.branch
            )),
            Err(error) => Some(format!(
                "worktree removed; branch {} retained: {error}",
                active.branch
            )),
        };

        Ok(ToolOutput::success(serde_json::json!({
            "action": "remove",
            "warning": warning,
            "worktree_path": active.path,
            "branch": active.branch,
            "discarded_files": uncommitted.len(),
            "discarded_commits": unmerged_commits,
            "message": format!("Removed worktree {}.", active.path),
        })))
    }
}

fn refused_removal(result: SessionRemoval) -> ToolOutput {
    ToolOutput {
        staged_output: None,
        client_metadata: None,
        content: Vec::new(),
        ok: false,
        value: serde_json::json!({"error":"worktree has uncommitted files or unmerged commits; pass discard_changes: true to remove anyway","uncommitted_files":result.uncommitted_files,"uncommitted_count":result.uncommitted_count,"unmerged_commits":result.unmerged_commits}),
        truncated: result.uncommitted_count > MAX_LISTED_FILES,
    }
}
fn removed_output(active: &ActiveWorktree, result: SessionRemoval) -> ToolOutput {
    ToolOutput::success(
        serde_json::json!({"action":"remove","worktree_path":active.path,"branch":active.branch,"discarded_files":result.uncommitted_count,"discarded_commits":result.unmerged_commits,"warning":result.warning,"message":format!("Removed worktree {}.",active.path)}),
    )
}

fn native_result<T: serde::de::DeserializeOwned>(
    result: Result<crate::bash_tool::CommandOutcome>,
) -> std::result::Result<T, String> {
    let result = result.map_err(|e| e.to_string())?;
    if result.exit_code != Some(0) {
        return Err(result.stderr);
    }
    serde_json::from_str(&result.stdout).map_err(|e| format!("invalid native worktree result: {e}"))
}

fn entered_output(active: &ActiveWorktree) -> ToolOutput {
    let relative = format!("{WORKTREE_DIR}/{}", active.name);
    ToolOutput::success(serde_json::json!({
        "worktree_path":active.path, "relative_path":relative, "branch":active.branch,
        "message":format!("Created worktree at {relative} on branch {}. Work inside it using that path; finish with exit_worktree (keep or remove).", active.branch),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bash_tool::SystemExecutor;

    /// Init a git repo with one commit in a tempdir; returns (dir, cwd string).
    fn git_repo() -> Option<(tempfile::TempDir, String)> {
        let dir = tempfile::tempdir().unwrap();
        let cwd = dir.path().to_string_lossy().to_string();
        let run = |args: &[&str]| {
            std::process::Command::new("git")
                .arg("-C")
                .arg(&cwd)
                .args(args)
                .output()
                .ok()
                .map(|o| o.status.success())
                .unwrap_or(false)
        };
        if !run(&["init", "-q"]) {
            return None; // no git available — skip
        }
        assert!(run(&["config", "user.email", "test@example.com"]));
        assert!(run(&["config", "user.name", "test"]));
        assert!(run(&["commit", "--allow-empty", "-q", "-m", "init"]));
        Some((dir, cwd))
    }

    fn tools(
        cwd: &str,
    ) -> (
        EnterWorktreeTool<SystemExecutor>,
        ExitWorktreeTool<SystemExecutor>,
    ) {
        let state = worktree_session_state();
        (
            EnterWorktreeTool::new(SystemExecutor, cwd, state.clone()),
            ExitWorktreeTool::new(SystemExecutor, cwd, state),
        )
    }

    #[test]
    fn name_validation() {
        assert!(validate_worktree_name("feature-1_x.2").is_ok());
        assert!(validate_worktree_name("").is_err());
        assert!(validate_worktree_name(".hidden").is_err());
        assert!(validate_worktree_name("bad/slash").is_err());
        assert!(validate_worktree_name(&"a".repeat(65)).is_err());
    }

    #[tokio::test]
    async fn enter_creates_worktree_and_rejects_reentry() {
        let Some((_dir, cwd)) = git_repo() else {
            return;
        };
        let (enter, _exit) = tools(&cwd);

        let out = enter
            .invoke(serde_json::json!({ "name": "feat-a" }))
            .await
            .unwrap();
        assert!(out.ok, "enter failed: {}", out.value);
        assert_eq!(out.value["branch"], "wt/feat-a");
        let wt_path = out.value["worktree_path"].as_str().unwrap().to_string();
        assert!(std::path::Path::new(&wt_path).is_dir());
        // The in-repo worktree dir must be git-ignored after enter.
        let ignored = std::process::Command::new("git")
            .arg("-C")
            .arg(&cwd)
            .args(["check-ignore", "-q", WORKTREE_DIR])
            .status()
            .unwrap()
            .success();
        assert!(ignored, "worktree dir must be ignored after enter");

        // Second enter while a session is active must fail (CC gate).
        let again = enter.invoke(serde_json::json!({})).await.unwrap();
        assert!(!again.ok);
    }

    #[tokio::test]
    async fn exit_keep_clears_session_and_leaves_worktree() {
        let Some((_dir, cwd)) = git_repo() else {
            return;
        };
        let (enter, exit) = tools(&cwd);
        let out = enter
            .invoke(serde_json::json!({ "name": "keepme" }))
            .await
            .unwrap();
        assert!(out.ok);
        let wt_path = out.value["worktree_path"].as_str().unwrap().to_string();

        let kept = exit
            .invoke(serde_json::json!({ "action": "keep" }))
            .await
            .unwrap();
        assert!(kept.ok, "{}", kept.value);
        assert!(
            std::path::Path::new(&wt_path).is_dir(),
            "keep must not delete"
        );

        // Session is closed: exiting again fails.
        let again = exit
            .invoke(serde_json::json!({ "action": "keep" }))
            .await
            .unwrap();
        assert!(!again.ok);
    }

    #[tokio::test]
    async fn remove_refuses_dirty_worktree_then_discards_explicitly() {
        let Some((_dir, cwd)) = git_repo() else {
            return;
        };
        let (enter, exit) = tools(&cwd);
        let out = enter
            .invoke(serde_json::json!({ "name": "dirty" }))
            .await
            .unwrap();
        assert!(out.ok, "{}", out.value);
        let wt_path = out.value["worktree_path"].as_str().unwrap().to_string();
        std::fs::write(std::path::Path::new(&wt_path).join("draft.txt"), "wip").unwrap();

        // Refused without discard_changes (CC contract), listing the file.
        let refused = exit
            .invoke(serde_json::json!({ "action": "remove" }))
            .await
            .unwrap();
        assert!(!refused.ok);
        assert_eq!(refused.value["uncommitted_count"], 1);

        // Explicit discard removes worktree + branch.
        let removed = exit
            .invoke(serde_json::json!({ "action": "remove", "discard_changes": true }))
            .await
            .unwrap();
        assert!(removed.ok, "{}", removed.value);
        assert!(!std::path::Path::new(&wt_path).exists());
        let branch_gone = !std::process::Command::new("git")
            .arg("-C")
            .arg(&cwd)
            .args(["rev-parse", "--verify", "-q", "wt/dirty"])
            .status()
            .unwrap()
            .success();
        assert!(branch_gone, "branch must be deleted on remove");
    }

    #[tokio::test]
    async fn remove_clean_worktree_needs_no_discard() {
        let Some((_dir, cwd)) = git_repo() else {
            return;
        };
        let (enter, exit) = tools(&cwd);
        assert!(
            enter
                .invoke(serde_json::json!({ "name": "clean" }))
                .await
                .unwrap()
                .ok
        );
        let removed = exit
            .invoke(serde_json::json!({ "action": "remove" }))
            .await
            .unwrap();
        assert!(removed.ok, "{}", removed.value);
        assert_eq!(removed.value["discarded_files"], 0);
    }

    #[tokio::test]
    async fn enter_fails_outside_git_repo() {
        let dir = tempfile::tempdir().unwrap();
        let cwd = dir.path().to_string_lossy().to_string();
        let (enter, _exit) = tools(&cwd);
        let out = enter.invoke(serde_json::json!({})).await.unwrap();
        assert!(!out.ok, "must fail outside a git repository");
    }

    #[tokio::test]
    async fn exit_without_session_fails() {
        let Some((_dir, cwd)) = git_repo() else {
            return;
        };
        let (_enter, exit) = tools(&cwd);
        let out = exit
            .invoke(serde_json::json!({ "action": "remove" }))
            .await
            .unwrap();
        assert!(!out.ok);
    }
}
