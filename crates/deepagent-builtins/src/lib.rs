//! # deepagent-builtins
//!
//! The built-in tool set, aligned with Claude Code's first-party tools and
//! routed through the [`deepagent_tools`] capability registry (开发计划.md
//! Phase 4; Claude Code 复刻规范 §"工具系统"). These are the tools the agent
//! can use out of the box, every one of them gated by [`Permission`] and
//! [`RiskLevel`] and (for file tools) confined to a [`WorkspaceRoot`].
//!
//! ## Tool inventory
//!
//! | built-in     | Claude Code analogue | risk    | permission        |
//! |--------------|----------------------|---------|-------------------|
//! | `read_file`  | Read                 | Safe    | read-only         |
//! | `write_file` | Write                | Low     | WorkspaceWrite    |
//! | `edit_file`  | Edit                 | Low     | WorkspaceWrite    |
//! | `multi_edit` | MultiEdit            | Low     | WorkspaceWrite    |
//! | `list_dir`   | LS                   | Safe    | read-only         |
//! | `artifact_task` | Batch files      | Low     | ReadOnly / WorkspaceWrite |
//! | `glob`       | Glob                 | Safe    | read-only         |
//! | `grep`       | Grep                 | Safe    | read-only         |
//! | `bash`       | Bash                 | Medium+ | ShellSafe         |
//! | `todo_write` | TodoWrite            | Safe    | read-only         |
//! | `task_list`  | TaskList             | Safe    | read-only         |
//! | `web_fetch`  | WebFetch             | Medium  | Network (http ft) |
//! | `web_search` | WebSearch            | Medium  | Network (http ft) |
//!
//! ## Safety model
//!
//! - **Path confinement** ([`fs_guard`]): file tools reject `..` traversal,
//!   absolute paths outside the root, and sensitive files (`.env`, keys).
//! - **Command safety** ([`bash_tool`]): the `bash` tool enforces a
//!   `Bash(prefix:*)` allow-list and refuses dangerous fragments (`rm -rf`,
//!   `curl | sh`, `sudo`, remote pushes) on its safe path, surfacing them for
//!   explicit approval.
//! - **No external deps**: glob matching ([`glob_match`]) is hand-rolled so the
//!   crate stays light and builds offline.
//!
//! ## Wiring
//!
//! Use [`register_builtins`] to install every built-in into a
//! [`ToolRegistry`], or the per-family helpers ([`file_tools::file_tools`]) for
//! finer control.

#![warn(missing_docs)]

mod artifact_task;
pub mod ask_user_tool;
pub mod bash_analysis;
pub mod bash_tool;
pub mod classifier;
pub mod codegraph_tools;
pub mod cron_tools;
mod discovery_index;
pub mod file_cache;
mod file_move;
mod file_mutation;
pub mod file_tools;
pub mod fs_guard;
pub mod git_tools;
pub mod glob_match;
pub mod guard_hooks;
pub mod http_request;
pub mod knowledge_tools;
pub mod lsp_tools;
pub mod memory_tools;
#[allow(missing_docs)]
pub mod mobile_tools;
pub mod office_tools;
pub mod patch_tool;
pub mod plan_execute;
pub mod plan_mode;
pub mod project_map_tools;
pub mod remote_tools;
mod search;
pub mod skill_tool;
pub mod snip_tool;
pub mod task_tool;
pub mod terminal_tools;
pub mod todo_tool;
pub mod tool_search;
pub mod web_search;
pub mod web_tools;
pub mod worktree_tools;

#[cfg(feature = "http")]
pub mod reqwest_web;

use std::sync::Arc;

use deepagent_core::error::Result;
use deepagent_hooks::{HookPoint, HookRegistry};
use deepagent_tools::{Tool, ToolRegistry};

pub use ask_user_tool::{
    AskUserQuestionTool, DeclineResponder, Question, QuestionOption, QuestionResponder,
    RecommendedResponder, ASK_USER_QUESTION_TOOL_NAME,
};
pub use bash_analysis::{
    analyze, command_prefix_for, danger_reasons, is_command_tool, prefix_covers,
};
pub use bash_tool::{
    detect_command_injection, is_allowed, is_dangerous, BashTool, CommandExecutor, CommandOutcome,
    CommandShell, SystemExecutor,
};
pub use classifier::{
    ClassifierConfig, ClassifierRule, SafetyClassifier, SafetyVerdict, VerdictKind,
};
pub use codegraph_tools::{
    CodeGraphBackend, CodeGraphCalleesTool, CodeGraphCallersTool, CodeGraphExploreTool,
    CodeGraphImpactTool, CodeGraphLocateTool, CodeGraphNodeTool, CodeGraphSearchTool,
    CODEGRAPH_CALLEES_TOOL_NAME, CODEGRAPH_CALLERS_TOOL_NAME, CODEGRAPH_EXPLORE_TOOL_NAME,
    CODEGRAPH_IMPACT_TOOL_NAME, CODEGRAPH_LOCATE_TOOL_NAME, CODEGRAPH_NODE_TOOL_NAME,
    CODEGRAPH_SEARCH_TOOL_NAME,
};
pub use cron_tools::{
    CronBackend, CronCreateTool, CronDeleteTool, CronTaskSummary, UnavailableCronBackend,
};
pub use file_cache::{CachedFile, FileStateCache};
pub use file_tools::{
    file_tools, note_edit_tools, DeletePathTool, EditFileTool, GlobTool, GrepTool, ListDirTool,
    MovePathTool, MultiEditTool, ReadFileTool, WriteFileTool,
};
pub use fs_guard::{is_sensitive_path, FsAccess, WorkspaceRoot};
pub use git_tools::{GitCommitTool, GitDiffTool, GitLogTool, GitStatusTool};
pub use glob_match::glob_match;
pub use guard_hooks::{BashGuardHook, PathGuardHook};
pub use knowledge_tools::{
    KnowledgeBackend, KnowledgeSearchTool, KnowledgeToolDraft, KnowledgeToolHit,
    KnowledgeWriteTool, UnavailableKnowledgeBackend, KNOWLEDGE_SEARCH_TOOL_NAME,
    KNOWLEDGE_WRITE_TOOL_NAME,
};
pub use memory_tools::{
    MemoryBackend, MemoryRecallHit, MemoryRecallTool, MemoryWriteDraft, MemoryWriteTool,
    UnavailableMemoryBackend, MEMORY_RECALL_TOOL_NAME, MEMORY_WRITE_TOOL_NAME,
};
pub use mobile_tools::{
    mobile_tools, ArtifactRefDto, MobileBackend, MobileDeviceDto, MobileDeviceInfoTool,
    MobileInputTool, MobileInstallTool, MobileLaunchTool, MobileListDevicesTool,
    MobileScreenshotTool, MobileTerminateTool, MobileUiSnapshotTool, UnavailableMobileBackend,
    MOBILE_DEVICE_INFO_TOOL_NAME, MOBILE_INPUT_TOOL_NAME, MOBILE_INSTALL_TOOL_NAME,
    MOBILE_LAUNCH_TOOL_NAME, MOBILE_LIST_DEVICES_TOOL_NAME, MOBILE_READ_LOGS_TOOL_NAME,
    MOBILE_SCREENSHOT_TOOL_NAME, MOBILE_TERMINATE_TOOL_NAME, MOBILE_UI_SNAPSHOT_TOOL_NAME,
};
pub use office_tools::{
    OfficeBackend, OfficeDocxCreateTool, OfficeReadTool, OfficeXlsxCreateTool,
    OFFICE_DOCX_CREATE_TOOL_NAME, OFFICE_READ_TOOL_NAME, OFFICE_XLSX_CREATE_TOOL_NAME,
};
pub use plan_execute::{
    DagExecutionData, DagNodeData, PlanExecuteTool, PlanExecutionResult, PlanExecutor,
    UnavailablePlanExecutor, PLAN_EXECUTE_TOOL_NAME,
};
pub use plan_mode::{
    is_plan_safe_tool, EnterPlanModeTool, ExitPlanModeTool, PlanMode, PlanModeHook, PLAN_SAFE_TOOLS,
};
pub use project_map_tools::{
    CodeMapImpactTool, CodeMapNeighborsTool, CodeMapOverviewTool, CodeMapRefreshTool,
    CodeMapSearchTool, ProjectMapBackend, CODE_MAP_IMPACT_TOOL_NAME, CODE_MAP_NEIGHBORS_TOOL_NAME,
    CODE_MAP_OVERVIEW_TOOL_NAME, CODE_MAP_REFRESH_TOOL_NAME, CODE_MAP_SEARCH_TOOL_NAME,
};
pub use remote_tools::{
    RemoteInstallArgs, RemoteInstallTool, RemoteOpsBackend, RemoteProbeArgs, RemoteProbeTool,
    RemotePushBundleArgs, RemotePushBundleTool, RemotePushFileArgs, RemotePushFileTool,
    RemoteRequireArgs, RemoteRequireTool, RemoteRuntimeRequirement, REMOTE_INSTALL_TOOL_NAME,
    REMOTE_PROBE_TOOL_NAME, REMOTE_PUSH_BUNDLE_TOOL_NAME, REMOTE_PUSH_FILE_TOOL_NAME,
    REMOTE_REQUIRE_TOOL_NAME,
};
pub use skill_tool::{SkillTool, SKILL_TOOL_NAME};
pub use snip_tool::{SnipHistoryTool, SNIP_HISTORY_TOOL_NAME};
pub use task_tool::{
    BackgroundSubagent, SubagentOutcome, SubagentRequest, SubagentRunner, SubagentStatus,
    TaskAgentType, TaskTool, UnavailableSubagentRunner, TASK_TOOL_NAME,
};
pub use terminal_tools::terminal_tools;
pub use todo_tool::{TaskListTool, TodoItem, TodoStatus, TodoStore, TodoWriteTool};
pub use tool_search::{
    is_deferred_tool, parse_tool_name, score_tool, DeferredToolSnapshot, ToolSearchMode,
    ToolSearchTool, TOOL_SEARCH_DEFAULT_MAX_RESULTS, TOOL_SEARCH_MAX_RESULTS_CAP,
    TOOL_SEARCH_TOOL_NAME,
};
pub use web_search::types::{
    EngineAttempt, ResultEvidence, ResultSource, SearchEvidence, SearchOutput,
};
pub use web_tools::{SearchAttempt, SearchResponse, WebClient, WebFetchTool};
pub use worktree_tools::{
    worktree_session_state, ActiveWorktree, EnterWorktreeTool, ExitWorktreeTool,
    WorktreeSessionState, ENTER_WORKTREE_TOOL_NAME, EXIT_WORKTREE_TOOL_NAME,
};

#[cfg(feature = "http")]
pub use reqwest_web::{AnySearchConfig, ReqwestWebClient};
#[cfg(feature = "http")]
pub use web_search::WebSearchTool;

// Re-export the permission vocabulary callers need to grant access.
pub use deepagent_tools::permission::{Permission, PermissionSet, RiskLevel};

/// Configuration for assembling the built-in tool set.
pub struct BuiltinConfig {
    /// The confined workspace root for file tools.
    pub root: WorkspaceRoot,
    /// Working directory for the `bash` tool (usually the root path).
    pub bash_cwd: String,
    /// Allow-listed command prefixes for `bash` (`Bash(prefix:*)` semantics).
    pub bash_allow: Vec<String>,
    /// Shared session todo list backing `todo_write`.
    pub todo_store: TodoStore,
    /// Optional custom command executor for bash/git commands.
    /// When set, this overrides the default SystemExecutor.
    /// Used for remote execution over SSH or local software sandboxes.
    pub command_executor: Option<std::sync::Arc<dyn bash_tool::CommandExecutor>>,
    /// Whether the runtime has already installed a BeforeToolUse/approval gate
    /// for bash safety. When true, BashTool executes approved commands instead
    /// of applying a second internal allow-list/danger refusal.
    pub bash_external_safety_gate: bool,
    /// Durable host worktree binding for one conversation; children opt in separately.
    pub worktree_persistence: Option<Arc<worktree_tools::WorktreeSessionPersistence>>,
}

impl BuiltinConfig {
    /// Build a config rooted at `root` with a `bash` allow-list. The bash cwd
    /// defaults to the root path and a fresh [`TodoStore`] is created.
    pub fn new(root: WorkspaceRoot, bash_allow: impl IntoIterator<Item = String>) -> Self {
        let bash_cwd = root.path().to_string_lossy().to_string();
        Self {
            root,
            bash_cwd,
            bash_allow: bash_allow.into_iter().collect(),
            todo_store: TodoStore::new(),
            command_executor: None,
            bash_external_safety_gate: false,
            worktree_persistence: None,
        }
    }

    /// Set a custom command executor for bash/git commands.
    pub fn with_command_executor(
        mut self,
        executor: std::sync::Arc<dyn bash_tool::CommandExecutor>,
    ) -> Self {
        self.command_executor = Some(executor);
        self
    }

    /// Persist the host worktree binding for this conversation across toolset rebuilds.
    pub fn with_worktree_persistence(
        mut self,
        db: Arc<deepagent_persistence::Database>,
        session_id: deepagent_core::id::SessionId,
    ) -> Self {
        self.worktree_persistence = Some(Arc::new(
            worktree_tools::WorktreeSessionPersistence::new(db, session_id, self.bash_cwd.clone()),
        ));
        self
    }

    /// Tell the bash tool to trust an external runtime safety gate.
    pub fn with_bash_external_safety_gate(mut self, enabled: bool) -> Self {
        self.bash_external_safety_gate = enabled;
        self
    }
}

/// Assemble every built-in tool over the given config, using the real
/// [`SystemExecutor`] for `bash` unless a custom [`CommandExecutor`] was
/// supplied via [`BuiltinConfig::with_command_executor`].
///
/// Returns the tools plus the [`TodoStore`] so the caller can render the todo
/// list between turns.
pub fn builtin_tools(config: BuiltinConfig) -> (Vec<Arc<dyn Tool>>, TodoStore) {
    let BuiltinConfig {
        root,
        bash_cwd,
        bash_allow,
        todo_store,
        command_executor,
        bash_external_safety_gate,
        worktree_persistence,
    } = config;

    let mut tools = file_tools(root);
    // Worktree session state shared by the enter/exit pair (per-run scope).
    let worktree_state = worktree_session_state();
    if let Some(exec) = command_executor {
        tools.push(Arc::new(
            BashTool::new(exec.clone(), bash_cwd.clone(), bash_allow)
                .with_external_safety_gate(bash_external_safety_gate),
        ));
        tools.push(Arc::new(GitStatusTool::new(exec.clone(), bash_cwd.clone())));
        tools.push(Arc::new(GitDiffTool::new(exec.clone(), bash_cwd.clone())));
        tools.push(Arc::new(GitLogTool::new(exec.clone(), bash_cwd.clone())));
        tools.push(Arc::new(
            EnterWorktreeTool::new(exec.clone(), bash_cwd.clone(), worktree_state.clone())
                .with_persistence(worktree_persistence.clone()),
        ));
        tools.push(Arc::new(
            ExitWorktreeTool::new(exec.clone(), bash_cwd.clone(), worktree_state)
                .with_persistence(worktree_persistence.clone()),
        ));
        tools.push(Arc::new(GitCommitTool::new(exec, bash_cwd)));
    } else {
        tools.push(Arc::new(
            BashTool::new(SystemExecutor, bash_cwd.clone(), bash_allow)
                .with_external_safety_gate(bash_external_safety_gate),
        ));
        // Git tools (read-only status/diff/log + workspace-write commit). They run
        // through the same SystemExecutor as bash, rooted at the workspace dir.
        tools.push(Arc::new(GitStatusTool::new(
            SystemExecutor,
            bash_cwd.clone(),
        )));
        tools.push(Arc::new(GitDiffTool::new(SystemExecutor, bash_cwd.clone())));
        tools.push(Arc::new(GitLogTool::new(SystemExecutor, bash_cwd.clone())));
        tools.push(Arc::new(
            EnterWorktreeTool::new(SystemExecutor, bash_cwd.clone(), worktree_state.clone())
                .with_persistence(worktree_persistence.clone()),
        ));
        tools.push(Arc::new(
            ExitWorktreeTool::new(SystemExecutor, bash_cwd.clone(), worktree_state)
                .with_persistence(worktree_persistence.clone()),
        ));
        tools.push(Arc::new(GitCommitTool::new(SystemExecutor, bash_cwd)));
    }
    tools.push(Arc::new(TodoWriteTool::new(todo_store.clone())));
    tools.push(Arc::new(TaskListTool::new(todo_store.clone())));
    (tools, todo_store)
}

/// Register every built-in tool into `registry`, returning the [`TodoStore`].
///
/// Tools are registered with the risk/permission metadata from their
/// descriptors; the registry then gates them per the agent's granted
/// permissions. Fails if any tool name collides with one already registered.
pub fn register_builtins(registry: &mut ToolRegistry, config: BuiltinConfig) -> Result<TodoStore> {
    let (tools, store) = builtin_tools(config);
    for tool in tools {
        registry.register(tool)?;
    }
    Ok(store)
}

/// Register the security-boundary guard hooks ([`PathGuardHook`] +
/// [`BashGuardHook`]) at [`HookPoint::BeforeToolUse`].
///
/// This enforces path confinement and command safety *centrally* at the
/// runtime's permission gate, so the boundary holds for every tool — built-in,
/// MCP, or custom — not just the file/bash built-ins themselves.
pub fn register_guard_hooks(
    hooks: &mut HookRegistry,
    root: WorkspaceRoot,
    bash_allow: impl IntoIterator<Item = String>,
) {
    let bash_full_access = root.access() == fs_guard::FsAccess::Full;
    register_guard_hooks_with_bash_full_access(hooks, root, bash_allow, bash_full_access);
}

/// Register guard hooks while explicitly controlling whether bash is fully
/// trusted. Filesystem access and shell approval are separate policies: Auto
/// Review may allow broad filesystem reads/writes while still classifying shell
/// commands, whereas Full Access lets bash pass without prompting.
pub fn register_guard_hooks_with_bash_full_access(
    hooks: &mut HookRegistry,
    root: WorkspaceRoot,
    bash_allow: impl IntoIterator<Item = String>,
    bash_full_access: bool,
) {
    let access = root.access();
    hooks.register(HookPoint::BeforeToolUse, Arc::new(PathGuardHook::new(root)));
    hooks.register(
        HookPoint::BeforeToolUse,
        Arc::new(
            BashGuardHook::new(bash_allow)
                .with_full_access(bash_full_access)
                .with_sandbox_mode(access),
        ),
    );
}

/// Register network web tools with legacy stateless search defaults.
/// Application entrypoints should register the settings-backed web_search.
#[cfg(feature = "http")]
pub fn register_web_tools(registry: &mut ToolRegistry) -> Result<()> {
    registry.register(Arc::new(WebFetchTool::new(ReqwestWebClient::new())))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use std::sync::{Arc as StdArc, Mutex};

    fn temp_config() -> (tempfile::TempDir, BuiltinConfig) {
        let dir = tempfile::tempdir().unwrap();
        let root = WorkspaceRoot::new(dir.path());
        let config = BuiltinConfig::new(root, ["git".to_string(), "cargo".to_string()]);
        (dir, config)
    }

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

    #[test]
    fn builtin_tools_includes_every_family() {
        let (_d, config) = temp_config();
        let (tools, _store) = builtin_tools(config);
        let names: Vec<String> = tools.iter().map(|t| t.descriptor().name).collect();
        for expected in [
            "read_file",
            "write_file",
            "edit_file",
            "multi_edit",
            "delete_path",
            "move_path",
            "artifact_task",
            "list_dir",
            "glob",
            "grep",
            "bash",
            "git_status",
            "git_diff",
            "git_log",
            "git_commit",
            "enter_worktree",
            "exit_worktree",
            "todo_write",
            "task_list",
        ] {
            assert!(names.contains(&expected.to_string()), "missing {expected}");
        }
        assert_eq!(tools.len(), 20);
    }

    #[test]
    fn register_builtins_populates_registry() {
        let (_d, config) = temp_config();
        let mut registry = ToolRegistry::new();
        let _store = register_builtins(&mut registry, config).unwrap();
        assert!(registry.get("read_file").is_some());
        assert!(registry.get("bash").is_some());
        assert!(registry.get("todo_write").is_some());
    }

    #[test]
    fn register_guard_hooks_adds_two_before_tool_use_hooks() {
        let dir = tempfile::tempdir().unwrap();
        let root = WorkspaceRoot::new(dir.path());
        let mut hooks = HookRegistry::new();
        register_guard_hooks(&mut hooks, root, ["git".to_string()]);
        assert_eq!(hooks.count_at(HookPoint::BeforeToolUse), 2);
    }

    #[tokio::test]
    async fn external_gate_registers_bash_without_internal_hard_refusal() {
        let dir = tempfile::tempdir().unwrap();
        let root = WorkspaceRoot::new(dir.path()).with_access(FsAccess::Full);
        let config = BuiltinConfig::new(root, ["git".to_string()])
            .with_bash_external_safety_gate(true)
            .with_command_executor(StdArc::new(RecordingExecutor::default()));
        let (tools, _) = builtin_tools(config);
        let bash = tools
            .iter()
            .find(|tool| tool.descriptor().name == "bash")
            .expect("bash tool registered");

        let out = bash
            .invoke(serde_json::json!({"command": "dir G:\\Code\\Kotlin_code\\demo"}))
            .await
            .unwrap();

        assert!(out.ok);
        assert_eq!(out.value["stdout"], "ran: dir G:\\Code\\Kotlin_code\\demo");
    }
}
