//! # deepagent-app-core
//!
//! The application-service façade (开发计划.md Phase 8 backing layer).
//!
//! This crate is the stable boundary between the kernel and any UI. It exposes:
//! - [`dto`] — plain serializable shapes the frontend consumes,
//! - [`service::AppService`] — DTO-returning operations (list sessions, open a
//!   session with its timeline + stats).
//!
//! Tauri commands and a potential web backend are thin wrappers over
//! [`service::AppService`]; the UI never touches kernel internals, so the wire
//! contract stays stable as the kernel evolves.

#[cfg(all(test, feature = "web"))]
#[path = "../../deepagent-models/tests/support/sse_http_fixture.rs"]
mod cache_http_fixture;
#[cfg(test)]
#[path = "../../deepagent-models/tests/support/metadata.rs"]
mod metadata_fixture;

#[cfg(test)]
#[path = "../tests/support/model_registry.rs"]
mod registry_fixture;

#[cfg(test)]
extern crate self as deepagent_app_core;

#[cfg(test)]
#[path = "../tests/support/chat_sdk.rs"]
mod chat_sdk_fixture;
#[cfg(test)]
#[path = "../tests/support/preparation_clock.rs"]
mod preparation_clock;
#[cfg(test)]
#[path = "../../deepagent-models/tests/support/sdk_capture.rs"]
mod sdk_http_fixture;
#[cfg(test)]
#[path = "../../deepagent-models/tests/support/sequence.rs"]
pub mod test_sequence;

#[path = "execution/agent_cli.rs"]
pub mod agent_cli;
#[path = "execution/approval_bridge.rs"]
pub mod approval_bridge;
#[path = "services/archive_service.rs"]
pub mod archive_service;
#[path = "storage/atomic_file.rs"]
pub(crate) mod atomic_file;
#[path = "services/attachment_service.rs"]
pub mod attachment_service;
#[path = "resources/builtin_resources.rs"]
pub mod builtin_resources;
#[path = "execution/call_usage.rs"]
mod call_usage;
#[path = "canvas/mod.rs"]
mod canvas;
pub use canvas::canvas_artifact_service;
pub use canvas::canvas_artifact_uploads;
pub use canvas::canvas_documents;
pub use canvas::canvas_model_gateway;
pub use canvas::canvas_node_contract;
pub use canvas::canvas_preferences;
pub use canvas::canvas_provider_service;
pub use canvas::canvas_provider_usage;
pub use canvas::canvas_scope;
pub use canvas::canvas_workflow_store;
#[path = "chat_service/mod.rs"]
pub mod chat_service;
#[path = "execution/command_guard_llm.rs"]
pub mod command_guard_llm;
#[path = "api/commands.rs"]
pub mod commands;
#[path = "execution/completion_plan.rs"]
pub mod completion_plan;
#[path = "execution/context_runtime.rs"]
pub mod context_runtime;
#[path = "services/cost_service.rs"]
pub mod cost_service;
#[path = "services/cron_service.rs"]
pub mod cron_service;
#[path = "execution/dag_orchestration.rs"]
pub(crate) mod dag_orchestration;
#[path = "storage/data_root.rs"]
pub mod data_root;
#[path = "api/diff.rs"]
pub mod diff;
#[path = "platform/doctor.rs"]
pub mod doctor;
#[path = "api/dto.rs"]
pub mod dto;
#[path = "services/external_editor.rs"]
pub mod external_editor;
#[path = "services/feedback.rs"]
pub mod feedback;
#[path = "services/file_operations.rs"]
pub mod file_operations;
#[path = "services/file_preview_service.rs"]
pub mod file_preview_service;
#[path = "services/file_transfer_service.rs"]
pub mod file_transfer_service;
#[path = "services/file_workspace.rs"]
pub mod file_workspace;
#[cfg(test)]
#[path = "tests/git_context_invalidation_tests.rs"]
mod git_context_invalidation_tests;
#[path = "services/git_integration.rs"]
pub mod git_integration;
#[path = "services/git_service.rs"]
pub mod git_service;
#[path = "execution/goal_mode.rs"]
pub mod goal_mode;
#[path = "execution/harness_model_resolver.rs"]
pub mod harness_model_resolver;
#[path = "execution/harness_model_service.rs"]
pub mod harness_model_service;
#[cfg(test)]
#[path = "tests/harness_scale_tests/mod.rs"]
mod harness_scale_tests;
#[path = "hooks/hook_assembly.rs"]
pub mod hook_assembly;
#[path = "hooks/hook_input.rs"]
mod hook_input;
#[path = "hooks/hook_runtime.rs"]
pub mod hook_runtime;
#[path = "platform/host_lock.rs"]
pub mod host_lock;
#[path = "platform/host.rs"]
pub mod host_platform;
pub use host_platform::HostPlatform;
#[path = "execution/http_runtime.rs"]
mod http_runtime;
#[path = "execution/input_runtime.rs"]
pub mod input_runtime;
#[path = "storage/install_ledger.rs"]
pub mod install_ledger;
#[path = "execution/kernel_runtime.rs"]
pub mod kernel_runtime;
#[path = "services/knowledge_service.rs"]
pub mod knowledge_service;
#[path = "services/lsp_service.rs"]
pub mod lsp_service;
#[path = "storage/managed_files.rs"]
pub mod managed_files;
#[path = "mcp/image_store.rs"]
mod mcp_image_store;
#[path = "mcp/runtime.rs"]
pub mod mcp_runtime;
#[path = "mcp/service.rs"]
pub mod mcp_service;
#[path = "memory/memory_consolidation.rs"]
pub mod memory_consolidation;
#[path = "memory/memory_migration.rs"]
pub mod memory_migration;
#[path = "memory/memory_service.rs"]
pub mod memory_service;
#[path = "storage/migrate.rs"]
pub mod migrate;
#[path = "platform/mobile_service/mod.rs"]
pub mod mobile_service;
#[path = "execution/model_runtime.rs"]
pub mod model_runtime;
#[path = "execution/nested_instructions.rs"]
pub mod nested_instructions;
#[path = "services/office_service.rs"]
pub mod office_service;
#[path = "execution/permissions_prompt.rs"]
pub mod permissions_prompt;
#[path = "execution/pin_history.rs"]
mod pin_history;
#[path = "execution/plan_mode_reminder.rs"]
pub mod plan_mode_reminder;
pub mod plugin;
#[path = "plugins/dependency.rs"]
pub mod plugin_dependency;
#[path = "plugins/loader.rs"]
pub mod plugin_loader;
#[path = "plugins/manifest.rs"]
pub mod plugin_manifest;
#[path = "plugins/runtime.rs"]
pub mod plugin_runtime;
#[path = "plugins/security.rs"]
pub mod plugin_security;
#[path = "plugins/service.rs"]
pub mod plugin_service;
#[path = "plugins/storage.rs"]
pub mod plugin_storage;
#[path = "services/project_map_service.rs"]
pub mod project_map_service;
#[path = "services/project_service.rs"]
pub mod project_service;
#[path = "execution/prompt_gate.rs"]
pub mod prompt_gate;
#[path = "execution/question_bridge.rs"]
pub mod question_bridge;
#[path = "services/recording_service.rs"]
pub mod recording_service;
#[cfg(test)]
#[path = "../tests/kernel_v2_e2e/responses_fixture.rs"]
mod responses_fixture;
#[path = "execution/run_assembler.rs"]
pub mod run_assembler;
#[path = "execution/run_capabilities.rs"]
mod run_capabilities;
#[path = "execution/run_config.rs"]
pub mod run_config;
#[path = "execution/run_coordinator.rs"]
pub mod run_coordinator;
#[path = "execution/run_environment.rs"]
pub mod run_environment;
#[path = "execution/run_finalizer.rs"]
pub mod run_finalizer;
#[path = "execution/run_graph.rs"]
pub mod run_graph;
#[path = "execution/runtime_event_log.rs"]
pub mod runtime_event_log;
#[path = "plugins/runtime_payload.rs"]
mod runtime_payload;
#[path = "runtime_service/mod.rs"]
pub mod runtime_service;
#[path = "execution/runtime_snapshot.rs"]
mod runtime_snapshot;
#[path = "platform/sandbox_backend/mod.rs"]
pub mod sandbox_backend;
#[cfg(all(
    feature = "desktop-screen",
    any(windows, target_os = "macos", target_os = "linux")
))]
#[path = "platform/screen_capture/mod.rs"]
mod screen_capture;
#[cfg(all(
    feature = "desktop-screen",
    any(windows, target_os = "macos", target_os = "linux")
))]
pub use screen_capture::capture_primary_monitor_png;
#[path = "platform/secret_store/mod.rs"]
pub mod secret_store;
#[path = "service/mod.rs"]
pub mod service;
#[path = "sessions/session_memory.rs"]
pub mod session_memory;
#[path = "sessions/session_state_service.rs"]
pub mod session_state_service;
#[path = "sessions/session_title.rs"]
pub mod session_title;
#[path = "settings/mod.rs"]
pub mod settings;
#[path = "execution/skill_catalog_reminder.rs"]
pub mod skill_catalog_reminder;
#[path = "services/skills_service.rs"]
pub mod skills_service;
#[path = "execution/slash_panel.rs"]
pub mod slash_panel;
#[path = "execution/slash_runtime.rs"]
pub mod slash_runtime;
#[path = "services/speech_service.rs"]
pub mod speech_service;
#[path = "execution/stall_classifier.rs"]
pub mod stall_classifier;
#[path = "execution/subagent_runner.rs"]
pub mod subagent_runner;
#[path = "execution/subagent_view.rs"]
mod subagent_view;
#[path = "execution/system_context.rs"]
pub mod system_context;
#[path = "execution/system_prompt.rs"]
pub mod system_prompt;
#[path = "execution/system_reminder.rs"]
pub mod system_reminder;
#[path = "platform/terminal_lease.rs"]
pub mod terminal_lease;
#[path = "services/terminal_service.rs"]
pub mod terminal_service;
#[path = "execution/todo_snapshot_reminder.rs"]
pub mod todo_snapshot_reminder;
#[path = "execution/tool_manifest.rs"]
pub mod tool_manifest;
#[path = "execution/tool_runtime/mod.rs"]
pub mod tool_runtime;
#[path = "services/trust_service.rs"]
pub mod trust_service;
#[path = "storage/uninstall.rs"]
pub mod uninstall;
#[path = "verification/verification_commands.rs"]
mod verification_commands;
#[path = "verification/verification_decorator.rs"]
pub mod verification_decorator;
#[path = "verification/verification_dispatcher.rs"]
pub mod verification_dispatcher;
#[path = "verification/verification_panel.rs"]
pub mod verification_panel;
#[cfg(feature = "wasm")]
#[path = "platform/wasm_tools.rs"]
pub(crate) mod wasm_tools;
#[path = "execution/workflow_code.rs"]
mod workflow_code;
#[path = "services/workspace_service.rs"]
pub mod workspace_service;

pub use approval_bridge::{
    ApprovalScope, ChannelApprovalGate, CommandPrefixSource, PendingApprovals, PolicyGate,
    PrefixGrants, SessionGrants,
};
pub use archive_service::ArchiveService;
pub use attachment_service::AttachmentService;
#[cfg(feature = "web")]
pub use chat_service::WebSearchEngineTestResult;
pub use chat_service::{ChatService, HarnessRunOverrides};
pub use commands::{
    builtin_commands, commands_from_roots, commands_from_roots_and_plugins, filter_commands,
};
pub use cost_service::{BudgetConfig, CostRecord, CostService, CostSummary, ModelPricing};
pub use cron_service::{
    CronService, ScheduledPage, ScheduledRunEntry, ScheduledRunView, ScheduledTaskView,
};
pub use deepagent_persistence::subagent_store::SubagentRunRecord;
pub use deepagent_runtime::schedule::store::AutomationExecution;
pub use diff::{diff_lines, DiffKind, DiffLine, DiffResult};
pub use doctor::{format_diagnostics, run_diagnostics, DiagStatus, DiagnosticResult};
pub use dto::{
    ActiveRunDto, ApprovalRequestDto, ArchiveProjectResultDto, ArchivedConversationDto,
    AttachmentDto, AttachmentIngestDto, CommandDto, ConversationMessageDto, ConversationPartDto,
    ConversationTurnDto, ConversationUsageBucketsDto, ConversationUsageDto, ForkResultDto,
    GitBatchCommitPreviewItemDto, GitBatchCommitTargetDto, GitBatchProjectResultDto, GitBranchDto,
    GitChangedFileDto, GitChangesDto, GitCommitFileDto, GitCommitMessageDraftDto,
    GitCompareCommitDto, GitDiffDto, GitLogEntryDto, GitOperationResultDto, GitProjectStatusDto,
    GitPushCommitDto, GitPushPreviewDto, GitPushRiskItemDto, GitPushRiskScanDto, GitRefCompareDto,
    GitWorktreeDto, PdfRenderResultDto, PreflightToolCallDto, PreviewMetadataDto, PreviewResultDto,
    ProjectDto, QuestionRequestDto, RecordingSessionDto, RewindResultDto, RunRecoveryDto,
    RuntimeProgressDto, RuntimeRootsDto, RuntimeStatusDto, SessionDetailDto, SessionSearchHitDto,
    SessionSearchIssueDto, SessionSearchReportDto, SessionStatsDto, SessionSummaryDto,
    SessionUiPrefsDto, SheetPreviewDto, TerminalResultDto, TimelineEntryDto, TranscriptDto,
    TranscriptSegmentDto, WorkspaceInfoDto,
};
pub use file_preview_service::FilePreviewService;
pub use git_service::GitService;
pub use knowledge_service::{
    KnowledgeDraftDto, KnowledgeDto, KnowledgeHitDto, KnowledgeService, KnowledgeServiceBackend,
};
pub use managed_files::ManagedFileInventory;
pub use mcp_service::{McpConnectionStatusDto, McpServerDto, McpService, McpToolInfoDto};
pub use memory_migration::{migrate_legacy_memory_items, MemoryMigrationReport};
pub use memory_service::MemoryService;
pub use office_service::{markdown_to_docspec, DocBlock, DocSpec, OfficeService};
pub use plugin_loader::{PluginLoadError, PluginOrigin, PluginRoots};
pub use plugin_runtime::{
    PluginAgentRoot, PluginAppEntry, PluginCommandRoot, PluginConnectorEntry,
    PluginMcpServerSource, PluginOutputStyleEntry, PluginRuntimeError, PluginRuntimeProjection,
};
pub use plugin_security::{PluginComponentSummaryDto, PluginRiskItemDto, PluginScanReportDto};
pub use plugin_service::{
    prepare_runtime_payload, prepare_runtime_payloads, CreatePluginDraftDto, PluginDto,
    PluginExecutionKind, PluginHealthStatus, PluginLicenseStatus, PluginLifecycleState,
    PluginRuntimeInspectionDto, PluginService, PluginSettingsDto, PluginSourceDto,
    PluginSummaryDto, PreparedPluginInstallDto,
};
pub use project_map_service::{
    ProjectMapEdgeDto, ProjectMapGraphDto, ProjectMapHitDto, ProjectMapImpactDto,
    ProjectMapNeighborDto, ProjectMapNeighborsDto, ProjectMapNodeDto, ProjectMapOverviewDto,
    ProjectMapRefreshDto, ProjectMapService, ProjectMapStatusDto,
};
pub use project_service::{folder_name, ProjectService};
pub use question_bridge::{ChannelQuestionResponder, PendingQuestions};
pub use recording_service::{AudioRecorder, RecordingService, UnavailableRecorder};
pub use run_coordinator::{CoordinatorReadiness, RunCoordinator};
pub use runtime_service::{
    default_registry, ArchiveKind, Downloader, Platform, RuntimeArtifact, RuntimeBroker,
    RuntimeDiagnostic, RuntimeEntry, RuntimeKind, RuntimePreference, RuntimeRequirement,
    RuntimeResolution, RuntimeService, RuntimeSource, UnavailableDownloader,
};
pub use sandbox_backend::{
    DirectSandboxBackend, SandboxBackend, SandboxBackendCommandExecutor, SandboxBackendKind,
    SandboxBackendRegistry, SandboxCapabilities, SandboxErrorCode, SandboxExecutionAudit,
    SandboxExecutionRequest, SandboxExecutionResult, SandboxLifecyclePhase, SandboxNetworkPolicy,
    SandboxPolicy,
};
pub use secret_store::{EnvSecretStore, MemorySecretStore, SecretStore, SqliteSecretStore};
pub use service::AppService;
pub use session_state_service::SessionStateService;
pub use settings::{
    AppSettings, ApprovalPolicy, ApprovalPrompt, EffectivePermissionProfile, ExecutionFeatures,
    LocalExecutionMode, OutputStyle, PermissionPreset, PermissionPresetVisibility, SandboxMode,
    SettingsService, SettingsView, TerminalShell, VerificationPolicy, WebSearchConfigState,
    WebSearchEngineId, WebSearchEngineSettings, WebSearchEngineStatus, WebSearchRankingMethod,
    WebSearchRankingProfile, WebSearchRankingSettings, WebSearchRequest, WebSearchRuntimeConfig,
    WebSearchSettings, WebSearchSettingsView, WebSearchStrategy,
};
pub use skill_catalog_reminder::SkillCatalogSendState;
pub use skills_service::{
    ai_security_review, parse_verdict, AiReviewResult, ReviewDepth, SkillActivationDto, SkillDto,
    SkillsService, AI_SECURITY_REVIEW_SYSTEM_PROMPT,
};
pub use slash_panel::{kv, SlashPanel, SlashPanelItem, SlashSection};
pub use speech_service::{SpeechService, TranscriptionEngine, UnavailableEngine};
pub use trust_service::{ProjectTrustDto, TrustService};

// Re-export marketplace types from `deepagent-skills` so the desktop Tauri
// layer can plumb the SkillsMP client handle into `AppState` without taking a
// direct dependency on the skills crate.
pub use deepagent_skills::{
    scan_dir, ApiKeySource, GithubLocator, MarketSearchData, MarketSkill, Pagination, ScanReport,
    SearchQuery, SkillsMpClient, SkillsMpClientHandle, SkillsRoots, SortBy, TempSkillDir,
};

// Tool-search lazy loading (tool-search spec): re-exposed via app-core so the
// desktop Tauri layer + downstream callers don't have to depend on
// `deepagent-builtins` directly to get the user-facing config enum.
pub use deepagent_builtins::ToolSearchMode;
pub use deepagent_terminal;
pub use run_graph::{RunGraphNodeDto, RunGraphViewDto};
pub use terminal_lease::SqliteTerminalLeaseStore;
pub use terminal_service::{
    DirectTerminalSessionBackend, LocalPtyHandle, PtyReadChunk, TerminalService,
};
pub use workspace_service::WorkspaceService;

// Re-export the live runtime event + approval types so the Tauri/web layer can
// forward them.
pub use deepagent_hooks::{
    HookAction, HookActionType, HookCommandResult, HookCommandRunner, HookCommandShell,
    HookDefinitions, PermissionRules, SystemHookRunner,
};
pub use deepagent_persistence::run_store::{RunRecord, StoredRunEvent};
pub use deepagent_persistence::runtime_log_store::{
    NewRuntimeLogEntry, RuntimeLogEntry, RuntimeLogStore,
};
pub use deepagent_runtime::workflow::WorkflowRequest;
pub use deepagent_runtime::{ApprovalDecision, InputAttachment, RuntimeEvent};
pub use hook_runtime::{test_hook_action, HookActionTestResult};
pub use model_runtime::build_chat_model_client;

#[cfg(feature = "keychain")]
pub use secret_store::KeychainStore;
pub use secret_store::KEYCHAIN_SERVICE;

#[path = "platform/computer_control/mod.rs"]
pub mod computer_control;
