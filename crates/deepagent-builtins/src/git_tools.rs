//! Git built-in tools (gap-closure spec, Phase 2A).
//!
//! Read-only inspection tools (`git_status`, `git_diff`, `git_log`) and one
//! workspace-mutating tool (`git_commit`). Read queries go through a typed
//! [`CommandExecutor`] seam: the host executor uses the shared Rust SDK, while
//! remote/confined executors retain their own transport. Host commits also
//! use the SDK and preserve the shared secret/identity/hook policy.
//!
//! Safety model:
//! - `git_status` / `git_diff` / `git_log` are [`RiskLevel::Safe`], read-only.
//! - `git_commit` is [`RiskLevel::Low`] and requires [`Permission::WorkspaceWrite`]
//!   (a local, reversible operation).
//! - `git push` is deliberately NOT offered as a built-in: pushing to a remote
//!   needs [`Permission::GitPush`], which the default developer permission set
//!   does not grant. The model can still attempt it through `bash`, where the
//!   danger classifier forces explicit approval.

use async_trait::async_trait;

use deepagent_core::error::Result;
use deepagent_tools::permission::{Permission, PermissionSet, RiskLevel};
use deepagent_tools::{Tool, ToolDescriptor, ToolOutput};

use crate::bash_tool::CommandExecutor;
use deepagent_workspace::git_sdk::{ReadRequest, WriteRequest};

/// Cap on captured output bytes per git tool (keeps diffs/logs bounded).
const MAX_OUTPUT_BYTES: usize = 16_000;

/// Truncate `s` to [`MAX_OUTPUT_BYTES`], appending a notice when cut.
fn cap(s: String) -> String {
    if s.len() <= MAX_OUTPUT_BYTES {
        return s;
    }
    let mut out = s;
    // Truncate on a char boundary.
    let mut end = MAX_OUTPUT_BYTES;
    while !out.is_char_boundary(end) {
        end -= 1;
    }
    out.truncate(end);
    out.push_str("\n... (output truncated; refine the query or use bash for full output)");
    out
}

/// Shared runner for the read-only git tools.
async fn run_git<E: CommandExecutor>(
    executor: &E,
    cwd: &str,
    request: ReadRequest,
) -> Result<ToolOutput> {
    let command = request.display_command();
    command_result(executor.read_git(request, cwd).await, &command)
}

fn command_result(
    outcome: Result<crate::bash_tool::CommandOutcome>,
    command: &str,
) -> Result<ToolOutput> {
    match outcome {
        Ok(out) => {
            let ok = out.exit_code == Some(0);
            let truncated =
                out.stdout.len() > MAX_OUTPUT_BYTES || out.stderr.len() > MAX_OUTPUT_BYTES;
            let value = serde_json::json!({
                "command": command,
                "exit_code": out.exit_code,
                "stdout": cap(out.stdout),
                "stderr": cap(out.stderr),
            });
            Ok(ToolOutput {
                staged_output: None,
                client_metadata: None,
                content: Vec::new(),
                ok,
                value,
                truncated,
            })
        }
        Err(e) => Ok(ToolOutput::failure(e.to_string())),
    }
}

/// `git_status`: porcelain working-tree status (read-only).
pub struct GitStatusTool<E: CommandExecutor> {
    executor: E,
    cwd: String,
}

impl<E: CommandExecutor> GitStatusTool<E> {
    /// Build rooted at `cwd` (the workspace/repo directory).
    pub fn new(executor: E, cwd: impl Into<String>) -> Self {
        Self {
            executor,
            cwd: cwd.into(),
        }
    }
}

#[async_trait]
impl<E: CommandExecutor> Tool for GitStatusTool<E> {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "git_status".into(),
            description: "Show the working-tree status (branch + changed files). No args.".into(),
            parameters: serde_json::json!({ "type": "object", "properties": {} }),
            risk: RiskLevel::Safe,
            required_permissions: PermissionSet::from_iter_perms([Permission::ReadOnly]),
        }
    }

    async fn invoke(&self, _args: serde_json::Value) -> Result<ToolOutput> {
        run_git(&self.executor, &self.cwd, ReadRequest::Status).await
    }
}

/// `git_diff`: show changes. Optional `path` narrows to a file; `staged` shows
/// the staged diff.
pub struct GitDiffTool<E: CommandExecutor> {
    executor: E,
    cwd: String,
}

impl<E: CommandExecutor> GitDiffTool<E> {
    /// Build rooted at `cwd`.
    pub fn new(executor: E, cwd: impl Into<String>) -> Self {
        Self {
            executor,
            cwd: cwd.into(),
        }
    }
}

#[async_trait]
impl<E: CommandExecutor> Tool for GitDiffTool<E> {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "git_diff".into(),
            description: "Show uncommitted changes. Args: { path?: string, staged?: bool }.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Limit the diff to this file/dir." },
                    "staged": { "type": "boolean", "description": "Show the staged (cached) diff." }
                }
            }),
            risk: RiskLevel::Safe,
            required_permissions: PermissionSet::from_iter_perms([Permission::ReadOnly]),
        }
    }

    async fn invoke(&self, args: serde_json::Value) -> Result<ToolOutput> {
        let staged = args
            .get("staged")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let path = args.get("path").and_then(|v| v.as_str()).unwrap_or("");
        let path = path.trim();
        let request = ReadRequest::Diff {
            staged,
            path: (!path.is_empty()).then(|| path.to_owned()),
        };
        run_git(&self.executor, &self.cwd, request).await
    }
}

/// `git_log`: recent commit history (read-only). Optional `limit` (default 10).
pub struct GitLogTool<E: CommandExecutor> {
    executor: E,
    cwd: String,
}

impl<E: CommandExecutor> GitLogTool<E> {
    /// Build rooted at `cwd`.
    pub fn new(executor: E, cwd: impl Into<String>) -> Self {
        Self {
            executor,
            cwd: cwd.into(),
        }
    }
}

#[async_trait]
impl<E: CommandExecutor> Tool for GitLogTool<E> {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "git_log".into(),
            description: "Show recent commit history (one line each). Args: { limit?: number }."
                .into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "limit": { "type": "number", "description": "How many commits (default 10, max 50)." }
                }
            }),
            risk: RiskLevel::Safe,
            required_permissions: PermissionSet::from_iter_perms([Permission::ReadOnly]),
        }
    }

    async fn invoke(&self, args: serde_json::Value) -> Result<ToolOutput> {
        let limit = args
            .get("limit")
            .and_then(|v| v.as_u64())
            .unwrap_or(10)
            .clamp(1, 50);
        run_git(
            &self.executor,
            &self.cwd,
            ReadRequest::Log {
                limit: limit as usize,
            },
        )
        .await
    }
}

/// `git_commit`: stage all changes and commit with a message (workspace write).
pub struct GitCommitTool<E: CommandExecutor> {
    executor: E,
    cwd: String,
}

impl<E: CommandExecutor> GitCommitTool<E> {
    /// Build rooted at `cwd`.
    pub fn new(executor: E, cwd: impl Into<String>) -> Self {
        Self {
            executor,
            cwd: cwd.into(),
        }
    }
}

#[async_trait]
impl<E: CommandExecutor> Tool for GitCommitTool<E> {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "git_commit".into(),
            description:
                "Stage all changes and create a commit. Args: { message: string, all?: bool }."
                    .into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "message": { "type": "string", "description": "Commit message." },
                    "all": { "type": "boolean", "description": "Stage all tracked+untracked changes first (default true)." }
                },
                "required": ["message"]
            }),
            risk: RiskLevel::Low,
            required_permissions: PermissionSet::from_iter_perms([Permission::WorkspaceWrite]),
        }
    }

    async fn invoke(&self, args: serde_json::Value) -> Result<ToolOutput> {
        let Some(message) = args.get("message").and_then(|v| v.as_str()) else {
            return Ok(ToolOutput::failure("missing 'message'"));
        };
        let message = message.trim();
        if message.is_empty() {
            return Ok(ToolOutput::failure("commit message must not be empty"));
        }
        // Native writes do not interpolate messages into a shell.
        if !self.executor.native_git() && message.contains('"') {
            return Ok(ToolOutput::failure(
                "commit message must not contain a double-quote character",
            ));
        }
        let all = args.get("all").and_then(|v| v.as_bool()).unwrap_or(true);
        let _git_context =
            deepagent_workspace::GitContextMutation::new(std::path::Path::new(&self.cwd));

        if all {
            // Stage everything first (best-effort; report failure if it errors).
            let add = self
                .executor
                .write_git(WriteRequest::Stage { paths: None }, &self.cwd)
                .await;
            if let Ok(o) = &add {
                if o.exit_code != Some(0) {
                    return Ok(ToolOutput {
                        staged_output: None,
                        client_metadata: None,
                        content: Vec::new(),
                        ok: false,
                        value: serde_json::json!({
                            "stage_exit_code": o.exit_code,
                            "stderr": cap(o.stderr.clone()),
                            "error": "git add -A failed",
                        }),
                        truncated: false,
                    });
                }
            } else if let Err(e) = add {
                return Ok(ToolOutput::failure(e.to_string()));
            }
        }

        // Secret pre-commit guard (D10): refuse to commit almost-certainly-live
        // credentials so the agent cannot leak a secret into git history. Only
        // High-severity findings block (masked, never echoing the value) to keep
        // false positives from locking out legitimate commits; the agent is told
        // to remove the secret or unstage the file and retry.
        // The native writer scans the exact commit tree with a bounded,
        // fail-closed scan. Compatibility executors retain this guard.
        if self.executor.native_git() {
            let request = WriteRequest::Commit {
                message: message.into(),
                paths: None,
            };
            return command_result(
                self.executor.write_git(request.clone(), &self.cwd).await,
                &request.display_command(),
            );
        }
        let diff = self
            .executor
            .read_git(
                ReadRequest::Diff {
                    staged: true,
                    path: None,
                },
                &self.cwd,
            )
            .await?;
        if diff.exit_code != Some(0) || diff.stdout.contains("output truncated") {
            return Ok(ToolOutput::failure(
                "cannot completely inspect staged changes; commit refused",
            ));
        }
        let findings = deepagent_security::SecretScanner::default().scan(&diff.stdout);
        let blocking: Vec<&deepagent_security::SecretFinding> = findings
            .iter()
            .filter(|finding| finding.severity >= deepagent_security::Severity::High)
            .collect();
        if !blocking.is_empty() {
            return Ok(ToolOutput {
                staged_output: None,
                client_metadata: None,
                content: Vec::new(),
                ok: false,
                value: serde_json::json!({
                    "error": "refusing to commit: potential secret(s) detected in staged changes",
                    "findings": blocking
                        .iter()
                        .map(|finding| serde_json::json!({
                            "rule": finding.rule,
                            "line": finding.line,
                            "masked": finding.masked,
                        }))
                        .collect::<Vec<_>>(),
                    "hint": "remove the secret (or unstage that file) and retry the commit",
                }),
                truncated: false,
            });
        }

        let command = format!("git commit -m \"{message}\"");
        command_result(
            self.executor
                .write_git(
                    WriteRequest::Commit {
                        message: message.into(),
                        paths: None,
                    },
                    &self.cwd,
                )
                .await,
            &command,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bash_tool::CommandOutcome;
    use std::sync::Mutex;

    #[derive(Default)]
    struct RecordingExecutor {
        ran: Mutex<Vec<String>>,
    }

    #[async_trait]
    impl CommandExecutor for RecordingExecutor {
        async fn run(&self, command: &str, _cwd: &str) -> Result<CommandOutcome> {
            self.ran.lock().unwrap().push(command.to_string());
            Ok(CommandOutcome {
                exit_code: Some(0),
                stdout: format!("ran: {command}"),
                stderr: String::new(),
            })
        }
    }

    #[tokio::test]
    async fn status_runs_git_status() {
        let tool = GitStatusTool::new(RecordingExecutor::default(), "/work");
        let out = tool.invoke(serde_json::json!({})).await.unwrap();
        assert!(out.ok);
        assert_eq!(out.value["command"], "git status");
    }

    #[tokio::test]
    async fn diff_with_path_and_staged() {
        let exec = RecordingExecutor::default();
        let tool = GitDiffTool::new(exec, "/work");
        let out = tool
            .invoke(serde_json::json!({ "path": "src/main.rs", "staged": true }))
            .await
            .unwrap();
        assert!(out.ok);
        assert_eq!(out.value["command"], "git diff --staged -- \"src/main.rs\"");
    }

    #[tokio::test]
    async fn diff_rejects_quote_in_path() {
        let tool = GitDiffTool::new(RecordingExecutor::default(), "/work");
        let out = tool
            .invoke(serde_json::json!({ "path": "a\"b" }))
            .await
            .unwrap();
        assert!(!out.ok);
    }

    #[tokio::test]
    async fn log_clamps_limit() {
        let tool = GitLogTool::new(RecordingExecutor::default(), "/work");
        let out = tool
            .invoke(serde_json::json!({ "limit": 999 }))
            .await
            .unwrap();
        assert!(out.ok);
        assert_eq!(out.value["command"], "git log -50 --oneline --decorate");
    }

    #[tokio::test]
    async fn commit_stages_then_commits() {
        let tool = GitCommitTool::new(RecordingExecutor::default(), "/work");
        let out = tool
            .invoke(serde_json::json!({ "message": "do a thing" }))
            .await
            .unwrap();
        assert!(out.ok);
        assert_eq!(out.value["command"], "git commit -m \"do a thing\"");
    }

    #[tokio::test]
    async fn commit_requires_message() {
        let tool = GitCommitTool::new(RecordingExecutor::default(), "/work");
        let out = tool.invoke(serde_json::json!({})).await.unwrap();
        assert!(!out.ok);
    }

    /// Returns a staged diff containing an AWS access key for `git diff
    /// --staged`, and success for everything else.
    #[derive(Default)]
    struct SecretDiffExecutor {
        ran: Mutex<Vec<String>>,
    }

    #[async_trait]
    impl CommandExecutor for SecretDiffExecutor {
        async fn run(&self, command: &str, _cwd: &str) -> Result<CommandOutcome> {
            self.ran.lock().unwrap().push(command.to_string());
            let stdout = if command.contains("git diff --staged") {
                "+const key = \"AKIAIOSFODNN7EXAMPLE\";".to_string()
            } else {
                format!("ran: {command}")
            };
            Ok(CommandOutcome {
                exit_code: Some(0),
                stdout,
                stderr: String::new(),
            })
        }
    }

    #[tokio::test]
    async fn commit_refuses_when_staged_changes_contain_a_secret() {
        let tool = GitCommitTool::new(SecretDiffExecutor::default(), "/work");
        let out = tool
            .invoke(serde_json::json!({ "message": "add config" }))
            .await
            .unwrap();
        assert!(!out.ok, "commit must be refused when a secret is staged");
        assert!(out.value.get("findings").is_some());
        // The actual commit must NOT have run.
        let ran = tool.executor.ran.lock().unwrap().clone();
        assert!(
            !ran.iter().any(|c| c.starts_with("git commit")),
            "git commit must not run when a secret is detected: {ran:?}"
        );
        // The masked finding must not leak the raw key.
        let masked = out.value["findings"][0]["masked"].as_str().unwrap_or("");
        assert!(!masked.contains("AKIAIOSFODNN7EXAMPLE"));
    }

    #[tokio::test]
    async fn commit_rejects_quote_in_message() {
        let tool = GitCommitTool::new(RecordingExecutor::default(), "/work");
        let out = tool
            .invoke(serde_json::json!({ "message": "bad \"quote\"" }))
            .await
            .unwrap();
        assert!(!out.ok);
    }

    #[tokio::test]
    async fn descriptors_have_expected_risk_and_perms() {
        let status = GitStatusTool::new(RecordingExecutor::default(), "/w");
        assert_eq!(status.descriptor().risk, RiskLevel::Safe);
        let commit = GitCommitTool::new(RecordingExecutor::default(), "/w");
        assert_eq!(commit.descriptor().risk, RiskLevel::Low);
        assert!(commit
            .descriptor()
            .required_permissions
            .contains(Permission::WorkspaceWrite));
    }
}
