//! DeepAgent Studio desktop shell (Tauri v2).
//!
//! Thin command layer over `deepagent-app-core`. Each `#[command]` delegates to
//! a service and returns the serializable DTOs the React UI consumes. Services:
//! - [`AppService`] — sessions, timeline, commands, diff, fork/rewind/export.
//! - [`SettingsService`] — project init + model discovery (encrypted SQLite secrets).
//! - [`SkillsService`] — skill discovery/install/activation.
//! - [`ChatService`] — streamed chat runs (rooted at the active project).
//! - [`McpService`] — visual MCP server config + live tool registration.
//! - [`ProjectService`] — multi-project registry (folders → sessions).
//! - [`WorkspaceService`] — active-project identity (folder name/path).
//! - [`TerminalService`] — interactive terminal in the active project dir.

use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use base64::Engine as _;

mod chat_update;
mod composer_voice;
mod computer_control;
mod cron_lifecycle;
mod desktop_notifications;
mod desktop_preferences;
mod dictation;
mod git_connection_commands;
mod git_preferences;
mod pet;
mod pet_creation;
mod pet_store;
mod pet_workflow;
mod remote_shell;
mod remote_terminal;
mod ssh_lifecycle;
mod subagent_manager;
mod system_integration;
mod system_management;
mod system_tray;

// App commands registered through generate_handler are unrestricted by default.
fn limit_utility_invoke(
    handler: impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync + 'static,
) -> impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync + 'static {
    move |invoke| {
        if pet::allow_invoke(&invoke)
            && system_tray::popup::allow_invoke(
                invoke.message.webview_ref(),
                invoke.message.command(),
            )
        {
            handler(invoke)
        } else {
            invoke
                .resolver
                .reject("This command is unavailable in this window");
            true
        }
    }
}

use deepagent_app_core::{
    builtin_resources, data_root, migrate,
    mobile_service::{AppMobileService, ArtifactRefDto, BackendStatusDto, DeviceDto},
    project_service::{EnvironmentSnapshot, EnvironmentSummary, ProjectEnvironment},
    ActiveRunDto, AppService, ArchiveProjectResultDto, ArchiveService, ArchivedConversationDto,
    AttachmentDto, AttachmentIngestDto, AttachmentService, BudgetConfig, ChatService, CommandDto,
    ConversationMessageDto, CostService, CostSummary, CreatePluginDraftDto, DiagnosticResult,
    DiffResult, DirectSandboxBackend, DirectTerminalSessionBackend, FilePreviewService,
    ForkResultDto, GitBatchCommitPreviewItemDto, GitBatchCommitTargetDto, GitBatchProjectResultDto,
    GitBranchDto, GitChangesDto, GitCommitMessageDraftDto, GitDiffDto, GitLogEntryDto,
    GitOperationResultDto, GitProjectStatusDto, GitPushPreviewDto, GitPushRiskScanDto,
    GitRefCompareDto, GitService, GitWorktreeDto, KeychainStore, KnowledgeDraftDto, KnowledgeDto,
    KnowledgeHitDto, KnowledgeService, LocalPtyHandle, McpServerDto, McpService,
    NewRuntimeLogEntry, OfficeService, PdfRenderResultDto, PluginAppEntry, PluginDto,
    PluginOutputStyleEntry, PluginRoots, PluginRuntimeInspectionDto, PluginScanReportDto,
    PluginService, PluginSummaryDto, PreflightToolCallDto, PreviewMetadataDto, PreviewResultDto,
    ProjectDto, ProjectMapGraphDto, ProjectMapHitDto, ProjectMapImpactDto, ProjectMapNeighborsDto,
    ProjectMapNodeDto, ProjectMapOverviewDto, ProjectMapRefreshDto, ProjectMapService,
    ProjectMapStatusDto, ProjectService, ProjectTrustDto, PtyReadChunk, RecordingService,
    RecordingSessionDto, RewindResultDto, RuntimeBroker, RuntimeLogEntry, RuntimeLogStore,
    RuntimeProgressDto, RuntimeRootsDto, RuntimeService, RuntimeStatusDto, SandboxBackend,
    SandboxBackendRegistry, SecretStore, SessionDetailDto, SessionSearchReportDto,
    SessionStateService, SessionSummaryDto, SessionUiPrefsDto, SettingsService, SettingsView,
    SkillActivationDto, SkillDto, SkillsMpClientHandle, SkillsRoots, SkillsService, SpeechService,
    SqliteSecretStore, StoredRunEvent, TerminalResultDto, TerminalService, TerminalShell,
    TranscriptDto, TranscriptSegmentDto, TrustService, WebSearchSettings, WebSearchSettingsView,
    WorkspaceInfoDto, WorkspaceService,
};
use deepagent_models::ReqwestTransport;
use deepagent_ssh::SshService;
use deepagent_terminal::{
    TerminalInputHolder, TerminalInputLease, TerminalOpenRequest, TerminalReadChunk,
    TerminalRecoveryStatus, TerminalSession, TerminalSessionBackend,
};
use ignore::WalkBuilder;
use serde::{Deserialize, Serialize};
use tauri::window::{Effect as WindowEffect, EffectsBuilder};
use tauri::{Emitter, Manager, State};

// One keychain service name for every host; defined in `deepagent-app-core`.
use deepagent_app_core::KEYCHAIN_SERVICE;

/// Logical name for the user-supplied SkillsMP API key in the encrypted SQLite
/// secret table.
const KEYCHAIN_SKILLSMP_KEY_NAME: &str = "skillsmp_api_key";

#[cfg(test)]
mod ssh_trust_tests;

use deepagent_app_core::secret_store::ssh::SqliteSshConfigStore;

/// A [`CommandExecutor`] that routes bash/git commands through SSH to a
/// remote machine. Created by the [`ExecutorFactory`] bound to
/// [`ChatService`] when a session is in [`SessionMode::Remote`].
struct SshExecutor {
    ssh: Arc<SshService>,
    connection_id: String,
}

struct SshRemoteOpsBackend {
    ssh: Arc<SshService>,
    connection_id: String,
}

async fn build_remote_context(
    ssh: Arc<SshService>,
    connection_id: String,
) -> Result<Option<String>, deepagent_core::error::CoreError> {
    let probe = ssh
        .remote_probe(&connection_id, false)
        .await
        .map_err(|e| deepagent_core::error::CoreError::other(format!("SSH probe: {e}")))?;
    let mut lines = vec![
        "Remote mode is active. Treat local workspace file tools as host-only unless verified via SSH tools or SSH commands.".to_string(),
    ];
    if let Some(os) = &probe.os {
        let mut platform = os.clone();
        if let Some(distro) = &probe.distro {
            platform.push_str(" / ");
            platform.push_str(distro);
        }
        if let Some(version) = &probe.distro_version {
            platform.push(' ');
            platform.push_str(version);
        }
        if let Some(arch) = &probe.arch {
            platform.push_str(" (");
            platform.push_str(arch);
            platform.push(')');
        }
        lines.push(format!("Platform: {platform}"));
    }
    if let Some(user) = &probe.user {
        lines.push(format!("User: {user}"));
    }
    if let Some(shell) = &probe.shell {
        lines.push(format!("Remote login shell: {shell}"));
    }
    lines.push("Command execution uses independent SSH exec channels on this connection, with bash/zsh login profiles initialized. It does not inherit later cd, conda activation, aliases or variables from the visible terminal. Use an explicit cd for a non-default remote directory.".into());
    lines.push("For an operational request, prefer existing shell functions, aliases, project scripts and documented startup entry points. Inspect those entry points before broad service discovery or new installation; execute the smallest authorized action and verify its result.".into());
    if let Some(cwd) = &probe.cwd {
        lines.push(format!("Working directory: {cwd}"));
    }
    if !probe.package_managers.is_empty() {
        lines.push(format!(
            "Package managers: {}",
            probe.package_managers.join(", ")
        ));
    }
    let available_commands: Vec<String> = probe
        .commands
        .iter()
        .filter_map(|(name, ok)| if *ok { Some(name.clone()) } else { None })
        .collect();
    if !available_commands.is_empty() {
        let mut commands = available_commands;
        commands.sort();
        lines.push(format!(
            "Available commands: {}",
            commands.into_iter().take(20).collect::<Vec<_>>().join(", ")
        ));
    }
    if probe.runtimes.is_empty() {
        lines.push("No probed runtime versions were reported.".to_string());
    } else {
        let mut runtimes: Vec<String> = probe
            .runtimes
            .iter()
            .map(|(name, version)| format!("{name}={version}"))
            .collect();
        runtimes.sort();
        lines.push(format!("Runtime versions: {}", runtimes.join("; ")));
    }
    let snapshot = lines.join("\n");
    if snapshot.trim().is_empty() {
        Ok(None)
    } else {
        Ok(Some(snapshot))
    }
}

#[async_trait::async_trait]
impl deepagent_builtins::bash_tool::CommandExecutor for SshExecutor {
    fn is_remote(&self) -> bool {
        true
    }
    async fn run(
        &self,
        command: &str,
        _cwd: &str,
    ) -> Result<deepagent_builtins::bash_tool::CommandOutcome, deepagent_core::error::CoreError>
    {
        let handle =
            self.ssh.connect(&self.connection_id).await.map_err(|e| {
                deepagent_core::error::CoreError::other(format!("SSH connect: {e}"))
            })?;
        let probe = self
            .ssh
            .remote_probe(&self.connection_id, false)
            .await
            .map_err(|e| {
                deepagent_core::error::CoreError::other(format!("SSH shell probe: {e}"))
            })?;
        let command = if remote_shell::supports_profiles(probe.shell.as_deref()) {
            remote_shell::prepare_command(command)
        } else {
            command.to_owned()
        };
        let result = self
            .ssh
            .exec(&handle, &command)
            .await
            .map_err(|e| deepagent_core::error::CoreError::other(format!("SSH exec: {e}")))?;
        Ok(deepagent_builtins::bash_tool::CommandOutcome {
            exit_code: Some(result.exit_code),
            stdout: result.stdout,
            stderr: result.stderr,
        })
    }
}

#[async_trait::async_trait]
impl deepagent_builtins::RemoteOpsBackend for SshRemoteOpsBackend {
    async fn probe(
        &self,
        args: deepagent_builtins::RemoteProbeArgs,
    ) -> Result<serde_json::Value, deepagent_core::error::CoreError> {
        let result = self
            .ssh
            .remote_probe(&self.connection_id, args.force_refresh)
            .await
            .map_err(|e| deepagent_core::error::CoreError::other(format!("SSH probe: {e}")))?;
        serde_json::to_value(result)
            .map_err(|e| deepagent_core::error::CoreError::other(e.to_string()))
    }

    async fn push_file(
        &self,
        args: deepagent_builtins::RemotePushFileArgs,
    ) -> Result<serde_json::Value, deepagent_core::error::CoreError> {
        let request = deepagent_ssh::RemotePushFileRequest {
            local_path: args.local_path,
            remote_path: args.remote_path,
            create_parent: args.create_parent,
            overwrite: args.overwrite,
            verify_mode: parse_verify_mode(&args.verify_mode),
        };
        let result = self
            .ssh
            .remote_push_file(&self.connection_id, request)
            .await
            .map_err(|e| deepagent_core::error::CoreError::other(format!("SSH push file: {e}")))?;
        serde_json::to_value(result)
            .map_err(|e| deepagent_core::error::CoreError::other(e.to_string()))
    }

    async fn push_bundle(
        &self,
        args: deepagent_builtins::RemotePushBundleArgs,
    ) -> Result<serde_json::Value, deepagent_core::error::CoreError> {
        let request = deepagent_ssh::RemoteBundleRequest {
            local_path: args.local_path,
            remote_path: args.remote_path,
            create_parent: args.create_parent,
            overwrite: args.overwrite,
            verify_mode: parse_verify_mode(&args.verify_mode),
            remove_archive_after_extract: args.remove_archive_after_extract,
        };
        let result = self
            .ssh
            .remote_push_bundle(&self.connection_id, request)
            .await
            .map_err(|e| {
                deepagent_core::error::CoreError::other(format!("SSH push bundle: {e}"))
            })?;
        serde_json::to_value(result)
            .map_err(|e| deepagent_core::error::CoreError::other(e.to_string()))
    }

    async fn require(
        &self,
        args: deepagent_builtins::RemoteRequireArgs,
    ) -> Result<serde_json::Value, deepagent_core::error::CoreError> {
        let request = deepagent_ssh::RemoteRequireRequest {
            commands: args.commands,
            runtimes: args
                .runtimes
                .into_iter()
                .map(|runtime| deepagent_ssh::RemoteRuntimeRequirement {
                    name: runtime.name,
                    version: runtime.version,
                })
                .collect(),
            archives: args.archives,
        };
        let result = self
            .ssh
            .remote_require(&self.connection_id, request)
            .await
            .map_err(|e| deepagent_core::error::CoreError::other(format!("SSH require: {e}")))?;
        serde_json::to_value(result)
            .map_err(|e| deepagent_core::error::CoreError::other(e.to_string()))
    }

    async fn install(
        &self,
        args: deepagent_builtins::RemoteInstallArgs,
    ) -> Result<serde_json::Value, deepagent_core::error::CoreError> {
        let request = deepagent_ssh::RemoteInstallRequest {
            package_manager: args.package_manager,
            commands: args.commands,
            runtimes: args
                .runtimes
                .into_iter()
                .map(|runtime| deepagent_ssh::RemoteRuntimeRequirement {
                    name: runtime.name,
                    version: runtime.version,
                })
                .collect(),
            packages: args.packages,
            update_index: args.update_index,
        };
        let result = self
            .ssh
            .remote_install(&self.connection_id, request)
            .await
            .map_err(|e| deepagent_core::error::CoreError::other(format!("SSH install: {e}")))?;
        serde_json::to_value(result)
            .map_err(|e| deepagent_core::error::CoreError::other(e.to_string()))
    }
}

fn parse_verify_mode(mode: &str) -> deepagent_ssh::RemoteVerifyMode {
    match mode.trim().to_lowercase().as_str() {
        "none" => deepagent_ssh::RemoteVerifyMode::None,
        "size" => deepagent_ssh::RemoteVerifyMode::Size,
        _ => deepagent_ssh::RemoteVerifyMode::Sha256,
    }
}

mod composer_settings;
mod follow_ups;
mod workspace_browser;
mod workspace_tools;

/// Revision signal for the durable `run_events` ledger.
///
/// The WebView event listener is intentionally only a low-latency projection.
/// A watch channel gives every renderer wait its own cursor, so a refresh or a
/// second window cannot consume another consumer's notification. The event
/// rows in SQLite remain the source of truth; this channel only wakes readers
/// so they can replay from their exclusive sequence cursor.
#[derive(Clone)]
struct RunEventNotifier {
    updates: tokio::sync::watch::Sender<u64>,
}

impl RunEventNotifier {
    fn new() -> Self {
        let (updates, _) = tokio::sync::watch::channel(0_u64);
        Self { updates }
    }

    fn subscribe(&self) -> tokio::sync::watch::Receiver<u64> {
        self.updates.subscribe()
    }

    fn bump(&self) {
        let next = self.updates.borrow().wrapping_add(1);
        let _ = self.updates.send(next);
    }
}

#[cfg(test)]
mod run_event_notifier_tests {
    use super::RunEventNotifier;

    #[test]
    fn every_follower_observes_the_same_revision() {
        let runtime = tokio::runtime::Runtime::new().expect("tokio runtime");
        runtime.block_on(async {
            let notifier = RunEventNotifier::new();
            let mut first = notifier.subscribe();
            let mut second = notifier.subscribe();

            notifier.bump();

            assert!(first.changed().await.is_ok());
            assert!(second.changed().await.is_ok());
            assert_eq!(*first.borrow(), 1);
            assert_eq!(*second.borrow(), 1);
        });
    }
}

struct AppState {
    computer_control: Arc<deepagent_app_core::computer_control::ComputerControlService>,
    service: Arc<Mutex<AppService>>,
    settings: Arc<SettingsService>,
    secrets: Arc<dyn SecretStore>,
    /// Shared skills service. Wrapped in `Arc<Mutex>` so the chat service
    /// (`with_skills`) and the Tauri command layer share the same registry —
    /// installing a skill via `install_skill` / `skill_market_install`
    /// becomes visible to the next chat run on its first turn (subject to
    /// the per-session send-once tracker, which the install paths reset
    /// via [`ChatService::reset_all_sent_skills`] so the new skill is
    /// announced in the next turn's catalog reminder).
    skills: Arc<Mutex<SkillsService>>,
    /// SkillsMP marketplace client wrapped in a swap-able handle so the Tauri
    /// command layer can replace the inner `SkillsMpClient` (rebuilt with a
    /// different API key) without rebuilding the rest of `AppState`.
    skillsmp: Arc<SkillsMpClientHandle>,
    /// Holders for downloaded-but-not-yet-installed skill scans. Keyed by an
    /// opaque temp_id returned from `skill_market_scan`; the entry owns the
    /// `TempSkillDir` so the extracted files survive on disk until the user
    /// confirms install (`skill_market_install`) or cancels
    /// (`skill_market_cancel`). Stale entries (>30 min) are reaped lazily by
    /// every command that touches the map.
    pending_scans: Arc<Mutex<HashMap<String, PendingScan>>>,
    chat: Arc<ChatService>,
    plugins: Arc<PluginService>,
    mcp: Arc<McpService>,
    /// Infinite-canvas provider/model configuration (SQLite documents +
    /// encrypted api keys).
    canvas_providers: Arc<deepagent_app_core::canvas_provider_service::CanvasProviderService>,
    /// Canvas operation routing and cross-protocol model calls.
    canvas_gateway: Arc<deepagent_app_core::canvas_model_gateway::CanvasModelGateway>,
    /// Canvas workflow graphs (live canvas per mode + saved library).
    canvas_workflows: Arc<deepagent_app_core::canvas_workflow_store::CanvasWorkflowStore>,
    /// Canvas media bytes plus their index; nodes reference them by artifact URI.
    canvas_artifacts: Arc<deepagent_app_core::canvas_artifact_service::CanvasArtifactService>,
    /// Canvas preference documents (snippets, creative library, output dirs).
    canvas_preferences: Arc<deepagent_app_core::canvas_preferences::CanvasPreferencesStore>,
    /// Harness provider/model registry behind the main settings "模型" page.
    harness_models: Arc<deepagent_app_core::harness_model_service::HarnessModelService>,
    knowledge: Arc<KnowledgeService>,

    cost: Arc<CostService>,
    runtime_logs: Arc<RuntimeLogStore>,
    archive: Arc<ArchiveService>,
    session_state: Arc<SessionStateService>,
    projects: Arc<ProjectService>,
    project_map: Arc<ProjectMapService>,
    workspace: Arc<WorkspaceService>,
    terminal: Arc<TerminalService>,
    /// Shared session/lease backend for the gradual Terminal protocol
    /// migration. Legacy `local_pty_*` commands remain available below.
    terminal_sessions: Arc<DirectTerminalSessionBackend>,
    ssh_terminal_sessions: Arc<deepagent_ssh::SshTerminalSessionBackend>,
    transfers: deepagent_app_core::file_transfer_service::TransferCoordinator,
    external_editor: deepagent_app_core::external_editor::ExternalEditorService,
    git: Arc<GitService>,
    /// File preview for the desktop "File Preview" panel (office-agent).
    preview: Arc<FilePreviewService>,
    /// Composer attachments persisted under the application data directory.
    attachments: Arc<AttachmentService>,
    /// Microphone recording for the desktop recording panel (office-agent).
    recording: Arc<RecordingService>,
    /// Transient native recording owned by the DAS-Skydive island.
    skydive_voice_session: Arc<Mutex<Option<String>>>,
    /// Managed-runtime download/install manager (office-agent).
    runtime: Arc<RuntimeService>,
    agent_cli: Arc<deepagent_app_core::agent_cli::AgentCliService>,
    video_trim_operations: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
    /// Platform-native sandbox registry used by new runs and onboarding.
    sandbox_registry: Arc<SandboxBackendRegistry>,
    /// Speech transcription + meeting-minutes (office-agent).
    speech: Arc<SpeechService>,
    /// Office document read/generate (office-agent).
    office: Arc<OfficeService>,
    /// SSH long-lived connection service.
    ssh: Arc<SshService>,
    /// Per-project workspace trust (§6.2): grant/query trust; the run hook
    /// gate (opt-in) escalates bash in untrusted projects to approval.
    trust: Arc<TrustService>,
    /// Mobile device debugging subsystem (Android/iOS/Remote Mac).
    mobile: AppMobileService,
    mobile_ready: tokio::sync::OnceCell<()>,
    inventory_roots: Vec<(String, PathBuf)>,
    /// Tokio runtime for async calls invoked from sync commands.
    rt: tokio::runtime::Runtime,
    /// Wakes durable run-event followers after a row has been committed.
    run_events: RunEventNotifier,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CanvasVideoTrimProgress {
    operation_id: String,
    fraction: f64,
}

/// Run filesystem/database work outside Tauri's command dispatcher.
///
/// Tauri's async command wrapper does not make synchronous work non-blocking;
/// the closure must be moved to the blocking pool explicitly. Keeping this
/// boundary in one helper also makes failures visible to the IPC caller.
async fn run_blocking<T, F>(task: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(task)
        .await
        .map_err(|error| format!("blocking task failed: {error}"))?
}

/// Maximum idle time for an entry in [`AppState::pending_scans`] before the
/// reaper drops it.
const PENDING_SCAN_TTL: std::time::Duration = std::time::Duration::from_secs(30 * 60);

/// One entry in [`AppState::pending_scans`].
///
/// Owns the [`TempSkillDir`] handle so the extracted skill files stay on disk
/// until the user confirms or cancels — dropping `temp` removes the temp
/// directory. Caches the [`ScanReport`] produced by the scanner so a second
/// frontend read (e.g. when re-rendering the install dialog) does not have to
/// re-scan the disk.
struct PendingScan {
    /// Owning handle to the temp dir — kept alive so the extracted files
    /// stay on disk until the user confirms or cancels.
    temp: deepagent_app_core::TempSkillDir,
    /// Cached scan report (so multiple frontend reads don't re-scan).
    report: deepagent_app_core::ScanReport,
    /// When the scan was initiated. Stale entries (>30 min) are reaped.
    created_at: std::time::Instant,
}

use deepagent_app_core::runtime_service::{copy_legacy_runtime_dir, import_bundled_runtimes};

fn preferred_runtime_resource_dir(app: &tauri::AppHandle) -> PathBuf {
    if let Ok(resource_dir) = app.path().resource_dir() {
        return resource_dir.join("runtimes");
    }
    std::env::current_exe()
        .ok()
        .and_then(|exe| {
            exe.parent()
                .map(|dir| dir.join("resources").join("runtimes"))
        })
        .unwrap_or_else(|| std::env::temp_dir().join("deepagent-runtimes"))
}

/// Resolve the user-directory data root and move in whatever an older build left
/// behind. Migration is a *move*: once an entry lands in `~/.deepagent` its
/// legacy location is pruned, so there is exactly one root to read and one root
/// for the uninstaller to clean. A refusal (live host, corrupt database, or a
/// colliding file) stops startup instead of half-moving.
fn prepare_data_root(app: &tauri::AppHandle) -> Result<data_root::UserPaths, String> {
    let preparation = migrate::install_data_root(&migrate::DataRootRequest {
        app_data_dir: app.path().app_data_dir().ok().as_deref(),
        extra_sources: &[],
        dry_run: false,
    })
    .map_err(|error| format!("failed to prepare the data root: {error}"))?;
    for report in preparation.reports.iter().filter(|report| !report.skipped) {
        eprintln!(
            "[data-root] moved {} entries from '{}' to '{}'",
            report.moved.len(),
            report.source.display(),
            report.target.display()
        );
    }
    if preparation.folded > 0 {
        eprintln!(
            "[data-root] folded {} entry/entries into the current layout under '{}'",
            preparation.folded,
            preparation.paths.root.display()
        );
    }
    Ok(preparation.paths)
}

/// Drop entries older than [`PENDING_SCAN_TTL`] from `pending`. Pull-based:
/// every `skill_market_*` command that touches the map calls this first, so
/// no background tokio task is needed (no thread leak at shutdown).
fn reap_pending_scans(pending: &Arc<Mutex<HashMap<String, PendingScan>>>) {
    if let Ok(mut map) = pending.lock() {
        let now = std::time::Instant::now();
        map.retain(|_, scan| {
            now.checked_duration_since(scan.created_at)
                .map(|elapsed| elapsed < PENDING_SCAN_TTL)
                .unwrap_or(true)
        });
    }
}

/// Generate an opaque temp-id for a `skill_market_scan` entry.
///
/// Uses `SystemTime` millis + a process-local atomic counter so we don't pull
/// in `uuid` as a direct dependency. The id is opaque to the frontend; only
/// uniqueness within the running process matters (the map is in-memory).
fn new_temp_id() -> String {
    static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    format!("scan-{millis}-{n}")
}

#[derive(Debug, Clone, Serialize)]
struct RunEventEnvelope<T: Serialize> {
    run_id: String,
    payload: T,
}

#[derive(Debug, Clone, Serialize)]
struct SessionCompletedPayload {
    run_id: String,
    session_id: Option<String>,
    status: String,
    error: Option<String>,
}

/// Read the kernel's durable terminal record before publishing the transport
/// completion event. `KernelTerminal::into_completion_result()` intentionally
/// treats cancellation as a clean return for headless callers, so inspecting
/// the run ledger here is the only way for Desktop to distinguish a user stop
/// from a successful completion without adding a second result channel.
fn run_was_cancelled(chat: &deepagent_app_core::ChatService, run_id: &str) -> bool {
    run_terminal_outcome(chat, run_id).0
}

/// `(cancelled, failure_reason)` —— 供应商/传输错误与用户取消竞态时，
/// run_failed 事件携带的错误原文优先于 "cancelled by user" 兜底文案。
fn run_terminal_outcome(
    chat: &deepagent_app_core::ChatService,
    run_id: &str,
) -> (bool, Option<String>) {
    let events = match chat.run_events(run_id, None) {
        Ok(events) => events,
        Err(_) => return (false, None),
    };
    let mut cancelled = false;
    let mut failure_reason = None;
    for event in events.iter().rev() {
        match event.event_type.as_str() {
            // 倒序遍历：最近一条 run_terminal 决定是否取消。
            "run_terminal" => {
                cancelled = event
                    .data
                    .get("kind")
                    .and_then(serde_json::Value::as_str)
                    .is_some_and(|kind| kind == "cancelled");
            }
            "run_failed" => {
                failure_reason = event
                    .data
                    .get("reason")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned);
            }
            _ => {}
        }
        if cancelled && failure_reason.is_some() {
            break;
        }
    }
    (cancelled, failure_reason)
}

#[derive(Debug, Clone, Serialize)]
struct SessionTitleUpdatedPayload {
    session_id: String,
    title: String,
}

// ---- session / view commands ---------------------------------------------

#[tauri::command]
async fn list_active_runs(state: State<'_, AppState>) -> Result<Vec<ActiveRunDto>, String> {
    let service = Arc::clone(&state.service);
    run_blocking(move || {
        let svc = service.lock().map_err(|e| e.to_string())?;
        svc.list_active_runs().map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn list_sessions(state: State<'_, AppState>) -> Result<Vec<SessionSummaryDto>, String> {
    let service = Arc::clone(&state.service);
    run_blocking(move || {
        let svc = service.lock().map_err(|e| e.to_string())?;
        svc.list_sessions().map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn scheduled_task_page(
    state: State<'_, AppState>,
    query: String,
    filter: u8,
    offset: usize,
) -> Result<deepagent_app_core::ScheduledPage, String> {
    let chat = state.chat.clone();
    run_blocking(move || {
        chat.cron_backend()
            .and_then(|c| c.page(&query, filter, offset))
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn get_scheduled_task(
    state: State<'_, AppState>,
    id: String,
) -> Result<Option<deepagent_app_core::ScheduledTaskView>, String> {
    let chat = state.chat.clone();
    run_blocking(move || {
        chat.cron_backend()
            .and_then(|c| c.task_detail(&id))
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn list_scheduled_tasks(
    state: State<'_, AppState>,
) -> Result<Vec<deepagent_app_core::ScheduledTaskView>, String> {
    let chat = Arc::clone(&state.chat);
    run_blocking(move || {
        chat.list_scheduled_tasks()
            .map_err(|error| error.to_string())
    })
    .await
}

#[tauri::command]
async fn create_scheduled_task(
    state: State<'_, AppState>,
    cron: String,
    prompt: String,
    recurring: bool,
    execution: Option<deepagent_app_core::AutomationExecution>,
) -> Result<deepagent_app_core::ScheduledTaskView, String> {
    let chat = Arc::clone(&state.chat);
    run_blocking(move || {
        chat.create_configured_task(cron, prompt, recurring, execution.unwrap_or_default())
            .map_err(|error| error.to_string())
    })
    .await
}

#[tauri::command]
async fn scheduled_output_files(
    state: State<'_, AppState>,
    id: String,
    run_id: String,
) -> Result<Vec<String>, String> {
    let chat = state.chat.clone();
    run_blocking(move || {
        chat.cron_backend()
            .and_then(|c| c.output_files(&id, &run_id))
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn list_scheduled_task_runs(
    state: State<'_, AppState>,
    id: String,
    before: Option<String>,
) -> Result<Vec<deepagent_app_core::ScheduledRunEntry>, String> {
    let chat = state.chat.clone();
    run_blocking(move || {
        chat.cron_backend()
            .and_then(|c| c.history(&id, before.as_deref()))
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn update_scheduled_task(
    state: State<'_, AppState>,
    id: String,
    revision: u64,
    cron: String,
    prompt: String,
    recurring: bool,
    title: Option<String>,
    execution: Option<deepagent_app_core::AutomationExecution>,
) -> Result<deepagent_app_core::ScheduledTaskView, String> {
    let chat = state.chat.clone();
    run_blocking(move || {
        chat.cron_backend()
            .and_then(|c| c.update_task(&id, revision, cron, prompt, recurring, title, execution))
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn set_scheduled_task_enabled(
    state: State<'_, AppState>,
    id: String,
    revision: u64,
    enabled: bool,
) -> Result<deepagent_app_core::ScheduledTaskView, String> {
    let chat = state.chat.clone();
    run_blocking(move || {
        chat.cron_backend()
            .and_then(|c| c.set_enabled(&id, revision, enabled))
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn run_scheduled_task_now(
    state: State<'_, AppState>,
    id: String,
    request_id: String,
) -> Result<deepagent_app_core::ScheduledRunView, String> {
    let chat = state.chat.clone();
    run_blocking(move || {
        chat.cron_backend()
            .and_then(|c| c.run_now(&id, &request_id))
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn delete_scheduled_task(
    state: State<'_, AppState>,
    id: String,
    revision: Option<u64>,
) -> Result<usize, String> {
    let chat = Arc::clone(&state.chat);
    run_blocking(move || {
        match revision {
            Some(rev) => chat
                .cron_backend()
                .and_then(|c| c.delete_versioned(&id, rev)),
            None => chat.delete_scheduled_task(&id),
        }
        .map_err(|error| error.to_string())
    })
    .await
}

#[tauri::command]
async fn archive_scheduled_task(
    state: State<'_, AppState>,
    id: String,
    revision: u64,
    archived: bool,
) -> Result<deepagent_app_core::ScheduledTaskView, String> {
    let chat = state.chat.clone();
    run_blocking(move || {
        chat.cron_backend()
            .and_then(|c| c.set_archived(&id, revision, archived))
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn pin_scheduled_task(
    state: State<'_, AppState>,
    id: String,
    revision: u64,
    pinned: bool,
) -> Result<deepagent_app_core::ScheduledTaskView, String> {
    let chat = state.chat.clone();
    run_blocking(move || {
        chat.cron_backend()
            .and_then(|c| c.set_pinned(&id, revision, pinned))
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn fork_scheduled_task(
    state: State<'_, AppState>,
    id: String,
    revision: u64,
) -> Result<deepagent_app_core::ScheduledTaskView, String> {
    let chat = state.chat.clone();
    run_blocking(move || {
        chat.cron_backend()
            .and_then(|c| c.fork_task(&id, revision))
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn get_scheduled_run(
    state: State<'_, AppState>,
    id: String,
    run_id: String,
) -> Result<deepagent_app_core::ScheduledRunView, String> {
    let chat = state.chat.clone();
    run_blocking(move || {
        chat.cron_backend()
            .and_then(|c| c.run_view(&id, &run_id))
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn search_sessions(
    state: State<'_, AppState>,
    query: String,
    project: Option<String>,
    limit: Option<usize>,
    validate_all: Option<bool>,
) -> Result<SessionSearchReportDto, String> {
    let service = Arc::clone(&state.service);
    run_blocking(move || {
        let svc = service.lock().map_err(|e| e.to_string())?.clone();
        svc.search_sessions_with_validation(
            &query,
            project.as_deref(),
            limit.unwrap_or(50),
            validate_all.unwrap_or(false),
        )
        .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn session_detail(
    state: State<'_, AppState>,
    session_id: String,
    paged: Option<bool>,
    before: Option<String>,
) -> Result<SessionDetailDto, String> {
    let service = Arc::clone(&state.service);
    run_blocking(move || {
        // The shared facade is cheap to clone. A cold file scan must not hold
        // the desktop service mutex used by admission and unrelated commands.
        let svc = service.lock().map_err(|e| e.to_string())?.clone();
        if paged.unwrap_or(false) {
            svc.session_history_page(&session_id, before.as_deref())
        } else {
            svc.session_detail(&session_id)
        }
        .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn session_conversation(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<Vec<ConversationMessageDto>, String> {
    let service = Arc::clone(&state.service);
    run_blocking(move || {
        let svc = service.lock().map_err(|e| e.to_string())?;
        svc.session_conversation(&session_id)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn record_ui_action(
    state: State<'_, AppState>,
    interaction: deepagent_app_core::feedback::Interaction,
    run_id: Option<String>,
) -> Result<(), String> {
    let service = state.service.clone();
    let logs = state.runtime_logs.clone();
    run_blocking(move || {
        let db = service.lock().map_err(|e| e.to_string())?.shared_database();
        deepagent_app_core::feedback::record_interaction(&logs, interaction, &db, run_id.as_deref())
            .map_err(|e| e.to_string())
    })
    .await
}

fn allowed_feedback_receipt(label: &str, id: &str) -> bool {
    (label == "main" || label.starts_with("session-"))
        && id.strip_prefix("FB-").is_some_and(|digits| {
            digits.len() == 16
                && digits
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'A'..=b'F').contains(&b))
        })
}

#[tauri::command]
fn feedback_copy_receipt(window: tauri::WebviewWindow, id: String) -> Result<bool, String> {
    if !allowed_feedback_receipt(window.label(), &id) {
        return Err("invalid feedback receipt or window".into());
    }
    #[cfg(windows)]
    {
        use windows::core::HSTRING;
        use windows::ApplicationModel::DataTransfer::{Clipboard, DataPackage};

        let content = DataPackage::new().map_err(|e| e.to_string())?;
        content
            .SetText(&HSTRING::from(id))
            .map_err(|e| e.to_string())?;
        Clipboard::SetContent(&content).map_err(|e| e.to_string())?;
        Clipboard::Flush().map_err(|e| e.to_string())?;
        Ok(true)
    }
    #[cfg(not(windows))]
    Ok(false)
}

#[tauri::command]
async fn feedback_turns(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<Vec<deepagent_app_core::feedback::LocalTurn>, String> {
    let service = Arc::clone(&state.service);
    run_blocking(move || {
        let svc = service.lock().map_err(|e| e.to_string())?;
        deepagent_app_core::feedback::turns(&svc, &session_id).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn feedback_preview(
    state: State<'_, AppState>,
    session_id: String,
    run_ids: Vec<String>,
) -> Result<String, String> {
    let service = Arc::clone(&state.service);
    let logs = state.runtime_logs.clone();
    run_blocking(move || {
        let svc = service.lock().map_err(|e| e.to_string())?;
        let conversation = svc
            .session_conversation(&session_id)
            .map_err(|e| e.to_string())?;
        let db = svc.shared_database();
        drop(svc);
        deepagent_app_core::feedback::preview(
            &db,
            &logs,
            &session_id,
            &run_ids,
            env!("CARGO_PKG_VERSION"),
            &conversation,
        )
        .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
fn runtime_logs_recent(
    state: State<'_, AppState>,
    limit: Option<usize>,
) -> Result<Vec<RuntimeLogEntry>, String> {
    state
        .runtime_logs
        .recent(limit.unwrap_or(200))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn runtime_logs_for_session(
    state: State<'_, AppState>,
    session_id: String,
    limit: Option<usize>,
) -> Result<Vec<RuntimeLogEntry>, String> {
    state
        .runtime_logs
        .recent_for_session(&session_id, limit.unwrap_or(200))
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn rename_session(
    state: State<'_, AppState>,
    session_id: String,
    title: String,
) -> Result<SessionSummaryDto, String> {
    let service = Arc::clone(&state.service);
    run_blocking(move || {
        let svc = service.lock().map_err(|e| e.to_string())?;
        svc.rename_session(&session_id, &title)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn set_session_pinned(
    state: State<'_, AppState>,
    session_id: String,
    pinned: bool,
) -> Result<bool, String> {
    let session_state = Arc::clone(&state.session_state);
    run_blocking(move || {
        session_state
            .set_pinned(&session_id, pinned)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
fn get_session_ui_prefs(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<SessionUiPrefsDto, String> {
    let prefs = state
        .session_state
        .ui_prefs(&session_id)
        .map_err(|e| e.to_string())?;
    Ok(SessionUiPrefsDto {
        env_panel_auto_open: prefs.env_panel_auto_open,
    })
}

#[tauri::command]
fn get_sidebar_preferences(
    state: State<'_, AppState>,
) -> Result<deepagent_app_core::session_state_service::SidebarPreferences, String> {
    state
        .session_state
        .sidebar_preferences()
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn update_sidebar_preferences(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    action: deepagent_app_core::session_state_service::SidebarPreferenceAction,
) -> Result<deepagent_app_core::session_state_service::SidebarPreferences, String> {
    let prefs = state
        .session_state
        .update_sidebar_preferences(action)
        .map_err(|e| e.to_string())?;
    if let Err(error) = app.emit("sidebar://preferences", &prefs) {
        eprintln!("sidebar preferences notification failed: {error}");
    }
    Ok(prefs)
}

#[tauri::command]
async fn session_working_directory(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<String, String> {
    let service = Arc::clone(&state.service);
    let fallback = state.workspace.root_display();
    run_blocking(move || {
        let project = service
            .lock()
            .map_err(|e| e.to_string())?
            .session_project_path(&session_id)
            .map_err(|e| e.to_string())?;
        Ok(project.unwrap_or(fallback))
    })
    .await
}

#[tauri::command]
async fn open_session_target(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    session_id: String,
    target: String,
) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    if !deepagent_app_core::session_state_service::OPEN_TARGETS.contains(&target.as_str()) {
        return Err("unsupported open target".into());
    }
    let path = session_working_directory(state, session_id.clone()).await?;
    if !Path::new(&path).is_dir() {
        return Err("会话工作目录不存在或不可访问".into());
    }
    if target == "File Explorer" {
        return open_project_in_file_manager(path);
    }
    // Explicit user UI action. Fixed executable allowlist; no model tool or shell command string.
    eprintln!("opening session directory from user menu: session={session_id}, target={target}");
    if target == "Terminal" || target == "WSL" {
        #[cfg(target_os = "windows")]
        {
            let mut command = std::process::Command::new("wt.exe");
            command.args(["-d", &path]);
            if target == "WSL" {
                command.args(["wsl.exe", "--cd", &path]);
            }
            command
                .spawn()
                .map_err(|e| format!("无法打开 {target}：{e}"))?;
            return Ok(());
        }
        #[cfg(not(target_os = "windows"))]
        return Err("Terminal / WSL 打开方式仅支持 Windows".into());
    }
    let program = match target.as_str() {
        "VS Code" => Some("code"),
        "Visual Studio" => Some("devenv"),
        "Cursor" => Some("cursor"),
        "Zed" => Some("zed"),
        "Antigravity" => Some("antigravity"),
        _ => None,
    };
    app.opener()
        .open_path(path, program)
        .map_err(|e| format!("无法打开 {target}，请确认已安装且可从命令行启动：{e}"))
}

#[tauri::command]
fn set_session_env_panel_auto_open(
    state: State<'_, AppState>,
    session_id: String,
    enabled: bool,
) -> Result<SessionUiPrefsDto, String> {
    let prefs = state
        .session_state
        .set_env_panel_auto_open(&session_id, enabled)
        .map_err(|e| e.to_string())?;
    Ok(SessionUiPrefsDto {
        env_panel_auto_open: prefs.env_panel_auto_open,
    })
}

#[tauri::command]
async fn commands(state: State<'_, AppState>, query: String) -> Result<Vec<CommandDto>, String> {
    let projects = Arc::clone(&state.projects);
    let workspace = Arc::clone(&state.workspace);
    let plugins = Arc::clone(&state.plugins);
    run_blocking(move || {
        let mut roots = Vec::new();
        if let Ok(Some(active)) = projects.active() {
            roots.push(std::path::PathBuf::from(active));
        }
        roots.push(std::path::PathBuf::from(workspace.root_display()));
        let projection = plugins.runtime_projection().map_err(|e| e.to_string())?;
        let mut commands = deepagent_app_core::commands_from_roots_and_plugins(
            &query,
            roots,
            &projection.command_roots,
        );
        if "/pet".contains(&query.trim().to_ascii_lowercase()) {
            commands.retain(|command| command.title != "/pet");
            commands.push(CommandDto {
                id: "slash.pet".into(),
                title: "/pet".into(),
                description: "Create a desktop pet".into(),
                category: "System".into(),
                shortcut: None,
            });
        }
        Ok(commands)
    })
    .await
}

#[tauri::command]
async fn compute_diff(
    state: State<'_, AppState>,
    old: String,
    new: String,
) -> Result<DiffResult, String> {
    let service = Arc::clone(&state.service);
    run_blocking(move || {
        let svc = service.lock().map_err(|e| e.to_string())?;
        Ok(svc.diff(&old, &new))
    })
    .await
}

#[tauri::command]
async fn fork_session(
    state: State<'_, AppState>,
    session_id: String,
    at_seq: u64,
) -> Result<ForkResultDto, String> {
    let service = Arc::clone(&state.service);
    run_blocking(move || {
        let svc = service.lock().map_err(|e| e.to_string())?;
        svc.fork_session(&session_id, at_seq)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn rewind_session(
    state: State<'_, AppState>,
    session_id: String,
    to_seq: u64,
) -> Result<RewindResultDto, String> {
    let service = Arc::clone(&state.service);
    run_blocking(move || {
        let svc = service.lock().map_err(|e| e.to_string())?;
        svc.rewind_session(&session_id, to_seq)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn export_transcript(
    state: State<'_, AppState>,
    session_id: String,
    format: String,
) -> Result<TranscriptDto, String> {
    let service = Arc::clone(&state.service);
    run_blocking(move || {
        let svc = service.lock().map_err(|e| e.to_string())?;
        svc.export_transcript(&session_id, &format)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
fn save_text_file(path: String, content: String) -> Result<(), String> {
    let target = PathBuf::from(&path);
    let _git_context = deepagent_app_core::git_service::GitContextMutation::new(&target);
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(&target, content).map_err(|e| e.to_string())
}

#[tauri::command]
fn save_binary_file(path: String, bytes: Vec<u8>) -> Result<(), String> {
    let target = PathBuf::from(&path);
    let _git_context = deepagent_app_core::git_service::GitContextMutation::new(&target);
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    std::fs::write(&target, bytes).map_err(|e| e.to_string())
}

// ---- settings / initialization commands -----------------------------------

#[tauri::command]
fn set_window_translucent(window: tauri::Window, enable: bool) -> Result<(), String> {
    if enable {
        let effects = EffectsBuilder::new().effect(WindowEffect::Mica).build();
        window.set_effects(effects).map_err(|e| e.to_string())?;
    } else {
        window
            .set_effects(None::<tauri::utils::config::WindowEffectsConfig>)
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[tauri::command]
async fn get_settings(state: State<'_, AppState>) -> Result<Option<SettingsView>, String> {
    let settings = Arc::clone(&state.settings);
    run_blocking(move || settings.view().map_err(|e| e.to_string())).await
}

#[derive(Deserialize)]
struct IpLocaleResponse {
    country_code: Option<String>,
}

/// Best-effort IP country lookup used only before first-run UI rendering.
/// Failures intentionally return `None` so offline installation remains usable.
#[tauri::command]
async fn detect_ip_locale() -> Result<Option<String>, String> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_millis(1200))
        .build()
        .map_err(|error| error.to_string())?;
    let response = match client
        .get("https://ipapi.co/json/")
        .header(reqwest::header::ACCEPT, "application/json")
        .send()
        .await
    {
        Ok(response) if response.status().is_success() => response,
        _ => return Ok(None),
    };
    let payload = match response.json::<IpLocaleResponse>().await {
        Ok(payload) => payload,
        Err(_) => return Ok(None),
    };
    Ok(payload.country_code)
}

#[tauri::command]
async fn remote_assistant_chat(
    state: State<'_, AppState>,
    message: String,
) -> Result<String, String> {
    let system_prompt = "\
You are a remote server assistant. The user is connected to a remote Linux server via SSH.
When the user asks you to do something, respond with the shell commands needed.
Format commands in code blocks using ```bash ... ```.
If no command is needed, just respond with text.
Keep responses concise.";

    let response = state
        .chat
        .run_oneshot_streaming(system_prompt, &message, |_| {})
        .await
        .map_err(|e| e.to_string())?;

    Ok(response)
}

#[tauri::command]
fn get_welcome_name(state: State<'_, AppState>) -> Result<String, String> {
    state.settings.welcome_name().map_err(|e| e.to_string())
}

#[tauri::command]
fn set_welcome_name(state: State<'_, AppState>, name: String) -> Result<String, String> {
    state
        .settings
        .set_welcome_name(&name)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_personalization(
    state: State<'_, AppState>,
) -> Result<deepagent_app_core::settings::PersonalizationSettings, String> {
    state.settings.personalization().map_err(|e| e.to_string())
}

#[tauri::command]
fn update_personalization(
    state: State<'_, AppState>,
    patch: deepagent_app_core::settings::PersonalizationPatch,
) -> Result<deepagent_app_core::settings::PersonalizationSettings, String> {
    state
        .settings
        .update_personalization(patch)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn reset_conversation_memories(state: State<'_, AppState>) -> Result<usize, String> {
    let knowledge = state.knowledge.clone();
    tokio::task::spawn_blocking(move || knowledge.reset_conversation_memories())
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[derive(Debug, Clone, Serialize)]
struct SandboxStatusDto {
    platform: String,
    backend: String,
    supported: bool,
    checking: bool,
    ready: bool,
    message: String,
}

fn current_sandbox_status(registry: &SandboxBackendRegistry) -> SandboxStatusDto {
    let kind = registry.default_kind();
    let capabilities = registry.capabilities(kind);
    SandboxStatusDto {
        platform: std::env::consts::OS.to_string(),
        backend: kind.label().to_string(),
        supported: registry.supported(kind).unwrap_or(false),
        checking: capabilities
            .as_ref()
            .is_some_and(|value| value.probe_pending()),
        ready: capabilities.as_ref().is_some_and(|value| value.available),
        message: capabilities
            .map(|value| value.message)
            .unwrap_or_else(|| "platform sandbox is not registered".to_string()),
    }
}

#[tauri::command]
fn sandbox_status(state: State<'_, AppState>) -> Result<SandboxStatusDto, String> {
    Ok(current_sandbox_status(&state.sandbox_registry))
}

#[derive(Debug, Clone, Serialize)]
struct OnboardingResourceDto {
    id: String,
    kind: String,
    name: String,
    version: String,
    runtime_id: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
struct OnboardingResourcesDto {
    sandbox: SandboxStatusDto,
    /// Only resources that are missing and can be initialized are returned.
    /// Installed or unsupported runtimes stay backend-only.
    resources: Vec<OnboardingResourceDto>,
}

#[tauri::command]
async fn onboarding_resources(
    state: State<'_, AppState>,
) -> Result<OnboardingResourcesDto, String> {
    let mut resources = Vec::new();

    let service = state.runtime.clone();
    let missing = run_blocking(move || Ok(service.missing_sdks())).await?;
    for runtime in missing {
        resources.push(OnboardingResourceDto {
            id: runtime.id.clone(),
            kind: "runtime".to_string(),
            name: runtime.name,
            version: runtime.version,
            runtime_id: Some(runtime.id),
        });
    }

    // Always check dependencies, including when Node was already on PATH.
    // Appending after the runtimes preserves the wizard's execution order.
    let plugins = state.plugins.clone();
    let pending = run_blocking(move || {
        plugins
            .pending_builtin_dependencies()
            .map_err(|e| e.to_string())
    })
    .await?;
    for (id, name) in pending {
        resources.push(OnboardingResourceDto {
            id,
            kind: "plugin".to_string(),
            name,
            version: String::new(),
            runtime_id: None,
        });
    }

    // The bundled backend may finish probing while the SDKs are being checked.
    // It is never an installable resource.
    let sandbox = current_sandbox_status(&state.sandbox_registry);
    let _ = state.runtime_logs.append(
        NewRuntimeLogEntry::info("onboarding", "resource_detection")
            .with_data(serde_json::json!({
                "missing_count": resources.len(),
                "missing_ids": resources.iter().map(|resource| resource.id.as_str()).collect::<Vec<_>>(),
                "sandbox_supported": sandbox.supported,
                "sandbox_checking": sandbox.checking,
                "sandbox_ready": sandbox.ready,
            })),
    );

    Ok(OnboardingResourcesDto { sandbox, resources })
}

#[tauri::command]
async fn initialize_plugin_dependencies(
    state: State<'_, AppState>,
    id: String,
    personal_confirmed: Option<bool>,
) -> Result<(), String> {
    let plugins = state.plugins.clone();
    let runtime = state.runtime.clone();
    let plugin_id = id.clone();
    let result = run_blocking(move || {
        let environment = runtime.plugin_environment().map_err(|e| e.to_string())?;
        plugins
            .initialize_plugin_dependencies(
                &plugin_id,
                &environment,
                personal_confirmed.unwrap_or(false),
            )
            .map_err(|error| error.to_string())
    })
    .await;
    let _ = state.runtime_logs.append(
        NewRuntimeLogEntry::info("plugins", "dependency_initialization").with_data(
            serde_json::json!({
                "plugin_id": id,
                "success": result.is_ok(),
                "installed": matches!(result, Ok(true)),
            }),
        ),
    );
    if result? {
        sync_plugin_runtime_after_change(state.inner()).await?;
    }
    Ok(())
}

/// AnySearch API-key state surfaced to the web-search settings panel.
#[derive(Debug, serde::Serialize)]
struct AnySearchApiKeyInfo {
    has_user_key: bool,
}

#[tauri::command]
fn get_anysearch_api_key(state: State<'_, AppState>) -> Result<AnySearchApiKeyInfo, String> {
    let has_user_key = state
        .settings
        .anysearch_api_key()
        .map_err(|e| e.to_string())?
        .map(|key| !key.trim().is_empty())
        .unwrap_or(false);
    Ok(AnySearchApiKeyInfo { has_user_key })
}

#[tauri::command]
fn set_anysearch_api_key(state: State<'_, AppState>, key: String) -> Result<(), String> {
    state
        .settings
        .set_anysearch_api_key(&key)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn clear_anysearch_api_key(state: State<'_, AppState>) -> Result<(), String> {
    state
        .settings
        .clear_anysearch_api_key()
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn test_web_search_engine(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    engine: deepagent_app_core::WebSearchEngineId,
) -> Result<deepagent_app_core::WebSearchEngineTestResult, String> {
    let run_id = format!("web_search_test_{}", deepagent_core::id::EventId::new());
    let event_run_id = run_id.clone();
    let approval_run_id = run_id.clone();
    let event_app = app.clone();
    let approval_app = app.clone();
    let event_notifier = state.run_events.clone();
    let result = state
        .chat
        .test_web_search_engine(
            engine,
            &run_id,
            move |event| {
                let _ = event_app.emit(
                    "chat://event",
                    RunEventEnvelope {
                        run_id: event_run_id.clone(),
                        payload: event,
                    },
                );
                event_notifier.bump();
            },
            move |approval| {
                let _ = approval_app.emit(
                    "chat://approval",
                    RunEventEnvelope {
                        run_id: approval_run_id.clone(),
                        payload: approval,
                    },
                );
            },
        )
        .await
        .map_err(|error| error.to_string())?;
    state.run_events.bump();
    let _ = app.emit("session://completed", {
        let (cancelled, failure_reason) = run_terminal_outcome(&state.chat, &result.run_id);
        SessionCompletedPayload {
            run_id,
            session_id: Some(result.session_id.clone()),
            status: if cancelled {
                "cancelled".into()
            } else if failure_reason.is_some() {
                "failed".into()
            } else {
                "completed".into()
            },
            error: failure_reason,
        }
    });
    Ok(result)
}

// ---- skill commands -------------------------------------------------------

fn sync_plugin_skill_roots(state: &AppState) -> Result<(), String> {
    sync_plugin_skill_roots_from_services(&state.plugins, &state.skills, &state.chat)
}

fn sync_plugin_skill_roots_from_services(
    plugins: &PluginService,
    skills: &Mutex<SkillsService>,
    chat: &ChatService,
) -> Result<(), String> {
    let projection = plugins.runtime_projection().map_err(|e| e.to_string())?;
    let mut skills = skills.lock().map_err(|e| e.to_string())?;
    if skills.plugin_roots() != projection.skill_roots.as_slice() {
        skills
            .set_plugin_roots(projection.skill_roots)
            .map_err(|e| e.to_string())?;
        drop(skills);
        chat.reset_all_sent_skills();
    }
    Ok(())
}

async fn sync_plugin_runtime_after_change(state: &AppState) -> Result<(), String> {
    subagent_manager::sync_active(state.agent_cli.clone(), state.plugins.clone()).await?;
    state
        .runtime
        .sync_plugin_resources(&state.plugins)
        .map_err(|error| error.to_string())?;
    sync_plugin_skill_roots(state)?;
    state.chat.reset_all_sent_skills();
    state.mcp.start_preparation();
    Ok(())
}

#[tauri::command]
async fn list_skills(state: State<'_, AppState>) -> Result<Vec<SkillDto>, String> {
    let plugins = Arc::clone(&state.plugins);
    let skills = Arc::clone(&state.skills);
    let chat = Arc::clone(&state.chat);
    run_blocking(move || {
        sync_plugin_skill_roots_from_services(&plugins, &skills, &chat)?;
        let svc = skills.lock().map_err(|e| e.to_string())?;
        Ok(svc.list())
    })
    .await
}

#[tauri::command]
fn reload_skills(state: State<'_, AppState>) -> Result<Vec<SkillDto>, String> {
    let mut svc = state.skills.lock().map_err(|e| e.to_string())?;
    svc.reload().map_err(|e| e.to_string())?;
    let dtos = svc.list();
    drop(svc);
    // Skill set may have changed — clear every session's send-once
    // tracker so the next turn re-announces the full visible registry.
    state.chat.reset_all_sent_skills();
    Ok(dtos)
}

#[tauri::command]
fn install_skill(state: State<'_, AppState>, source_dir: String) -> Result<SkillDto, String> {
    let mut svc = state.skills.lock().map_err(|e| e.to_string())?;
    let dto = svc
        .install_from_dir(&source_dir)
        .map_err(|e| e.to_string())?;
    drop(svc);
    state.chat.reset_all_sent_skills();
    Ok(dto)
}

/// Install a skill from a `.zip` archive: extract to a temp dir, then install
/// the unpacked source (the archive's single top-level folder when present).
#[tauri::command]
fn install_skill_from_zip(
    state: State<'_, AppState>,
    zip_path: String,
) -> Result<SkillDto, String> {
    let tmp = tempfile::tempdir().map_err(|e| format!("temp dir failed: {e}"))?;
    let source = extract_zip(&zip_path, tmp.path()).map_err(|e| e.to_string())?;
    let mut svc = state.skills.lock().map_err(|e| e.to_string())?;
    let dto = svc.install_from_dir(&source).map_err(|e| e.to_string())?;
    drop(svc);
    state.chat.reset_all_sent_skills();
    Ok(dto)
}

#[tauri::command]
fn uninstall_skill(state: State<'_, AppState>, id: String) -> Result<bool, String> {
    let mut svc = state.skills.lock().map_err(|e| e.to_string())?;
    let removed = svc.uninstall(&id).map_err(|e| e.to_string())?;
    drop(svc);
    if removed {
        state.chat.reset_all_sent_skills();
    }
    Ok(removed)
}

#[tauri::command]
fn preview_skill_activation(
    state: State<'_, AppState>,
    query: String,
) -> Result<Option<SkillActivationDto>, String> {
    let svc = state.skills.lock().map_err(|e| e.to_string())?;
    Ok(svc.preview_activation(&query))
}

#[tauri::command]
fn activate_skill(
    state: State<'_, AppState>,
    id: String,
) -> Result<Option<SkillActivationDto>, String> {
    let svc = state.skills.lock().map_err(|e| e.to_string())?;
    Ok(svc.activate(&id))
}

// ---- plugin commands ------------------------------------------------------

fn list_plugins_for_display(plugins: &PluginService) -> Result<Vec<PluginSummaryDto>, String> {
    plugins.list_summaries().map_err(|e| e.to_string())
}

#[tauri::command]
fn list_plugins(state: State<'_, AppState>) -> Result<Vec<PluginSummaryDto>, String> {
    list_plugins_for_display(&state.plugins)
}

#[tauri::command]
async fn reload_plugins(state: State<'_, AppState>) -> Result<Vec<PluginDto>, String> {
    let plugins = state.plugins.reload().map_err(|e| e.to_string())?;
    sync_plugin_runtime_after_change(state.inner()).await?;
    Ok(plugins)
}

#[tauri::command]
fn read_plugin(state: State<'_, AppState>, id: String) -> Result<Option<PluginDto>, String> {
    state.plugins.read(&id).map_err(|e| e.to_string())
}

#[tauri::command]
fn read_plugin_settings_page(
    state: State<'_, AppState>,
    plugin_id: String,
    contribution_id: String,
) -> Result<deepagent_app_core::PluginSettingsDto, String> {
    state
        .plugins
        .read_settings_page(&plugin_id, &contribution_id)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn save_plugin_settings_page(
    state: State<'_, AppState>,
    plugin_id: String,
    contribution_id: String,
    values: serde_json::Value,
) -> Result<deepagent_app_core::PluginSettingsDto, String> {
    state
        .plugins
        .save_settings_page(&plugin_id, &contribution_id, values)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn inspect_plugin_runtime(
    state: State<'_, AppState>,
    id: String,
) -> Result<Option<PluginRuntimeInspectionDto>, String> {
    state
        .plugins
        .inspect_plugin_runtime(&id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn check_plugin_health(
    state: State<'_, AppState>,
    id: String,
) -> Result<Option<PluginRuntimeInspectionDto>, String> {
    state
        .plugins
        .check_plugin_health(&id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn list_plugin_apps(state: State<'_, AppState>) -> Result<Vec<PluginAppEntry>, String> {
    state.plugins.list_apps().map_err(|e| e.to_string())
}

#[tauri::command]
fn list_plugin_output_styles(
    state: State<'_, AppState>,
) -> Result<Vec<PluginOutputStyleEntry>, String> {
    state
        .plugins
        .list_output_styles()
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn set_plugin_enabled(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
    id: String,
    enabled: bool,
) -> Result<PluginDto, String> {
    let plugin = state
        .plugins
        .set_enabled(&id, enabled)
        .map_err(|e| e.to_string())?;
    if id == "browser@builtin" {
        app.state::<workspace_browser::WorkspaceBrowser>()
            .refresh_access(state.plugins.clone(), &app)
            .await?;
    }
    if id == deepagent_app_core::computer_control::PLUGIN_ID {
        if !enabled {
            state
                .computer_control
                .revoke()
                .await
                .map_err(|e| e.to_string())?;
        }
        let _ = state.computer_control.refresh().await;
    }
    if id == deepagent_app_core::agent_cli::PLUGIN_ID {
        state.agent_cli.set_active(plugin.enabled);
        let _ = app.emit(deepagent_app_core::agent_cli::CHANGED_EVENT, ());
        if plugin.enabled {
            subagent_manager::start_refresh(state.agent_cli.clone(), app);
        }
    }
    sync_plugin_runtime_after_change(state.inner()).await?;
    Ok(plugin)
}

#[tauri::command]
async fn create_plugin(
    state: State<'_, AppState>,
    draft: CreatePluginDraftDto,
) -> Result<PluginDto, String> {
    let plugin = state
        .plugins
        .create_plugin(draft)
        .map_err(|e| e.to_string())?;
    sync_plugin_runtime_after_change(state.inner()).await?;
    Ok(plugin)
}

#[tauri::command]
async fn install_plugin_from_dir(
    state: State<'_, AppState>,
    source_dir: String,
    scan_confirmed: Option<bool>,
) -> Result<PluginDto, String> {
    let report = state
        .plugins
        .scan_plugin(PathBuf::from(&source_dir))
        .map_err(|e| e.to_string())?;
    ensure_plugin_scan_allowed(&report, scan_confirmed.unwrap_or(false))?;
    let plugin = state
        .plugins
        .install_from_dir(PathBuf::from(source_dir))
        .map_err(|e| e.to_string())?;
    sync_plugin_runtime_after_change(state.inner()).await?;
    Ok(plugin)
}

#[tauri::command]
async fn install_plugin_from_zip(
    state: State<'_, AppState>,
    zip_path: String,
    scan_confirmed: Option<bool>,
) -> Result<PluginDto, String> {
    let tmp = tempfile::tempdir().map_err(|e| format!("temp dir failed: {e}"))?;
    let source = extract_zip(&zip_path, tmp.path()).map_err(|e| e.to_string())?;
    let report = state
        .plugins
        .scan_plugin(&source)
        .map_err(|e| e.to_string())?;
    ensure_plugin_scan_allowed(&report, scan_confirmed.unwrap_or(false))?;
    let plugin = state
        .plugins
        .install_from_dir(source)
        .map_err(|e| e.to_string())?;
    sync_plugin_runtime_after_change(state.inner()).await?;
    Ok(plugin)
}

#[tauri::command]
fn scan_plugin_zip(
    state: State<'_, AppState>,
    zip_path: String,
) -> Result<PluginScanReportDto, String> {
    let tmp = tempfile::tempdir().map_err(|e| format!("temp dir failed: {e}"))?;
    let source = extract_zip(&zip_path, tmp.path()).map_err(|e| e.to_string())?;
    state.plugins.scan_plugin(source).map_err(|e| e.to_string())
}

#[tauri::command]
async fn uninstall_plugin(
    state: State<'_, AppState>,
    id: String,
    remove_data: bool,
) -> Result<bool, String> {
    let removed = state
        .plugins
        .uninstall(&id, remove_data)
        .map_err(|e| e.to_string())?;
    sync_plugin_runtime_after_change(state.inner()).await?;
    Ok(removed)
}

#[tauri::command]
fn scan_plugin(
    state: State<'_, AppState>,
    source_dir: String,
) -> Result<PluginScanReportDto, String> {
    state
        .plugins
        .scan_plugin(PathBuf::from(source_dir))
        .map_err(|e| e.to_string())
}

fn ensure_plugin_scan_allowed(
    report: &PluginScanReportDto,
    scan_confirmed: bool,
) -> Result<(), String> {
    if !report.errors.is_empty() {
        return Err(format!("plugin scan failed: {}", report.errors.join("; ")));
    }
    let high_risks = report
        .risks
        .iter()
        .filter(|risk| matches!(risk.severity.as_str(), "high" | "critical"))
        .collect::<Vec<_>>();
    if !high_risks.is_empty() && !scan_confirmed {
        let summary = high_risks
            .iter()
            .take(5)
            .map(|risk| format!("{}: {}", risk.severity, risk.title))
            .collect::<Vec<_>>()
            .join("; ");
        return Err(format!(
            "plugin scan requires confirmation before install ({summary})"
        ));
    }
    Ok(())
}

// ---- skill marketplace (skillsmp.com + GitHub) ----------------------------
//
// The 9 `skill_market_*` commands implement the marketplace install flow
// described in design.md §Tauri 命令清单 (R3.1, R4.1, R4.9-R4.12, R9.1, R9.2,
// R9.4-R9.6).
//
// Async-safe lock discipline: `SkillsMpClientHandle::with_client` holds a
// `std::sync::Mutex` for the duration of its closure. Every async command
// here clones the inner `SkillsMpClient` *out* of the closure (cheap — the
// reqwest client is `Arc`-backed and the rate-limit cache is shared via
// `Arc<Mutex<…>>`) so the handle's mutex is always released before any
// `.await`. Holding a sync mutex across an await would stall the executor.

/// Search-side input passed by the frontend `skillMarketSearch` wrapper.
/// Empty / `None` fields are dropped on the wire by [`SkillsMpClient::search`]
/// so the SkillsMP defaults apply.
#[derive(Debug, Default, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct MarketSearchInput {
    q: Option<String>,
    page: Option<u32>,
    limit: Option<u32>,
    sort_by: Option<deepagent_app_core::SortBy>,
    category: Option<String>,
    occupation: Option<String>,
}

impl From<MarketSearchInput> for deepagent_app_core::SearchQuery {
    fn from(input: MarketSearchInput) -> Self {
        deepagent_app_core::SearchQuery {
            q: input.q.unwrap_or_default(),
            page: input.page,
            limit: input.limit,
            sort_by: input.sort_by,
            category: input.category,
            occupation: input.occupation,
        }
    }
}

/// `GET https://skillsmp.com/api/v1/skills/search` — used by both the Market
/// tab's first paint (empty `q`, `sortBy=stars`) and live search-as-you-type.
///
/// _Validates: Requirements R3.1._
#[tauri::command]
async fn skill_market_search(
    state: State<'_, AppState>,
    input: MarketSearchInput,
) -> Result<deepagent_app_core::MarketSearchData, String> {
    // Clone the inner client so we drop the handle's std::sync::Mutex BEFORE
    // awaiting the HTTP call.
    let client = state.skillsmp.with_client(|c| c.clone());
    let query: deepagent_app_core::SearchQuery = input.into();
    client.search(&query).await.map_err(|e| e.to_string())
}

/// Result of [`skill_market_test_key`].
///
/// Renders the "Test connection" outcome in the Provider Config popover.
/// `daily_remaining` is the value of the most recent
/// `X-RateLimit-Daily-Remaining` header observed by the client (returned for
/// both success and failure responses, when present).
#[derive(Debug, serde::Serialize)]
struct TestKeyResult {
    ok: bool,
    daily_remaining: Option<u32>,
    error: Option<String>,
}

/// Run a tiny `search` to exercise the configured SkillsMP API key.
///
/// _Validates: Requirements R9.5._
#[tauri::command]
async fn skill_market_test_key(state: State<'_, AppState>) -> Result<TestKeyResult, String> {
    let client = state.skillsmp.with_client(|c| c.clone());
    let query = deepagent_app_core::SearchQuery {
        q: "test".to_string(),
        limit: Some(1),
        ..Default::default()
    };
    match client.search(&query).await {
        Ok(_) => Ok(TestKeyResult {
            ok: true,
            daily_remaining: client.last_daily_remaining(),
            error: None,
        }),
        Err(e) => Ok(TestKeyResult {
            ok: false,
            daily_remaining: client.last_daily_remaining(),
            error: Some(e.to_string()),
        }),
    }
}

/// API-key state surfaced to the Provider Config popover.
///
/// **Never** carries the key value itself — only the boolean / source label
/// the UI needs to render the "using built-in / using custom" badge. The key
/// stays in the OS keychain + the backend `SkillsMpClient::api_key` field.
#[derive(Debug, serde::Serialize)]
struct ApiKeyInfo {
    has_user_key: bool,
    source: deepagent_app_core::ApiKeySource,
}

/// Inspect the current SkillsMP API-key configuration.
///
/// _Validates: Requirements R9.4._
#[tauri::command]
fn skill_market_get_api_key(state: State<'_, AppState>) -> Result<ApiKeyInfo, String> {
    let source = state.skillsmp.source();
    Ok(ApiKeyInfo {
        has_user_key: source == deepagent_app_core::ApiKeySource::User,
        source,
    })
}

/// Save a user-supplied SkillsMP API key to encrypted SQLite and rebuild the
/// in-memory client so subsequent calls use it.
///
/// _Validates: Requirements R9.2._
#[tauri::command]
fn skill_market_set_api_key(state: State<'_, AppState>, key: String) -> Result<(), String> {
    let trimmed = key.trim();
    if trimmed.is_empty() {
        return Err("API key cannot be empty".into());
    }
    state
        .secrets
        .set(KEYCHAIN_SKILLSMP_KEY_NAME, trimmed)
        .map_err(|e| e.to_string())?;
    state.skillsmp.set_user_key(Some(trimmed.to_string()));
    Ok(())
}

/// Delete the user-supplied SkillsMP API key from encrypted SQLite and fall the
/// in-memory client back to the built-in / anonymous tier.
///
/// _Validates: Requirements R9.6._
#[tauri::command]
fn skill_market_clear_api_key(state: State<'_, AppState>) -> Result<(), String> {
    // Best-effort delete: ignore "no entry" errors. If the user never set a
    // custom key, the encrypted SQLite table has no entry to remove.
    let _ = state.secrets.delete(KEYCHAIN_SKILLSMP_KEY_NAME);
    state.skillsmp.set_user_key(None);
    Ok(())
}

/// Result of [`skill_market_scan`]: an opaque temp-id (used as the install
/// confirmation handle) plus the static-scan report rendered by the install
/// dialog.
#[derive(Debug, serde::Serialize)]
struct ScanResult {
    temp_id: String,
    report: deepagent_app_core::ScanReport,
}

/// Download a skill from GitHub via codeload, run the static safety scan,
/// and stash the unpacked tempdir keyed by an opaque temp-id. The frontend
/// renders `ScanResult.report` in the install dialog and passes `temp_id`
/// back to [`skill_market_install`] / [`skill_market_cancel`] /
/// [`skill_market_ai_review`].
///
/// _Validates: Requirements R3.1, R4.1, R4.2._
#[tauri::command]
async fn skill_market_scan(
    state: State<'_, AppState>,
    github_url: String,
) -> Result<ScanResult, String> {
    reap_pending_scans(&state.pending_scans);
    let client = state.skillsmp.with_client(|c| c.clone());
    let locator = deepagent_app_core::SkillsMpClient::parse_github_url(&github_url)
        .map_err(|e| e.to_string())?;
    let temp = client
        .download_skill_to_temp(&locator)
        .await
        .map_err(|e| e.to_string())?;
    let report = deepagent_app_core::scan_dir(&temp.root).map_err(|e| e.to_string())?;
    let temp_id = new_temp_id();
    {
        let mut map = state.pending_scans.lock().map_err(|e| e.to_string())?;
        map.insert(
            temp_id.clone(),
            PendingScan {
                temp,
                report: report.clone(),
                created_at: std::time::Instant::now(),
            },
        );
    }
    Ok(ScanResult { temp_id, report })
}

/// Kick off the streaming AI security review for a pending scan. The review
/// runs on a background task that emits two Tauri events with the
/// `temp_id` carried in the payload:
///   - `skill-ai-review`       — one event per token, payload `{ temp_id, token }`
///   - `skill-ai-review-done`  — one event when the review settles, payload
///     `{ temp_id, result, error }` (`result` is the parsed [`AiReviewResult`]
///     or `null`; `error` carries a string when the review failed).
///
/// `re_review = Some(true)` switches the call from the default
/// [`ReviewDepth::Initial`] (Simple thinking, 2K reply cap) to
/// [`ReviewDepth::ReReview`] (Medium thinking, 3K reply cap), so the
/// frontend can offer a "更深入复审" button without a separate command.
///
/// Returns immediately so the install dialog can stay responsive.
///
/// _Validates: Requirements R4.6, R4.7, R4.8._
#[tauri::command]
async fn skill_market_ai_review(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
    temp_id: String,
    re_review: Option<bool>,
) -> Result<(), String> {
    // Snapshot the report so the background task does not need to take the
    // pending_scans mutex during the (potentially long) AI call.
    let report = {
        reap_pending_scans(&state.pending_scans);
        let map = state.pending_scans.lock().map_err(|e| e.to_string())?;
        let entry = map.get(&temp_id).ok_or("temp_id not found or expired")?;
        entry.report.clone()
    };
    let chat = state.chat.clone();
    let id = temp_id.clone();
    let app_handle = app.clone();
    let depth = if re_review.unwrap_or(false) {
        deepagent_app_core::ReviewDepth::ReReview
    } else {
        deepagent_app_core::ReviewDepth::Initial
    };
    tokio::spawn(async move {
        let id_for_token = id.clone();
        let app_for_token = app_handle.clone();
        let result = deepagent_app_core::ai_security_review(&chat, &report, depth, move |tok| {
            let _ = app_for_token.emit(
                "skill-ai-review",
                serde_json::json!({ "temp_id": id_for_token.clone(), "token": tok }),
            );
        })
        .await;
        let payload = match &result {
            Ok(r) => serde_json::json!({
                "temp_id": id,
                "result": r,
                "error": serde_json::Value::Null,
            }),
            Err(e) => serde_json::json!({
                "temp_id": id,
                "result": serde_json::Value::Null,
                "error": e.to_string(),
            }),
        };
        let _ = app_handle.emit("skill-ai-review-done", payload);
    });
    Ok(())
}

/// Confirm-and-install: take the pending scan keyed by `temp_id` out of the
/// map, copy its tempdir into the marketplace install root, and return the
/// freshly registered [`SkillDto`]. Dropping the entry's `TempSkillDir`
/// after install removes the tempdir on disk.
///
/// _Validates: Requirements R4.10, R4.11._
#[tauri::command]
fn skill_market_install(state: State<'_, AppState>, temp_id: String) -> Result<SkillDto, String> {
    reap_pending_scans(&state.pending_scans);
    // Remove the entry BEFORE installing so we own the `TempSkillDir`. The
    // tempdir on disk lives until `pending` is dropped at the end of this
    // function; `install_from_temp` copies the contents into marketplace,
    // so dropping the temp afterwards is safe.
    let pending = {
        let mut map = state.pending_scans.lock().map_err(|e| e.to_string())?;
        map.remove(&temp_id).ok_or(
            "temp_id not found or expired (the install dialog has timed out — please re-download)",
        )?
    };
    let mut svc = state.skills.lock().map_err(|e| e.to_string())?;
    let dto = svc
        .install_from_temp(&pending.temp.root)
        .map_err(|e| e.to_string())?;
    drop(svc);
    // Skill set has materially changed — clear every session's send-once
    // tracker so the next turn re-announces the new skill via channel A
    // (skill-marketplace task 14).
    state.chat.reset_all_sent_skills();
    // `pending` is dropped here → temp dir removed from disk.
    Ok(dto)
}

/// User cancelled the install dialog: drop the pending scan (and its
/// tempdir). Idempotent: a missing `temp_id` is treated as already-cleared
/// (e.g. the entry was reaped or already installed).
///
/// _Validates: Requirements R4.9._
#[tauri::command]
fn skill_market_cancel(state: State<'_, AppState>, temp_id: String) -> Result<(), String> {
    reap_pending_scans(&state.pending_scans);
    let mut map = state.pending_scans.lock().map_err(|e| e.to_string())?;
    map.remove(&temp_id);
    Ok(())
}

// ---- knowledge base -------------------------------------------------------

async fn read_knowledge<T: Send + 'static>(
    state: State<'_, AppState>,
    read: impl FnOnce(&KnowledgeService) -> T + Send + 'static,
) -> Result<T, String> {
    let knowledge = state.knowledge.clone();
    run_blocking(move || {
        knowledge
            .ensure_loaded()
            .map_err(|error| error.to_string())?;
        Ok(read(&knowledge))
    })
    .await
}

#[tauri::command]
async fn kb_list(state: State<'_, AppState>) -> Result<Vec<KnowledgeDto>, String> {
    read_knowledge(state, KnowledgeService::list).await
}

#[tauri::command]
async fn kb_summaries(
    state: State<'_, AppState>,
    query: String,
    offset: usize,
    graph: bool,
    rescan: bool,
) -> Result<deepagent_app_core::knowledge_service::KnowledgePage, String> {
    let knowledge = state.knowledge.clone();
    run_blocking(move || {
        if rescan {
            knowledge.reload().map_err(|error| error.to_string())?;
        } else {
            knowledge
                .ensure_loaded()
                .map_err(|error| error.to_string())?;
        }
        Ok(knowledge.summaries(&query, offset, graph))
    })
    .await
}

#[tauri::command]
async fn kb_graph_page(
    state: State<'_, AppState>,
    query: String,
    scope: deepagent_app_core::knowledge_service::GraphScope,
    page: usize,
) -> Result<deepagent_app_core::knowledge_service::KnowledgeGraphPage, String> {
    read_knowledge(state, move |knowledge| {
        knowledge.graph_page(&query, scope, page)
    })
    .await
}

#[tauri::command]
async fn kb_search(
    state: State<'_, AppState>,
    query: String,
    kind: Option<String>,
    limit: Option<usize>,
) -> Result<Vec<KnowledgeHitDto>, String> {
    let limit = limit.unwrap_or(10).clamp(1, 50);
    read_knowledge(state, move |knowledge| {
        knowledge.search(&query, kind.as_deref(), limit)
    })
    .await
}

#[tauri::command]
async fn kb_get(state: State<'_, AppState>, id: String) -> Result<Option<KnowledgeDto>, String> {
    read_knowledge(state, move |knowledge| knowledge.get(&id)).await
}

#[tauri::command]
fn kb_save(state: State<'_, AppState>, draft: KnowledgeDraftDto) -> Result<KnowledgeDto, String> {
    state.knowledge.save(draft).map_err(|e| e.to_string())
}

#[tauri::command]
fn kb_delete(state: State<'_, AppState>, id: String) -> Result<bool, String> {
    state.knowledge.delete(&id).map_err(|e| e.to_string())
}

#[tauri::command]
async fn kb_reload(state: State<'_, AppState>) -> Result<Vec<KnowledgeDto>, String> {
    let knowledge = state.knowledge.clone();
    run_blocking(move || {
        knowledge.reload().map_err(|error| error.to_string())?;
        Ok(knowledge.list())
    })
    .await
}

#[tauri::command]
fn kb_set_passive(state: State<'_, AppState>, enabled: bool) -> Result<bool, String> {
    state.knowledge.set_passive_enabled(enabled);
    Ok(state.knowledge.passive_enabled())
}

#[tauri::command]
fn kb_passive_enabled(state: State<'_, AppState>) -> Result<bool, String> {
    Ok(state.knowledge.passive_enabled())
}

#[tauri::command]
async fn kb_list_drafts(state: State<'_, AppState>) -> Result<Vec<KnowledgeDto>, String> {
    read_knowledge(state, KnowledgeService::list_drafts).await
}

#[tauri::command]
fn kb_accept_draft(state: State<'_, AppState>, id: String) -> Result<KnowledgeDto, String> {
    state.knowledge.accept_draft(&id).map_err(|e| e.to_string())
}

#[tauri::command]
fn kb_discard_draft(state: State<'_, AppState>, id: String) -> Result<bool, String> {
    state
        .knowledge
        .discard_draft(&id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn kb_set_auto_capture(state: State<'_, AppState>, enabled: bool) -> Result<bool, String> {
    state.knowledge.set_auto_capture(enabled);
    Ok(state.knowledge.auto_capture_enabled())
}

#[tauri::command]
fn kb_auto_capture_enabled(state: State<'_, AppState>) -> Result<bool, String> {
    Ok(state.knowledge.auto_capture_enabled())
}

// ---- cost tracking + budget -----------------------------------------------

#[tauri::command]
fn get_cost_summary(
    state: State<'_, AppState>,
    session_id: Option<String>,
) -> Result<CostSummary, String> {
    state
        .cost
        .summary(session_id.as_deref().unwrap_or(""))
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_usage_statistics(
    state: State<'_, AppState>,
    start: i64,
    end: i64,
    timezone: String,
) -> Result<Vec<deepagent_app_core::cost_service::DailyUsage>, String> {
    let cost = state.cost.clone();
    tokio::task::spawn_blocking(move || cost.daily_usage(start, end, &timezone))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_session_usage_totals(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<deepagent_app_core::cost_service::UsageTotals, String> {
    let cost = state.cost.clone();
    tokio::task::spawn_blocking(move || cost.session_usage_totals(&session_id))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn set_budget(
    state: State<'_, AppState>,
    daily_limit: Option<f64>,
    monthly_limit: Option<f64>,
) -> Result<CostSummary, String> {
    state
        .cost
        .set_budget(BudgetConfig {
            daily_limit,
            monthly_limit,
        })
        .map_err(|e| e.to_string())?;
    state.cost.summary("").map_err(|e| e.to_string())
}

#[tauri::command]
async fn run_doctor(state: State<'_, AppState>) -> Result<Vec<DiagnosticResult>, String> {
    let settings = state.settings.clone();
    let db = {
        let svc = state.service.lock().map_err(|e| e.to_string())?;
        svc.shared_database()
    };
    let root = state
        .projects
        .active()
        .map_err(|e| e.to_string())?
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(state.workspace.info().path));
    let data_dir = data_root::resolve_data_root().map_err(|e| e.to_string())?;
    Ok(deepagent_app_core::run_diagnostics(&settings, &db, &root, &data_dir).await)
}

// ---- chat (streamed) ------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
struct StartChatV2Ack {
    run_id: String,
    session_id: Option<String>,
}

/// Start a v2 run without holding the IPC request open for the entire model
/// loop. Consumers follow `chat://event`, `session://completed`, or `run_events`.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
async fn start_chat_v2(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    prompt: String,
    session_id: Option<String>,
    env_mode: Option<String>,
    connection_id: Option<String>,
    run_id: Option<String>,
    remote_terminal: Option<remote_terminal::RemoteTerminalBinding>,
    preflight_tools: Option<Vec<PreflightToolCallDto>>,
    preflight_abort_message: Option<String>,
    initial_plan_mode: Option<bool>,
    confirmed_plan_id: Option<String>,
    goal_input: Option<deepagent_app_core::goal_mode::GoalRunInput>,
    attachments: Option<Vec<deepagent_app_core::InputAttachment>>,
) -> Result<StartChatV2Ack, String> {
    ChatService::validate_environment(env_mode.as_deref(), connection_id.as_deref())
        .map_err(|error| error.to_string())?;
    if confirmed_plan_id.is_some() && (session_id.is_none() || initial_plan_mode == Some(true)) {
        return Err("Plan confirmation requires an existing session in review".into());
    }
    if goal_input.is_some() && (confirmed_plan_id.is_some() || initial_plan_mode == Some(true)) {
        return Err("Goal mode and Plan mode cannot be used together".into());
    }
    if matches!(
        &goal_input,
        Some(deepagent_app_core::goal_mode::GoalRunInput::Resume { .. })
    ) && session_id.is_none()
    {
        return Err("Resuming a goal requires an existing session".into());
    }
    let run_id = run_id.unwrap_or_else(|| format!("run_{}", deepagent_core::id::EventId::new()));
    let terminal_audit = remote_terminal.as_ref().map(|binding| {
        serde_json::json!({
            "version": binding.version, "terminalSessionId": binding.session.session_id,
            "connectionGeneration": binding.session.connection_generation,
        })
    });
    let (borrowed_terminal, terminal_context) = if let Some(binding) = remote_terminal {
        binding
            .validate(env_mode.as_deref(), connection_id.as_deref())
            .map_err(|error| error.to_string())?;
        let emitter = app.clone();
        let terminal = deepagent_terminal::BorrowedTerminal::claim(
            state.ssh_terminal_sessions.clone(),
            binding.session,
            binding.lease,
            binding.bracketed_paste,
            move |lease| {
                let _ = emitter.emit("terminal://lease", lease);
            },
        )
        .await
        .map_err(|error| error.to_string())?;
        (Some(Arc::new(terminal)), Some(binding.context))
    } else {
        (None, None)
    };
    // Decide the session identity BEFORE the run is spawned. Minting it inside
    // the task and announcing it later through `session_registered` left the UI
    // holding the previously selected session as this run's identity for that
    // window, so a brand-new chat displayed the old session's data and a
    // navigation in between got yanked to the new session when the event landed.
    let admission_chat = state.chat.clone();
    let admission_run_id = run_id.clone();
    let admission_mode = env_mode.clone();
    let admission_input = prompt.clone();
    let confirming = confirmed_plan_id.is_some();
    let admission_logs = state.runtime_logs.clone();
    let (session_id, prepared) = run_blocking(move || {
        let id = match session_id {
            Some(id) => id,
            None => admission_chat
                .create_session(admission_mode.as_deref())
                .map_err(|error| error.to_string())?,
        };
        let prepared = if confirming {
            admission_chat
                .admit_run(&admission_run_id, &id)
                .map_err(|error| error.to_string())?;
            None
        } else {
            admission_chat
                .admit_run_input(&admission_run_id, &id, &admission_input)
                .map_err(|error| error.to_string())?
        };
        if let Err(error) = admission_logs.append(
            NewRuntimeLogEntry::info("ui", "ui_action")
                .with_source("deepagent-desktop")
                .with_run_id(&admission_run_id)
                .with_session_id(&id)
                .with_data(serde_json::json!({"action":"send","view":"chat"})),
        ) {
            eprintln!("failed to record chat admission: {error}");
        }
        if let Some(data) = terminal_audit {
            if let Err(error) = admission_logs.append(
                NewRuntimeLogEntry::info("terminal", "visible_terminal_bound")
                    .with_run_id(&admission_run_id)
                    .with_session_id(&id)
                    .with_data(data),
            ) {
                eprintln!("remote terminal binding audit failed: {error}");
            }
        }
        Ok((Some(id), prepared))
    })
    .await?;
    let acknowledgement = StartChatV2Ack {
        run_id: run_id.clone(),
        session_id: session_id.clone(),
    };
    let chat = match (&borrowed_terminal, terminal_context) {
        (Some(terminal), Some(context)) => remote_terminal::for_run(
            &state.chat,
            terminal.clone(),
            connection_id.clone().unwrap_or_default(),
            context,
        ),
        _ => (*state.chat).clone(),
    };
    let requested_session_id = session_id.clone();
    let event_emitter = app.clone();
    let approval_emitter = app.clone();
    let completion_emitter = app.clone();
    let title_emitter = app;
    let run_events_notifier = state.run_events.clone();
    let preflight_tools = preflight_tools.unwrap_or_default();
    let attachments = attachments.unwrap_or_default();
    state.rt.spawn(async move {
        let event_run_id = run_id.clone();
        let approval_run_id = run_id.clone();
        let event_notifier = run_events_notifier.clone();
        let on_event = move |event| {
            let _ = event_emitter.emit(
                "chat://event",
                RunEventEnvelope {
                    run_id: event_run_id.clone(),
                    payload: event,
                },
            );
            event_notifier.bump();
        };
        let on_approval = move |approval| {
            desktop_notifications::notify(
                &approval_emitter,
                desktop_notifications::Notice::Permission,
            );
            let _ = approval_emitter.emit(
                "chat://approval",
                RunEventEnvelope {
                    run_id: approval_run_id.clone(),
                    payload: approval,
                },
            );
        };
        let result = if let (Some(id), Some(proposal)) = (session_id.as_deref(), confirmed_plan_id)
        {
            chat.run_confirmed_plan_in_environment(
                id,
                proposal,
                &run_id,
                env_mode.as_deref(),
                connection_id.as_deref(),
                Some(&prompt),
                on_event,
                on_approval,
            )
            .await
        } else if let Some(prepared) = prepared {
            chat.run_prepared(prepared, &prompt, on_event, on_approval)
                .await
        } else {
            chat.run_desktop_turn(
                &prompt,
                session_id.as_deref(),
                env_mode.as_deref(),
                connection_id.as_deref(),
                preflight_tools,
                preflight_abort_message,
                initial_plan_mode.unwrap_or(false),
                Some(&run_id),
                attachments,
                goal_input,
                on_event,
                on_approval,
            )
            .await
        };
        if let Some(terminal) = &borrowed_terminal {
            if let Err(error) = terminal.restore().await {
                eprintln!("failed to return visible terminal control: {error}");
            }
        }
        let completed = match &result {
            Ok(session_id) if run_was_cancelled(&chat, &run_id) => {
                let (cancelled, failure_reason) = run_terminal_outcome(&chat, &run_id);
                SessionCompletedPayload {
                    run_id: run_id.clone(),
                    session_id: Some(session_id.clone()),
                    status: if cancelled {
                        "cancelled".to_string()
                    } else {
                        "failed".to_string()
                    },
                    error: Some(failure_reason.unwrap_or_else(|| "cancelled by user".to_string())),
                }
            }
            Ok(session_id) => SessionCompletedPayload {
                run_id: run_id.clone(),
                session_id: Some(session_id.clone()),
                status: "completed".to_string(),
                error: None,
            },
            Err(error) => SessionCompletedPayload {
                run_id: run_id.clone(),
                session_id: requested_session_id,
                status: "failed".to_string(),
                error: Some(error.to_string()),
            },
        };
        // The terminal event is persisted by the core before this completion
        // projection. Wake followers even when the last live UI event was
        // missed during a WebView refresh.
        run_events_notifier.bump();
        pet::notify_completion(&completion_emitter, &completed.status);
        desktop_notifications::completion(&completion_emitter, &completed.status);
        if let Some(session) = completed.session_id.as_deref() {
            follow_ups::boundary(
                &completion_emitter,
                session,
                &completed.run_id,
                completed.status == "completed",
            )
            .await;
            follow_ups::wake(&completion_emitter, session);
        }
        let _ = completion_emitter.emit("session://completed", completed);
        if let Ok(session_id) = result {
            match chat
                .maybe_generate_session_title_for_run(&session_id, &run_id)
                .await
            {
                Ok(Some(title)) => {
                    let _ = title_emitter.emit(
                        "session://title-updated",
                        SessionTitleUpdatedPayload { session_id, title },
                    );
                }
                Ok(None) => {}
                Err(error) => eprintln!(
                    "session title generation failed: run={run_id}, session={session_id}: {error}"
                ),
            }
        }
    });
    Ok(acknowledgement)
}

/// Canvas settings payload handed to the canvas window. Contains no secret
/// material: provider entries carry only masked key presence.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CanvasSettingsDto {
    providers: Vec<deepagent_app_core::canvas_provider_service::CanvasProviderDto>,
    bindings: Vec<deepagent_app_core::canvas_provider_service::CanvasScenarioBinding>,
}

/// Masked api-key presence for one canvas provider.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CanvasSecretStatusDto {
    set: bool,
    masked: Option<String>,
}

/// One selectable candidate model for a scenario.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CanvasCandidateDto {
    provider_id: String,
    provider_name: String,
    protocol: String,
    model_id: String,
    model_name: String,
    has_api_key: bool,
}

/// Harness "模型" page: every provider, with key presence only.
#[tauri::command]
fn harness_credentials_clear(state: State<'_, AppState>) -> Result<(), String> {
    state
        .harness_models
        .clear_credentials()
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn harness_providers_list(
    state: State<'_, AppState>,
) -> Result<Vec<deepagent_app_core::harness_model_service::HarnessProviderView>, String> {
    let models = Arc::clone(&state.harness_models);
    run_blocking(move || models.list_providers().map_err(|e| e.to_string())).await
}

/// Validate a provider's API key for onboarding without loading models into the registry.
#[tauri::command]
async fn harness_provider_connect(
    state: State<'_, AppState>,
    provider_id: String,
    api_key: String,
) -> Result<(), String> {
    state
        .harness_models
        .connect_provider(&provider_id, &api_key)
        .await
        .map_err(|error| error.to_string())
}

/// Create or update a harness provider. An absent `apiKey` keeps the stored key.
#[tauri::command]
async fn harness_provider_save(
    state: State<'_, AppState>,
    provider: deepagent_app_core::harness_model_service::HarnessProviderInput,
) -> Result<deepagent_app_core::harness_model_service::HarnessProviderView, String> {
    state
        .harness_models
        .save_provider(provider)
        .map_err(|e| e.to_string())
}

/// Remove a harness provider with its models and stored key.
#[tauri::command]
async fn harness_provider_remove(
    state: State<'_, AppState>,
    provider_id: String,
) -> Result<bool, String> {
    state
        .harness_models
        .remove_provider(&provider_id)
        .map_err(|e| e.to_string())
}

/// Models stored under one provider, activated or not.
#[tauri::command]
async fn harness_models_list(
    state: State<'_, AppState>,
    provider_id: String,
) -> Result<Vec<deepagent_app_core::harness_model_service::HarnessModelView>, String> {
    let models = Arc::clone(&state.harness_models);
    run_blocking(move || models.list_models(&provider_id).map_err(|e| e.to_string())).await
}

/// Search the bundled upstream model metadata directory for a model alias.
#[tauri::command]
async fn harness_model_catalog_search(
    state: State<'_, AppState>,
    query: String,
    limit: Option<usize>,
) -> Result<Vec<deepagent_app_core::harness_model_service::HarnessCatalogModelView>, String> {
    let models = Arc::clone(&state.harness_models);
    run_blocking(move || {
        models
            .search_model_catalog(&query, limit.unwrap_or(40))
            .map_err(|error| error.to_string())
    })
    .await
}

/// Update a stored model's protocol, capacity and neutral thinking declaration.
#[tauri::command]
async fn harness_model_save(
    state: State<'_, AppState>,
    model: deepagent_app_core::harness_model_service::HarnessModelInput,
) -> Result<deepagent_app_core::harness_model_service::HarnessModelView, String> {
    state
        .harness_models
        .save_model(model)
        .map_err(|error| error.to_string())
}

/// Pull `GET /models` for a provider with its stored key. New models start inactive.
#[tauri::command]
async fn harness_models_fetch(
    state: State<'_, AppState>,
    provider_id: String,
) -> Result<Vec<deepagent_app_core::harness_model_service::HarnessModelView>, String> {
    state
        .harness_models
        .fetch_models(&provider_id)
        .await
        .map_err(|e| e.to_string())
}

/// Toggle one model's activation (the chat model list shows activated models only).
#[tauri::command]
async fn harness_model_set_active(
    state: State<'_, AppState>,
    provider_id: String,
    model_name: String,
    active: bool,
) -> Result<bool, String> {
    state
        .harness_models
        .set_model_active(&provider_id, &model_name, active)
        .map_err(|e| e.to_string())
}

/// Activated models under enabled providers, for the chat window's model list.
#[tauri::command]
async fn harness_active_models(
    state: State<'_, AppState>,
) -> Result<Vec<deepagent_app_core::harness_model_service::ActiveModelView>, String> {
    let models = Arc::clone(&state.harness_models);
    run_blocking(move || models.active_models().map_err(|e| e.to_string())).await
}

/// Select an activated harness model for the next chat turn.
#[tauri::command]
fn harness_model_select(
    state: State<'_, AppState>,
    provider_id: String,
    model_name: String,
    reasoning_effort: Option<String>,
) -> Result<deepagent_app_core::harness_model_service::ActiveModelView, String> {
    state
        .harness_models
        .select_model_with_reasoning(&provider_id, &model_name, reasoning_effort.as_deref())
        .map_err(|e| e.to_string())
}

/// Read the selected harness model without exposing credentials.
#[tauri::command]
fn harness_model_selection(
    state: State<'_, AppState>,
) -> Result<Option<deepagent_app_core::harness_model_service::ActiveModelView>, String> {
    state
        .harness_models
        .selected_model()
        .map_err(|e| e.to_string())
}

/// Query one harness provider's configured balance adapter. The response is
/// normalized and never contains the provider API key.
#[tauri::command]
async fn harness_balance(
    state: State<'_, AppState>,
    provider_id: String,
) -> Result<deepagent_app_core::harness_model_service::HarnessBalanceView, String> {
    state
        .harness_models
        .fetch_balance(&provider_id)
        .await
        .map_err(|e| e.to_string())
}

/// Read the full canvas model configuration: providers (with masked key
/// status only) plus the workspace's scenario bindings.
#[tauri::command]
fn canvas_settings_read(
    state: State<'_, AppState>,
    workspace_id: Option<String>,
) -> Result<CanvasSettingsDto, String> {
    let providers = state
        .canvas_providers
        .list_providers()
        .map_err(|e| e.to_string())?;
    let bindings = state
        .canvas_providers
        .bindings(workspace_id.as_deref())
        .map_err(|e| e.to_string())?;
    Ok(CanvasSettingsDto {
        providers,
        bindings,
    })
}

/// Insert or update a canvas provider. An empty / absent `api_key` leaves the
/// stored secret untouched; a non-empty one replaces it in the secret store.
#[tauri::command]
fn canvas_provider_save(
    state: State<'_, AppState>,
    provider: deepagent_app_core::canvas_provider_service::CanvasProviderInput,
) -> Result<deepagent_app_core::canvas_provider_service::CanvasProviderDto, String> {
    state
        .canvas_providers
        .save_provider(provider)
        .map_err(|e| e.to_string())
}

/// Remove a provider together with its stored api key.
#[tauri::command]
fn canvas_provider_remove(state: State<'_, AppState>, provider_id: String) -> Result<bool, String> {
    state
        .canvas_providers
        .remove_provider(&provider_id)
        .map_err(|e| e.to_string())
}

/// Add or replace one model under a provider.
#[tauri::command]
fn canvas_model_save(
    state: State<'_, AppState>,
    provider_id: String,
    model: deepagent_app_core::canvas_provider_service::CanvasModelConfig,
) -> Result<deepagent_app_core::canvas_provider_service::CanvasProviderDto, String> {
    state
        .canvas_providers
        .save_model(&provider_id, model)
        .map_err(|e| e.to_string())
}

/// Remove one model from a provider.
#[tauri::command]
fn canvas_model_remove(
    state: State<'_, AppState>,
    provider_id: String,
    model_id: String,
) -> Result<bool, String> {
    state
        .canvas_providers
        .remove_model(&provider_id, &model_id)
        .map_err(|e| e.to_string())
}

/// Persist the scenario → model candidate order for a workspace.
#[tauri::command]
fn canvas_bindings_save(
    state: State<'_, AppState>,
    workspace_id: Option<String>,
    bindings: Vec<deepagent_app_core::canvas_provider_service::CanvasScenarioBinding>,
) -> Result<Vec<deepagent_app_core::canvas_provider_service::CanvasScenarioBinding>, String> {
    state
        .canvas_providers
        .save_bindings(workspace_id.as_deref(), bindings)
        .map_err(|e| e.to_string())
}

/// Masked api-key presence for one provider.
#[tauri::command]
fn canvas_secret_status(
    state: State<'_, AppState>,
    provider_id: String,
) -> Result<CanvasSecretStatusDto, String> {
    let key = state
        .canvas_providers
        .provider_api_key(&provider_id)
        .map_err(|e| e.to_string())?;
    Ok(CanvasSecretStatusDto {
        set: key.is_some(),
        masked: key
            .as_deref()
            .map(deepagent_app_core::canvas_provider_service::mask_secret),
    })
}

/// Store a provider api key in the encrypted secret store.
#[tauri::command]
fn canvas_secret_set(
    state: State<'_, AppState>,
    provider_id: String,
    api_key: String,
) -> Result<CanvasSecretStatusDto, String> {
    state
        .canvas_providers
        .set_provider_api_key(&provider_id, &api_key)
        .map_err(|e| e.to_string())?;
    canvas_secret_status(state, provider_id)
}

/// Drop a provider api key.
#[tauri::command]
fn canvas_secret_clear(state: State<'_, AppState>, provider_id: String) -> Result<(), String> {
    state
        .canvas_providers
        .clear_provider_api_key(&provider_id)
        .map_err(|e| e.to_string())
}

/// Probe a saved provider/model. The renderer never sees the key and never
/// issues the request itself.
#[tauri::command]
async fn canvas_provider_test(
    state: State<'_, AppState>,
    provider_id: String,
    model_id: String,
    scenario: String,
) -> Result<deepagent_app_core::canvas_model_gateway::CanvasConnectionTestResult, String> {
    let scenario =
        deepagent_app_core::canvas_provider_service::CanvasScenario::from_label(&scenario)
            .ok_or_else(|| format!("unknown canvas scenario `{scenario}`"))?;
    let gateway = state.canvas_gateway.clone();
    Ok(gateway
        .test_connection(&provider_id, &model_id, scenario)
        .await)
}

/// All canvas prompt profiles and skills, after validating that node kinds,
/// profile ids, skill allowlists and the workflow graph registry agree.
#[tauri::command]
fn canvas_prompt_profiles_read(
) -> Result<deepagent_app_core::canvas_node_contract::CanvasPromptCatalogDto, String> {
    deepagent_app_core::canvas_node_contract::canvas_prompt_catalog().map_err(|e| e.to_string())
}

/// Resolve the one prompt profile a canvas node kind owns, plus the user prompt
/// the node should currently display (profile default or the node's own edit).
#[tauri::command]
fn canvas_prompt_resolve(
    node_kind: String,
    user_prompt_mode: Option<String>,
    user_prompt_override: Option<String>,
) -> Result<deepagent_app_core::canvas_node_contract::CanvasPromptResolution, String> {
    deepagent_app_core::canvas_node_contract::resolve_canvas_prompt(
        &node_kind,
        user_prompt_mode.as_deref(),
        user_prompt_override.as_deref(),
    )
    .map_err(|e| e.to_string())
}

/// List a provider's real model catalog (OpenAI-compatible `/models`).
#[tauri::command]
async fn canvas_models_discover(
    state: State<'_, AppState>,
    provider_id: String,
) -> Result<Vec<String>, String> {
    let gateway = state.canvas_gateway.clone();
    gateway
        .discover_models(&provider_id)
        .await
        .map_err(|e| e.to_string())
}

/// Candidate models for a scenario in fallback order.
#[tauri::command]
fn canvas_scenario_candidates(
    state: State<'_, AppState>,
    scenario: String,
    workspace_id: Option<String>,
) -> Result<Vec<CanvasCandidateDto>, String> {
    let scenario =
        deepagent_app_core::canvas_provider_service::CanvasScenario::from_label(&scenario)
            .ok_or_else(|| format!("unknown canvas scenario `{scenario}`"))?;
    let candidates = state
        .canvas_providers
        .candidates_for_scenario(scenario, workspace_id.as_deref())
        .map_err(|e| e.to_string())?;
    Ok(candidates
        .into_iter()
        .map(|candidate| CanvasCandidateDto {
            provider_id: candidate.provider.id,
            provider_name: candidate.provider.name,
            protocol: candidate.provider.protocol.as_str().to_string(),
            model_id: candidate.model.id,
            model_name: candidate.model.name,
            has_api_key: candidate.api_key.is_some(),
        })
        .collect())
}

/// Read the live canvas graph for one mode (and optionally one workspace).
/// The graph JSON is opaque to the backend on purpose: node shapes belong to
/// the canvas UI, storage location belongs to the kernel.
#[tauri::command]
fn canvas_workflow_state_read(
    state: State<'_, AppState>,
    mode: String,
    workspace_id: Option<String>,
) -> Result<deepagent_app_core::canvas_workflow_store::CanvasWorkflowState, String> {
    state
        .canvas_workflows
        .read_current(&mode, workspace_id.as_deref())
        .map_err(|e| e.to_string())
}

/// Persist the live canvas graph for one mode.
#[tauri::command]
fn canvas_workflow_state_write(
    state: State<'_, AppState>,
    mode: String,
    workspace_id: Option<String>,
    graph: serde_json::Value,
    expected_revision: Option<String>,
) -> Result<
    deepagent_app_core::canvas_workflow_store::CanvasWorkflowWriteReceipt,
    deepagent_app_core::canvas_workflow_store::CanvasWorkflowWriteError,
> {
    state.canvas_workflows.write_current(
        &mode,
        workspace_id.as_deref(),
        &graph,
        expected_revision.as_deref(),
    )
}

/// List saved workflows (newest first, live slots excluded).
#[tauri::command]
fn canvas_workflow_list(
    state: State<'_, AppState>,
    workspace_id: Option<String>,
) -> Result<Vec<deepagent_app_core::canvas_workflow_store::CanvasWorkflowMeta>, String> {
    state
        .canvas_workflows
        .list_workflows(workspace_id.as_deref())
        .map_err(|e| e.to_string())
}

/// Save or overwrite a named workflow in the library.
#[allow(clippy::too_many_arguments)]
#[tauri::command]
fn canvas_workflow_save(
    state: State<'_, AppState>,
    id: Option<String>,
    name: String,
    mode: String,
    workspace_id: Option<String>,
    graph: serde_json::Value,
) -> Result<deepagent_app_core::canvas_workflow_store::CanvasWorkflowMeta, String> {
    state
        .canvas_workflows
        .save_workflow(id.as_deref(), &name, &mode, workspace_id.as_deref(), &graph)
        .map_err(|e| e.to_string())
}

/// Load one saved workflow, graph included.
#[tauri::command]
fn canvas_workflow_load(
    state: State<'_, AppState>,
    id: String,
    workspace_id: Option<String>,
) -> Result<Option<deepagent_app_core::canvas_workflow_store::CanvasWorkflowDoc>, String> {
    state
        .canvas_workflows
        .load_workflow(&id, workspace_id.as_deref())
        .map_err(|e| e.to_string())
}

/// Remove one saved workflow.
#[tauri::command]
fn canvas_workflow_delete(
    state: State<'_, AppState>,
    id: String,
    workspace_id: Option<String>,
) -> Result<bool, String> {
    state
        .canvas_workflows
        .delete_workflow(&id, workspace_id.as_deref())
        .map_err(|e| e.to_string())
}

/// Store canvas media (uploaded, cropped, annotated or pasted) as an artifact.
/// The node keeps only the returned `artifact://` reference, so base64 never
/// enters the graph, the events or the logs.
#[tauri::command]
fn canvas_artifact_import(
    state: State<'_, AppState>,
    artifact: deepagent_app_core::canvas_artifact_service::CanvasArtifactImport,
) -> Result<deepagent_app_core::canvas_artifact_service::CanvasArtifactDto, String> {
    state
        .canvas_artifacts
        .import(&artifact)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn canvas_artifact_upload(
    window: tauri::WebviewWindow,
    state: State<'_, Arc<deepagent_app_core::canvas_artifact_uploads::CanvasArtifactUploads>>,
    action: deepagent_app_core::canvas_artifact_uploads::ArtifactUploadAction,
    workspace_id: Option<String>,
) -> Result<serde_json::Value, String> {
    let uploads = state.inner().clone();
    let caller_id = window.label().to_string();
    tauri::async_runtime::spawn_blocking(move || {
        uploads.apply(action, workspace_id.as_deref(), &caller_id)
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())
}

/// Resolve a node-stored media reference for display. Returns `None` for
/// `http(s)`, `data:` and `asset:` values, which the renderer uses as-is.
#[tauri::command]
fn canvas_artifact_url(
    state: State<'_, AppState>,
    reference: String,
    workspace_id: Option<String>,
) -> Result<Option<deepagent_app_core::canvas_artifact_service::CanvasArtifactDto>, String> {
    state
        .canvas_artifacts
        .display_target(&reference, workspace_id.as_deref())
        .map_err(|e| e.to_string())
}

/// Trim a stored video with the app-managed FFmpeg runtime. The source artifact
/// is kept intact and the new artifact is published only after FFmpeg succeeds.
#[tauri::command]
async fn canvas_video_trim(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    operation_id: String,
    reference: String,
    workspace_id: Option<String>,
    start_seconds: f64,
    end_seconds: f64,
) -> Result<deepagent_app_core::canvas_artifact_service::CanvasArtifactDto, String> {
    let operation_id = operation_id.trim().to_string();
    if operation_id.is_empty() || operation_id.len() > 128 {
        return Err("视频处理任务标识无效".to_string());
    }
    if !start_seconds.is_finite()
        || !end_seconds.is_finite()
        || start_seconds < 0.0
        || end_seconds <= start_seconds
    {
        return Err("裁剪时间范围无效".to_string());
    }
    let input = state
        .canvas_artifacts
        .video_file_path(&reference, workspace_id.as_deref())
        .map_err(|error| error.to_string())?;
    let record = state
        .canvas_artifacts
        .record(
            reference.trim().trim_start_matches("artifact://"),
            workspace_id.as_deref(),
        )
        .map_err(|error| error.to_string())?
        .ok_or_else(|| "视频素材不存在".to_string())?;
    let (extension, mime) = video_trim_output_format(&input, record.media_type.as_deref())?;
    let ffmpeg = state
        .runtime
        .installed_executable("ffmpeg")
        .ok_or_else(|| "FFmpeg 尚未安装，请在设置 > 按需下载资源中安装视频处理工具".to_string())?;
    let artifacts = state.canvas_artifacts.clone();
    let runtime_dir = ffmpeg
        .parent()
        .ok_or_else(|| "FFmpeg 安装路径无效".to_string())?
        .to_path_buf();
    let ffprobe_name = if cfg!(windows) {
        "ffprobe.exe"
    } else {
        "ffprobe"
    };
    let ffprobe = runtime_dir.join(ffprobe_name);
    if !ffprobe.is_file() {
        return Err("托管视频工具包缺少 FFprobe，请重新安装 FFmpeg 与 FFprobe".to_string());
    }
    let operations = state.video_trim_operations.clone();
    let event_operation_id = operation_id.clone();
    let cancelled = Arc::new(AtomicBool::new(false));
    {
        let mut operations = operations
            .lock()
            .map_err(|_| "视频处理任务状态不可用".to_string())?;
        if operations.contains_key(&operation_id) {
            return Err("视频处理任务标识重复".to_string());
        }
        operations.insert(operation_id.clone(), cancelled.clone());
    }
    let task_result = tauri::async_runtime::spawn_blocking(move || {
        let probe = std::process::Command::new(&ffprobe)
            .args([
                "-v",
                "error",
                "-show_entries",
                "format=duration",
                "-of",
                "default=noprint_wrappers=1:nokey=1",
            ])
            .arg(&input)
            .output()
            .map_err(|error| format!("启动托管 FFprobe 失败：{error}"))?;
        if !probe.status.success() {
            return Err(format!(
                "FFprobe 无法读取视频：{}",
                String::from_utf8_lossy(&probe.stderr).trim()
            ));
        }
        let duration = String::from_utf8_lossy(&probe.stdout)
            .trim()
            .parse::<f64>()
            .map_err(|error| format!("FFprobe 返回了无效时长：{error}"))?;
        if end_seconds > duration + 0.05 {
            return Err(format!("裁剪结束时间超过视频时长（{duration:.3} 秒）"));
        }
        if cancelled.load(Ordering::Relaxed) {
            return Err("已取消视频导出".to_string());
        }
        let staging = tempfile::Builder::new()
            .prefix("deepagent-video-trim-")
            .tempdir()
            .map_err(|error| format!("创建视频临时目录失败：{error}"))?;
        let output_path = staging.path().join(format!("output.{extension}"));
        let mut command = std::process::Command::new(ffmpeg);
        command
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-nostdin",
                "-y",
                "-progress",
                "pipe:1",
                "-nostats",
            ])
            .arg("-ss")
            .arg(format!("{start_seconds:.3}"))
            .arg("-i")
            .arg(&input)
            .arg("-t")
            .arg(format!("{:.3}", end_seconds - start_seconds))
            .args(["-map", "0:v:0", "-map", "0:a?", "-c", "copy"]);
        if extension == "mp4" {
            command.args(["-avoid_negative_ts", "make_zero", "-movflags", "+faststart"]);
        }
        let path_var = std::env::var_os("PATH").unwrap_or_default();
        let mut search_paths = vec![runtime_dir];
        search_paths.extend(std::env::split_paths(&path_var));
        if let Ok(path) = std::env::join_paths(search_paths) {
            command.env("PATH", path);
        }
        command.arg(&output_path);
        run_ffmpeg_with_progress(
            &cancelled,
            command,
            end_seconds - start_seconds,
            |fraction| {
                let _ = app.emit(
                    "canvas-video-trim-progress",
                    CanvasVideoTrimProgress {
                        operation_id: event_operation_id.clone(),
                        fraction,
                    },
                );
            },
        )?;
        let metadata = std::fs::metadata(&output_path)
            .map_err(|error| format!("读取 FFmpeg 输出失败：{error}"))?;
        if metadata.len() == 0 {
            return Err("FFmpeg 输出为空".to_string());
        }
        let output_probe = std::process::Command::new(&ffprobe)
            .args([
                "-v",
                "error",
                "-show_entries",
                "format=duration",
                "-of",
                "default=noprint_wrappers=1:nokey=1",
            ])
            .arg(&output_path)
            .output()
            .map_err(|error| format!("校验导出视频失败：{error}"))?;
        if !output_probe.status.success()
            || !String::from_utf8_lossy(&output_probe.stdout)
                .trim()
                .parse::<f64>()
                .is_ok_and(|duration| duration > 0.0)
        {
            return Err("FFprobe 无法确认导出文件是有效视频".to_string());
        }
        if cancelled.load(Ordering::Relaxed) {
            return Err("已取消视频导出".to_string());
        }
        let artifact = artifacts
            .import_video_file(
                mime,
                &format!("video-trim.{extension}"),
                &output_path,
                workspace_id.as_deref(),
            )
            .map_err(|error| format!("保存裁剪视频失败：{error}"))?;
        let _ = app.emit(
            "canvas-video-trim-progress",
            CanvasVideoTrimProgress {
                operation_id: event_operation_id,
                fraction: 1.0,
            },
        );
        Ok(artifact)
    })
    .await;
    if let Ok(mut operations) = operations.lock() {
        operations.remove(operation_id.as_str());
    }
    task_result.map_err(|error| error.to_string())?
}

#[tauri::command]
fn canvas_video_trim_cancel(
    state: State<'_, AppState>,
    operation_id: String,
) -> Result<(), String> {
    let operations = state
        .video_trim_operations
        .lock()
        .map_err(|_| "视频处理任务状态不可用".to_string())?;
    let cancellation = operations
        .get(operation_id.trim())
        .ok_or_else(|| "视频处理任务已结束".to_string())?;
    cancellation.store(true, Ordering::Relaxed);
    Ok(())
}

fn run_ffmpeg_with_progress(
    cancelled: &AtomicBool,
    mut command: std::process::Command,
    duration_seconds: f64,
    on_progress: impl Fn(f64),
) -> Result<(), String> {
    use std::process::Stdio;

    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|error| format!("启动托管 FFmpeg 失败：{error}"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| "无法读取 FFmpeg 进度".to_string())?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| "无法读取 FFmpeg 错误输出".to_string())?;
    let (progress_tx, progress_rx) = std::sync::mpsc::channel();
    let progress_reader = std::thread::spawn(move || {
        let mut reader = std::io::BufReader::new(stdout);
        let mut line = String::new();
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    if let Some(value) = line
                        .strip_prefix("out_time_us=")
                        .and_then(|value| value.trim().parse::<f64>().ok())
                    {
                        let _ = progress_tx.send(value / 1_000_000.0);
                    }
                }
            }
        }
    });
    let stderr_reader = std::thread::spawn(move || {
        let mut reader = std::io::BufReader::new(stderr);
        let mut output = String::new();
        let _ = reader.read_to_string(&mut output);
        output
    });

    let mut was_cancelled = false;
    let status = loop {
        if cancelled.load(Ordering::Relaxed) {
            was_cancelled = true;
            let _ = child.kill();
        }
        if let Some(status) = child
            .try_wait()
            .map_err(|error| format!("等待 FFmpeg 退出失败：{error}"))?
        {
            break status;
        }
        if let Ok(processed_seconds) =
            progress_rx.recv_timeout(std::time::Duration::from_millis(100))
        {
            let fraction = if duration_seconds.is_finite() && duration_seconds > 0.0 {
                (0.05 + 0.9 * processed_seconds / duration_seconds).clamp(0.05, 0.95)
            } else {
                0.05
            };
            on_progress(fraction);
        }
    };
    let _ = progress_reader.join();
    let stderr = stderr_reader.join().unwrap_or_default();
    if was_cancelled || cancelled.load(Ordering::Relaxed) {
        return Err("已取消视频导出".to_string());
    }
    if !status.success() {
        let detail = stderr.trim();
        return Err(if detail.is_empty() {
            format!("FFmpeg 裁剪失败，退出码 {:?}", status.code())
        } else {
            format!("FFmpeg 裁剪失败：{detail}")
        });
    }
    Ok(())
}

/// Preserve the source container for stream-copy trimming. The artifact path
/// keeps its detected/imported extension, which is more reliable than MIME
/// sniffing for Matroska because WebM is a Matroska subset.
fn video_trim_output_format(
    input: &std::path::Path,
    media_type: Option<&str>,
) -> Result<(&'static str, &'static str), String> {
    let from_extension = input
        .extension()
        .and_then(std::ffi::OsStr::to_str)
        .map(str::to_ascii_lowercase);
    match from_extension.as_deref() {
        Some("mp4" | "m4v") => return Ok(("mp4", "video/mp4")),
        Some("mov") => return Ok(("mov", "video/quicktime")),
        Some("webm") => return Ok(("webm", "video/webm")),
        Some("mkv" | "mka" | "matroska") => return Ok(("mkv", "video/x-matroska")),
        _ => {}
    }

    match media_type
        .map(|value| {
            value
                .split(';')
                .next()
                .unwrap_or(value)
                .trim()
                .to_ascii_lowercase()
        })
        .as_deref()
    {
        Some("video/mp4" | "video/quicktime") => Ok(("mp4", "video/mp4")),
        Some("video/webm") => Ok(("webm", "video/webm")),
        Some("video/x-matroska" | "video/matroska") => Ok(("mkv", "video/x-matroska")),
        Some(other) => Err(format!("FFmpeg 裁剪暂不支持此容器：{other}")),
        None => Err("无法识别视频容器，请重新导入 MP4、MOV、WebM 或 MKV 文件".to_string()),
    }
}

/// One-off `data:` URL for the crop / annotate overlays, which need actual
/// pixels. The value is transient by contract: overlays draw with it, nodes keep
/// storing the artifact reference.
#[tauri::command]
fn canvas_artifact_data_url(
    state: State<'_, AppState>,
    reference: String,
    workspace_id: Option<String>,
) -> Result<Option<String>, String> {
    state
        .canvas_artifacts
        .resolve_for_provider(&reference, workspace_id.as_deref())
        .map_err(|e| e.to_string())
}

/// Bounded original document preview; no model call or general host-path access.
#[tauri::command]
async fn canvas_document_preview(
    state: State<'_, AppState>,
    reference: String,
    workspace_id: Option<String>,
) -> Result<String, String> {
    let artifacts = state.canvas_artifacts.clone();
    tauri::async_runtime::spawn_blocking(move || {
        artifacts.document_preview(&reference, workspace_id.as_deref())
    })
    .await
    .map_err(|_| "文档预览任务失败".to_string())?
    .map_err(|_| "文档原件不可用或超过预览限制".to_string())
}

/// Read one canvas preference document (creative library, snippet library or
/// workspace output directories). `None` means never written yet.
#[tauri::command]
fn canvas_preference_read(
    state: State<'_, AppState>,
    key: String,
) -> Result<Option<serde_json::Value>, String> {
    state
        .canvas_preferences
        .read(&key)
        .map_err(|e| e.to_string())
}

/// Replace one canvas preference document.
#[tauri::command]
fn canvas_preference_write(
    state: State<'_, AppState>,
    key: String,
    value: serde_json::Value,
) -> Result<i64, String> {
    state
        .canvas_preferences
        .write(&key, &value)
        .map_err(|e| e.to_string())
}

/// Start a professional-canvas workflow run. The workflow graph is compiled
/// and executed through the same kernel pipeline as chat runs. Consumers
/// follow `chat://event` and `session://completed` for progress.
#[tauri::command]
async fn start_workflow(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    workflow: deepagent_app_core::WorkflowRequest,
    session_id: Option<String>,
) -> Result<StartChatV2Ack, String> {
    let run_id = format!("run_{}", deepagent_core::id::EventId::new());
    let admission_chat = state.chat.clone();
    let admission_run_id = run_id.clone();
    let session_id = Some(
        run_blocking(move || {
            let id = match session_id {
                Some(id) => id,
                None => admission_chat
                    .create_session(None)
                    .map_err(|error| error.to_string())?,
            };
            admission_chat
                .admit_run(&admission_run_id, &id)
                .map_err(|error| error.to_string())?;
            Ok(id)
        })
        .await?,
    );
    let acknowledgement = StartChatV2Ack {
        run_id: run_id.clone(),
        session_id: session_id.clone(),
    };
    let chat = state.chat.clone();
    let requested_session_id = session_id.clone();
    let event_emitter = app.clone();
    let approval_emitter = app.clone();
    let completion_emitter = app;
    let run_events_notifier = state.run_events.clone();
    state.rt.spawn(async move {
        let event_run_id = run_id.clone();
        let approval_run_id = run_id.clone();
        let event_notifier = run_events_notifier.clone();
        let result = chat
            .run_workflow(
                workflow,
                run_id.clone(),
                requested_session_id
                    .clone()
                    .expect("workflow session admitted before spawn"),
                move |event| {
                    let _ = event_emitter.emit(
                        "chat://event",
                        RunEventEnvelope {
                            run_id: event_run_id.clone(),
                            payload: event,
                        },
                    );
                    event_notifier.bump();
                },
                move |approval| {
                    desktop_notifications::notify(
                        &approval_emitter,
                        desktop_notifications::Notice::Permission,
                    );
                    let _ = approval_emitter.emit(
                        "chat://approval",
                        RunEventEnvelope {
                            run_id: approval_run_id.clone(),
                            payload: approval,
                        },
                    );
                },
            )
            .await;
        let completed = match &result {
            Ok(session_id) if run_was_cancelled(&chat, &run_id) => {
                let (cancelled, failure_reason) = run_terminal_outcome(&chat, &run_id);
                SessionCompletedPayload {
                    run_id: run_id.clone(),
                    session_id: Some(session_id.clone()),
                    status: if cancelled {
                        "cancelled".to_string()
                    } else {
                        "failed".to_string()
                    },
                    error: Some(failure_reason.unwrap_or_else(|| "cancelled by user".to_string())),
                }
            }
            Ok(session_id) => SessionCompletedPayload {
                run_id: run_id.clone(),
                session_id: Some(session_id.clone()),
                status: "completed".to_string(),
                error: None,
            },
            Err(error) => SessionCompletedPayload {
                run_id: run_id.clone(),
                session_id: requested_session_id,
                status: "failed".to_string(),
                error: Some(error.to_string()),
            },
        };
        run_events_notifier.bump();
        pet::notify_completion(&completion_emitter, &completed.status);
        desktop_notifications::completion(&completion_emitter, &completed.status);
        let _ = completion_emitter.emit("session://completed", completed);
    });
    Ok(acknowledgement)
}

#[tauri::command]
fn resolve_approval(
    state: State<'_, AppState>,
    call_id: String,
    approved: bool,
    scope: Option<String>,
) -> Result<bool, String> {
    state
        .chat
        .resolve_approval_scoped(&call_id, approved, scope.as_deref(), "desktop_user")
        .map_err(|error| error.to_string())
}

/// Answer a pending `ask_user_question` dialog. `answers` maps each question
/// text to the chosen answer; omitting it declines, which unblocks the run with
/// the same "no answer" contract the headless hosts get. Returns whether a
/// matching question was still pending.
#[tauri::command]
fn respond_question(
    state: State<'_, AppState>,
    session_id: String,
    question_id: String,
    answers: Option<std::collections::BTreeMap<String, String>>,
) -> Result<bool, String> {
    Ok(state
        .chat
        .resolve_question(&session_id, &question_id, answers))
}

/// Request a manual stop of an in-flight run for `session_id`. The cancellation
/// signal is propagated to the model stream and active tools, then the run is
/// finalized with paired tool results. Returns whether a matching in-flight run
/// was found.
#[tauri::command]
fn stop_chat(state: State<'_, AppState>, session_id: String) -> Result<bool, String> {
    let accepted = state
        .chat
        .request_cancel(&session_id)
        .map(|request| request.accepted)
        .map_err(|error| error.to_string())?;
    if accepted {
        state.run_events.bump();
    }
    Ok(accepted)
}

#[derive(Debug, Clone, Serialize)]
struct CancelRunAck {
    accepted: bool,
    state: String,
}

/// Immediate run-id based cancellation. Unlike `stop_chat`, this works before
/// a newly-created session has emitted `session_registered`.
#[tauri::command]
fn cancel_run(state: State<'_, AppState>, run_id: String) -> Result<CancelRunAck, String> {
    let accepted = state
        .chat
        .request_cancel(&run_id)
        .map_err(|error| error.to_string())?
        .accepted;
    if accepted {
        state.run_events.bump();
    }
    Ok(CancelRunAck {
        accepted,
        state: if accepted { "cancelling" } else { "not_found" }.to_string(),
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct WaitForRunEventsResult {
    changed: bool,
    revision: u64,
}

/// Wait for a durable event after an exclusive sequence cursor.
///
/// This is deliberately a long-poll over the backend revision signal rather
/// than a second event transport. SQLite remains authoritative and the caller
/// always re-reads the event suffix after waking, which makes refresh/reload
/// recovery independent from the lifetime of a WebView listener.
#[tauri::command]
async fn wait_for_run_events(
    state: State<'_, AppState>,
    run_id: String,
    after_sequence: Option<u64>,
    timeout_ms: Option<u64>,
) -> Result<WaitForRunEventsResult, String> {
    let chat = state.chat.clone();
    let notifier = state.run_events.clone();
    let mut updates = notifier.subscribe();
    let mut seen_revision = *updates.borrow();
    let timeout = std::time::Duration::from_millis(timeout_ms.unwrap_or(30_000).clamp(100, 60_000));
    let deadline = tokio::time::Instant::now() + timeout;

    loop {
        let query_chat = chat.clone();
        let query_run_id = run_id.clone();
        let events = run_blocking(move || {
            query_chat
                .run_events(&query_run_id, after_sequence)
                .map_err(|error| error.to_string())
        })
        .await?;
        if !events.is_empty() {
            return Ok(WaitForRunEventsResult {
                changed: true,
                revision: *updates.borrow(),
            });
        }

        let current_revision = *updates.borrow();
        if current_revision != seen_revision {
            seen_revision = current_revision;
            continue;
        }

        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            return Ok(WaitForRunEventsResult {
                changed: false,
                revision: seen_revision,
            });
        }

        match tokio::time::timeout(remaining, updates.changed()).await {
            Ok(Ok(())) => {
                seen_revision = *updates.borrow();
            }
            Ok(Err(_)) | Err(_) => {
                return Ok(WaitForRunEventsResult {
                    changed: false,
                    revision: seen_revision,
                });
            }
        }
    }
}

#[tauri::command]
fn run_events(
    state: State<'_, AppState>,
    run_id: String,
    after_sequence: Option<u64>,
) -> Result<Vec<StoredRunEvent>, String> {
    state
        .chat
        .run_events(&run_id, after_sequence)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn subagent_runs(
    state: State<'_, AppState>,
    parent_run_id: String,
) -> Result<Vec<deepagent_app_core::SubagentRunRecord>, String> {
    state
        .chat
        .subagent_runs(&parent_run_id)
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn subagent_conversation(
    state: State<'_, AppState>,
    session_id: String,
    parent_run_id: String,
    subagent_id: String,
) -> Result<deepagent_app_core::dto::SubagentConversationDto, String> {
    let chat = state.chat.clone();
    tauri::async_runtime::spawn_blocking(move || {
        chat.subagent_conversation(&session_id, &parent_run_id, &subagent_id)
            .map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
fn cancel_subagent(
    state: State<'_, AppState>,
    subagent_id: String,
) -> Result<CancelRunAck, String> {
    let accepted = state.chat.cancel_subagent(&subagent_id);
    Ok(CancelRunAck {
        accepted,
        state: if accepted { "cancelling" } else { "not_found" }.to_string(),
    })
}

#[tauri::command]
async fn get_plan_review(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<serde_json::Value, String> {
    let chat = state.chat.clone();
    run_blocking(move || {
        chat.plan_review(&session_id)
            .and_then(|review| serde_json::to_value(review).map_err(Into::into))
            .map_err(|error| error.to_string())
    })
    .await
}

#[tauri::command]
async fn get_session_goal(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<Option<deepagent_core::event::SessionGoal>, String> {
    let chat = state.chat.clone();
    run_blocking(move || {
        chat.session_goal(&session_id)
            .map_err(|error| error.to_string())
    })
    .await
}

#[tauri::command]
async fn control_session_goal(
    state: State<'_, AppState>,
    session_id: String,
    control: deepagent_app_core::goal_mode::GoalControl,
) -> Result<Option<deepagent_core::event::SessionGoal>, String> {
    let chat = state.chat.clone();
    run_blocking(move || {
        chat.control_session_goal(&session_id, control)
            .map_err(|error| error.to_string())
    })
    .await
}

#[tauri::command]
fn get_plan_mode(state: State<'_, AppState>, session_id: String) -> Result<bool, String> {
    state
        .chat
        .is_plan_mode(&session_id)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn set_plan_mode(
    state: State<'_, AppState>,
    session_id: String,
    active: bool,
) -> Result<bool, String> {
    state
        .chat
        .set_plan_mode(&session_id, active)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn get_approval_policy(state: State<'_, AppState>) -> Result<String, String> {
    state
        .settings
        .approval_policy()
        .map(|p| p.label().to_string())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn set_approval_policy(state: State<'_, AppState>, policy: String) -> Result<SettingsView, String> {
    let parsed = match policy.as_str() {
        "always_ask" => deepagent_app_core::ApprovalPolicy::AlwaysAsk,
        "auto_review" => deepagent_app_core::ApprovalPolicy::AutoReview,
        "full_access" => deepagent_app_core::ApprovalPolicy::FullAccess,
        other => return Err(format!("unknown approval policy: {other}")),
    };
    state
        .settings
        .set_approval_policy(parsed)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_sandbox_mode(state: State<'_, AppState>) -> Result<String, String> {
    state
        .settings
        .sandbox_mode()
        .map(|m| m.label().to_string())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn set_sandbox_mode(state: State<'_, AppState>, mode: String) -> Result<SettingsView, String> {
    let parsed = match mode.as_str() {
        "read_only" => deepagent_app_core::SandboxMode::ReadOnly,
        "workspace_write" => deepagent_app_core::SandboxMode::WorkspaceWrite,
        "full_access" => deepagent_app_core::SandboxMode::FullAccess,
        other => return Err(format!("unknown sandbox mode: {other}")),
    };
    state
        .settings
        .set_sandbox_mode(parsed)
        .map_err(|e| e.to_string())
}

// ---- permission presets (native sandbox integration) ------------------------

#[tauri::command]
fn get_active_permission_preset(state: State<'_, AppState>) -> Result<String, String> {
    state
        .settings
        .active_permission_preset()
        .map(|p| p.label().to_string())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn set_active_permission_preset(state: State<'_, AppState>, preset: String) -> Result<(), String> {
    let parsed = deepagent_app_core::PermissionPreset::parse(&preset)
        .ok_or_else(|| format!("unknown permission preset: {preset}"))?;
    state
        .settings
        .set_active_permission_preset(parsed)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_permission_preset_visibility(
    state: State<'_, AppState>,
) -> Result<deepagent_app_core::PermissionPresetVisibility, String> {
    state
        .settings
        .permission_preset_visibility()
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn set_permission_preset_visibility(
    state: State<'_, AppState>,
    visibility: deepagent_app_core::PermissionPresetVisibility,
) -> Result<(), String> {
    state
        .settings
        .set_permission_preset_visibility(visibility)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn set_terminal_shell(state: State<'_, AppState>, shell: String) -> Result<SettingsView, String> {
    let parsed = TerminalShell::parse(&shell).ok_or_else(|| {
        "shell must be one of: powershell, command_prompt, git_bash, wsl, bash, zsh, sh".to_string()
    })?;
    state
        .settings
        .set_terminal_shell(parsed)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn set_reasoning_effort(
    state: State<'_, AppState>,
    effort: String,
) -> Result<SettingsView, String> {
    let parsed = deepagent_models::ReasoningEffort::parse(&effort).ok_or_else(|| {
        format!("unknown reasoning effort '{effort}'; expected none, low, medium, high, or max")
    })?;
    state
        .settings
        .set_reasoning_effort(parsed)
        .map_err(|e| e.to_string())
}

// ---- opt-in advanced execution safeguards (§2.2/§2.3/§6.1/§6.2) -----------

#[tauri::command]
fn get_execution_features(
    state: State<'_, AppState>,
) -> Result<deepagent_app_core::ExecutionFeatures, String> {
    Ok(state.settings.execution_features())
}

#[tauri::command]
fn set_execution_features(
    state: State<'_, AppState>,
    features: deepagent_app_core::ExecutionFeatures,
) -> Result<deepagent_app_core::ExecutionFeatures, String> {
    state
        .settings
        .set_execution_features(features)
        .map_err(|e| e.to_string())?;
    Ok(state.settings.execution_features())
}

// ---- built-in output style (§7.1) -----------------------------------------

#[tauri::command]
fn get_output_style(state: State<'_, AppState>) -> Result<String, String> {
    Ok(state.settings.output_style().as_str().to_string())
}

#[tauri::command]
fn set_output_style(state: State<'_, AppState>, style: String) -> Result<String, String> {
    let parsed = deepagent_app_core::OutputStyle::parse(&style)
        .ok_or_else(|| format!("unknown output style: {style}"))?;
    state
        .settings
        .set_output_style(parsed)
        .map_err(|e| e.to_string())?;
    Ok(parsed.as_str().to_string())
}

// ---- post-edit verification policy (Phase 4C) ------------------------------

#[tauri::command]
fn get_verification_policy(state: State<'_, AppState>) -> Result<String, String> {
    state
        .settings
        .verification_policy()
        .map(|p| p.label().to_string())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn set_verification_policy(state: State<'_, AppState>, policy: String) -> Result<String, String> {
    let parsed = deepagent_app_core::VerificationPolicy::parse(&policy)
        .ok_or_else(|| format!("unknown verification policy: {policy}"))?;
    state
        .settings
        .set_verification_policy(parsed)
        .map_err(|e| e.to_string())?;
    Ok(parsed.label().to_string())
}

// ---- tool-search lazy loading (tool-search spec) --------------------------

#[tauri::command]
fn get_tool_search_mode(state: State<'_, AppState>) -> Result<String, String> {
    state
        .settings
        .tool_search_mode()
        .map(|m| m.label().to_string())
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn set_tool_search_mode(state: State<'_, AppState>, mode: String) -> Result<String, String> {
    let parsed = deepagent_app_core::ToolSearchMode::parse(&mode)
        .ok_or_else(|| format!("unknown tool-search mode: {mode}"))?;
    state
        .settings
        .set_tool_search_mode(parsed)
        .map_err(|e| e.to_string())?;
    Ok(parsed.label().to_string())
}

#[tauri::command]
fn get_tool_search_threshold(state: State<'_, AppState>) -> Result<usize, String> {
    state
        .settings
        .tool_search_auto_threshold()
        .map_err(|e| e.to_string())
}

/// Persist the Auto-mode threshold (characters of deferred-tool schema). Pass
/// `None` to revert to the built-in default. Negative or zero values are
/// rejected; the backend itself clamps via `set_tool_search_auto_threshold`.
#[tauri::command]
fn set_tool_search_threshold(
    state: State<'_, AppState>,
    value: Option<usize>,
) -> Result<usize, String> {
    state
        .settings
        .set_tool_search_auto_threshold(value)
        .map_err(|e| e.to_string())?;
    state
        .settings
        .tool_search_auto_threshold()
        .map_err(|e| e.to_string())
}

// ---- web-search provider settings ----------------------------------------

#[tauri::command]
fn get_web_search_settings(state: State<'_, AppState>) -> Result<WebSearchSettingsView, String> {
    state
        .settings
        .web_search_settings_view()
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn set_web_search_settings(
    state: State<'_, AppState>,
    settings: WebSearchSettings,
) -> Result<WebSearchSettingsView, String> {
    state
        .settings
        .set_web_search_settings(settings)
        .map_err(|e| e.to_string())?;
    state
        .settings
        .web_search_settings_view()
        .map_err(|e| e.to_string())
}

// ---- Skill marketplace settings (Skill Marketplace spec, R10) -------------

#[tauri::command]
fn get_skill_catalog_enabled(state: State<'_, AppState>) -> Result<bool, String> {
    state
        .settings
        .skill_catalog_enabled()
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn set_skill_catalog_enabled(state: State<'_, AppState>, enabled: bool) -> Result<bool, String> {
    state
        .settings
        .set_skill_catalog_enabled(enabled)
        .map_err(|e| e.to_string())?;
    state
        .settings
        .skill_catalog_enabled()
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_skill_catalog_char_budget(state: State<'_, AppState>) -> Result<usize, String> {
    state
        .settings
        .skill_catalog_char_budget()
        .map_err(|e| e.to_string())
}

/// Persist the catalog character budget. `0` is allowed and is treated as
/// "disabled" by the consumer site (R10.5).
#[tauri::command]
fn set_skill_catalog_char_budget(
    state: State<'_, AppState>,
    budget: usize,
) -> Result<usize, String> {
    state
        .settings
        .set_skill_catalog_char_budget(budget)
        .map_err(|e| e.to_string())?;
    state
        .settings
        .skill_catalog_char_budget()
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_skill_install_ai_review_enabled(state: State<'_, AppState>) -> Result<bool, String> {
    state
        .settings
        .skill_install_ai_review_enabled()
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn set_skill_install_ai_review_enabled(
    state: State<'_, AppState>,
    enabled: bool,
) -> Result<bool, String> {
    state
        .settings
        .set_skill_install_ai_review_enabled(enabled)
        .map_err(|e| e.to_string())?;
    state
        .settings
        .skill_install_ai_review_enabled()
        .map_err(|e| e.to_string())
}

/// Returns the AI review model override, or `None` to mean "follow chat model".
#[tauri::command]
fn get_skill_install_ai_review_model(state: State<'_, AppState>) -> Result<Option<String>, String> {
    state
        .settings
        .skill_install_ai_review_model()
        .map_err(|e| e.to_string())
}

/// Persist the AI review model override. Pass `None` (or an empty string,
/// which is normalized to `None` by the service) to fall back to the chat
/// model.
#[tauri::command]
fn set_skill_install_ai_review_model(
    state: State<'_, AppState>,
    model: Option<String>,
) -> Result<Option<String>, String> {
    state
        .settings
        .set_skill_install_ai_review_model(model)
        .map_err(|e| e.to_string())?;
    state
        .settings
        .skill_install_ai_review_model()
        .map_err(|e| e.to_string())
}

// ---- MCP server management (visual config) --------------------------------

#[tauri::command]
async fn list_mcp_servers(state: State<'_, AppState>) -> Result<Vec<McpServerDto>, String> {
    state.mcp.ensure_preparation();
    let plugins = state.plugins.clone();
    let mcp = state.mcp.clone();
    run_blocking(move || {
        let projection = plugins.configured_projection().map_err(|e| e.to_string())?;
        mcp.list_with_plugin_overlay(projection.mcp_config, &projection.mcp_server_sources)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn save_mcp_server(
    state: State<'_, AppState>,
    server: McpServerDto,
) -> Result<McpServerDto, String> {
    let mcp = state.mcp.clone();
    run_blocking(move || {
        let result = mcp.upsert(server).map_err(|e| e.to_string())?;
        mcp.start_preparation();
        Ok(result)
    })
    .await
}

#[tauri::command]
async fn remove_mcp_server(state: State<'_, AppState>, name: String) -> Result<bool, String> {
    let mcp = state.mcp.clone();
    run_blocking(move || {
        let result = mcp.remove(&name).map_err(|e| e.to_string())?;
        mcp.start_preparation();
        Ok(result)
    })
    .await
}

#[tauri::command]
async fn set_mcp_server_enabled(
    state: State<'_, AppState>,
    name: String,
    enabled: bool,
) -> Result<bool, String> {
    let mcp = state.mcp.clone();
    run_blocking(move || {
        let result = mcp.set_enabled(&name, enabled).map_err(|e| e.to_string())?;
        mcp.start_preparation();
        Ok(result)
    })
    .await
}

#[tauri::command]
async fn test_mcp_server(
    state: State<'_, AppState>,
    server: McpServerDto,
) -> Result<deepagent_app_core::McpConnectionStatusDto, String> {
    state
        .mcp
        .test_server(server)
        .await
        .map_err(|e| e.to_string())
}

/// Read configured rows and existing lifecycle snapshots; never starts a probe.
#[tauri::command]
async fn mcp_connection_status(
    state: State<'_, AppState>,
    refresh: Option<bool>,
) -> Result<Vec<deepagent_app_core::McpConnectionStatusDto>, String> {
    let plugins = state.plugins.clone();
    let mcp = state.mcp.clone();
    let runtime = tokio::runtime::Handle::current();
    let statuses = run_blocking(move || {
        let projection = plugins.configured_projection().map_err(|e| e.to_string())?;
        runtime
            .block_on(async {
                if refresh.unwrap_or(false) {
                    mcp.refresh_connection_status_with_plugin_overlay(
                        projection.mcp_config,
                        &projection.mcp_server_sources,
                    )
                    .await
                } else {
                    mcp.connection_status_with_plugin_overlay(
                        projection.mcp_config,
                        &projection.mcp_server_sources,
                    )
                    .await
                }
            })
            .map_err(|e| e.to_string())
    })
    .await?;
    Ok(statuses)
}

// ---- permission rules + hooks.json ----------------------------------------

#[tauri::command]
fn get_permission_rules(
    state: State<'_, AppState>,
) -> Result<deepagent_app_core::PermissionRules, String> {
    state.settings.permission_rules().map_err(|e| e.to_string())
}

#[tauri::command]
fn set_permission_rules(
    state: State<'_, AppState>,
    rules: deepagent_app_core::PermissionRules,
) -> Result<(), String> {
    state
        .settings
        .set_permission_rules(rules)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_hooks_json(state: State<'_, AppState>) -> Result<String, String> {
    state.settings.hooks_json().map_err(|e| e.to_string())
}

#[tauri::command]
fn set_hooks_json(state: State<'_, AppState>, hooks_json: String) -> Result<(), String> {
    state
        .settings
        .set_hooks_json(&hooks_json)
        .map_err(|e| e.to_string())
}

#[derive(Debug, Clone, Serialize)]
struct HooksValidationDto {
    valid: bool,
    action_count: usize,
    warnings: Vec<String>,
    errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
struct EffectiveHookActionDto {
    action_type: String,
    command: String,
    prompt: String,
    model: Option<String>,
    agent: Option<String>,
    arguments: serde_json::Value,
    url: String,
    timeout: Option<u64>,
    shell: String,
    env_count: usize,
}

#[derive(Debug, Clone, Serialize)]
struct EffectiveHookGroupDto {
    source: String,
    event: String,
    matcher: Option<String>,
    actions: Vec<EffectiveHookActionDto>,
}

#[derive(Debug, Clone, Serialize)]
struct EffectiveHooksDto {
    user_hooks: Vec<EffectiveHookGroupDto>,
    project_hooks: Vec<EffectiveHookGroupDto>,
    plugin_hooks: Vec<EffectiveHookGroupDto>,
    builtin_hooks: Vec<EffectiveHookGroupDto>,
    project_hooks_path: Option<String>,
    project_hooks_trusted: bool,
    project_hooks_exists: bool,
    errors: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
struct ProjectHooksStateDto {
    hooks_json: String,
    path: String,
    trusted: bool,
    exists: bool,
}

#[derive(Debug, Clone, Deserialize)]
struct TestHookActionDto {
    #[serde(rename = "type", default = "default_hook_action_type")]
    action_type: String,
    #[serde(default)]
    command: String,
    timeout: Option<u64>,
    #[serde(default)]
    shell: Option<String>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    #[serde(default)]
    prompt: String,
    #[serde(default)]
    model: Option<String>,
    #[serde(default)]
    agent: Option<String>,
    #[serde(default)]
    arguments: serde_json::Value,
    #[serde(default)]
    url: String,
    #[serde(default)]
    method: Option<String>,
    #[serde(default)]
    headers: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Deserialize)]
struct TestHookCommandRequestDto {
    event: String,
    matcher: Option<String>,
    action: TestHookActionDto,
    sample_payload: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize)]
struct TestHookCommandResultDto {
    exit_code: i32,
    stdout: String,
    stderr: String,
    outcome: String,
    duration_ms: u64,
    stdin_json: String,
}

const KNOWN_HOOK_EVENTS: &[&str] = &[
    "SessionStart",
    "InstructionsLoaded",
    "PreToolUse",
    "PostToolUse",
    "PostToolUseFailure",
    "PostToolBatch",
    "PermissionRequest",
    "PermissionDenied",
    "UserPromptSubmit",
    "Stop",
    "StopFailure",
    "PreCompact",
    "PostCompact",
    "SubagentStart",
    "SubagentStop",
    "SessionEnd",
    "TaskCreated",
    "TaskCompleted",
    "WorktreeCreate",
    "WorktreeRemove",
    "CwdChanged",
    "FileChanged",
    "Notification",
];

fn default_hook_action_type() -> String {
    "command".to_string()
}

fn hook_action_type_label(action_type: &deepagent_app_core::HookActionType) -> String {
    match action_type {
        deepagent_app_core::HookActionType::Command => "command".to_string(),
        deepagent_app_core::HookActionType::Http => "http".to_string(),
        deepagent_app_core::HookActionType::McpTool => "mcp_tool".to_string(),
        deepagent_app_core::HookActionType::Prompt => "prompt".to_string(),
        deepagent_app_core::HookActionType::Agent => "agent".to_string(),
    }
}

fn hook_groups_from_defs(
    source: &str,
    defs: &deepagent_app_core::HookDefinitions,
) -> Vec<EffectiveHookGroupDto> {
    defs.hooks
        .iter()
        .flat_map(|(event, groups)| {
            groups.iter().map(move |group| EffectiveHookGroupDto {
                source: source.to_string(),
                event: event.clone(),
                matcher: group.matcher.clone(),
                actions: group
                    .hooks
                    .iter()
                    .map(|action| EffectiveHookActionDto {
                        action_type: hook_action_type_label(&action.action_type),
                        command: action.command.clone(),
                        prompt: action.prompt.clone(),
                        model: action.model.clone(),
                        agent: action.agent.clone(),
                        arguments: action.arguments.clone(),
                        url: action.url.clone(),
                        timeout: action.timeout,
                        shell: action.shell.label().to_string(),
                        env_count: action.env.len(),
                    })
                    .collect(),
            })
        })
        .collect()
}

fn hooks_validation_for_defs(defs: &deepagent_app_core::HookDefinitions) -> HooksValidationDto {
    let mut warnings = Vec::new();
    for (event, groups) in &defs.hooks {
        if !KNOWN_HOOK_EVENTS.contains(&event.as_str()) {
            warnings.push(format!("unknown hook event `{event}` will be skipped"));
        }
        for group in groups {
            for action in &group.hooks {
                if action.action_type == deepagent_app_core::HookActionType::Command
                    && action.command.trim().is_empty()
                {
                    warnings.push(format!("{event}: empty command will be skipped"));
                }
            }
        }
    }
    HooksValidationDto {
        valid: true,
        action_count: defs.action_count(),
        warnings,
        errors: Vec::new(),
    }
}

#[tauri::command]
fn validate_hooks_json(hooks_json: String) -> HooksValidationDto {
    if hooks_json.trim().is_empty() {
        return HooksValidationDto {
            valid: true,
            action_count: 0,
            warnings: Vec::new(),
            errors: Vec::new(),
        };
    }
    match deepagent_app_core::HookDefinitions::parse(&hooks_json) {
        Ok(defs) => hooks_validation_for_defs(&defs),
        Err(e) => HooksValidationDto {
            valid: false,
            action_count: 0,
            warnings: Vec::new(),
            errors: vec![e.to_string()],
        },
    }
}

#[tauri::command]
fn list_effective_hooks(state: State<'_, AppState>) -> EffectiveHooksDto {
    let mut errors = Vec::new();
    let user_hooks = match state.settings.hook_definitions() {
        Ok(defs) => hook_groups_from_defs("user", &defs),
        Err(e) => {
            errors.push(format!("user hooks: {e}"));
            Vec::new()
        }
    };
    let project_state = active_project_hooks_state(&state).ok();
    let project_hooks = match &project_state {
        Some(project) if project.exists && project.trusted => {
            match deepagent_app_core::HookDefinitions::parse(&project.hooks_json) {
                Ok(defs) => hook_groups_from_defs("project", &defs),
                Err(e) => {
                    errors.push(format!("project hooks: {e}"));
                    Vec::new()
                }
            }
        }
        _ => Vec::new(),
    };
    let plugin_hooks = match state.plugins.runtime_projection() {
        Ok(projection) => {
            for error in projection.errors {
                errors.push(format!(
                    "{} {}: {}",
                    error.plugin_id,
                    error.path.unwrap_or(error.component),
                    error.message
                ));
            }
            hook_groups_from_defs("plugin", &projection.hook_definitions)
        }
        Err(e) => {
            errors.push(format!("plugin hooks: {e}"));
            Vec::new()
        }
    };
    let builtin_hooks = vec![
        EffectiveHookGroupDto {
            source: "builtin".to_string(),
            event: "PreToolUse".to_string(),
            matcher: None,
            actions: vec![EffectiveHookActionDto {
                action_type: "builtin".to_string(),
                command: "plan mode guard".to_string(),
                prompt: String::new(),
                model: None,
                agent: None,
                arguments: serde_json::Value::Null,
                url: String::new(),
                timeout: None,
                shell: "internal".to_string(),
                env_count: 0,
            }],
        },
        EffectiveHookGroupDto {
            source: "builtin".to_string(),
            event: "PreToolUse".to_string(),
            matcher: None,
            actions: vec![EffectiveHookActionDto {
                action_type: "builtin".to_string(),
                command: "permission rules / workspace guard / bash guard".to_string(),
                prompt: String::new(),
                model: None,
                agent: None,
                arguments: serde_json::Value::Null,
                url: String::new(),
                timeout: None,
                shell: "internal".to_string(),
                env_count: 0,
            }],
        },
    ];
    EffectiveHooksDto {
        user_hooks,
        project_hooks,
        plugin_hooks,
        builtin_hooks,
        project_hooks_path: project_state.as_ref().map(|s| s.path.clone()),
        project_hooks_trusted: project_state.as_ref().map(|s| s.trusted).unwrap_or(false),
        project_hooks_exists: project_state.as_ref().map(|s| s.exists).unwrap_or(false),
        errors,
    }
}

fn project_hooks_file(root: &Path) -> PathBuf {
    root.join(".deepagent").join("hooks.json")
}

fn project_hooks_state_for_root(
    state: &State<'_, AppState>,
    root: &Path,
) -> Result<ProjectHooksStateDto, String> {
    let path = project_hooks_file(root);
    let exists = path.is_file();
    let hooks_json = if exists {
        std::fs::read_to_string(&path)
            .map_err(|e| format!("cannot read '{}': {e}", path.display()))?
    } else {
        String::new()
    };
    let project_path = root.to_string_lossy().into_owned();
    let trusted = state
        .projects
        .hooks_trusted(&project_path)
        .map_err(|e| e.to_string())?;
    Ok(ProjectHooksStateDto {
        hooks_json,
        path: path.to_string_lossy().into_owned(),
        trusted,
        exists,
    })
}

fn active_project_hooks_state(state: &State<'_, AppState>) -> Result<ProjectHooksStateDto, String> {
    let root = resolve_project_root(state, None)?;
    project_hooks_state_for_root(state, &root)
}

#[tauri::command]
fn get_project_hooks_state(
    state: State<'_, AppState>,
    project_path: Option<String>,
) -> Result<ProjectHooksStateDto, String> {
    let root = resolve_project_root(&state, project_path)?;
    project_hooks_state_for_root(&state, &root)
}

#[tauri::command]
fn set_project_hooks_json(
    state: State<'_, AppState>,
    hooks_json: String,
    project_path: Option<String>,
) -> Result<ProjectHooksStateDto, String> {
    if !hooks_json.trim().is_empty() {
        deepagent_app_core::HookDefinitions::parse(&hooks_json).map_err(|e| e.to_string())?;
    }
    let root = resolve_project_root(&state, project_path)?;
    let path = project_hooks_file(&root);
    let _git_context = deepagent_app_core::git_service::GitContextMutation::new(&path);
    if hooks_json.trim().is_empty() {
        if path.exists() {
            std::fs::remove_file(&path)
                .map_err(|e| format!("cannot remove '{}': {e}", path.display()))?;
        }
    } else {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("cannot create '{}': {e}", parent.display()))?;
        }
        std::fs::write(&path, hooks_json)
            .map_err(|e| format!("cannot write '{}': {e}", path.display()))?;
    }
    project_hooks_state_for_root(&state, &root)
}

#[tauri::command]
fn set_project_hooks_trusted(
    state: State<'_, AppState>,
    trusted: bool,
    project_path: Option<String>,
) -> Result<ProjectHooksStateDto, String> {
    let root = resolve_project_root(&state, project_path)?;
    let project_path = root.to_string_lossy().into_owned();
    state
        .projects
        .set_hooks_trusted(&project_path, trusted)
        .map_err(|e| e.to_string())?;
    project_hooks_state_for_root(&state, &root)
}

fn test_tool_name_for_matcher(matcher: Option<&str>) -> String {
    matcher
        .and_then(|raw| {
            raw.split('|')
                .map(str::trim)
                .find(|part| !part.is_empty() && *part != "*" && *part != ".*")
        })
        .unwrap_or("Bash")
        .to_string()
}

fn default_hook_test_payload(
    event: &str,
    matcher: Option<&str>,
) -> serde_json::Map<String, serde_json::Value> {
    let mut payload = serde_json::Map::new();
    payload.insert(
        "session_id".into(),
        serde_json::Value::String("test".into()),
    );
    payload.insert(
        "hook_event_name".into(),
        serde_json::Value::String(event.to_string()),
    );

    match event {
        "PreToolUse" | "PostToolUse" => {
            let tool_name = test_tool_name_for_matcher(matcher);
            payload.insert(
                "tool_name".into(),
                serde_json::Value::String(tool_name.clone()),
            );
            let tool_input = if tool_name.eq_ignore_ascii_case("bash")
                || tool_name.eq_ignore_ascii_case("shell")
            {
                serde_json::json!({ "command": "echo hook-test" })
            } else {
                serde_json::json!({})
            };
            payload.insert("tool_input".into(), tool_input);
            if event == "PostToolUse" {
                payload.insert("tool_response".into(), serde_json::json!({ "ok": true }));
            }
        }
        "UserPromptSubmit" => {
            payload.insert(
                "prompt".into(),
                serde_json::Value::String("Test prompt from hooks settings".into()),
            );
        }
        "Stop" => {
            payload.insert(
                "content".into(),
                serde_json::Value::String("Test session completed".into()),
            );
        }
        "SubagentStop" => {
            payload.insert(
                "content".into(),
                serde_json::Value::String("Test subagent completed".into()),
            );
        }
        _ => {}
    }

    payload
}

fn hook_test_payload(req: &TestHookCommandRequestDto) -> Result<String, String> {
    let mut payload = default_hook_test_payload(&req.event, req.matcher.as_deref());
    if let Some(sample) = &req.sample_payload {
        let Some(sample_object) = sample.as_object() else {
            return Err("sample_payload must be a JSON object".to_string());
        };
        for (key, value) in sample_object {
            payload.insert(key.clone(), value.clone());
        }
    }
    serde_json::to_string(&serde_json::Value::Object(payload)).map_err(|e| e.to_string())
}

fn hook_test_outcome(result: &deepagent_app_core::HookCommandResult) -> String {
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(result.stdout.trim()) {
        if value
            .get("decision")
            .and_then(|v| v.as_str())
            .is_some_and(|decision| decision.eq_ignore_ascii_case("block"))
        {
            return "blocked".to_string();
        }
        if value
            .get("permissionDecision")
            .and_then(|v| v.as_str())
            .is_some_and(|decision| {
                decision.eq_ignore_ascii_case("deny") || decision.eq_ignore_ascii_case("ask")
            })
        {
            return "blocked".to_string();
        }
        if value.get("continue").and_then(|v| v.as_bool()) == Some(false) {
            return "blocked".to_string();
        }
    }

    match result.exit_code {
        0 => "continued".to_string(),
        2 => "blocked".to_string(),
        _ => "error".to_string(),
    }
}

#[tauri::command]
async fn test_hook_command(
    state: State<'_, AppState>,
    request: TestHookCommandRequestDto,
) -> Result<TestHookCommandResultDto, String> {
    // Non-command actions (http/mcp_tool/prompt/agent) run through the SAME
    // registration + dispatch path as production hooks (Phase E). Command
    // actions keep the legacy direct-runner path below because it returns
    // full stdout/stderr for the settings page.
    if request.action.action_type != "command" {
        let stdin_json = hook_test_payload(&request)?;
        let action = deepagent_app_core::HookAction {
            action_type: match request.action.action_type.as_str() {
                "http" => deepagent_app_core::HookActionType::Http,
                "mcp_tool" => deepagent_app_core::HookActionType::McpTool,
                "prompt" => deepagent_app_core::HookActionType::Prompt,
                "agent" => deepagent_app_core::HookActionType::Agent,
                other => return Err(format!("unknown hook action type: {other}")),
            },
            command: request.action.command.clone(),
            prompt: request.action.prompt.clone(),
            model: request.action.model.clone(),
            agent: request.action.agent.clone(),
            arguments: request.action.arguments.clone(),
            url: request.action.url.clone(),
            method: request.action.method.clone(),
            headers: request.action.headers.clone(),
            timeout: request.action.timeout,
            shell: deepagent_app_core::HookCommandShell::default(),
            env: request.action.env.clone(),
            status_message: None,
            async_mode: None,
            allowed_env_vars: Vec::new(),
        };
        // prompt/agent hooks need a model client; build it from settings the
        // same way chat does. http/mcp don't need one.
        let model = if matches!(
            action.action_type,
            deepagent_app_core::HookActionType::Prompt | deepagent_app_core::HookActionType::Agent
        ) {
            match deepagent_app_core::build_chat_model_client(
                &state.settings,
                Arc::new(ReqwestTransport::new()),
            ) {
                Ok((client, model, depth)) => Some((client, model, depth)),
                Err(error) => return Err(format!("hook test needs a configured model: {error}")),
            }
        } else {
            None
        };
        let result = deepagent_app_core::test_hook_action(
            &request.event,
            request.matcher.as_deref(),
            action,
            model,
            None,
        )
        .await
        .map_err(|e| e.to_string())?;
        let exit_code = match result.outcome.as_str() {
            "continued" | "modified" => 0,
            "blocked" | "approval_required" => 2,
            _ => -1,
        };
        return Ok(TestHookCommandResultDto {
            exit_code,
            stdout: String::new(),
            stderr: result.detail,
            outcome: result.outcome,
            duration_ms: result.duration_ms,
            stdin_json,
        });
    }
    if request.action.command.trim().is_empty() {
        return Err("hook command is empty".to_string());
    }

    let stdin_json = hook_test_payload(&request)?;
    let timeout =
        std::time::Duration::from_secs(request.action.timeout.unwrap_or(60).clamp(1, 300));
    let shell = request
        .action
        .shell
        .as_deref()
        .and_then(deepagent_app_core::HookCommandShell::parse)
        .unwrap_or_default();
    let runner = deepagent_app_core::SystemHookRunner;
    let started = std::time::Instant::now();
    let result =
        <deepagent_app_core::SystemHookRunner as deepagent_app_core::HookCommandRunner>::run(
            &runner,
            &request.action.command,
            &stdin_json,
            shell,
            &request.action.env,
            timeout,
        )
        .await
        .map_err(|e| e.to_string())?;
    let duration_ms = started.elapsed().as_millis().min(u128::from(u64::MAX)) as u64;
    let outcome = hook_test_outcome(&result);

    Ok(TestHookCommandResultDto {
        exit_code: result.exit_code,
        stdout: result.stdout,
        stderr: result.stderr,
        outcome,
        duration_ms,
        stdin_json,
    })
}

// ---- workspace (active project) -------------------------------------------

#[tauri::command]
fn workspace_info(state: State<'_, AppState>) -> Result<WorkspaceInfoDto, String> {
    Ok(state.workspace.info())
}

#[derive(Debug, Clone, Serialize)]
struct ProjectFileEntryDto {
    path: String,
    name: String,
    rel_path: String,
    is_dir: bool,
    size_bytes: Option<u64>,
    ext: String,
}

#[derive(Debug, Clone, Serialize)]
struct ProjectFileListDto {
    root_path: String,
    entries: Vec<ProjectFileEntryDto>,
}

#[derive(Debug, Clone, Serialize)]
struct ProjectFileSearchDto {
    root_path: String,
    entries: Vec<ProjectFileEntryDto>,
}

fn resolve_project_root(
    state: &State<'_, AppState>,
    project_path: Option<String>,
) -> Result<std::path::PathBuf, String> {
    if let Some(path) = project_path.filter(|p| !p.trim().is_empty()) {
        return Ok(std::path::PathBuf::from(path));
    }
    Ok(state
        .projects
        .active()
        .map_err(|e| e.to_string())?
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(state.workspace.info().path)))
}

fn canonicalize_path(path: &Path) -> Result<PathBuf, String> {
    std::fs::canonicalize(path).map_err(|e| format!("cannot access '{}': {e}", path.display()))
}

fn normalize_relative_path(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('\\', "/");
    raw.trim_start_matches("./").to_string()
}

fn resolve_browse_dir(root: &Path, requested: Option<String>) -> Result<PathBuf, String> {
    let requested_path = match requested.filter(|p| !p.trim().is_empty()) {
        Some(path) => {
            let candidate = PathBuf::from(path);
            if candidate.is_absolute() {
                candidate
            } else {
                root.join(candidate)
            }
        }
        None => root.to_path_buf(),
    };
    let canonical = canonicalize_path(&requested_path)?;
    if !canonical.starts_with(root) {
        return Err("requested path is outside the active project".to_string());
    }
    let meta = std::fs::metadata(&canonical)
        .map_err(|e| format!("cannot stat '{}': {e}", canonical.display()))?;
    if !meta.is_dir() {
        return Err(format!("'{}' is not a directory", canonical.display()));
    }
    Ok(canonical)
}

fn list_project_directory(root: &Path, dir: &Path) -> Result<Vec<ProjectFileEntryDto>, String> {
    let read_dir =
        std::fs::read_dir(dir).map_err(|e| format!("read_dir '{}': {e}", dir.display()))?;
    let mut entries = Vec::new();
    for dirent in read_dir {
        let dirent = dirent.map_err(|e| format!("read_dir '{}': {e}", dir.display()))?;
        let file_type = dirent
            .file_type()
            .map_err(|e| format!("file_type '{}': {e}", dirent.path().display()))?;
        if file_type.is_symlink() {
            continue;
        }

        let visible_path = dirent.path();
        let canonical_path = canonicalize_path(&visible_path)?;
        if !canonical_path.starts_with(root) {
            continue;
        }

        let meta = dirent
            .metadata()
            .map_err(|e| format!("metadata '{}': {e}", visible_path.display()))?;
        let name = dirent.file_name().to_string_lossy().into_owned();
        let rel_path = visible_path
            .strip_prefix(root)
            .map(normalize_relative_path)
            .unwrap_or_else(|_| name.clone());
        let ext = visible_path
            .extension()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default();

        entries.push(ProjectFileEntryDto {
            path: canonical_path.to_string_lossy().into_owned(),
            name,
            rel_path,
            is_dir: file_type.is_dir(),
            size_bytes: if file_type.is_file() {
                Some(meta.len())
            } else {
                None
            },
            ext,
        });
    }

    entries.sort_by(|a, b| {
        a.is_dir
            .cmp(&b.is_dir)
            .reverse()
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(entries)
}

#[tauri::command]
fn list_project_files(
    state: State<'_, AppState>,
    project_path: Option<String>,
    path: Option<String>,
) -> Result<ProjectFileListDto, String> {
    let root = canonicalize_path(&resolve_project_root(&state, project_path)?)?;
    let dir = resolve_browse_dir(&root, path)?;
    let entries = list_project_directory(&root, &dir)?;
    Ok(ProjectFileListDto {
        root_path: root.to_string_lossy().into_owned(),
        entries,
    })
}

fn should_skip_search_dir(name: &str) -> bool {
    matches!(
        name,
        ".git"
            | ".hg"
            | ".svn"
            | "node_modules"
            | "dist"
            | "build"
            | "target"
            | ".next"
            | ".nuxt"
            | ".turbo"
            | ".cache"
            | "__pycache__"
            | ".venv"
            | "venv"
    )
}

fn fuzzy_file_score(query: &str, rel_path: &str, name: &str, is_dir: bool) -> Option<i64> {
    let q = query.trim().replace('\\', "/").to_lowercase();
    let path = rel_path.replace('\\', "/").to_lowercase();
    let file_name = name.to_lowercase();

    if q.is_empty() {
        let depth = path.matches('/').count() as i64;
        return Some(depth * 20 + if is_dir { 0 } else { 6 } + path.len() as i64);
    }

    if file_name == q {
        return Some(if is_dir { 0 } else { 2 });
    }
    if path == q {
        return Some(if is_dir { 1 } else { 3 });
    }
    if file_name.starts_with(&q) {
        return Some(20 + file_name.len() as i64 + if is_dir { 0 } else { 4 });
    }
    if path.starts_with(&q) {
        return Some(40 + path.len() as i64 + if is_dir { 0 } else { 4 });
    }
    if file_name.contains(&q) {
        return Some(80 + file_name.find(&q).unwrap_or(0) as i64 + file_name.len() as i64);
    }
    if path.contains(&q) {
        return Some(120 + path.find(&q).unwrap_or(0) as i64 + path.len() as i64);
    }

    let mut score = 220i64;
    let mut last = 0usize;
    for ch in q.chars() {
        let tail = &path[last..];
        let found = tail.find(ch)?;
        score += found as i64;
        last += found + ch.len_utf8();
    }
    Some(score + path.len() as i64 + if is_dir { 0 } else { 8 })
}

#[tauri::command]
async fn search_project_files(
    state: State<'_, AppState>,
    project_path: Option<String>,
    query: Option<String>,
    limit: Option<usize>,
) -> Result<ProjectFileSearchDto, String> {
    let root = canonicalize_path(&resolve_project_root(&state, project_path)?)?;
    let q = query.unwrap_or_default();
    let limit = limit.unwrap_or(30).clamp(1, 100);
    run_blocking(move || {
        let mut scored: Vec<(i64, ProjectFileEntryDto)> = Vec::new();

        let mut builder = WalkBuilder::new(&root);
        builder
            .hidden(false)
            .git_ignore(true)
            .git_global(true)
            .git_exclude(true)
            .parents(true)
            .require_git(false)
            .filter_entry(|entry| {
                let Some(name) = entry.file_name().to_str() else {
                    return true;
                };
                !(entry.file_type().map(|ft| ft.is_dir()).unwrap_or(false)
                    && should_skip_search_dir(name))
            });

        for result in builder.build().take(20_000) {
            let entry = match result {
                Ok(entry) => entry,
                Err(_) => continue,
            };
            if entry.path() == root {
                continue;
            }
            let file_type = match entry.file_type() {
                Some(file_type) if !file_type.is_symlink() => file_type,
                _ => continue,
            };
            let visible_path = entry.path().to_path_buf();
            let canonical_path = match canonicalize_path(&visible_path) {
                Ok(path) if path.starts_with(&root) => path,
                _ => continue,
            };
            let name = entry.file_name().to_string_lossy().into_owned();
            let rel_path = visible_path
                .strip_prefix(&root)
                .map(normalize_relative_path)
                .unwrap_or_else(|_| name.clone());
            let is_dir = file_type.is_dir();
            let Some(score) = fuzzy_file_score(&q, &rel_path, &name, is_dir) else {
                continue;
            };
            let meta = entry.metadata().ok();
            let ext = visible_path
                .extension()
                .map(|s| s.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            scored.push((
                score,
                ProjectFileEntryDto {
                    path: canonical_path.to_string_lossy().into_owned(),
                    name,
                    rel_path,
                    is_dir,
                    size_bytes: if file_type.is_file() {
                        meta.as_ref().map(|m| m.len())
                    } else {
                        None
                    },
                    ext,
                },
            ));
        }

        scored.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| b.1.is_dir.cmp(&a.1.is_dir))
                .then_with(|| {
                    a.1.rel_path
                        .to_lowercase()
                        .cmp(&b.1.rel_path.to_lowercase())
                })
        });
        let entries = scored
            .into_iter()
            .take(limit)
            .map(|(_, entry)| entry)
            .collect();

        Ok(ProjectFileSearchDto {
            root_path: root.to_string_lossy().into_owned(),
            entries,
        })
    })
    .await
}

// ---- project map -----------------------------------------------------------

#[tauri::command]
async fn project_map_status(
    state: State<'_, AppState>,
    project_path: Option<String>,
) -> Result<ProjectMapStatusDto, String> {
    let root = resolve_project_root(&state, project_path)?;
    let project_map = Arc::clone(&state.project_map);
    run_blocking(move || Ok(project_map.status(&root))).await
}

#[tauri::command]
async fn project_map_overview(
    state: State<'_, AppState>,
    project_path: Option<String>,
) -> Result<ProjectMapOverviewDto, String> {
    let root = resolve_project_root(&state, project_path)?;
    let project_map = Arc::clone(&state.project_map);
    run_blocking(move || Ok(project_map.overview(&root))).await
}

#[tauri::command]
async fn project_map_search(
    state: State<'_, AppState>,
    project_path: Option<String>,
    query: String,
    limit: Option<usize>,
) -> Result<Vec<ProjectMapHitDto>, String> {
    let root = resolve_project_root(&state, project_path)?;
    let project_map = Arc::clone(&state.project_map);
    run_blocking(move || {
        project_map
            .search(&root, &query, limit.unwrap_or(20).clamp(1, 50))
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn project_map_node(
    state: State<'_, AppState>,
    project_path: Option<String>,
    node_id: String,
) -> Result<Option<ProjectMapNodeDto>, String> {
    let root = resolve_project_root(&state, project_path)?;
    let project_map = Arc::clone(&state.project_map);
    run_blocking(move || project_map.node(&root, &node_id).map_err(|e| e.to_string())).await
}

#[tauri::command]
async fn project_map_neighbors(
    state: State<'_, AppState>,
    project_path: Option<String>,
    node_id: String,
) -> Result<ProjectMapNeighborsDto, String> {
    let root = resolve_project_root(&state, project_path)?;
    let project_map = Arc::clone(&state.project_map);
    run_blocking(move || {
        project_map
            .neighbors(&root, &node_id)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn project_map_graph(
    state: State<'_, AppState>,
    project_path: Option<String>,
    limit: Option<usize>,
) -> Result<ProjectMapGraphDto, String> {
    let root = resolve_project_root(&state, project_path)?;
    let project_map = Arc::clone(&state.project_map);
    run_blocking(move || {
        project_map
            .graph(&root, limit.unwrap_or(80))
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn project_map_impact(
    state: State<'_, AppState>,
    project_path: Option<String>,
    target: String,
) -> Result<ProjectMapImpactDto, String> {
    let root = resolve_project_root(&state, project_path)?;
    let project_map = Arc::clone(&state.project_map);
    run_blocking(move || {
        project_map
            .impact(&root, &target)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn project_map_refresh_deep(
    state: State<'_, AppState>,
    project_path: Option<String>,
) -> Result<ProjectMapRefreshDto, String> {
    let root = resolve_project_root(&state, project_path)?;
    let project_map = Arc::clone(&state.project_map);
    tauri::async_runtime::spawn_blocking(move || {
        project_map.refresh_deep(&root).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

// ---- projects (sidebar: folders → sessions) -------------------------------

#[tauri::command]
async fn list_project_environments(
    window: tauri::Webview,
    state: State<'_, AppState>,
) -> Result<Vec<EnvironmentSummary>, String> {
    desktop_preferences::require_desktop(&window)?;
    let projects = state.projects.clone();
    run_blocking(move || projects.environment_summaries().map_err(|e| e.to_string())).await
}

#[tauri::command]
async fn get_project_environment(
    window: tauri::Webview,
    state: State<'_, AppState>,
    path: String,
) -> Result<EnvironmentSnapshot, String> {
    desktop_preferences::require_desktop(&window)?;
    let projects = state.projects.clone();
    run_blocking(move || projects.environment(&path).map_err(|e| e.to_string())).await
}

#[tauri::command]
async fn save_project_environment(
    window: tauri::Webview,
    state: State<'_, AppState>,
    path: String,
    expected_revision: u64,
    value: ProjectEnvironment,
) -> Result<EnvironmentSnapshot, String> {
    desktop_preferences::require_desktop(&window)?;
    let projects = state.projects.clone();
    run_blocking(move || {
        projects
            .save_environment(&path, expected_revision, value)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn list_projects(state: State<'_, AppState>) -> Result<Vec<ProjectDto>, String> {
    let projects = Arc::clone(&state.projects);
    run_blocking(move || projects.list().map_err(|e| e.to_string())).await
}

#[tauri::command]
async fn active_project(state: State<'_, AppState>) -> Result<Option<String>, String> {
    let projects = Arc::clone(&state.projects);
    run_blocking(move || projects.active().map_err(|e| e.to_string())).await
}

#[tauri::command]
async fn add_project(state: State<'_, AppState>, path: String) -> Result<ProjectDto, String> {
    let projects = state.projects.clone();
    let knowledge = state.knowledge.clone();
    run_blocking(move || {
        let dto = projects.add_project(&path).map_err(|e| e.to_string())?;
        knowledge
            .activate_project(std::path::Path::new(&path))
            .map_err(|e| e.to_string())?;
        Ok(dto)
    })
    .await
}

#[tauri::command]
async fn create_project(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    parent: Option<String>,
    name: String,
) -> Result<ProjectDto, String> {
    let projects = state.projects.clone();
    let knowledge = state.knowledge.clone();
    run_blocking(move || {
        let default_parent = resolve_default_project_parent(&app)?;
        let parent = parent.unwrap_or_else(|| default_parent.clone());
        if parent == default_parent {
            std::fs::create_dir_all(&parent)
                .map_err(|error| format!("创建默认项目目录失败：{error}"))?;
        }
        let dto = projects
            .create_project(&parent, &name)
            .map_err(|e| e.to_string())?;
        knowledge
            .activate_project(std::path::Path::new(&dto.path))
            .map_err(|e| e.to_string())?;
        Ok(dto)
    })
    .await
}

#[tauri::command]
fn default_project_parent(app: tauri::AppHandle) -> Result<String, String> {
    resolve_default_project_parent(&app)
}

fn resolve_default_project_parent(app: &tauri::AppHandle) -> Result<String, String> {
    let base = app
        .path()
        .document_dir()
        .or_else(|_| app.path().home_dir())
        .map_err(|error| format!("无法确定默认项目位置：{error}"))?;
    base.join("DeepAgent Projects")
        .to_str()
        .map(str::to_owned)
        .ok_or_else(|| "默认项目路径不是有效文本".to_string())
}

#[tauri::command]
fn set_active_project(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    path: Option<String>,
) -> Result<(), String> {
    if let Some(path) = path.filter(|path| !path.trim().is_empty()) {
        state
            .projects
            .set_active(&path)
            .map_err(|e| e.to_string())?;
        state
            .knowledge
            .activate_project(std::path::Path::new(&path))
            .map_err(|e| e.to_string())?;
    } else {
        state.projects.clear_active().map_err(|e| e.to_string())?;
        state
            .knowledge
            .activate_project(std::path::Path::new(&state.workspace.info().path))
            .map_err(|e| e.to_string())?;
    }
    let active = state.projects.active().map_err(|e| e.to_string())?;
    if state
        .plugins
        .set_active_workspace_root(active.map(std::path::PathBuf::from))
    {
        let mcp = state.mcp.clone();
        state.rt.spawn(async move {
            mcp.start_preparation();
        });
        let _ = app.emit("deepagent:plugins-changed", ());
    }
    Ok(())
}

#[tauri::command]
fn remove_project(
    app: tauri::AppHandle,
    state: State<'_, AppState>,
    path: String,
) -> Result<bool, String> {
    let removed = state
        .projects
        .remove_project(&path)
        .map_err(|e| e.to_string())?;
    if removed {
        if let Some(active) = state.projects.active().map_err(|e| e.to_string())? {
            state
                .knowledge
                .activate_project(std::path::Path::new(&active))
                .map_err(|e| e.to_string())?;
        }
        let active = state.projects.active().map_err(|e| e.to_string())?;
        if state
            .plugins
            .set_active_workspace_root(active.map(std::path::PathBuf::from))
        {
            let mcp = state.mcp.clone();
            state.rt.spawn(async move {
                mcp.start_preparation();
            });
            let _ = app.emit("deepagent:plugins-changed", ());
        }
    }
    Ok(removed)
}

#[tauri::command]
fn set_project_pinned(
    state: State<'_, AppState>,
    path: String,
    pinned: bool,
) -> Result<ProjectDto, String> {
    state
        .projects
        .set_pinned(&path, pinned)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn rename_project(
    state: State<'_, AppState>,
    path: String,
    name: String,
) -> Result<ProjectDto, String> {
    state
        .projects
        .rename_project(&path, &name)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn set_project_folder(
    state: State<'_, AppState>,
    path: String,
    new_path: String,
) -> Result<ProjectDto, String> {
    let projects = state.projects.clone();
    run_blocking(move || {
        projects
            .set_project_folder(&path, &new_path)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
fn open_project_in_file_manager(path: String) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut cmd = std::process::Command::new("explorer");
        cmd.arg(&path);
        cmd
    };

    #[cfg(target_os = "macos")]
    let mut command = {
        let mut cmd = std::process::Command::new("open");
        cmd.arg(&path);
        cmd
    };

    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = {
        let mut cmd = std::process::Command::new("xdg-open");
        cmd.arg(&path);
        cmd
    };

    command.spawn().map_err(|e| e.to_string())?;
    Ok(())
}

// ---- archived conversations ----------------------------------------------

#[tauri::command]
async fn archive_project_conversations(
    state: State<'_, AppState>,
    project_path: String,
) -> Result<ArchiveProjectResultDto, String> {
    let archive = Arc::clone(&state.archive);
    run_blocking(move || {
        archive
            .archive_project(&project_path)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn archive_conversation(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<bool, String> {
    let archive = Arc::clone(&state.archive);
    let session_state = Arc::clone(&state.session_state);
    run_blocking(move || {
        let archived = archive
            .archive_session(&session_id)
            .map_err(|e| e.to_string())?;
        if archived {
            session_state
                .clear_session(&session_id)
                .map_err(|e| e.to_string())?;
        }
        Ok(archived)
    })
    .await
}

#[tauri::command]
async fn archive_all_conversations(state: State<'_, AppState>) -> Result<u32, String> {
    let archive = Arc::clone(&state.archive);
    let session_state = Arc::clone(&state.session_state);
    let service = Arc::clone(&state.service);
    run_blocking(move || {
        let sessions = {
            let svc = service.lock().map_err(|e| e.to_string())?;
            svc.list_sessions().map_err(|e| e.to_string())?
        };
        let mut archived_count = 0u32;
        for session in sessions {
            if archive
                .archive_session(&session.id)
                .map_err(|e| e.to_string())?
            {
                session_state
                    .clear_session(&session.id)
                    .map_err(|e| e.to_string())?;
                archived_count += 1;
            }
        }
        Ok(archived_count)
    })
    .await
}

#[tauri::command]
async fn list_archived_conversations(
    state: State<'_, AppState>,
) -> Result<Vec<ArchivedConversationDto>, String> {
    let archive = Arc::clone(&state.archive);
    run_blocking(move || archive.list().map_err(|e| e.to_string())).await
}

#[tauri::command]
async fn unarchive_conversation(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<bool, String> {
    let archive = Arc::clone(&state.archive);
    run_blocking(move || {
        archive
            .unarchive_session(&session_id)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn delete_archived_conversation(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<bool, String> {
    let archive = Arc::clone(&state.archive);
    let session_state = Arc::clone(&state.session_state);
    run_blocking(move || {
        let deleted = archive
            .delete_archived_session(&session_id)
            .map_err(|e| e.to_string())?;
        if deleted {
            session_state
                .purge_session_state(&session_id)
                .map_err(|e| e.to_string())?;
        }
        Ok(deleted)
    })
    .await
}

#[tauri::command]
async fn delete_all_archived_conversations(state: State<'_, AppState>) -> Result<u32, String> {
    let archive = Arc::clone(&state.archive);
    let session_state = Arc::clone(&state.session_state);
    run_blocking(move || {
        let archived = archive.list().map_err(|e| e.to_string())?;
        let deleted = archive.delete_all().map_err(|e| e.to_string())?;
        for session in archived {
            session_state
                .purge_session_state(&session.session_id)
                .map_err(|e| e.to_string())?;
        }
        Ok(deleted)
    })
    .await
}

// ---- terminal (interactive command in the active project) -----------------

#[tauri::command]
fn run_terminal(state: State<'_, AppState>, command: String) -> Result<TerminalResultDto, String> {
    let terminal = state.terminal.clone();
    state
        .rt
        .block_on(async move { terminal.run(&command).await })
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn terminal_cwd(state: State<'_, AppState>) -> String {
    state.terminal.current_dir()
}

#[tauri::command]
fn open_system_terminal(state: State<'_, AppState>) -> Result<String, String> {
    let shell = state.settings.terminal_shell().map_err(|e| e.to_string())?;
    state.terminal.open_system(shell).map_err(|e| e.to_string())
}

#[tauri::command]
async fn local_pty_spawn(
    state: State<'_, AppState>,
    cols: u16,
    rows: u16,
) -> Result<LocalPtyHandle, String> {
    let shell = state.settings.terminal_shell().map_err(|e| e.to_string())?;
    state
        .terminal
        .pty_spawn(shell, cols, rows)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn local_pty_write(
    state: State<'_, AppState>,
    pty_id: String,
    data: String,
) -> Result<(), String> {
    state
        .terminal
        .pty_write(
            &LocalPtyHandle {
                pty_id,
                cols: 0,
                rows: 0,
            },
            data.as_bytes(),
        )
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn local_pty_read(state: State<'_, AppState>, pty_id: String) -> Result<Vec<u8>, String> {
    state
        .terminal
        .pty_read(&LocalPtyHandle {
            pty_id,
            cols: 0,
            rows: 0,
        })
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn local_pty_read_cursor(
    state: State<'_, AppState>,
    pty_id: String,
    after_cursor: u64,
) -> Result<PtyReadChunk, String> {
    state
        .terminal
        .pty_read_with_cursor(
            &LocalPtyHandle {
                pty_id,
                cols: 0,
                rows: 0,
            },
            after_cursor,
        )
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn local_pty_resize(
    state: State<'_, AppState>,
    pty_id: String,
    cols: u16,
    rows: u16,
) -> Result<(), String> {
    state
        .terminal
        .pty_resize(&LocalPtyHandle { pty_id, cols, rows }, cols, rows)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn local_pty_close(state: State<'_, AppState>, pty_id: String) -> Result<(), String> {
    state
        .terminal
        .pty_close(&LocalPtyHandle {
            pty_id,
            cols: 0,
            rows: 0,
        })
        .await
        .map_err(|e| e.to_string())
}

// ---- shared terminal-session protocol (gradual migration) ----------------

fn terminal_backend<'a>(
    state: &'a AppState,
    backend: &str,
) -> Result<&'a dyn TerminalSessionBackend, String> {
    match backend {
        "direct" => Ok(state.terminal_sessions.as_ref()),
        "ssh" => Ok(state.ssh_terminal_sessions.as_ref()),
        _ => Err(format!("Unsupported terminal backend: {backend}")),
    }
}

#[tauri::command]
async fn terminal_session_open(
    state: State<'_, AppState>,
    run_id: String,
    cols: u16,
    rows: u16,
    target: Option<deepagent_terminal::TerminalTarget>,
    cwd: Option<String>,
) -> Result<(TerminalSession, TerminalInputLease), String> {
    let target = target.unwrap_or_default();
    let backend = match &target {
        deepagent_terminal::TerminalTarget::Local => "direct",
        deepagent_terminal::TerminalTarget::Ssh { .. } => "ssh",
    };
    terminal_backend(&state, backend)?
        .open(TerminalOpenRequest {
            target,
            run_id,
            cwd: cwd.unwrap_or_else(|| {
                if backend == "ssh" {
                    String::new()
                } else {
                    state.terminal.current_dir()
                }
            }),
            cols,
            rows,
            initial_holder: TerminalInputHolder::User,
        })
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn coordinator_readiness(
    state: State<'_, AppState>,
) -> Result<deepagent_app_core::CoordinatorReadiness, String> {
    state
        .chat
        .coordinator_readiness()
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn terminal_session_write(
    state: State<'_, AppState>,
    session: TerminalSession,
    lease: TerminalInputLease,
    data: String,
) -> Result<(), String> {
    terminal_backend(&state, &session.backend)?
        .write(&session, &lease, data.as_bytes())
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn terminal_session_renew(
    state: State<'_, AppState>,
    session: TerminalSession,
    lease: TerminalInputLease,
) -> Result<(), String> {
    terminal_backend(&state, &session.backend)?
        .renew(&session, &lease)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn terminal_session_write_bytes(
    state: State<'_, AppState>,
    session: TerminalSession,
    lease: TerminalInputLease,
    data: Vec<u8>,
) -> Result<(), String> {
    if data.len() > 64 * 1024 {
        return Err("Terminal binary input exceeds 64 KiB".into());
    }
    terminal_backend(&state, &session.backend)?
        .write(&session, &lease, &data)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn terminal_session_lock(
    state: State<'_, AppState>,
    session: TerminalSession,
    lease: TerminalInputLease,
    password: String,
    hide_output: bool,
) -> Result<(), String> {
    terminal_backend(&state, &session.backend)?
        .lock(&session, &lease, &password, hide_output)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn terminal_session_unlock(
    state: State<'_, AppState>,
    session: TerminalSession,
    lease: TerminalInputLease,
    password: String,
) -> Result<(), String> {
    terminal_backend(&state, &session.backend)?
        .unlock(&session, &lease, &password)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn terminal_session_lock_status(
    state: State<'_, AppState>,
    session: TerminalSession,
) -> Result<Option<bool>, String> {
    terminal_backend(&state, &session.backend)?
        .lock_status(&session)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn terminal_session_read(
    state: State<'_, AppState>,
    session: TerminalSession,
    after_cursor: u64,
) -> Result<TerminalReadChunk, String> {
    terminal_backend(&state, &session.backend)?
        .read(&session, after_cursor)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn terminal_session_wait(
    state: State<'_, AppState>,
    session: TerminalSession,
    after_revision: u64,
) -> Result<deepagent_terminal::TerminalOutputNotice, String> {
    let mut subscription = terminal_backend(&state, &session.backend)?
        .subscribe_output(&session)
        .await
        .map_err(|error| error.to_string())?;
    // No detached worker, persisted subscription, output copy or global event
    // broadcast. Dropped UI waits expire, while session close wakes them early.
    Ok(subscription
        .wait_after(after_revision, std::time::Duration::from_secs(5))
        .await)
}

#[tauri::command]
fn terminal_session_last_cursor(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<u64, String> {
    if session_id.starts_with("ssh:") {
        return state
            .ssh_terminal_sessions
            .last_cursor(&session_id)
            .map_err(|error| error.to_string());
    }
    state
        .terminal_sessions
        .last_cursor(&session_id)
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn terminal_session_recovery_status(
    state: State<'_, AppState>,
    session: TerminalSession,
) -> Result<TerminalRecoveryStatus, String> {
    match session.backend.as_str() {
        "ssh" => state
            .ssh_terminal_sessions
            .recovery_status(&session)
            .await
            .map_err(|error| error.to_string()),
        "direct" => state
            .terminal_sessions
            .recovery_status(&session)
            .await
            .map_err(|error| error.to_string()),
        backend => Err(format!("Unsupported terminal backend: {backend}")),
    }
}

#[tauri::command]
async fn terminal_session_resize(
    state: State<'_, AppState>,
    session: TerminalSession,
    lease: TerminalInputLease,
    cols: u16,
    rows: u16,
) -> Result<(), String> {
    terminal_backend(&state, &session.backend)?
        .resize(&session, &lease, cols, rows)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn terminal_session_takeover(
    state: State<'_, AppState>,
    session: TerminalSession,
    holder: TerminalInputHolder,
) -> Result<TerminalInputLease, String> {
    terminal_backend(&state, &session.backend)?
        .takeover(&session, holder)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn terminal_session_release(
    state: State<'_, AppState>,
    session: TerminalSession,
    lease: TerminalInputLease,
    next_holder: TerminalInputHolder,
) -> Result<TerminalInputLease, String> {
    terminal_backend(&state, &session.backend)?
        .release(&session, &lease, next_holder)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn terminal_session_close(
    state: State<'_, AppState>,
    session: TerminalSession,
    lease: TerminalInputLease,
) -> Result<(), String> {
    terminal_backend(&state, &session.backend)?
        .close(&session, &lease)
        .await
        .map_err(|error| error.to_string())
}

// ---- ssh (long-lived remote connections) -----------------------------------

use deepagent_ssh::{
    CreateSshConnectionRequest as DtoCreateSshConnectionRequest,
    RemoteBundleRequest as DtoRemoteBundleRequest, RemoteBundleResult as DtoRemoteBundleResult,
    RemoteInstallRequest as DtoRemoteInstallRequest, RemoteInstallResult as DtoRemoteInstallResult,
    RemoteProbeResult as DtoRemoteProbeResult, RemotePushFileRequest as DtoRemotePushFileRequest,
    RemotePushFileResult as DtoRemotePushFileResult,
    RemoteRequireRequest as DtoRemoteRequireRequest, RemoteRequireResult as DtoRemoteRequireResult,
    SshAuthType as DtoSshAuthType, SshConnectionDto as DtoSshConnectionDto,
    SshDirListing as DtoSshDirListing, SshError, SshExecResult as DtoSshExecResult,
    SshFileBinary as DtoSshFileBinary, SshFileContent as DtoSshFileContent,
    SshServiceHandle as DtoSshServiceHandle, SshStatus as DtoSshStatus,
    UpdateSshConnectionRequest as DtoUpdateSshConnectionRequest,
};

fn to_dto_auth_type(t: DtoSshAuthType) -> &'static str {
    match t {
        DtoSshAuthType::Agent => "agent",
        DtoSshAuthType::OpenSshAgent => "openssh_agent",
        DtoSshAuthType::Pageant => "pageant",
        DtoSshAuthType::AutoPublicKey => "auto_public_key",
        DtoSshAuthType::KeyFile => "key_file",
        DtoSshAuthType::KeyContent => "key_content",
        DtoSshAuthType::Password => "password",
        DtoSshAuthType::Chain => "chain",
    }
}

fn to_dto_status(s: DtoSshStatus) -> &'static str {
    match s {
        DtoSshStatus::Disconnected => "disconnected",
        DtoSshStatus::Connecting => "connecting",
        DtoSshStatus::Connected => "connected",
        DtoSshStatus::Error => "error",
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct SshConnectionFrontendDto {
    pub id: String,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub auth_type: &'static str,
    pub agent_fingerprint: Option<String>,
    pub authentication_factors: Vec<deepagent_ssh::SshAuthenticationFactorDto>,
    pub proxy: Option<deepagent_ssh::SshProxyDto>,
    pub jump: Option<deepagent_ssh::SshJumpDto>,
    #[serde(default)]
    pub timing: deepagent_ssh::SshConnectionTiming,
    #[serde(default)]
    pub advanced: deepagent_ssh::SshAdvancedOptions,
    pub key_path: Option<String>,
    pub has_key_content: bool,
    pub certificate_path: Option<String>,
    pub known_hosts_path: Option<String>,
    #[serde(default)]
    pub host_key_policy: deepagent_ssh::SshHostKeyPolicy,
    pub status: &'static str,
    pub last_error: Option<String>,
    pub latency_ms: Option<u64>,
}

impl From<DtoSshConnectionDto> for SshConnectionFrontendDto {
    fn from(dto: DtoSshConnectionDto) -> Self {
        Self {
            id: dto.id,
            name: dto.name,
            host: dto.host,
            port: dto.port,
            username: dto.username,
            auth_type: to_dto_auth_type(dto.auth_type),
            agent_fingerprint: dto.agent_fingerprint,
            authentication_factors: dto.authentication_factors,
            proxy: dto.proxy,
            jump: dto.jump,
            timing: dto.timing,
            advanced: dto.advanced,
            key_path: dto.key_path,
            has_key_content: dto.has_key_content,
            certificate_path: dto.certificate_path,
            known_hosts_path: dto.known_hosts_path,
            host_key_policy: dto.host_key_policy,
            status: to_dto_status(dto.status),
            last_error: dto.last_error,
            latency_ms: dto.latency_ms,
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct SshExecResultFrontend {
    pub exit_code: i32,
    pub stdout: String,
    pub stderr: String,
    pub duration_ms: u64,
}

impl From<DtoSshExecResult> for SshExecResultFrontend {
    fn from(r: DtoSshExecResult) -> Self {
        Self {
            exit_code: r.exit_code,
            stdout: r.stdout,
            stderr: r.stderr,
            duration_ms: r.duration_ms,
        }
    }
}

#[tauri::command]
async fn ssh_inspect_host_trust(
    state: State<'_, AppState>,
    host: String,
    port: u16,
    known_hosts_path: Option<String>,
    connection_id: Option<String>,
) -> Result<deepagent_ssh::SshHostTrustInspection, String> {
    if let Some(id) = connection_id {
        return state
            .ssh
            .inspect_connection_host_trust(&id)
            .await
            .map_err(|error| error.to_string());
    }
    state
        .ssh
        .inspect_host_trust(&host, port, known_hosts_path.as_deref())
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn ssh_list_host_keys(
    state: State<'_, AppState>,
    id: String,
) -> Result<Vec<deepagent_ssh::SshHostKeyRecord>, String> {
    state
        .ssh
        .list_host_keys(&id)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn ssh_import_host_trust(
    state: State<'_, AppState>,
    id: String,
    expected: deepagent_ssh::SshHostTrustInspection,
) -> Result<Vec<deepagent_ssh::SshHostKeyRecord>, String> {
    state
        .ssh
        .import_host_trust(&id, expected)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn ssh_preview_known_hosts_import(
    state: State<'_, AppState>,
    id: String,
) -> Result<deepagent_ssh::SshKnownHostsImportPreview, String> {
    state
        .ssh
        .preview_known_hosts_import(&id)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn ssh_import_known_hosts(
    state: State<'_, AppState>,
    id: String,
    expected: deepagent_ssh::SshKnownHostsImportPreview,
) -> Result<deepagent_ssh::SshKnownHostsImportResult, String> {
    state
        .ssh
        .import_known_hosts(&id, expected)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn ssh_revoke_host_key(
    state: State<'_, AppState>,
    id: String,
    fingerprint: String,
) -> Result<(), String> {
    state
        .ssh
        .revoke_host_key(&id, &fingerprint)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn ssh_begin_host_key_rotation(
    state: State<'_, AppState>,
    id: String,
) -> Result<deepagent_ssh::SshHostKeyRotationPreview, String> {
    state
        .ssh
        .begin_host_key_rotation(&id)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn ssh_host_trust_audit(
    state: State<'_, AppState>,
    id: String,
) -> Result<deepagent_ssh::SshHostTrustAudit, String> {
    state
        .ssh
        .host_trust_audit(&id)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn ssh_confirm_host_key_rotation(
    state: State<'_, AppState>,
    id: String,
    attempt_id: String,
    challenge_id: String,
) -> Result<deepagent_ssh::SshHostKeyRotationResult, String> {
    state
        .ssh
        .confirm_host_key_rotation(&id, &attempt_id, &challenge_id)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn ssh_preview_agent_identity(
    request: deepagent_ssh::SshAgentAddRequest,
) -> Result<deepagent_ssh::SshAgentIdentity, String> {
    deepagent_ssh::preview_agent_identity(request)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn ssh_add_agent_identity(
    request: deepagent_ssh::SshAgentAddRequest,
) -> Result<deepagent_ssh::SshAgentAddResult, String> {
    deepagent_ssh::add_ssh_agent_identity(request)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn ssh_probe_x11(options: deepagent_ssh::SshX11Options) -> deepagent_ssh::SshX11Probe {
    deepagent_ssh::probe_x11(options).await
}

#[tauri::command]
async fn ssh_connection_details(
    state: State<'_, AppState>,
    id: String,
) -> Result<deepagent_ssh::SshConnectionDetails, String> {
    state
        .ssh
        .connection_details(&id)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn ssh_list_forwards(
    state: State<'_, AppState>,
    id: String,
    generation: u64,
) -> Result<Vec<deepagent_ssh::SshForwardTask>, String> {
    state
        .ssh
        .list_forwards(&id, generation)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn ssh_start_forward(
    state: State<'_, AppState>,
    id: String,
    generation: u64,
    request: deepagent_ssh::SshForwardRequest,
) -> Result<deepagent_ssh::SshForwardTask, String> {
    state
        .ssh
        .start_forward(&id, generation, request)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn ssh_stop_forward(
    state: State<'_, AppState>,
    id: String,
    generation: u64,
    task_id: String,
) -> Result<deepagent_ssh::SshForwardTask, String> {
    state
        .ssh
        .stop_forward(&id, generation, &task_id)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn ssh_probe_agent(
    provider: deepagent_ssh::SshAgentProvider,
) -> Vec<deepagent_ssh::SshAgentProbe> {
    deepagent_ssh::probe_ssh_agent(provider).await
}

#[tauri::command]
async fn ssh_discover_default_identities() -> Result<Vec<deepagent_ssh::SshDefaultIdentity>, String>
{
    deepagent_ssh::discover_default_ssh_identities()
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn ssh_preview_config_import(
    path: Option<String>,
    alias: Option<String>,
    overrides: deepagent_ssh::SshConfigOverrides,
) -> Result<deepagent_ssh::SshConfigImportPreview, String> {
    deepagent_ssh::preview_ssh_config(path, alias, overrides)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn ssh_list_connections(
    state: State<'_, AppState>,
) -> Result<Vec<SshConnectionFrontendDto>, String> {
    let ssh = state.ssh.clone();
    let list = ssh.list_connections().await;
    Ok(list.into_iter().map(Into::into).collect())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn ssh_create_connection(
    state: State<'_, AppState>,
    name: String,
    host: String,
    port: u16,
    username: String,
    auth_type: String,
    agent_fingerprint: Option<String>,
    authentication_factors: Option<Vec<deepagent_ssh::SshAuthenticationFactorRequest>>,
    proxy: Option<deepagent_ssh::SshProxyRequest>,
    jump: Option<deepagent_ssh::SshJumpRequest>,
    timing: Option<deepagent_ssh::SshConnectionTiming>,
    advanced: Option<deepagent_ssh::SshAdvancedOptions>,
    key_path: Option<String>,
    key_content: Option<String>,
    certificate_path: Option<String>,
    password: Option<String>,
    known_hosts_path: Option<String>,
    host_key_policy: Option<deepagent_ssh::SshHostKeyPolicy>,
) -> Result<SshConnectionFrontendDto, String> {
    let ssh = state.ssh.clone();
    let auth: DtoSshAuthType = serde_json::from_value(serde_json::Value::String(auth_type))
        .map_err(|error| format!("Invalid SSH authentication method: {error}"))?;
    ssh.create_connection(DtoCreateSshConnectionRequest {
        advanced: advanced.unwrap_or_default(),
        name,
        host,
        port,
        username,
        auth_type: auth,
        agent_fingerprint,
        authentication_factors,
        proxy,
        jump,
        timing: timing.unwrap_or_default(),
        key_path,
        key_content,
        certificate_path,
        password,
        known_hosts_path,
        host_key_policy: host_key_policy.unwrap_or_default(),
    })
    .await
    .map(Into::into)
    .map_err(|e| e.to_string())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn ssh_update_connection(
    state: State<'_, AppState>,
    id: String,
    name: String,
    host: String,
    port: u16,
    username: String,
    auth_type: String,
    agent_fingerprint: Option<String>,
    authentication_factors: Option<Vec<deepagent_ssh::SshAuthenticationFactorRequest>>,
    proxy: Option<deepagent_ssh::SshProxyRequest>,
    jump: Option<deepagent_ssh::SshJumpRequest>,
    timing: Option<deepagent_ssh::SshConnectionTiming>,
    advanced: Option<deepagent_ssh::SshAdvancedOptions>,
    key_path: Option<String>,
    key_content: Option<String>,
    certificate_path: Option<String>,
    password: Option<String>,
    known_hosts_path: Option<String>,
    host_key_policy: Option<deepagent_ssh::SshHostKeyPolicy>,
) -> Result<SshConnectionFrontendDto, String> {
    let ssh = state.ssh.clone();
    let auth: DtoSshAuthType = serde_json::from_value(serde_json::Value::String(auth_type))
        .map_err(|error| format!("Invalid SSH authentication method: {error}"))?;
    ssh.update_connection(DtoUpdateSshConnectionRequest {
        advanced,
        id,
        name,
        host,
        port,
        username,
        auth_type: auth,
        agent_fingerprint,
        authentication_factors,
        proxy,
        jump,
        timing,
        key_path,
        key_content,
        certificate_path,
        password,
        known_hosts_path,
        host_key_policy,
    })
    .await
    .map(Into::into)
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn ssh_remove_connection(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let ssh = state.ssh.clone();
    ssh.remove_connection(&id).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn ssh_connect(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let ssh = state.ssh.clone();
    ssh.connect(&id)
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn ssh_disconnect(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let ssh = state.ssh.clone();
    ssh.disconnect(&id).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn ssh_begin_connection(
    state: State<'_, AppState>,
    id: String,
) -> Result<deepagent_ssh::SshConnectionAttempt, String> {
    state
        .ssh
        .begin_connection(&id)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn ssh_respond_host_key(
    state: State<'_, AppState>,
    id: String,
    attempt_id: String,
    challenge_id: String,
    decision: deepagent_ssh::SshHostKeyDecision,
) -> Result<deepagent_ssh::SshConnectionAttempt, String> {
    state
        .ssh
        .respond_host_key(&id, &attempt_id, &challenge_id, decision)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn ssh_cancel_host_key(
    state: State<'_, AppState>,
    id: String,
    attempt_id: String,
    challenge_id: String,
) -> Result<(), String> {
    state
        .ssh
        .cancel_host_key(&id, &attempt_id, &challenge_id)
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn ssh_respond_keyboard_interactive(
    state: State<'_, AppState>,
    id: String,
    attempt_id: String,
    challenge_id: String,
    responses: Vec<String>,
) -> Result<deepagent_ssh::SshConnectionAttempt, String> {
    state
        .ssh
        .respond_keyboard_interactive(&id, &attempt_id, &challenge_id, responses)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn ssh_cancel_connection_attempt(
    state: State<'_, AppState>,
    id: String,
    attempt_id: String,
    challenge_id: String,
) -> Result<(), String> {
    state
        .ssh
        .cancel_connection_attempt(&id, &attempt_id, &challenge_id)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn ssh_status(
    state: State<'_, AppState>,
    id: String,
) -> Result<SshConnectionFrontendDto, String> {
    let ssh = state.ssh.clone();
    let snap = ssh.status(&id).await.map_err(|e: SshError| e.to_string())?;
    let configs = ssh.list_connections().await;
    let cfg = configs
        .into_iter()
        .find(|c| c.id == id)
        .ok_or_else(|| format!("SSH connection not found: {id}"))?;
    let mut frontend = SshConnectionFrontendDto::from(cfg);
    frontend.status = to_dto_status(snap.status);
    frontend.last_error = snap.last_error;
    frontend.latency_ms = snap.latency_ms;
    Ok(frontend)
}

#[tauri::command]
async fn ssh_test_connection(
    state: State<'_, AppState>,
    id: String,
) -> Result<SshTestResultFrontend, String> {
    let ssh = state.ssh.clone();
    let configs = ssh.list_connections().await;
    let cfg = configs
        .into_iter()
        .find(|c| c.id == id)
        .ok_or_else(|| format!("SSH connection not found: {id}"))?;
    let result = ssh
        .test_connection(&cfg)
        .await
        .map_err(|e: SshError| e.to_string())?;
    Ok(SshTestResultFrontend {
        ok: result.ok,
        latency_ms: result.latency_ms,
        banner: result.banner,
        error: result.error,
    })
}

#[derive(Debug, Serialize, Deserialize)]
struct SshTestResultFrontend {
    ok: bool,
    latency_ms: Option<u64>,
    banner: Option<String>,
    error: Option<String>,
}

#[derive(Debug, Serialize, Deserialize)]
struct SshPtyHandleFrontend {
    connection_id: String,
    token: String,
    cols: u16,
    rows: u16,
}

#[tauri::command]
async fn ssh_exec(
    state: State<'_, AppState>,
    connection_id: String,
    command: String,
) -> Result<SshExecResultFrontend, String> {
    let ssh = state.ssh.clone();
    let handle = DtoSshServiceHandle {
        connection_id: connection_id.clone(),
        token: connection_id.clone(),
        cols: 80,
        rows: 24,
        connection_generation: None,
    };
    ssh.exec(&handle, &command)
        .await
        .map(Into::into)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn ssh_list_dir(
    state: State<'_, AppState>,
    connection_id: String,
    path: String,
) -> Result<DtoSshDirListing, String> {
    let ssh = state.ssh.clone();
    let handle = DtoSshServiceHandle {
        connection_id: connection_id.clone(),
        token: connection_id.clone(),
        cols: 80,
        rows: 24,
        connection_generation: None,
    };
    ssh.list_dir(&handle, &path)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn file_chmod_preview(
    state: State<'_, AppState>,
    connection_id: String,
    path: String,
    mode: u32,
    recursive: bool,
) -> Result<deepagent_ssh::RemoteChmodPreview, String> {
    state
        .ssh
        .preview_chmod(
            &connection_id,
            &path,
            mode,
            recursive,
            deepagent_ssh::DirectoryWalkLimits::default(),
            tokio_util::sync::CancellationToken::new(),
        )
        .await
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn file_copy_preview(
    state: State<'_, AppState>,
    spec: deepagent_ssh::ServerCopySpec,
) -> Result<deepagent_ssh::ServerCopyPreview, String> {
    state
        .ssh
        .preview_server_copy(spec, tokio_util::sync::CancellationToken::new())
        .await
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn file_copy_probe(
    state: State<'_, AppState>,
    source_id: String,
    destination_id: String,
) -> Result<deepagent_ssh::DirectCopyProbe, String> {
    Ok(state
        .ssh
        .probe_direct_copy(
            &source_id,
            &destination_id,
            tokio_util::sync::CancellationToken::new(),
        )
        .await)
}
#[tauri::command]
async fn file_archive_preview(
    state: State<'_, AppState>,
    spec: deepagent_ssh::ArchiveSpec,
) -> Result<deepagent_ssh::ArchivePreview, String> {
    state
        .ssh
        .preview_archive(spec, tokio_util::sync::CancellationToken::new())
        .await
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn file_operation_submit(
    state: State<'_, AppState>,
    operation: deepagent_app_core::file_operations::WorkbenchOperation,
) -> Result<deepagent_app_core::file_transfer_service::TransferTask, String> {
    state
        .transfers
        .submit_operation(operation)
        .await
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn file_editor_open(
    state: State<'_, AppState>,
    request: deepagent_app_core::external_editor::EditorOpenRequest,
) -> Result<deepagent_app_core::external_editor::EditorSession, String> {
    state.external_editor.open(request).await
}
#[tauri::command]
async fn file_editor_list(
    state: State<'_, AppState>,
) -> Result<Vec<deepagent_app_core::external_editor::EditorSession>, String> {
    Ok(state.external_editor.list().await)
}
#[tauri::command]
async fn file_editor_resolve(
    state: State<'_, AppState>,
    id: String,
    action: String,
    path: Option<String>,
) -> Result<deepagent_app_core::external_editor::EditorSession, String> {
    state.external_editor.resolve(&id, &action, path).await
}

#[cfg(any(windows, test))]
fn drive_roots(mask: u32) -> Vec<String> {
    (b'A'..=b'Z')
        .filter(|letter| mask & (1 << (letter - b'A')) != 0)
        .map(|letter| format!("{}:\\", letter as char))
        .collect()
}

#[test]
fn file_panel_drive_roots_are_absolute_and_skip_missing_letters() {
    assert_eq!(drive_roots(0x02000005), ["A:\\", "C:\\", "Z:\\"]);
    assert!(drive_roots(0).is_empty());
}

#[derive(serde::Serialize)]
struct FilePanelRoots {
    roots: Vec<String>,
    desktop: Option<std::path::PathBuf>,
    home: Option<std::path::PathBuf>,
}

#[tauri::command]
async fn file_panel_roots(window: tauri::Webview) -> Result<FilePanelRoots, String> {
    desktop_preferences::require_desktop(&window)?;
    #[cfg(windows)]
    let roots = {
        // No pointers or buffers. Reading the drive mask does not probe each volume.
        let mask = unsafe { windows_sys::Win32::Storage::FileSystem::GetLogicalDrives() };
        if mask == 0 {
            return Err(std::io::Error::last_os_error().to_string());
        }
        drive_roots(mask)
    };
    #[cfg(not(windows))]
    let roots = vec!["/".to_string()];
    Ok(FilePanelRoots {
        roots,
        desktop: window.path().desktop_dir().ok(),
        home: window.path().home_dir().ok(),
    })
}

#[tauri::command]
async fn file_panel_list(
    state: State<'_, AppState>,
    endpoint: deepagent_app_core::file_workspace::FileEndpoint,
    path: String,
) -> Result<deepagent_app_core::file_workspace::FilePanelListing, String> {
    deepagent_app_core::file_workspace::list_endpoint(&state.ssh, endpoint, path)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn ssh_read_file(
    state: State<'_, AppState>,
    connection_id: String,
    path: String,
) -> Result<DtoSshFileContent, String> {
    let ssh = state.ssh.clone();
    let handle = DtoSshServiceHandle {
        connection_id: connection_id.clone(),
        token: connection_id.clone(),
        cols: 80,
        rows: 24,
        connection_generation: None,
    };
    ssh.read_file(&handle, &path)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn ssh_file_metadata(
    state: State<'_, AppState>,
    connection_id: String,
    path: String,
    follow_symlinks: Option<bool>,
) -> Result<deepagent_ssh::RemoteFileMetadata, String> {
    state
        .ssh
        .file_metadata(
            &ssh_handle(&connection_id),
            &path,
            follow_symlinks.unwrap_or(false),
        )
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn remote_transfer_submit(
    state: State<'_, AppState>,
    request: deepagent_app_core::file_transfer_service::TransferRequest,
    detect_local_kind: Option<bool>,
) -> Result<deepagent_app_core::file_transfer_service::TransferTask, String> {
    if detect_local_kind.unwrap_or(false) {
        state.transfers.submit_detected_upload(request).await
    } else {
        state.transfers.submit(request).await
    }
    .map_err(|error| error.to_string())
}
#[tauri::command]
async fn remote_transfer_snapshot(
    state: State<'_, AppState>,
) -> Result<Vec<deepagent_app_core::file_transfer_service::TransferTask>, String> {
    state.transfers.snapshot().await.map_err(|e| e.to_string())
}
#[tauri::command]
async fn remote_transfer_watch(
    state: State<'_, AppState>,
    after_revision: Option<String>,
) -> Result<deepagent_app_core::file_transfer_service::TransferSnapshot, String> {
    if after_revision
        .as_ref()
        .is_some_and(|cursor| cursor.len() > 128)
    {
        return Err("invalid transfer watch cursor".into());
    }
    state
        .transfers
        .watch(after_revision.as_deref(), std::time::Duration::from_secs(5))
        .await
        .map_err(|error| error.to_string())
}
#[tauri::command]
async fn remote_transfer_cancel(
    state: State<'_, AppState>,
    id: String,
) -> Result<deepagent_app_core::file_transfer_service::TransferTask, String> {
    state.transfers.cancel(&id).await.map_err(|e| e.to_string())
}
#[tauri::command]
async fn remote_transfer_resolve_file_conflict(
    state: State<'_, AppState>,
    id: String,
    response: deepagent_app_core::file_transfer_service::FileConflictResponse,
) -> Result<deepagent_app_core::file_transfer_service::TransferTask, String> {
    state
        .transfers
        .resolve_file_conflict(&id, response)
        .await
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn remote_transfer_resolve_directory_conflict(
    state: State<'_, AppState>,
    id: String,
    response: deepagent_app_core::file_transfer_service::DirectoryConflictResponse,
) -> Result<deepagent_app_core::file_transfer_service::TransferTask, String> {
    state
        .transfers
        .resolve_directory_conflict(&id, response)
        .await
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn remote_transfer_retry(
    state: State<'_, AppState>,
    id: String,
    conflict: deepagent_ssh::FileConflictPolicy,
    directory_conflict: Option<deepagent_ssh::DirectoryConflictPolicy>,
) -> Result<deepagent_app_core::file_transfer_service::TransferTask, String> {
    state
        .transfers
        .retry_with_policies(&id, conflict, directory_conflict)
        .await
        .map_err(|e| e.to_string())
}
#[tauri::command]
async fn remote_transfer_clear(state: State<'_, AppState>) -> Result<(), String> {
    state
        .transfers
        .clear_finished()
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn ssh_realpath(
    state: State<'_, AppState>,
    connection_id: String,
    path: String,
) -> Result<deepagent_ssh::RemoteRealpath, String> {
    state
        .ssh
        .realpath(&ssh_handle(&connection_id), &path)
        .await
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn ssh_read_file_base64(
    state: State<'_, AppState>,
    connection_id: String,
    path: String,
) -> Result<DtoSshFileBinary, String> {
    let ssh = state.ssh.clone();
    let handle = DtoSshServiceHandle {
        connection_id: connection_id.clone(),
        token: connection_id.clone(),
        cols: 80,
        rows: 24,
        connection_generation: None,
    };
    ssh.read_file_binary(&handle, &path)
        .await
        .map_err(|e| e.to_string())
}

fn ssh_handle(connection_id: &str) -> DtoSshServiceHandle {
    DtoSshServiceHandle {
        connection_id: connection_id.to_owned(),
        token: connection_id.to_owned(),
        cols: 80,
        rows: 24,
        connection_generation: None,
    }
}

#[tauri::command]
async fn ssh_create_dir(
    state: State<'_, AppState>,
    connection_id: String,
    path: String,
) -> Result<(), String> {
    state
        .ssh
        .create_dir(&ssh_handle(&connection_id), &path)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn ssh_create_file(
    state: State<'_, AppState>,
    connection_id: String,
    path: String,
) -> Result<(), String> {
    state
        .ssh
        .create_file(&ssh_handle(&connection_id), &path)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn ssh_rename_path(
    state: State<'_, AppState>,
    connection_id: String,
    old_path: String,
    new_path: String,
) -> Result<(), String> {
    state
        .ssh
        .rename_path(&ssh_handle(&connection_id), &old_path, &new_path)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn ssh_remove_path(
    state: State<'_, AppState>,
    connection_id: String,
    path: String,
) -> Result<(), String> {
    state
        .ssh
        .remove_path(&ssh_handle(&connection_id), &path)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn ssh_remote_probe(
    state: State<'_, AppState>,
    connection_id: String,
    force_refresh: Option<bool>,
) -> Result<DtoRemoteProbeResult, String> {
    let ssh = state.ssh.clone();
    ssh.remote_probe(&connection_id, force_refresh.unwrap_or(false))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn ssh_push_file(
    state: State<'_, AppState>,
    connection_id: String,
    request: DtoRemotePushFileRequest,
) -> Result<DtoRemotePushFileResult, String> {
    let ssh = state.ssh.clone();
    ssh.remote_push_file(&connection_id, request)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn ssh_push_bundle(
    state: State<'_, AppState>,
    connection_id: String,
    request: DtoRemoteBundleRequest,
) -> Result<DtoRemoteBundleResult, String> {
    let ssh = state.ssh.clone();
    ssh.remote_push_bundle(&connection_id, request)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn ssh_remote_require(
    state: State<'_, AppState>,
    connection_id: String,
    request: DtoRemoteRequireRequest,
) -> Result<DtoRemoteRequireResult, String> {
    let ssh = state.ssh.clone();
    ssh.remote_require(&connection_id, request)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn ssh_remote_install(
    state: State<'_, AppState>,
    connection_id: String,
    request: DtoRemoteInstallRequest,
) -> Result<DtoRemoteInstallResult, String> {
    let ssh = state.ssh.clone();
    ssh.remote_install(&connection_id, request)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn ssh_pty_spawn(
    state: State<'_, AppState>,
    connection_id: String,
    cols: u16,
    rows: u16,
) -> Result<SshPtyHandleFrontend, String> {
    let ssh = state.ssh.clone();
    let handle = DtoSshServiceHandle {
        connection_id: connection_id.clone(),
        token: connection_id.clone(),
        cols,
        rows,
        connection_generation: None,
    };
    ssh.pty_spawn(&handle, cols, rows)
        .await
        .map(|h| SshPtyHandleFrontend {
            connection_id: h.connection_id,
            token: h.token,
            cols: h.cols,
            rows: h.rows,
        })
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn ssh_pty_write(
    state: State<'_, AppState>,
    connection_id: String,
    data: String,
) -> Result<(), String> {
    let ssh = state.ssh.clone();
    let handle = DtoSshServiceHandle {
        connection_id: connection_id.clone(),
        token: connection_id.clone(),
        cols: 80,
        rows: 24,
        connection_generation: None,
    };
    ssh.pty_write(&handle, data.as_bytes())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn ssh_pty_read(
    state: State<'_, AppState>,
    connection_id: String,
) -> Result<Vec<u8>, String> {
    let ssh = state.ssh.clone();
    let handle = DtoSshServiceHandle {
        connection_id: connection_id.clone(),
        token: connection_id.clone(),
        cols: 80,
        rows: 24,
        connection_generation: None,
    };
    ssh.pty_read(&handle).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn ssh_pty_resize(
    state: State<'_, AppState>,
    connection_id: String,
    cols: u16,
    rows: u16,
) -> Result<(), String> {
    let ssh = state.ssh.clone();
    let handle = DtoSshServiceHandle {
        connection_id: connection_id.clone(),
        token: connection_id.clone(),
        cols,
        rows,
        connection_generation: None,
    };
    ssh.pty_resize(&handle, cols, rows)
        .await
        .map_err(|e| e.to_string())
}

// ---- git (read-only project/worktree state for the Git Workbench) ---------

#[tauri::command]
async fn git_project_status(
    state: State<'_, AppState>,
    path: String,
) -> Result<GitProjectStatusDto, String> {
    let git = Arc::clone(&state.git);
    run_blocking(move || git.project_status(&path).map_err(|e| e.to_string())).await
}

#[tauri::command]
async fn git_projects_status(
    state: State<'_, AppState>,
    paths: Option<Vec<String>>,
) -> Result<Vec<GitProjectStatusDto>, String> {
    let git = Arc::clone(&state.git);
    run_blocking(move || git.projects_status(paths).map_err(|e| e.to_string())).await
}

#[tauri::command]
async fn git_branch_list(
    state: State<'_, AppState>,
    path: String,
) -> Result<Vec<GitBranchDto>, String> {
    let git = Arc::clone(&state.git);
    run_blocking(move || git.branch_list(&path).map_err(|e| e.to_string())).await
}

#[tauri::command]
async fn git_checkout_branch(
    state: State<'_, AppState>,
    path: String,
    branch: String,
) -> Result<GitOperationResultDto, String> {
    let git = Arc::clone(&state.git);
    run_blocking(move || {
        git.checkout_branch(&path, &branch)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn git_create_branch(
    state: State<'_, AppState>,
    path: String,
    name: String,
    start_point: Option<String>,
) -> Result<GitOperationResultDto, String> {
    let git = Arc::clone(&state.git);
    run_blocking(move || {
        git.create_branch(&path, &name, start_point.as_deref())
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn git_changes(state: State<'_, AppState>, path: String) -> Result<GitChangesDto, String> {
    let git = Arc::clone(&state.git);
    run_blocking(move || git.changes(&path).map_err(|e| e.to_string())).await
}

#[tauri::command]
async fn git_diff(
    state: State<'_, AppState>,
    path: String,
    file_path: String,
    staged: bool,
    whole_worktree: Option<bool>,
) -> Result<GitDiffDto, String> {
    let git = Arc::clone(&state.git);
    run_blocking(move || {
        if whole_worktree.unwrap_or(false) {
            git.worktree_diff(&path, &file_path)
        } else {
            git.diff(&path, &file_path, staged)
        }
        .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn workspace_change_turns(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<Vec<deepagent_app_core::service::workspace_changes::WorkspaceChangeTurn>, String> {
    let service = state.service.lock().map_err(|e| e.to_string())?.clone();
    run_blocking(move || {
        service
            .workspace_change_turns(&session_id)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn workspace_change_diff(
    state: State<'_, AppState>,
    session_id: String,
    checkpoint_id: String,
    file_path: String,
) -> Result<deepagent_app_core::service::workspace_changes::CheckpointReviewDiff, String> {
    let service = state.service.lock().map_err(|e| e.to_string())?.clone();
    run_blocking(move || {
        service
            .workspace_change_diff(&session_id, &checkpoint_id, &file_path)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn workspace_change_undo(
    state: State<'_, AppState>,
    session_id: String,
    run_id: String,
) -> Result<deepagent_app_core::service::workspace_changes::WorkspaceChangeTurn, String> {
    let service = state.service.lock().map_err(|e| e.to_string())?.clone();
    run_blocking(move || {
        service
            .workspace_change_undo(&session_id, &run_id)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn git_log(
    state: State<'_, AppState>,
    path: String,
    limit: Option<u32>,
) -> Result<Vec<GitLogEntryDto>, String> {
    let git = Arc::clone(&state.git);
    run_blocking(move || git.log(&path, limit).map_err(|e| e.to_string())).await
}

#[tauri::command]
async fn git_commit_diff(
    state: State<'_, AppState>,
    path: String,
    commit: String,
    file_path: String,
) -> Result<GitDiffDto, String> {
    let git = Arc::clone(&state.git);
    run_blocking(move || {
        git.commit_diff(&path, &commit, &file_path)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn git_stage(
    state: State<'_, AppState>,
    path: String,
    files: Vec<String>,
) -> Result<GitOperationResultDto, String> {
    let git = Arc::clone(&state.git);
    run_blocking(move || git.stage(&path, &files).map_err(|e| e.to_string())).await
}

#[tauri::command]
async fn git_unstage(
    state: State<'_, AppState>,
    path: String,
    files: Vec<String>,
) -> Result<GitOperationResultDto, String> {
    let git = Arc::clone(&state.git);
    run_blocking(move || git.unstage(&path, &files).map_err(|e| e.to_string())).await
}

#[tauri::command]
async fn git_apply_hunk(
    state: State<'_, AppState>,
    path: String,
    file_path: String,
    patch: String,
    staged: bool,
) -> Result<GitOperationResultDto, String> {
    let git = Arc::clone(&state.git);
    run_blocking(move || {
        git.apply_hunk(&path, &file_path, &patch, staged)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn git_commit(
    state: State<'_, AppState>,
    path: String,
    message: String,
    files: Option<Vec<String>>,
) -> Result<GitOperationResultDto, String> {
    let git = Arc::clone(&state.git);
    run_blocking(move || {
        git.commit(&path, &message, files.as_deref())
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn git_commit_message_draft(
    state: State<'_, AppState>,
    path: String,
    instructions: Option<String>,
) -> Result<GitCommitMessageDraftDto, String> {
    let git = Arc::clone(&state.git);
    let draft =
        run_blocking(move || git.commit_message_draft(&path).map_err(|e| e.to_string())).await?;
    git_preferences::apply_instructions(&state.chat, draft, instructions.as_deref()).await
}

#[tauri::command]
async fn git_push_preview(
    state: State<'_, AppState>,
    path: String,
) -> Result<GitPushPreviewDto, String> {
    let git = Arc::clone(&state.git);
    run_blocking(move || git.push_preview(&path).map_err(|e| e.to_string())).await
}

#[tauri::command]
async fn git_push_risk_scan(
    state: State<'_, AppState>,
    path: String,
) -> Result<GitPushRiskScanDto, String> {
    let git = Arc::clone(&state.git);
    run_blocking(move || git.push_risk_scan(&path).map_err(|e| e.to_string())).await
}

#[tauri::command]
async fn git_push(
    state: State<'_, AppState>,
    path: String,
    remote: Option<String>,
    branch: Option<String>,
) -> Result<GitOperationResultDto, String> {
    let git = Arc::clone(&state.git);
    run_blocking(move || {
        git.push(&path, remote.as_deref(), branch.as_deref())
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn git_fetch(
    state: State<'_, AppState>,
    path: String,
    all: bool,
) -> Result<GitOperationResultDto, String> {
    let git = Arc::clone(&state.git);
    run_blocking(move || git.fetch(&path, all).map_err(|e| e.to_string())).await
}

#[tauri::command]
async fn git_pull_update(
    state: State<'_, AppState>,
    path: String,
) -> Result<GitOperationResultDto, String> {
    let git = Arc::clone(&state.git);
    run_blocking(move || git.pull_update(&path).map_err(|e| e.to_string())).await
}

#[tauri::command]
async fn git_worktrees(
    state: State<'_, AppState>,
    path: String,
) -> Result<Vec<GitWorktreeDto>, String> {
    let git = Arc::clone(&state.git);
    run_blocking(move || git.worktrees(&path).map_err(|e| e.to_string())).await
}

/// §6.2 trust: current trust status for a project path (trusted + whether
/// enforcement is active).
#[tauri::command]
fn project_trust_status(
    state: State<'_, AppState>,
    path: String,
) -> Result<ProjectTrustDto, String> {
    Ok(state.trust.status(std::path::Path::new(&path)))
}

/// §6.2 trust: grant or revoke trust for a project path; returns the new status.
#[tauri::command]
fn set_project_trust(
    state: State<'_, AppState>,
    path: String,
    trusted: bool,
) -> Result<ProjectTrustDto, String> {
    state
        .trust
        .set_and_status(std::path::Path::new(&path), trusted)
        .map_err(|e| e.to_string())
}

/// §6.2 trust: list all explicitly-trusted project roots (for the revoke UI).
#[tauri::command]
fn list_trusted_projects(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    Ok(state.trust.list_trusted())
}

#[tauri::command]
async fn git_compare_refs(
    state: State<'_, AppState>,
    path: String,
    base_ref: String,
    target_ref: String,
) -> Result<GitRefCompareDto, String> {
    let git = Arc::clone(&state.git);
    run_blocking(move || {
        git.compare_refs(&path, &base_ref, &target_ref)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn git_ref_diff(
    state: State<'_, AppState>,
    path: String,
    base_ref: String,
    target_ref: String,
    file_path: Option<String>,
) -> Result<GitDiffDto, String> {
    let git = Arc::clone(&state.git);
    run_blocking(move || {
        git.ref_diff(&path, &base_ref, &target_ref, file_path.as_deref())
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn git_batch_commit_preview(
    state: State<'_, AppState>,
    targets: Vec<String>,
) -> Result<Vec<GitBatchCommitPreviewItemDto>, String> {
    let git = Arc::clone(&state.git);
    run_blocking(move || {
        git.batch_commit_preview(&targets)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn git_batch_commit(
    state: State<'_, AppState>,
    targets: Vec<GitBatchCommitTargetDto>,
    message: String,
    stage_all: bool,
) -> Result<Vec<GitBatchProjectResultDto>, String> {
    let git = Arc::clone(&state.git);
    run_blocking(move || {
        git.batch_commit(&targets, &message, stage_all)
            .map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn git_batch_push(
    state: State<'_, AppState>,
    targets: Vec<String>,
) -> Result<Vec<GitBatchProjectResultDto>, String> {
    let git = Arc::clone(&state.git);
    run_blocking(move || git.batch_push(&targets).map_err(|e| e.to_string())).await
}

#[tauri::command]
async fn git_batch_commit_and_push(
    state: State<'_, AppState>,
    targets: Vec<GitBatchCommitTargetDto>,
    message: String,
    stage_all: bool,
) -> Result<Vec<GitBatchProjectResultDto>, String> {
    let git = Arc::clone(&state.git);
    run_blocking(move || {
        git.batch_commit_and_push(&targets, &message, stage_all)
            .map_err(|e| e.to_string())
    })
    .await
}

// ---- file preview (office-agent: preview office files in the panel) -------

/// Read metadata (name / extension / size / classified kind) for a file.
#[tauri::command]
fn preview_get_metadata(
    state: State<'_, AppState>,
    path: String,
) -> Result<PreviewMetadataDto, String> {
    state.preview.get_metadata(&path).map_err(|e| e.to_string())
}

/// Extract a previewable representation of a file (text / xlsx sheets).
#[tauri::command]
fn preview_extract_text(
    state: State<'_, AppState>,
    path: String,
) -> Result<PreviewResultDto, String> {
    state.preview.extract_text(&path).map_err(|e| e.to_string())
}

/// Open a file for preview — returns the full preview result (metadata +
/// extracted content). The primary entry point the File Preview panel calls.
#[tauri::command]
fn preview_open_file(state: State<'_, AppState>, path: String) -> Result<PreviewResultDto, String> {
    state.preview.extract_text(&path).map_err(|e| e.to_string())
}

/// Read an image file as a base64 `data:` URL so the webview can display it
/// without the asset protocol.
#[tauri::command]
fn preview_read_data_url(state: State<'_, AppState>, path: String) -> Result<String, String> {
    state
        .preview
        .read_data_url(&path)
        .map_err(|e| e.to_string())
}

/// Render PDF pages. Tier C degrades to text extraction (with a note that
/// pdfium is needed for page images); full rasterization is a Tier R upgrade.
#[tauri::command]
fn preview_render_pages(
    state: State<'_, AppState>,
    path: String,
) -> Result<PdfRenderResultDto, String> {
    let out_dir = std::env::temp_dir().join("deepagent-pdf-pages");
    state
        .office
        .render_pdf_pages(&path, &out_dir.to_string_lossy(), 50)
        .map_err(|e| e.to_string())
}

// ---- composer attachments -------------------------------------------------

#[tauri::command]
fn attachment_ingest(
    state: State<'_, AppState>,
    input: AttachmentIngestDto,
) -> Result<AttachmentDto, String> {
    state.attachments.ingest(input).map_err(|e| e.to_string())
}

/// Capture the primary display with the host-native screen API and persist it
/// through the shared attachment store. DAS-Skydive uses this command instead
/// of opening the browser's `getDisplayMedia` picker.
#[tauri::command]
fn skydive_capture_screen(
    window: tauri::Webview,
    state: State<'_, AppState>,
) -> Result<AttachmentDto, String> {
    crate::desktop_preferences::require_desktop(&window)?;
    let (png, _width, _height) =
        deepagent_app_core::capture_primary_monitor_png().map_err(|error| error.to_string())?;
    let data_url = format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(png)
    );
    state
        .attachments
        .ingest(AttachmentIngestDto {
            id: None,
            session_id: Some("skydive-mvp".into()),
            kind: "image".into(),
            name: "skydive-frame.png".into(),
            mime: "image/png".into(),
            source: "picker".into(),
            local_path: None,
            data_url: Some(data_url),
            text: None,
        })
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn attachment_remove(
    state: State<'_, AppState>,
    session_id: Option<String>,
    id: String,
) -> Result<bool, String> {
    state
        .attachments
        .remove(session_id.as_deref(), &id)
        .map_err(|e| e.to_string())
}

// ---- recording (office-agent: microphone capture for the recording panel) -

#[tauri::command]
fn audio_list_input_devices(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    state
        .recording
        .list_input_devices()
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn audio_start_recording(
    state: State<'_, AppState>,
    name: String,
) -> Result<RecordingSessionDto, String> {
    state
        .recording
        .start_recording(&name)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn audio_pause_recording(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<RecordingSessionDto, String> {
    state
        .recording
        .pause_recording(&session_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn audio_resume_recording(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<RecordingSessionDto, String> {
    state
        .recording
        .resume_recording(&session_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn audio_stop_recording(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<RecordingSessionDto, String> {
    state
        .recording
        .stop_recording(&session_id)
        .map_err(|e| e.to_string())
}

fn cleanup_skydive_recording(recording: &RecordingService, session_id: &str, audio_path: &str) {
    let audio = Path::new(audio_path);
    let transcript = audio.with_file_name(format!(
        "{}_转写.json",
        audio.file_stem().unwrap_or_default().to_string_lossy()
    ));
    for file in [audio, transcript.as_path()] {
        if let Err(error) = std::fs::remove_file(file) {
            if error.kind() != std::io::ErrorKind::NotFound {
                eprintln!("[skydive] transient audio cleanup failed: {error}");
            }
        }
    }
    if let Err(error) = recording.forget_finished(session_id) {
        eprintln!("[skydive] transient recording cleanup failed: {error}");
    }
}

#[tauri::command]
fn skydive_voice_start(window: tauri::Webview, state: State<'_, AppState>) -> Result<(), String> {
    crate::desktop_preferences::require_desktop(&window)?;
    let mut active = state
        .skydive_voice_session
        .lock()
        .map_err(|error| error.to_string())?;
    if active.is_some() {
        return Ok(());
    }
    let session = state
        .recording
        .start_recording("skydive-voice")
        .map_err(|error| error.to_string())?;
    *active = Some(session.id);
    Ok(())
}

#[tauri::command]
async fn skydive_voice_stop(
    window: tauri::Webview,
    state: State<'_, AppState>,
) -> Result<String, String> {
    crate::desktop_preferences::require_desktop(&window)?;
    let session_id = state
        .skydive_voice_session
        .lock()
        .map_err(|error| error.to_string())?
        .clone()
        .ok_or_else(|| "DAS-Skydive 当前没有正在录音的会话".to_string())?;
    let session = state
        .recording
        .stop_recording(&session_id)
        .map_err(|error| error.to_string())?;
    let audio_path = session
        .audio_path
        .clone()
        .ok_or_else(|| "DAS-Skydive 录音文件不存在".to_string())?;
    let speech = state.speech.clone();
    let transcription = tauri::async_runtime::spawn_blocking(move || {
        speech
            .transcribe_file_with_prompt(&audio_path, "")
            .map(|segments| {
                segments
                    .into_iter()
                    .map(|segment| segment.text)
                    .collect::<Vec<_>>()
                    .join(" ")
                    .trim()
                    .to_string()
            })
            .map_err(|error| error.to_string())
    })
    .await
    .map_err(|error| error.to_string())
    .and_then(|result| result);
    cleanup_skydive_recording(
        &state.recording,
        &session_id,
        session.audio_path.as_deref().unwrap_or_default(),
    );
    *state
        .skydive_voice_session
        .lock()
        .map_err(|error| error.to_string())? = None;
    transcription
}

#[tauri::command]
fn skydive_voice_cancel(window: tauri::Webview, state: State<'_, AppState>) -> Result<(), String> {
    crate::desktop_preferences::require_desktop(&window)?;
    let session_id = state
        .skydive_voice_session
        .lock()
        .map_err(|error| error.to_string())?
        .clone();
    let Some(session_id) = session_id else {
        return Ok(());
    };
    let session = state
        .recording
        .stop_recording(&session_id)
        .map_err(|error| error.to_string())?;
    if let Some(audio_path) = session.audio_path.as_deref() {
        cleanup_skydive_recording(&state.recording, &session_id, audio_path);
    } else {
        let _ = state.recording.forget_finished(&session_id);
    }
    *state
        .skydive_voice_session
        .lock()
        .map_err(|error| error.to_string())? = None;
    Ok(())
}

// ---- managed runtimes (office-agent: on-demand download into app data) ----

#[tauri::command]
fn runtime_prepare_for_update(app: tauri::AppHandle) -> Result<(), String> {
    let runtime_dir = preferred_runtime_resource_dir(&app);
    std::fs::create_dir_all(&runtime_dir).map_err(|e| {
        format!(
            "create runtime resource dir '{}': {e}",
            runtime_dir.display()
        )
    })?;

    if let Ok(exe) = std::env::current_exe() {
        if let Some(exe_dir) = exe.parent() {
            let legacy_runtime_dir = exe_dir.join("runtimes");
            copy_legacy_runtime_dir(&legacy_runtime_dir, &runtime_dir).map_err(|e| {
                format!(
                    "migrate runtimes from '{}' to '{}': {e}",
                    legacy_runtime_dir.display(),
                    runtime_dir.display()
                )
            })?;
        }
    }

    Ok(())
}

async fn resource_read<T: Send + 'static>(
    app: &tauri::AppHandle,
    event: &'static str,
    read: impl FnOnce(&tauri::AppHandle) -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    let queued = std::time::Instant::now();
    let app = app.clone();
    run_blocking(move || {
        let started = std::time::Instant::now();
        let result = read(&app);
        let elapsed = started.elapsed();
        let _ = app.state::<AppState>().runtime_logs.append(
            NewRuntimeLogEntry::info("performance", event)
                .with_source("desktop-tauri")
                .with_data(serde_json::json!({
                    "queue_ms": started.duration_since(queued).as_millis(),
                    "work_ms": elapsed.as_millis(),
                    "total_ms": queued.elapsed().as_millis(),
                    "ok": result.is_ok(),
                })),
        );
        result
    })
    .await
}

#[tauri::command]
async fn runtime_catalog(app: tauri::AppHandle) -> Result<Vec<RuntimeStatusDto>, String> {
    resource_read(&app, "runtime_catalog", |app| {
        Ok(app.state::<AppState>().runtime.catalog())
    })
    .await
}

#[tauri::command]
async fn runtime_list(
    app: tauri::AppHandle,
    force: Option<bool>,
    cache_only: Option<bool>,
) -> Result<Option<Vec<RuntimeStatusDto>>, String> {
    let cache_only = cache_only.unwrap_or(false);
    let event = if cache_only {
        "runtime_snapshot"
    } else {
        "runtime_list"
    };
    resource_read(&app, event, move |app| {
        Ok(app
            .state::<AppState>()
            .runtime
            .display_list(force.unwrap_or(false), cache_only))
    })
    .await
}

#[tauri::command]
fn runtime_roots(state: State<'_, AppState>) -> Result<RuntimeRootsDto, String> {
    let active_root = state.runtime.install_root().to_string_lossy().into_owned();
    let fallback_roots = state
        .runtime
        .lookup_roots()
        .iter()
        .skip(1)
        .map(|path| path.to_string_lossy().into_owned())
        .collect();
    Ok(RuntimeRootsDto {
        active_root,
        fallback_roots,
    })
}

#[tauri::command]
async fn runtime_migrate_resources(
    state: State<'_, AppState>,
) -> Result<Vec<RuntimeStatusDto>, String> {
    let runtime = state.runtime.clone();
    run_blocking(move || {
        let active_root = runtime.install_root().to_path_buf();
        std::fs::create_dir_all(&active_root)
            .map_err(|e| format!("create active runtime dir '{}': {e}", active_root.display()))?;
        for root in runtime.lookup_roots().iter().skip(1) {
            if root.exists() {
                copy_legacy_runtime_dir(root, &active_root).map_err(|e| {
                    format!(
                        "migrate runtimes from '{}' to '{}': {e}",
                        root.display(),
                        active_root.display()
                    )
                })?;
            }
        }
        runtime
            .display_list(false, false)
            .ok_or_else(|| "runtime scan unavailable".into())
    })
    .await
}

#[tauri::command]
async fn runtime_status(
    state: State<'_, AppState>,
    id: String,
) -> Result<Option<RuntimeStatusDto>, String> {
    let runtime = state.runtime.clone();
    run_blocking(move || Ok(runtime.status(&id))).await
}

#[tauri::command]
async fn runtime_set_default(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let runtime = state.runtime.clone();
    let logs = state.runtime_logs.clone();
    run_blocking(move || {
        runtime.set_default(&id).map_err(|e| e.to_string())?;
        let _ = logs.append(
            NewRuntimeLogEntry::info("runtime", "runtime_default_saved")
                .with_source("desktop-tauri")
                .with_data(serde_json::json!({ "runtime_id": id })),
        );
        Ok(())
    })
    .await?;
    workspace_tools::changed(&state);
    Ok(())
}

/// Download + verify + install a managed runtime, emitting `runtime:progress`
/// events. High-risk (downloads + writes an executable/data file) — the UI
/// requires explicit user consent before calling this.
#[tauri::command]
async fn runtime_install(
    state: State<'_, AppState>,
    app: tauri::AppHandle,
    id: String,
) -> Result<RuntimeStatusDto, String> {
    if id == deepagent_app_core::computer_control::resource::ID {
        state
            .computer_control
            .stop_all()
            .await
            .map_err(|e| e.to_string())?;
    }
    let runtime = state.runtime.clone();
    let progress = workspace_tools::progress(app, id.clone());
    let result = runtime
        .install(&id, progress)
        .await
        .map_err(|e| e.to_string());
    if result.is_ok() && runtime.is_sdk(&id) {
        workspace_tools::changed(&state);
    }
    if id == deepagent_app_core::computer_control::resource::ID {
        let _ = state.computer_control.refresh().await;
    }
    result
}

#[tauri::command]
async fn runtime_cancel(state: State<'_, AppState>, id: String) -> Result<bool, String> {
    state.runtime.cancel(&id).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn runtime_uninstall(state: State<'_, AppState>, id: String) -> Result<bool, String> {
    if id == deepagent_app_core::computer_control::resource::ID {
        state
            .computer_control
            .revoke()
            .await
            .map_err(|e| e.to_string())?;
    }
    let runtime = state.runtime.clone();
    let computer = state.computer_control.clone();
    let is_computer = id == deepagent_app_core::computer_control::resource::ID;
    let workspace = runtime.is_sdk(&id);
    let result = run_blocking(move || runtime.uninstall(&id).map_err(|e| e.to_string())).await;
    if workspace && matches!(result, Ok(true)) {
        workspace_tools::changed(&state);
    }
    if is_computer {
        let _ = computer.refresh().await;
    }
    result
}

// ---- speech (office-agent: transcription + meeting minutes) ---------------

/// Transcribe a recorded WAV to timestamped segments (writes `<stem>_转写.json`).
/// Errors clearly when the model isn't installed or the engine isn't enabled.
#[tauri::command]
async fn speech_transcribe_file(
    state: State<'_, AppState>,
    wav_path: String,
) -> Result<Vec<TranscriptSegmentDto>, String> {
    let speech = state.speech.clone();
    tauri::async_runtime::spawn_blocking(move || {
        speech.transcribe_file(&wav_path).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("speech transcription task failed: {e}"))?
}

#[tauri::command]
async fn speech_export_transcript(wav_path: String, format: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        deepagent_app_core::speech_service::export_transcript_file(&wav_path, &format)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("speech transcript export task failed: {e}"))?
}

/// Whether a speech model is installed (so the UI can decide to prompt a
/// download before transcribing).
#[tauri::command]
fn speech_model_installed(state: State<'_, AppState>) -> Result<bool, String> {
    Ok(state.speech.model_installed())
}

/// Whether the local Sherpa-ONNX sidecar engine is installed.
#[tauri::command]
fn speech_engine_installed(state: State<'_, AppState>) -> Result<bool, String> {
    Ok(state.speech.engine_installed())
}

#[tauri::command]
fn speech_vad_installed(state: State<'_, AppState>) -> Result<bool, String> {
    Ok(state.speech.vad_installed())
}

#[tauri::command]
fn speech_speaker_installed(state: State<'_, AppState>) -> Result<bool, String> {
    Ok(state.speech.speaker_installed())
}

#[tauri::command]
fn speech_speaker_segmentation_installed(state: State<'_, AppState>) -> Result<bool, String> {
    Ok(state.speech.speaker_segmentation_installed())
}

/// Generate a structured Markdown meeting-minutes document from a transcript.
#[tauri::command]
async fn speech_generate_meeting_minutes(
    webview: tauri::Webview,
    state: State<'_, AppState>,
    transcript: String,
    on_delta: Option<tauri::ipc::JavaScriptChannelId>,
) -> Result<String, String> {
    let speech = state.speech.clone();
    let mut channel = on_delta.map(|id| id.channel_on(webview));
    speech
        .generate_meeting_minutes_streaming(&transcript, move |delta| {
            if let Some(stream) = &channel {
                if let Err(error) = stream.send(delta.to_owned()) {
                    eprintln!("meeting minutes preview channel disconnected: {error}");
                    channel = None;
                }
            }
        })
        .await
        .map_err(|e| e.to_string())
}

/// Persist generated meeting minutes with the source transcript.
#[tauri::command]
async fn speech_save_meeting_minutes(
    state: State<'_, AppState>,
    recording_path: String,
    transcript: String,
    markdown: String,
) -> Result<(), String> {
    let speech = state.speech.clone();
    run_blocking(move || {
        speech
            .save_meeting_minutes(&recording_path, &transcript, &markdown)
            .map_err(|error| error.to_string())
    })
    .await
}

// ---- office documents (office-agent: read + generate) ---------------------

/// Read readable text from an office/text file (Tier C, pure Rust).
#[tauri::command]
fn office_read_text(state: State<'_, AppState>, path: String) -> Result<String, String> {
    state.office.read_text(&path).map_err(|e| e.to_string())
}

/// Create a `.docx` from a Markdown source at an explicit path (Tier C).
#[tauri::command]
fn office_create_docx_from_markdown(
    state: State<'_, AppState>,
    markdown: String,
    title: Option<String>,
    out_path: String,
) -> Result<String, String> {
    state
        .office
        .create_docx_from_markdown(&markdown, title.as_deref(), &out_path)
        .map_err(|e| e.to_string())?;
    Ok(out_path)
}

/// Export Markdown meeting-minutes to a `.docx` in the recordings folder,
/// returning the written path. (New-file write — medium risk, no overwrite.)
#[tauri::command]
fn office_export_minutes_docx(
    state: State<'_, AppState>,
    markdown: String,
) -> Result<String, String> {
    let dir = state.recording.recordings_dir().to_path_buf();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let path = dir.join(format!("{stamp}_会议纪要.docx"));
    let out = path.to_string_lossy().into_owned();
    state
        .office
        .create_docx_from_markdown(&markdown, Some("会议纪要"), &out)
        .map_err(|e| e.to_string())?;
    Ok(out)
}

/// Export Markdown meeting-minutes to a `.md` file in the recordings folder.
#[tauri::command]
fn office_export_minutes_markdown(
    state: State<'_, AppState>,
    markdown: String,
) -> Result<String, String> {
    let dir = state.recording.recordings_dir().to_path_buf();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let path = dir.join(format!("{stamp}_会议纪要.md"));
    let out = path.to_string_lossy().into_owned();
    std::fs::write(&path, markdown).map_err(|e| e.to_string())?;
    Ok(out)
}

// ---- mobile device debugging (Android/iOS/Remote Mac) ---------------------

impl AppState {
    async fn mobile(&self) -> &AppMobileService {
        self.mobile_ready
            .get_or_init(|| self.mobile.register_android())
            .await;
        &self.mobile
    }
}

/// Probe all mobile backends and return their status.
#[tauri::command]
async fn mobile_backend_status(
    state: State<'_, AppState>,
) -> Result<Vec<BackendStatusDto>, String> {
    Ok(state.mobile().await.probe_backends().await)
}

/// List all known mobile devices.
#[tauri::command]
async fn mobile_list_devices(state: State<'_, AppState>) -> Result<Vec<DeviceDto>, String> {
    let mobile = state.mobile().await;
    mobile
        .ensure_discovery()
        .await
        .map_err(|error| error.to_string())?;
    Ok(mobile.list_devices().await)
}

/// Get device info by ID.
#[tauri::command]
async fn mobile_device_info(
    state: State<'_, AppState>,
    device_id: String,
) -> Result<DeviceDto, String> {
    state
        .mobile()
        .await
        .device_info(&device_id)
        .await
        .map_err(|e| e.to_string())
}

/// Capture a screenshot from a device.
#[tauri::command]
async fn mobile_screenshot(
    state: State<'_, AppState>,
    device_id: String,
) -> Result<ArtifactRefDto, String> {
    state
        .mobile()
        .await
        .screenshot(&device_id)
        .await
        .map_err(|e| e.to_string())
}

/// Capture a UI snapshot summary from a device.
#[tauri::command]
async fn mobile_ui_snapshot(
    state: State<'_, AppState>,
    device_id: String,
) -> Result<deepagent_mobile_protocol::UiSnapshot, String> {
    state
        .mobile()
        .await
        .ui_snapshot_full(&device_id)
        .await
        .map_err(|e| e.to_string())
}

/// Install an application on a device.
#[tauri::command]
async fn mobile_install_app(
    state: State<'_, AppState>,
    device_id: String,
    artifact_path: String,
) -> Result<(), String> {
    let req = deepagent_mobile_protocol::InstallRequest {
        device_id,
        artifact_path,
    };
    state
        .mobile()
        .await
        .install(&req)
        .await
        .map_err(|e| e.to_string())
}

/// Launch an application on a device.
#[tauri::command]
async fn mobile_launch_app(
    state: State<'_, AppState>,
    device_id: String,
    package: String,
    activity: Option<String>,
) -> Result<(), String> {
    let req = deepagent_mobile_protocol::LaunchRequest {
        device_id,
        package,
        activity,
    };
    state
        .mobile()
        .await
        .launch(&req)
        .await
        .map_err(|e| e.to_string())
}

/// Stop a running application on a device.
#[tauri::command]
async fn mobile_stop_app(
    state: State<'_, AppState>,
    device_id: String,
    package: String,
) -> Result<(), String> {
    let target = deepagent_mobile_protocol::AppTarget { device_id, package };
    state
        .mobile()
        .await
        .terminate(&target)
        .await
        .map_err(|e| e.to_string())
}

/// List available Android Virtual Devices.
#[tauri::command]
async fn mobile_list_avds(
    state: State<'_, AppState>,
) -> Result<Vec<deepagent_mobile_protocol::AvdInfo>, String> {
    state
        .mobile()
        .await
        .list_avds()
        .await
        .map_err(|e| e.to_string())
}

/// Start an Android Emulator.
#[tauri::command]
async fn mobile_start_emulator(
    state: State<'_, AppState>,
    avd_name: String,
    args: Option<Vec<String>>,
    boot_timeout_ms: Option<u64>,
) -> Result<String, String> {
    let req = deepagent_mobile_protocol::StartEmulatorRequest {
        avd_name,
        args: args.unwrap_or_default(),
        boot_timeout_ms: boot_timeout_ms.unwrap_or(60_000),
    };
    state
        .mobile()
        .await
        .start_emulator(&req)
        .await
        .map_err(|e| e.to_string())
}

/// Stop an Android Emulator.
#[tauri::command]
async fn mobile_stop_emulator(state: State<'_, AppState>, serial: String) -> Result<(), String> {
    let req = deepagent_mobile_protocol::StopEmulatorRequest { serial };
    state
        .mobile()
        .await
        .stop_emulator(&req)
        .await
        .map_err(|e| e.to_string())
}

/// Perform a UI action (tap, swipe, text input, etc.) on a device.
#[tauri::command]
async fn mobile_ui_action(
    state: State<'_, AppState>,
    device_id: String,
    snapshot_id: Option<String>,
    action: deepagent_mobile_protocol::InputAction,
) -> Result<deepagent_mobile_protocol::InputResult, String> {
    let req = deepagent_mobile_protocol::InputRequest {
        device_id,
        snapshot_id,
        action,
    };
    state
        .mobile()
        .await
        .input(&req)
        .await
        .map_err(|e| e.to_string())
}

/// Read device logs (logcat / syslog).
#[tauri::command]
async fn mobile_read_logs(
    state: State<'_, AppState>,
    device_id: String,
    max_lines: u32,
    since_ms: Option<u64>,
) -> Result<deepagent_mobile_protocol::LogPage, String> {
    let req = deepagent_mobile_protocol::LogRequest {
        device_id,
        max_lines,
        since_ms,
    };
    state
        .mobile()
        .await
        .read_logs(&req)
        .await
        .map_err(|e| e.to_string())
}

/// Start capturing network traffic for a device.
#[tauri::command]
async fn mobile_start_network_capture(
    state: State<'_, AppState>,
    device_id: String,
) -> Result<(), String> {
    state
        .mobile()
        .await
        .start_network_capture(&device_id)
        .await
        .map_err(|e| e.to_string())
}

/// Stop capturing network traffic for a device.
#[tauri::command]
async fn mobile_stop_network_capture(
    state: State<'_, AppState>,
    device_id: String,
) -> Result<(), String> {
    state
        .mobile()
        .await
        .stop_network_capture(&device_id)
        .await
        .map_err(|e| e.to_string())
}

/// Get captured network records (redacted).
#[tauri::command]
async fn mobile_get_network_records(
    state: State<'_, AppState>,
    device_id: String,
) -> Result<Vec<deepagent_mobile_protocol::NetworkRecord>, String> {
    state
        .mobile()
        .await
        .get_network_records(&device_id)
        .await
        .map_err(|e| e.to_string())
}

/// Extract `zip_path` into `dest`, returning the directory to install from: the
/// single top-level folder if the archive has exactly one, else `dest` itself.
/// Caps for unpacking a user-supplied archive. `prepare_runtime_payload` in
/// `deepagent-app-core` enforces the same budget for bundled runtime payloads;
/// this covers the interactive Zip install and scan paths.
const MAX_ARCHIVE_ENTRIES: usize = 10_000;
const MAX_ARCHIVE_UNCOMPRESSED_BYTES: u64 = 512 * 1024 * 1024;

fn extract_zip(zip_path: &str, dest: &std::path::Path) -> std::io::Result<std::path::PathBuf> {
    extract_zip_limited(
        zip_path,
        dest,
        MAX_ARCHIVE_ENTRIES,
        MAX_ARCHIVE_UNCOMPRESSED_BYTES,
    )
}

fn extract_zip_limited(
    zip_path: &str,
    dest: &std::path::Path,
    max_entries: usize,
    max_uncompressed_bytes: u64,
) -> std::io::Result<std::path::PathBuf> {
    let file = std::fs::File::open(zip_path)?;
    let mut archive = zip::ZipArchive::new(file)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))?;
    if archive.len() > max_entries {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!(
                "archive declares {} entries, exceeding the {max_entries} limit",
                archive.len()
            ),
        ));
    }
    let mut top_levels = std::collections::BTreeSet::new();
    let mut extracted: u64 = 0;
    for i in 0..archive.len() {
        let mut entry = archive
            .by_index(i)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e.to_string()))?;
        let Some(path) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            continue;
        };
        if let Some(first) = path.components().next() {
            top_levels.insert(first.as_os_str().to_string_lossy().into_owned());
        }
        let out = dest.join(&path);
        if entry.is_dir() {
            std::fs::create_dir_all(&out)?;
        } else {
            if let Some(parent) = out.parent() {
                std::fs::create_dir_all(parent)?;
            }
            // Bound by bytes actually written rather than the header's declared
            // size, which a crafted archive can understate. One extra byte is
            // allowed through so exceeding the budget is detected instead of a
            // legitimately sized file being rejected at the exact boundary.
            let budget = max_uncompressed_bytes.saturating_sub(extracted);
            let mut outfile = std::fs::File::create(&out)?;
            let written = std::io::copy(&mut entry.by_ref().take(budget + 1), &mut outfile)?;
            if written > budget {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    format!("archive unpacks beyond the {max_uncompressed_bytes} byte limit"),
                ));
            }
            extracted = extracted.saturating_add(written);
        }
    }
    if top_levels.len() == 1 {
        let only = top_levels.into_iter().next().unwrap();
        let candidate = dest.join(&only);
        if candidate.is_dir() {
            return Ok(candidate);
        }
    }
    Ok(dest.to_path_buf())
}

/// Startup splash gate.
///
/// The opaque `splashscreen` window draws and fills the brand mark while
/// the hidden `main` window loads. The main window is revealed only when both
/// the animation has finished and the main window has painted its first frame,
/// so the user never sees a blank main window or a cut-off animation.
#[derive(Clone)]
struct StartupTimeline {
    started: Arc<std::time::Instant>,
}

impl StartupTimeline {
    fn new() -> Self {
        Self {
            started: Arc::new(std::time::Instant::now()),
        }
    }

    fn mark(&self, phase: &str) {
        eprintln!(
            "[startup] phase={phase} elapsed_ms={}",
            self.started.elapsed().as_millis()
        );
    }
}

struct StartupDeferrals(Mutex<Option<Box<dyn FnOnce() + Send + 'static>>>);

impl StartupDeferrals {
    fn new(task: impl FnOnce() + Send + 'static) -> Self {
        Self(Mutex::new(Some(Box::new(task))))
    }

    fn start(&self) {
        let task = match self.0.lock() {
            Ok(mut task) => task.take(),
            Err(poisoned) => poisoned.into_inner().take(),
        };
        if let Some(task) = task {
            task();
        }
    }
}

#[derive(Default)]
struct SplashGate {
    animation_done: bool,
    frontend_ready: bool,
    finished: bool,
}

/// Upper bound for the splash after setup completes. If either webview fails
/// to report (script error, missing asset), the app still opens.
const SPLASH_FALLBACK: std::time::Duration = std::time::Duration::from_secs(8);

// DWM otherwise scales the two surfaces independently during the handoff,
// even when both WebViews occupy the same maximized work area.
#[cfg(windows)]
fn suppress_startup_transition(window: &tauri::WebviewWindow, suppress: bool) {
    use windows_sys::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_TRANSITIONS_FORCEDISABLED,
    };

    if let Ok(hwnd) = window.hwnd() {
        let value = i32::from(suppress);
        // SAFETY: Tauri owns the HWND. DWM reads the four-byte BOOL synchronously.
        unsafe {
            DwmSetWindowAttribute(
                hwnd.0 as _,
                DWMWA_TRANSITIONS_FORCEDISABLED as u32,
                std::ptr::from_ref(&value).cast(),
                std::mem::size_of_val(&value) as u32,
            );
        }
    }
}

fn finish_splash(app: &tauri::AppHandle) {
    if let Some(deferrals) = app.try_state::<StartupDeferrals>() {
        deferrals.start();
    }
    let gate = app.state::<Mutex<SplashGate>>();
    {
        let mut gate = match gate.lock() {
            Ok(gate) => gate,
            Err(poisoned) => poisoned.into_inner(),
        };
        if gate.finished {
            return;
        }
        gate.finished = true;
    }
    let main = app.get_webview_window("main");
    if let Some(main) = &main {
        #[cfg(windows)]
        suppress_startup_transition(main, true);
        let _ = main.show();
        let _ = main.set_focus();
        app.state::<StartupTimeline>().mark("main_window_revealed");
    }
    if let Some(splash) = app.get_webview_window("splashscreen") {
        #[cfg(windows)]
        suppress_startup_transition(&splash, true);
        let _ = splash.close();
    }
    #[cfg(windows)]
    if let Some(main) = main {
        // Restore ordinary minimize/restore effects once this frame is composited.
        // SAFETY: DwmFlush takes no pointers or handles.
        unsafe { windows_sys::Win32::Graphics::Dwm::DwmFlush() };
        suppress_startup_transition(&main, false);
    }
}

fn show_startup_splash(app: &tauri::AppHandle) -> tauri::Result<()> {
    let Some(splash) = app.get_webview_window("splashscreen") else {
        return Ok(());
    };
    // On Windows the borderless, non-resizable splash can report maximized
    // while retaining its restored origin. Place it before its first show.
    #[cfg(windows)]
    {
        suppress_startup_transition(&splash, true);
        let main = app.get_webview_window("main");
        let target = main.as_ref().unwrap_or(&splash);
        let placement = target.current_monitor().and_then(|monitor| {
            if let Some(monitor) = monitor {
                let work = monitor.work_area();
                splash.set_position(work.position)?;
                splash.set_size(work.size)?;
            }
            Ok(())
        });
        if let Err(error) = placement {
            eprintln!("[startup] failed to fit splash to work area: {error}");
        }
    }
    splash.show()?;
    app.state::<StartupTimeline>().mark("splash_window_shown");
    Ok(())
}

/// Called by the splash (`kind = "animation"`) and by the main window after
/// its first paint (`kind = "ready"`).
#[tauri::command]
fn splash_signal(
    app: tauri::AppHandle,
    window: tauri::WebviewWindow,
    gate: State<'_, Mutex<SplashGate>>,
    kind: String,
) -> Result<(), String> {
    let expected_window = match kind.as_str() {
        "animation" => "splashscreen",
        "ready" => "main",
        other => return Err(format!("unknown splash signal: {other}")),
    };
    // Session windows reuse the same frontend; only the main window gates startup.
    if window.label() != expected_window {
        return Ok(());
    }
    app.state::<StartupTimeline>().mark(match kind.as_str() {
        "animation" => "splash_animation_ready",
        "ready" => "frontend_first_frame",
        _ => "splash_signal",
    });
    if kind == "ready" {
        if let Some(deferrals) = app.try_state::<StartupDeferrals>() {
            deferrals.start();
        }
    }
    let should_finish = {
        let mut gate = gate.lock().map_err(|error| error.to_string())?;
        if gate.finished {
            return Ok(());
        }
        if kind == "animation" {
            gate.animation_done = true;
        } else {
            gate.frontend_ready = true;
        }
        gate.animation_done && gate.frontend_ready
    };
    if should_finish {
        finish_splash(&app);
    }
    Ok(())
}

/// Entry point invoked by `main.rs`.
pub fn run() {
    let startup_timeline = StartupTimeline::new();
    startup_timeline.mark("process_start");
    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().with_handler(|app, shortcut, event| {
            dictation::shortcut_event(app, shortcut, event.state);
        }).build())
        .plugin(tauri_plugin_decorum::init())
        .manage(workspace_browser::WorkspaceBrowser::default())
        .manage(composer_voice::VoiceInput::default())
        .on_window_event(composer_voice::window_event)
        .manage(follow_ups::FollowUps::default())
        .manage(Mutex::new(SplashGate::default()))
        .manage(startup_timeline.clone())
        .on_window_event(system_tray::on_window_event)
        .setup(move |app| {
            startup_timeline.mark("setup_start");
            if let Err(error) = show_startup_splash(app.handle()) {
                eprintln!("[startup] failed to show splash: {error}");
            }
            // Main-window chrome is rendered by React, including after a reload.
            let paths = prepare_data_root(app.handle())?;
            app.manage(desktop_notifications::DesktopNotifications::load(paths.root.join("desktop-notifications.json"))?);
            let attachments_dir = paths.attachments.clone();
            let recordings_dir = paths.recordings.clone();
            let plugins_dir = paths.plugins.clone();
            let skills_dir = paths.skills.clone();
            let runtimes_dir = paths.runtimes.clone();
            let cache_dir = paths.cache.clone();
            let mcp_dir = paths.mcp.clone();
            let tool_results_dir = paths.tool_results.clone();
            let artifacts_dir = paths.artifacts.clone();
            let db_path = paths.database.clone();
            let runtime_log_path = paths.runtime_logs.clone();

            let service = AppService::open(&db_path)
                .map_err(|e| format!("failed to open database: {e}"))?;
            let runtime_logs = RuntimeLogStore::open(&runtime_log_path).map_err(|error| {
                format!(
                    "failed to open runtime log database at the data root '{}': {error}",
                    runtime_log_path.display()
                )
            })?;
            let runtime_logs = Arc::new(runtime_logs);
            let _ = runtime_logs.append(
                NewRuntimeLogEntry::info("diagnostic", "runtime_log_store_opened")
                    .with_source("desktop-tauri")
                    .with_message(format!("runtime logs opened at {}", runtime_log_path.display()))
                    .with_data(serde_json::json!({
                        "path": runtime_log_path,
                        "fallback": false,
                    })),
            );
            let _ = runtime_logs.append(
                NewRuntimeLogEntry::info("diagnostic", "data_root")
                    .with_source("desktop-tauri")
                    .with_message(format!("data root resolved to '{}'", paths.root.display()))
                    .with_data(serde_json::json!({ "root": paths.root })),
            );
            if service
                .shared_database()
                .take_migration_notice("responses_history_reset_completed")
                .map_err(|error| format!("failed to read migration notice: {error}"))?
            {
                let _ = runtime_logs.append(
                    NewRuntimeLogEntry::info(
                        "persistence",
                        "responses_history_reset_completed",
                    )
                    .with_source("desktop-tauri")
                    .with_message("legacy Chat Completions conversation history reset completed")
                    .with_data(serde_json::json!({
                        "migration": 11,
                        "preserved": ["projects", "settings", "credentials", "costs", "runtime_logs"],
                    })),
                );
            }
            if service
                .shared_database()
                .take_migration_notice("session_files_v1_cutover_completed")
                .map_err(|error| format!("failed to read migration notice: {error}"))?
            {
                let _ = runtime_logs.append(
                    NewRuntimeLogEntry::info("persistence", "session_files_v1_cutover_completed")
                        .with_source("desktop-tauri")
                        .with_message(
                            "session event bodies switched to per-session Zstd JSONL files",
                        )
                        .with_data(serde_json::json!({
                            "migration": 18,
                            "source_of_truth": "files/sessions",
                            "sqlite_events_cleared": true,
                            "legacy_sessions_without_files_hidden": true,
                        })),
                );
            }
            let recovered_runs = service
                .recover_unfinished_runs()
                .map_err(|error| format!("failed to recover unfinished runs: {error}"))?;
            if !recovered_runs.is_empty() {
                let _ = runtime_logs.append(
                    NewRuntimeLogEntry::info("runtime", "unfinished_runs_recovered")
                        .with_source("desktop-tauri")
                        .with_message(format!(
                            "recovered {} unfinished run(s) from previous process",
                            recovered_runs.len()
                        ))
                        .with_data(serde_json::json!({
                            "count": recovered_runs.len(),
                            "runs": recovered_runs,
                        })),
                );
            }

            // Settings and credentials share the main DB. Credential ciphertext
            // is stored in SQLite; the OS keychain only protects the wrapping
            // secret used to decrypt the SQLite master-key record.
            let sqlite_secrets = Arc::new(SqliteSecretStore::new(
                service.shared_database(),
                Arc::new(KeychainStore::new(KEYCHAIN_SERVICE)),
            ));
            let settings_arc = Arc::new(SettingsService::new(
                service.shared_database(),
                Arc::new(ReqwestTransport::new()),
                sqlite_secrets.clone(),
            ));
            // One-time compatibility migration from the former per-secret
            // keychain entries into encrypted SQLite records. The device wrap
            // key remains in the keychain; migrated plaintext entries are
            // removed only after the SQLite write succeeds.
            if !data_root::is_explicitly_overridden() {
                sqlite_secrets
                    .migrate_legacy_keychain(&[
                        "vision_api_key",
                        "anysearch_api_key",
                        KEYCHAIN_SKILLSMP_KEY_NAME,
                    ])
                    .map_err(|error| format!("migrate legacy keychain: {error}"))?;
            }

            // SkillsMP API key uses the same encrypted SQLite store. Errors and
            // missing entries are non-fatal — the handle falls through to the
            // built-in key (or anonymous if no built-in is configured).
            let user_skillsmp_key = {
                match sqlite_secrets.get(KEYCHAIN_SKILLSMP_KEY_NAME) {
                    Ok(opt) => opt,
                    Err(e) => {
                        eprintln!("skillsmp encrypted secret read failed (falling back to builtin): {e}");
                        None
                    }
                }
            };
            let skillsmp = Arc::new(SkillsMpClientHandle::new(user_skillsmp_key));

            let rt = tokio::runtime::Runtime::new()
                .map_err(|e| format!("failed to create tokio runtime: {e}"))?;

            // Skills: four-tier storage layout (built-in + user + marketplace +
            // workspace).
            //
            // - BuiltIn:   Tauri resource dir → `<exe>/resources/skills/` (the
            //              7 skills bundled by `prebundle-skills.cjs`)
            // - User:      `~/.deepagent/skills/` (top-level, hand-managed by
            //              the user; compatible with Claude Code's
            //              `~/.claude/skills/` convention)
            // - Installed: `~/.deepagent/skills/marketplace/` (managed by the
            //              marketplace install flow; lives under the user dir
            //              so app reinstalls don't wipe it)
            // - Workspace: `<cwd>/.deepagent/skills/` (project-scoped, optional)
            //
            // Conflict precedence (high → low):
            //   Workspace > User > Installed > BuiltIn.
            //
            // _Validates: Requirements R1.1, R1.2, R1.4, R2.1, R2.4, R2.5, R2.6,
            // R8.1._
            let resource_skills_dir = match app.path().resource_dir() {
                Ok(dir) => builtin_resources::locate_builtin_skills_dir(&dir),
                Err(e) => {
                    eprintln!(
                        "[builtin-skills] resource_dir() failed ({e}); built-in \
                         skills will be unavailable for this run."
                    );
                    std::env::temp_dir().join("deepagent-builtin-skills-missing")
                }
            };

            // The user and marketplace roots live in the data root; the legacy
            // `~/.deepagent/skills` layout was folded into them by
            // `prepare_data_root`, so nothing is copied here anymore.
            let user_root = paths.skills_user.clone();
            let marketplace_dir = paths.skills_marketplace.clone();

            let workspace_skills = std::env::current_dir()
                .ok()
                .map(|c| c.join(".deepagent").join("skills"));

            let skills = SkillsService::open_v2(SkillsRoots {
                builtin: resource_skills_dir.clone(),
                user: user_root.clone(),
                marketplace: marketplace_dir.clone(),
                workspace: workspace_skills.clone(),
            })
            .map_err(|e| format!("failed to open skills service: {e}"))?
            .with_state_root(&paths.root);
            // Wrap in Arc<Mutex> so the chat service shares the same handle.
            // The Tauri command layer locks this mutex on every skill command
            // (list / install / uninstall / reload) and the chat service
            // snapshots the registry from it once per run for catalog
            // reminder + `skill` tool wiring (skill-marketplace task 14).
            let skills = Arc::new(Mutex::new(skills));

            // Per-project workspace trust (§6.2), over the shared DB.
            let trust = Arc::new(TrustService::new(service.shared_database()));

            // Workspace services provide the launch context, but no project is
            // implicitly opened. A project becomes active only after the user
            // explicitly adds or selects it from the sidebar.
            // The process cwd points at the per-user installation directory
            // for current-user Windows installs. Use the shared user data
            // root instead, so the implicit workspace is stable and remains
            // independent of where the desktop executable was launched from.
            let workspace_root = paths.root.join("workspace");
            std::fs::create_dir_all(&workspace_root).map_err(|error| {
                format!(
                    "create default workspace '{}': {error}",
                    workspace_root.display()
                )
            })?;
            let workspace = Arc::new(WorkspaceService::new(workspace_root.clone()));
            let projects = Arc::new(ProjectService::new(service.shared_database()));
            let project_map = Arc::new(ProjectMapService::new());

            let development_plugins_dir = cfg!(debug_assertions).then(|| {
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("resources")
                    .join("plugins")
            });
            let bundled_plugins_dir = match app.path().resource_dir() {
                Ok(resource_dir) => Some(builtin_resources::locate_builtin_plugins_dir(
                    &resource_dir,
                    development_plugins_dir.as_deref(),
                )),
                Err(e) => {
                    eprintln!(
                        "[builtin-plugins] resource_dir() failed ({e}); using managed plugins \
                         already present in the data root."
                    );
                    development_plugins_dir
                }
            };
            let builtin_plugins_dir = deepagent_app_core::plugin_storage::prepare_builtin_plugins(
                &paths,
                bundled_plugins_dir.as_deref(),
            )
            .map_err(|error| format!("prepare managed built-in plugins: {error}"))?;
            let session_plugins = builtin_resources::session_plugin_roots_from_env();
            let plugins = Arc::new(PluginService::new(
                PluginRoots {
                    session: session_plugins.clone(),
                    builtin: builtin_plugins_dir.clone(),
                    workspace: Some(workspace_root.join(".deepagent").join("plugins")),
                    personal: plugins_dir.clone(),
                },
                &paths.root,
            )
            .with_database(service.shared_database())
            .map_err(|error| format!("initialize plugin database catalog: {error}"))?);
            plugins.set_active_workspace_root(
                projects.active().map_err(|error| format!("read active project for plugins: {error}"))?
                    .map(std::path::PathBuf::from),
            );

            // Knowledge base: a project-local vault (`<project>/.deepagent/knowledge`)
            // plus a user-global vault (under the data root), loaded into one
            // index. Drives passive injection + the knowledge_search/write tools.
            let knowledge = Arc::new(
                KnowledgeService::open_deferred(&workspace_root, &paths.root)
                    .map_err(|e| format!("failed to open knowledge service: {e}"))?,
            );

            let git = Arc::new(
                GitService::new(projects.clone())
                    .with_native_git_network()
                    .with_git_credentials(sqlite_secrets.clone()),
            );

            // File preview: stateless office-file previewer for the desktop
            // "File Preview" panel (office-agent). Pure-Rust, no external runtime.
            let preview = Arc::new(FilePreviewService::new());
            let attachments = Arc::new(AttachmentService::new(attachments_dir.clone()));

            // Recording: microphone capture for the recording panel. Real cpal
            // recorder; WAVs land under <app_data>/files/recordings.
            let recording = Arc::new(RecordingService::new(
                recordings_dir.clone(),
                Arc::new(deepagent_app_core::recording_service::CpalRecorder::new()),
            ));

            // Managed runtimes are user-downloaded assets and live in the data
            // root; `prepare_data_root` already folded the older `<root>/runtimes`
            // and `<install>/runtimes` copies into it. Only the bundled
            // `resources/runtimes` remains a read-only fallback, since it ships
            // with the installer and is removed with it.
            let legacy_resource_runtime_dir = preferred_runtime_resource_dir(app.handle());
            if let Err(error) = import_bundled_runtimes(
                &legacy_resource_runtime_dir,
                &runtimes_dir,
                env!("CARGO_PKG_VERSION"),
            ) {
                eprintln!("bundled runtime import incomplete, will retry at next launch: {error}");
            }
            let legacy_runtime_roots = vec![legacy_resource_runtime_dir];
            let runtime = Arc::new(
                RuntimeService::with_lookup_roots(
                    std::slice::from_ref(&runtimes_dir),
                    &legacy_runtime_roots,
                    Arc::new(deepagent_app_core::runtime_service::ReqwestDownloader::default()),
                )
                .with_state_root(&paths.root),
            );
            runtime.apply_workspace_tools_enabled(settings_arc.workspace_tools_enabled()
                .map_err(|error| format!("read workspace tools preference: {error}"))?);
            plugins.attach_workspace_runtime(runtime.clone());
            let runtime_broker = Arc::new(RuntimeBroker::new(runtime.clone()));
            let agent_cli = Arc::new(
                deepagent_app_core::agent_cli::AgentCliService::new(
                    service.shared_database(),
                    Arc::new(
                        deepagent_app_core::agent_cli::LocalCliDiscovery::new(
                            runtime.clone(),
                            paths.root.clone(),
                        )
                        .with_managed_root(paths.root.clone()),
                    ),
                )
                .map_err(|error| format!("agent CLI catalog: {error}"))?
                .with_backend(Arc::new(
                    deepagent_app_core::agent_cli::LocalAgentCliBackend::new(
                        runtime_broker.clone(),
                    ),
                ))
                .with_management(Arc::new(
                    deepagent_app_core::agent_cli::LocalAgentCliManagementBackend::new(
                        paths.root.clone(),
                        runtimes_dir.clone(),
                        runtime_broker.clone(),
                        Arc::new(deepagent_app_core::runtime_service::ReqwestDownloader::default()),
                    )
                    .map_err(|error| format!("agent CLI management: {error}"))?,
                )),
            );
            subagent_manager::initialize(
                agent_cli.clone(),
                plugins.clone(),
                app.handle().clone(),
            );
            app.state::<workspace_browser::WorkspaceBrowser>()
                .initialize(plugins.clone(), app.handle().clone());
            let terminal = Arc::new(TerminalService::new(
                projects.clone(),
                workspace_root.to_string_lossy().into_owned(),
                runtime_broker.clone(),
            ));
            let terminal_shell = settings_arc
                .terminal_shell()
                .map_err(|error| format!("read terminal shell: {error}"))?;
            let terminal_sessions = Arc::new(
                DirectTerminalSessionBackend::with_sqlite_lease_store(
                    terminal.clone(),
                    terminal_shell,
                    service.shared_database(),
                )
                .map_err(|error| format!("initialize terminal lease store: {error}"))?,
            );
            let builtin_mcp_root = match app.path().resource_dir() {
                Ok(resource_dir) => builtin_resources::locate_builtin_mcp_dir(&resource_dir)
                    .join("js-reverse"),
                Err(_) => std::env::temp_dir().join("deepagent-builtin-mcp-missing"),
            };
            let builtin_mcp_data = mcp_dir.join("js-reverse");
            let mcp = Arc::new(
                McpService::new(service.shared_database())
                    .with_runtime(runtime_broker.clone(), projects.clone())
                    .with_builtin_mcp(builtin_mcp_root.clone(), builtin_mcp_data.clone()),
            );
            let computer_control = {
                // setup runs on the UI thread, outside a Tokio context. Only
                // schedule the access watcher here; verification stays async.
                let _runtime = rt.enter();
                deepagent_app_core::computer_control::ComputerControlService::new(
                    settings_arc.clone(), plugins.clone(), runtime.clone(), mcp.clone(), paths.root.join("computer-control"),
                )
            };

            // Cost tracking: records per-run token cost over the shared DB and
            // enforces optional daily/monthly budget limits using persisted rates.
            // Official USD prices are seeded once by database migrations.
            let cost = Arc::new(CostService::new(service.shared_database()));

            // Archived conversations: app-level visibility index, separate from
            // the append-only event log.
            let archive = Arc::new(ArchiveService::new(service.shared_database()));
            let session_state = Arc::new(SessionStateService::new(service.shared_database()));

            // Office: pure-Rust read + docx/xlsx generation (Tier C), with
            // Tier R conversion when a doc-convert runtime is installed.
            let office = Arc::new(OfficeService::new(runtime.clone()));

            // SSH: long-lived remote connections (ControlMaster multiplexing,
            // keepalive, reconnection). Configs and passwords use the same
            // encrypted SQLite secret store as model credentials. The old
            // JSON file is imported lazily on first access.
            let ssh_store = Arc::new(SqliteSshConfigStore {
                secrets: sqlite_secrets.clone(),
                legacy_path: paths.ssh.join("connections.json"),
            });
            let host_keys = Arc::new(deepagent_ssh::SshHostKeyStore::new(service.shared_database()));
            let ssh = Arc::new(
                SshService::with_config_store(paths.root.clone(), ssh_store)
                    .with_host_key_store(host_keys),
            );
            let ssh_lifecycle = ssh_lifecycle::SshLifecycle::new(ssh.clone());
            let ssh_monitor_stop = ssh_lifecycle.stop_token();
            app.manage(ssh_lifecycle);
            let ssh_terminal_sessions = Arc::new(deepagent_ssh::SshTerminalSessionBackend::for_service(
                ssh.clone(), Some(Arc::new(deepagent_app_core::SqliteTerminalLeaseStore::new(
                    service.shared_database(), deepagent_app_core::terminal_service::DEFAULT_TERMINAL_LEASE_TTL_MS,
                ).map_err(|error| format!("initialize SSH terminal leases: {error}"))?)),
            ));
            let transfers=deepagent_app_core::file_transfer_service::TransferCoordinator::new(service.shared_database(),ssh.clone()).map_err(|error|format!("initialize file transfer queue: {error}"))?;
            let external_editor = deepagent_app_core::external_editor::ExternalEditorService::new(paths.root.join("external-edits"), ssh.clone(), transfers.clone());

            // Canvas model configuration: same database as the main-window
            // settings, same encrypted secret store for api keys. The gateway is
            // attached to the chat pipeline below so canvas workflow nodes call
            // the provider the user configured instead of the chat model.
            let canvas_providers = Arc::new(
                deepagent_app_core::canvas_provider_service::CanvasProviderService::new(
                    service.shared_database(),
                    sqlite_secrets.clone(),
                ),
            );
            let harness_models = Arc::new(
                deepagent_app_core::harness_model_service::HarnessModelService::new(
                    service.shared_database(),
                    sqlite_secrets.clone(),
                    Arc::new(ReqwestTransport::new()),
                ),
            );
            let canvas_artifacts = Arc::new(
                deepagent_app_core::canvas_artifact_service::CanvasArtifactService::new(
                    &artifacts_dir,
                    service.shared_database(),
                )
                .map_err(|error| format!("failed to open canvas artifact store: {error}"))?,
            );
            app.manage(Arc::new(
                deepagent_app_core::canvas_artifact_uploads::CanvasArtifactUploads::new(
                    canvas_artifacts.clone(),
                ),
            ));
            let canvas_gateway = Arc::new(
                deepagent_app_core::canvas_model_gateway::CanvasModelGateway::new(
                    canvas_providers.clone(),
                )
                .with_artifacts(canvas_artifacts.clone()),
            );
            let canvas_workflows = Arc::new(
                deepagent_app_core::canvas_workflow_store::CanvasWorkflowStore::new(
                    service.shared_database(),
                ),
            );
            let canvas_preferences = Arc::new(
                deepagent_app_core::canvas_preferences::CanvasPreferencesStore::new(
                    service.shared_database(),
                ),
            );

            // Chat: streamed runs; MCP servers connect + live-register tools, each
            // run is rooted at the active project's folder, the knowledge base
            // is attached for passive injection + active tools, and the skill
            // service powers channel-A catalog reminders + the channel-B
            // `skill` tool (skill-marketplace task 14).
            let default_backend =
                deepagent_app_core::sandbox_backend::host_default_sandbox_backend();
            let mut registered_backends =
                vec![Arc::new(DirectSandboxBackend::new()) as Arc<dyn SandboxBackend>];
            registered_backends.extend(
                deepagent_app_core::sandbox_backend::host_sandbox_backends_async_probe(
                    std::env::temp_dir().join("deepagent-sandbox"),
                ),
            );
            let sandbox_registry =
                Arc::new(SandboxBackendRegistry::new(default_backend, registered_backends));
            let chat = {
                let browser = app
                    .state::<workspace_browser::WorkspaceBrowser>()
                    .inner()
                    .clone();
                let browser_app = app.handle().clone();
                let pet_root = paths.files.join("pets");
                let pet_runtime = runtime.clone();
                let pet_gateway = canvas_gateway.clone();
                let pet_artifacts = canvas_artifacts.clone();
                let browser_attachments =
                    deepagent_app_core::AttachmentService::new(paths.attachments.clone());
                let ssh_clone = ssh.clone();
                let ssh_context = ssh.clone();
                let ssh_ops = ssh.clone();
                Arc::new(
                    ChatService::new(
                        service.shared_database(),
                        settings_arc.clone(),
                        Arc::new(ReqwestTransport::new()),
                        workspace_root.clone(),
                    )
                    .with_updater(Arc::new(chat_update::Updater::new(app.handle().clone())))
                    .with_desktop_browser_tool(move |session, images| {
                        browser.tool(&browser_app, &browser_attachments, session, images)
                    })
                    .with_host_plugin_tool_binding(
                        "computer-control.tools",
                        deepagent_tools::PluginToolOwner {
                            plugin_id: deepagent_app_core::computer_control::PLUGIN_ID.into(),
                            origin: deepagent_app_core::plugin_loader::PluginOrigin::BuiltIn
                                .as_str()
                                .into(),
                        },
                        {
                            let computer_control = computer_control.clone();
                            move |session, run, policy, local, images| {
                                computer_control.tools_for_run(
                                    session, run, policy, local, images,
                                )
                            }
                        },
                    )
                    .with_agent_cli(agent_cli.clone())
                    .with_desktop_pet_tool(move |reference| {
                        Arc::new(pet_workflow::PetWorkflow::new(
                            pet_root.clone(), pet_runtime.clone(), pet_gateway.clone(),
                            pet_artifacts.clone(), reference,
                        ))
                    })
                    .with_runtime_broker(runtime_broker.clone())
                    .with_executor_factory(move |connection_id: String| {
                        Arc::new(SshExecutor {
                            ssh: ssh_clone.clone(),
                            connection_id,
                        })
                    })
                    .with_sandbox_backend_registry(sandbox_registry.clone())
                    .with_remote_context_factory(move |connection_id: String| {
                        build_remote_context(ssh_context.clone(), connection_id)
                    })
                    .with_remote_ops_factory(move |connection_id: String| {
                        Arc::new(SshRemoteOpsBackend {
                            ssh: ssh_ops.clone(),
                            connection_id,
                        })
                    })
                    .with_mcp(mcp.clone())
                    .with_plugins(plugins.clone())
                    .with_projects(projects.clone())
                    .with_knowledge(knowledge.clone())
                    .with_canvas_model(canvas_gateway.clone())
                    .with_project_map(project_map.clone())
                    .with_cost(cost.clone())
                    .with_runtime_logs(runtime_logs.clone())
                    .with_skills(skills.clone())
                    .with_office(office.clone())
                    .with_question_notifier({
                        let emitter = app.handle().clone();
                        move |question: deepagent_app_core::QuestionRequestDto| {
                            desktop_notifications::notify(&emitter, desktop_notifications::Notice::Question);
                            let _ = emitter.emit("chat://question", question);
                        }
                    })
                    .with_tool_results_dir(tool_results_dir.clone()),
                )
            };

            // Initialize and attach Cron service for scheduled tasks
            let run_events = RunEventNotifier::new();
            let progress = run_events.clone();
            let boundary = run_events.clone();
            let notices = app.handle().clone();
            let emitter = app.handle().clone();
            let cron_service = Arc::new(
                deepagent_app_core::CronService::new(&workspace_root, chat.clone())
                    .with_run_notifications(
                        move || progress.bump(),
                        move || {
                            boundary.bump();
                            let _ = emitter.emit("deepagent:scheduled-run-changed", ());
                        },
                        move |id, run_id, status| {
                            desktop_notifications::scheduled(&notices, id, run_id, status);
                            let _ = notices.emit("deepagent:scheduled-notice", (id, run_id, status));
                        },
                    ),
            );

            // Retain cancellation and completion ownership through app exit.
            app.manage(cron_lifecycle::CronLifecycle::start(cron_service.clone()));

            // Attach cron service to chat (returns new Arc, need to shadow)
            let chat = {
                let inner = Arc::try_unwrap(chat).unwrap_or_else(|arc| (*arc).clone());
                Arc::new(inner.with_cron(cron_service))
            };

            // Speech: transcription engine (whisper when the `whisper` feature
            // is enabled, else an "engine unavailable" guide) + the runtime
            // manager (to locate the model) + chat (for meeting minutes).
            let speech = Arc::new(SpeechService::new(
                deepagent_app_core::speech_service::default_engine(),
                runtime.clone(),
                chat.clone(),
                service.shared_database(),
            ));
            let live_speech = Arc::new(deepagent_app_core::speech_service::LiveTranscriptionWorker::new(
                speech.clone(),
                Arc::new({
                    let emitter = app.handle().clone();
                    move |update| {
                        let _ = emitter.emit("speech://live-transcript", update);
                    }
                }),
            ));
            recording
                .set_audio_chunk_listener(Some(live_speech.listener()))
                .map_err(|error| format!("configure live speech listener: {error}"))?;
            app.manage(live_speech);
            app.manage(dictation::Dictation::start(app.handle(), &paths.root, recording.clone(), speech.clone())?);

            // Inventory is refreshed only when the user creates a recovery point.
            let mut inventory_roots = vec![
                ("attachments".to_string(), attachments_dir.clone()),
                ("recordings".to_string(), recordings_dir.clone()),
                ("plugins".to_string(), plugins_dir.clone()),
                ("skills".to_string(), skills_dir.clone()),
                ("runtimes".to_string(), runtimes_dir.clone()),
                ("cache".to_string(), cache_dir.clone()),
                ("mcp".to_string(), mcp_dir.clone()),
                ("tool_results".to_string(), tool_results_dir.clone()),
                ("builtin_plugins".to_string(), builtin_plugins_dir.clone()),
                ("builtin_skills".to_string(), resource_skills_dir.clone()),
            ];
            if let Some(root) = workspace_skills.clone() {
                inventory_roots.push(("workspace_skills".to_string(), root));
            }
            let workspace_plugins = workspace_root.join(".deepagent").join("plugins");
            inventory_roots.push(("workspace_plugins".to_string(), workspace_plugins));
            // Forward events without starting ADB or a discovery timer.
            let mobile = AppMobileService::new();
            {
                let _entered = rt.enter();
                let emitter = app.handle().clone();
                mobile.start_event_forwarding(move |event| {
                    let _ = emitter.emit("mobile://event", event);
                });
            }

            let deferred_runtime_handle = rt.handle().clone();
            let deferred_timeline = startup_timeline.clone();
            let deferred_app = app.handle().clone();
            let deferred_runtime = runtime.clone();
            let deferred_plugins = plugins.clone();
            let deferred_mcp = mcp.clone();
            let deferred_computer_control = computer_control.clone();
            let deferred_ssh = ssh.clone();
            let deferred_chat = chat.clone();
            let deferred_tasks = StartupDeferrals::new(move || {
                deferred_timeline.mark("post_frame_tasks_scheduled");

                let plugin_resources = {
                    let timeline = deferred_timeline.clone();
                    let runtime = deferred_runtime.clone();
                    let plugins = deferred_plugins.clone();
                    deferred_runtime_handle.spawn_blocking(move || {
                        timeline.mark("plugin_resource_warmup_start");
                        if let Err(error) = runtime.sync_plugin_resources(&plugins) {
                            eprintln!("plugin runtime resource warmup failed: {error}");
                        }
                        timeline.mark("plugin_resource_warmup_done");
                    })
                };

                {
                    let timeline = deferred_timeline.clone();
                    let mut changes = deferred_mcp.subscribe_status_changes();
                    let emitter = deferred_app.clone();
                    deferred_runtime_handle.spawn(async move {
                        timeline.mark("mcp_status_listener_start");
                        while changes.changed().await.is_ok() {
                            let revision = *changes.borrow_and_update();
                            let _ = emitter.emit("deepagent:mcp-status-checked", revision);
                        }
                    });
                }

                {
                    let timeline = deferred_timeline.clone();
                    let computer = deferred_computer_control.clone();
                    let emitter = deferred_app.clone();
                    let mut changes = computer.subscribe_changes();
                    deferred_runtime_handle.spawn(async move {
                        // The Cua driver is declared by the plugin. Looking it up
                        // before registration caches a missing driver until refresh.
                        if let Err(error) = plugin_resources.await {
                            eprintln!("plugin resource warmup task failed: {error}");
                        }
                        timeline.mark("computer_control_refresh_start");
                        if let Err(error) = computer.refresh().await {
                            eprintln!("computer provider startup verification failed: {error}");
                        }
                        while changes.changed().await.is_ok() {
                            let _ = changes.borrow_and_update();
                            let _ = emitter.emit("computer:changed", ());
                        }
                    });
                }

                {
                    let timeline = deferred_timeline.clone();
                    let ssh_monitor = deferred_ssh.clone();
                    let ssh_monitor_stop = ssh_monitor_stop.clone();
                    deferred_runtime_handle.spawn(async move {
                        timeline.mark("ssh_status_monitor_start");
                        loop {
                            tokio::select! {
                                _ = ssh_monitor_stop.cancelled() => break,
                                result = ssh_monitor.refresh_due_statuses() => {
                                    if let Err(err) = result {
                                        eprintln!("ssh background status refresh loop failed: {err}");
                                    }
                                }
                            }
                            tokio::select! {
                                _ = ssh_monitor_stop.cancelled() => break,
                                _ = tokio::time::sleep(std::time::Duration::from_secs(15)) => {}
                            }
                        }
                    });
                }

                {
                    let timeline = deferred_timeline.clone();
                    let host = deferred_chat.clone();
                    let emitter = deferred_app.clone();
                    let plugins = deferred_plugins.clone();
                    let runtime = deferred_runtime.clone();
                    deferred_runtime_handle.spawn(async move {
                        timeline.mark("plugin_preparation_start");
                        host.start_plugin_watcher(Arc::new(move || {
                            if let Err(error) = runtime.sync_plugin_resources(&plugins) {
                                eprintln!("failed to sync plugin runtime resources: {error}");
                            }
                            let _ = emitter.emit("deepagent:plugins-changed", ());
                        }));
                    });
                }
            });
            app.manage(deferred_tasks);

            app.manage(AppState {
                computer_control,
                service: Arc::new(Mutex::new(service)),
                settings: settings_arc,
                secrets: sqlite_secrets,
                skills,
                skillsmp,
                pending_scans: Arc::new(Mutex::new(HashMap::new())),
                chat,
                plugins,
                mcp,
                canvas_providers,
                canvas_gateway,
                canvas_workflows,
                canvas_artifacts,
                canvas_preferences,
                harness_models,
                knowledge,
                cost,
                runtime_logs,
                archive,
                session_state,
                projects,
                project_map,
                workspace,
                terminal,
                terminal_sessions,
                ssh_terminal_sessions,
                transfers,
                external_editor,
                git,
                preview,
                attachments,
                recording,
                skydive_voice_session: Arc::new(Mutex::new(None)),
                runtime,
                agent_cli,
                video_trim_operations: Arc::new(Mutex::new(HashMap::new())),
                sandbox_registry,
                speech,
                office,
                ssh,
                trust,
                mobile,
                mobile_ready: tokio::sync::OnceCell::new(),
                inventory_roots,
                rt,
                run_events,
            });

            pet::setup(app.handle(), paths.files.join("pets"));
            system_tray::install(app.handle());
            startup_timeline.mark("setup_complete");

            // Never leave the user staring at the splash if a signal is lost.
            let splash_app = app.handle().clone();
            let splash_timeline = startup_timeline.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(SPLASH_FALLBACK).await;
                splash_timeline.mark("splash_fallback");
                finish_splash(&splash_app);
            });
            Ok(())
        })
        .invoke_handler(limit_utility_invoke(tauri::generate_handler![
            system_tray::popup::tray_popup_ready,
            system_tray::popup::tray_popup_layout,
            system_tray::popup::tray_popup_action,
            system_tray::tray_sync,
            system_tray::tray_finish_exit,
            computer_control::computer_status,
            subagent_manager::agent_cli_status,
            subagent_manager::agent_cli_refresh,
            subagent_manager::agent_cli_set_enabled,
            subagent_manager::agent_cli_preview,
            subagent_manager::agent_cli_apply,
            subagent_manager::agent_cli_cancel,
            computer_control::computer_refresh,
            computer_control::computer_authorize,
            computer_control::computer_revoke,
            pet::pet_get_state,
            pet::pet_prepare_assets,
            pet::pet_download_character,
            pet::pet_install_custom,
            pet::pet_discard_preview,
            pet::pet_get_preferences,
            pet::pet_update_preferences,
            pet::pet_ready,
            pet::pet_set_interaction,
            pet::pet_start_drag,
            pet::pet_roam,
            pet::pet_reset_position,
            pet::pet_work_snapshot,
            pet::pet_open_main,
            pet::pet_render_failed,
            splash_signal,
            list_active_runs,
            list_sessions,
            list_scheduled_tasks,
            scheduled_task_page,
            get_scheduled_task,
            list_scheduled_task_runs,
            scheduled_output_files,
            create_scheduled_task,
            update_scheduled_task,
            set_scheduled_task_enabled,
            run_scheduled_task_now,
            delete_scheduled_task,
            archive_scheduled_task,
            pin_scheduled_task,
            fork_scheduled_task,
            get_scheduled_run,
            search_sessions,
            session_detail,
            session_conversation,
            feedback_turns,
            feedback_copy_receipt,
            record_ui_action,
            feedback_preview,
            runtime_logs_recent,
            runtime_logs_for_session,
            rename_session,
            set_session_pinned,
            get_sidebar_preferences,
            update_sidebar_preferences,
            session_working_directory,
            open_session_target,
            get_session_ui_prefs,
            set_session_env_panel_auto_open,
            commands,
            compute_diff,
            fork_session,
            rewind_session,
            export_transcript,
            save_text_file,
            save_binary_file,
            get_settings,
            detect_ip_locale,
            composer_settings::composer_initialize,
            composer_settings::get_composer_settings,
            composer_settings::update_composer_settings,
            follow_ups::follow_up_list,
            follow_ups::follow_up_submit,
            follow_ups::follow_up_control,
            remote_assistant_chat,
            set_window_translucent,
            get_welcome_name,
            set_welcome_name,
            get_personalization,
            update_personalization,
            reset_conversation_memories,
            sandbox_status,
            onboarding_resources,
            initialize_plugin_dependencies,
            get_anysearch_api_key,
            set_anysearch_api_key,
            clear_anysearch_api_key,
            test_web_search_engine,
            list_skills,
            reload_skills,
            install_skill,
            install_skill_from_zip,
            uninstall_skill,
            preview_skill_activation,
            activate_skill,
            list_plugins,
            reload_plugins,
            read_plugin,
            read_plugin_settings_page,
            save_plugin_settings_page,
            inspect_plugin_runtime,
            check_plugin_health,
            list_plugin_apps,
            list_plugin_output_styles,
            set_plugin_enabled,
            create_plugin,
            install_plugin_from_dir,
            install_plugin_from_zip,
            uninstall_plugin,
            scan_plugin,
            scan_plugin_zip,
            skill_market_search,
            skill_market_test_key,
            skill_market_get_api_key,
            skill_market_set_api_key,
            skill_market_clear_api_key,
            skill_market_scan,
            skill_market_ai_review,
            skill_market_install,
            skill_market_cancel,
            kb_list,
            kb_summaries,
            kb_graph_page,
            kb_search,
            kb_get,
            kb_save,
            kb_delete,
            kb_reload,
            kb_set_passive,
            kb_passive_enabled,
            kb_list_drafts,
            kb_accept_draft,
            kb_discard_draft,
            kb_set_auto_capture,
            kb_auto_capture_enabled,
            get_cost_summary,
            get_usage_statistics,
            get_session_usage_totals,
            set_budget,
            run_doctor,
            start_chat_v2,
            workspace_browser::browser_tab_open,
            workspace_browser::browser_tab_navigate,
            workspace_browser::browser_tab_history,
            workspace_browser::data::browser_records,
            workspace_browser::data::browser_device_status,
            workspace_browser::data::browser_webmcp_permitted,
            workspace_browser::data::browser_profile,
            workspace_browser::data::browser_clear,
            workspace_browser::data::browser_annotation,
            workspace_browser::browser_tab_bounds,
            workspace_browser::browser_tab_visibility,
            workspace_browser::get_browser_settings,
            workspace_browser::set_browser_settings,
            workspace_browser::browser_tab_close,
            start_workflow,
            canvas_settings_read,
            canvas_provider_save,
            canvas_provider_remove,
            canvas_model_save,
            canvas_model_remove,
            canvas_bindings_save,
            canvas_secret_status,
            canvas_secret_set,
            canvas_secret_clear,
            canvas_provider_test,
            harness_credentials_clear,
            harness_providers_list,
            harness_provider_connect,
            harness_provider_save,
            harness_provider_remove,
            harness_models_list,
            harness_model_catalog_search,
            harness_model_save,
            harness_models_fetch,
            harness_model_set_active,
            harness_active_models,
            harness_model_select,
            harness_model_selection,
            harness_balance,
            canvas_models_discover,
            canvas_prompt_profiles_read,
            canvas_prompt_resolve,
            canvas_scenario_candidates,
            canvas_workflow_state_read,
            canvas_workflow_state_write,
            canvas_workflow_list,
            canvas_workflow_save,
            canvas_workflow_load,
            canvas_workflow_delete,
            canvas_artifact_import,
            canvas_artifact_upload,
            canvas_artifact_url,
            canvas_video_trim,
            canvas_video_trim_cancel,
            canvas_artifact_data_url,
            canvas_document_preview,
            canvas_preference_read,
            canvas_preference_write,
            resolve_approval,
            respond_question,
            stop_chat,
            cancel_run,
            wait_for_run_events,
            run_events,
            subagent_runs,
            subagent_conversation,
            cancel_subagent,
            get_plan_mode,
            get_plan_review,
            set_plan_mode,
            get_session_goal,
            control_session_goal,
            get_approval_policy,
            set_approval_policy,
            get_sandbox_mode,
            set_sandbox_mode,
            get_active_permission_preset,
            set_active_permission_preset,
            get_permission_preset_visibility,
            set_permission_preset_visibility,
            set_terminal_shell,
            set_reasoning_effort,
            get_verification_policy,
            set_verification_policy,
            get_execution_features,
            set_execution_features,
            get_output_style,
            set_output_style,
            get_tool_search_mode,
            set_tool_search_mode,
            get_tool_search_threshold,
            set_tool_search_threshold,
            get_web_search_settings,
            set_web_search_settings,
            get_skill_catalog_enabled,
            set_skill_catalog_enabled,
            get_skill_catalog_char_budget,
            set_skill_catalog_char_budget,
            get_skill_install_ai_review_enabled,
            set_skill_install_ai_review_enabled,
            get_skill_install_ai_review_model,
            set_skill_install_ai_review_model,
            list_mcp_servers,
            save_mcp_server,
            remove_mcp_server,
            set_mcp_server_enabled,
            test_mcp_server,
            mcp_connection_status,
            get_permission_rules,
            set_permission_rules,
            get_hooks_json,
            set_hooks_json,
            validate_hooks_json,
            list_effective_hooks,
            get_project_hooks_state,
            set_project_hooks_json,
            set_project_hooks_trusted,
            test_hook_command,
            workspace_info,
            list_project_files,
            search_project_files,
            project_map_status,
            project_map_overview,
            project_map_search,
            project_map_node,
            project_map_neighbors,
            project_map_graph,
            project_map_impact,
            project_map_refresh_deep,
            list_projects,
            get_project_environment,
            list_project_environments,
            save_project_environment,
            active_project,
            add_project,
            create_project,
            default_project_parent,
            set_active_project,
            remove_project,
            set_project_pinned,
            rename_project,
            set_project_folder,
            open_project_in_file_manager,
            archive_project_conversations,
            archive_conversation,
            archive_all_conversations,
            list_archived_conversations,
            unarchive_conversation,
            delete_archived_conversation,
            delete_all_archived_conversations,
            run_terminal,
            terminal_cwd,
            open_system_terminal,
            local_pty_spawn,
            local_pty_write,
            local_pty_read,
            local_pty_read_cursor,
            local_pty_resize,
            local_pty_close,
            terminal_session_open,
            coordinator_readiness,
            terminal_session_write,
            terminal_session_write_bytes,
            terminal_session_lock,
            terminal_session_unlock,
            terminal_session_lock_status,
            terminal_session_renew,
            terminal_session_read,
            terminal_session_wait,
            terminal_session_last_cursor,
            terminal_session_recovery_status,
            terminal_session_resize,
            terminal_session_takeover,
            terminal_session_release,
            terminal_session_close,
            ssh_list_connections,
            ssh_preview_agent_identity,
            ssh_add_agent_identity,
            ssh_probe_x11,
            ssh_connection_details,
            ssh_list_forwards,
            ssh_start_forward,
            ssh_stop_forward,
            ssh_probe_agent,
            ssh_discover_default_identities,
            ssh_preview_config_import,
            ssh_inspect_host_trust,
            ssh_list_host_keys,
            ssh_import_host_trust,
            ssh_preview_known_hosts_import,
            ssh_import_known_hosts,
            ssh_revoke_host_key,
            ssh_begin_host_key_rotation,
            ssh_host_trust_audit,
            ssh_confirm_host_key_rotation,
            ssh_create_connection,
            ssh_update_connection,
            ssh_remove_connection,
            ssh_connect,
            ssh_begin_connection,
            ssh_respond_host_key,
            ssh_cancel_host_key,
            ssh_respond_keyboard_interactive,
            ssh_cancel_connection_attempt,
            ssh_disconnect,
            ssh_status,
            ssh_test_connection,
            ssh_exec,
            ssh_list_dir,
            file_panel_roots,
            file_panel_list,
            file_chmod_preview, file_copy_preview, file_copy_probe, file_archive_preview, file_operation_submit,
            file_editor_open, file_editor_list, file_editor_resolve,
            ssh_file_metadata,
            remote_transfer_submit,
            remote_transfer_snapshot,
            remote_transfer_watch,
            remote_transfer_cancel,
            remote_transfer_retry,
            remote_transfer_resolve_file_conflict,
            remote_transfer_resolve_directory_conflict,
            remote_transfer_clear,
            ssh_realpath,
            ssh_read_file,
            ssh_read_file_base64,
            ssh_create_dir,
            ssh_create_file,
            ssh_rename_path,
            ssh_remove_path,
            ssh_remote_probe,
            ssh_push_file,
            ssh_push_bundle,
            ssh_remote_require,
            ssh_remote_install,
            ssh_pty_spawn,
            ssh_pty_write,
            ssh_pty_read,
            ssh_pty_resize,
            git_project_status,
            git_projects_status,
            git_branch_list,
            git_checkout_branch,
            git_create_branch,
            git_changes,
            git_diff,
            workspace_change_turns,
            workspace_change_diff,
            workspace_change_undo,
            git_log,
            git_commit_diff,
            git_stage,
            git_unstage,
            git_apply_hunk,
            git_commit,
            git_commit_message_draft,
            git_push_preview,
            git_push_risk_scan,
            git_push,
            git_fetch,
            git_pull_update,
            git_worktrees,
            git_connection_commands::git_integration_list,
            git_connection_commands::git_initialize_repository,
            git_connection_commands::git_integration_action,
            git_connection_commands::git_integration_validate,
            git_connection_commands::git_preferences,
            git_connection_commands::git_preferences_save,
            git_connection_commands::git_local_identity,
            git_connection_commands::git_identity_sync,
            git_connection_commands::git_recovery_status,
            git_connection_commands::git_recovery_apply,
            git_connection_commands::git_connection_settings,
            git_connection_commands::git_identity_save,
            git_connection_commands::git_credential_save,
            git_connection_commands::git_credential_remove,
            git_connection_commands::git_ssh_host_inspect,
            project_trust_status,
            set_project_trust,
            list_trusted_projects,
            git_compare_refs,
            git_ref_diff,
            git_batch_commit_preview,
            git_batch_commit,
            git_batch_push,
            git_batch_commit_and_push,
            preview_get_metadata,
            preview_extract_text,
            preview_open_file,
            preview_read_data_url,
            preview_render_pages,
            attachment_ingest,
            skydive_capture_screen,
            attachment_remove,
            audio_list_input_devices,
            audio_start_recording,
            audio_pause_recording,
            audio_resume_recording,
            audio_stop_recording,
            skydive_voice_start,
            skydive_voice_stop,
            skydive_voice_cancel,
            runtime_prepare_for_update,
            runtime_list,
            workspace_tools::workspace_tools_status,
            workspace_tools::workspace_tools_diagnose,
            workspace_tools::workspace_tools_set_enabled,
            workspace_tools::workspace_tools_repair,
            workspace_tools::workspace_tools_reinstall,
            system_management::system_management_backup_list,
            system_management::system_management_backup_create,
            system_management::system_management_backup_validate,
            system_management::system_management_backup_restore,
            system_integration::system_integration_status,
            system_integration::system_integration_set_startup,
            system_integration::system_integration_set_path,
            runtime_catalog,
            runtime_roots,
            runtime_migrate_resources,
            runtime_status,
            runtime_set_default,
            runtime_install,
            runtime_cancel,
            runtime_uninstall,
            speech_transcribe_file,
            speech_export_transcript,
            composer_voice::composer_voice_start,
            composer_voice::composer_voice_stop,
            dictation::dictation_snapshot,
            dictation::dictation_save,
            dictation::dictation_clear_history,
            dictation::dictation_shortcut_capture,
            desktop_notifications::desktop_notification_settings,
            desktop_notifications::desktop_notification_save,
            speech_model_installed,
            speech_engine_installed,
            speech_vad_installed,
            speech_speaker_installed,
            speech_speaker_segmentation_installed,
            speech_generate_meeting_minutes,
            speech_save_meeting_minutes,
            office_read_text,
            office_create_docx_from_markdown,
            office_export_minutes_docx,
            office_export_minutes_markdown,
            mobile_backend_status,
            mobile_list_devices,
            mobile_device_info,
            mobile_screenshot,
            mobile_ui_snapshot,
            mobile_install_app,
            mobile_launch_app,
            mobile_stop_app,
            mobile_list_avds,
            mobile_start_emulator,
            mobile_stop_emulator,
            mobile_ui_action,
            mobile_read_logs,
            mobile_start_network_capture,
            mobile_stop_network_capture,
            mobile_get_network_records
        ]))
        .build(tauri::generate_context!())
        .expect("error while building DeepAgent Studio")
        .run(|app, event| {
            pet::on_event(app, &event);
            cron_lifecycle::on_event(app, &event);
        });
}

#[cfg(test)]
mod tests {
    //! Shell-side unit tests. The bundled-resource layout probes moved to
    //! `deepagent_app_core::builtin_resources` and took their tests with them,
    //! because the CLI resolves the same directories.

    use super::*;
    use std::fs;
    use std::io::Write;

    #[test]
    fn onboarding_sandbox_status_preserves_a_missing_native_helper() {
        use deepagent_app_core::sandbox_backend::{PlatformSandboxBackend, SandboxBackendKind};
        let kind = SandboxBackendKind::WindowsMxc;
        let backend = PlatformSandboxBackend::unavailable(kind, "missing helper");
        let registry =
            SandboxBackendRegistry::new(kind, [Arc::new(backend) as Arc<dyn SandboxBackend>]);
        let status = current_sandbox_status(&registry);
        assert_eq!(status.backend, "windows_mxc");
        assert!(!status.ready && !status.supported && !status.checking);
        assert_eq!(status.message, "missing helper");
    }

    #[test]
    fn startup_deferrals_are_one_shot() {
        let runs = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let runs_for_task = runs.clone();
        let deferrals = StartupDeferrals::new(move || {
            runs_for_task.fetch_add(1, Ordering::SeqCst);
        });

        deferrals.start();
        deferrals.start();

        assert_eq!(runs.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn feedback_copy_receipt_limits_windows_and_text() {
        let id = "FB-0123456789ABCDEF";
        assert!(allowed_feedback_receipt("main", id));
        assert!(allowed_feedback_receipt("session-123", id));
        assert!(!allowed_feedback_receipt("splashscreen", id));
        for invalid in [
            "",
            "FB-1234",
            "FB-0123456789ABCDEF\n",
            "FB-0123456789ABCDEg",
            "XX-0123456789ABCDEF",
        ] {
            assert!(!allowed_feedback_receipt("main", invalid));
        }
    }

    #[test]
    #[ignore = "requires TEST_VIDEO_SOURCE and TEST_FFMPEG pointing to real local media/tools"]
    fn video_trim_real_media_and_cancel() {
        use deepagent_app_core::canvas_artifact_service::CanvasArtifactService;
        let source = PathBuf::from(std::env::var_os("TEST_VIDEO_SOURCE").expect("source video"));
        let ffmpeg = PathBuf::from(std::env::var_os("TEST_FFMPEG").expect("managed FFmpeg"));
        let original = std::fs::read(&source).unwrap();
        let staging = tempfile::tempdir().unwrap();
        let service = AppService::open(staging.path().join("test.db")).unwrap();
        let db = service.shared_database();
        let artifacts = CanvasArtifactService::new(staging.path().join("artifacts"), db).unwrap();
        let imported = artifacts
            .import_video_file("video/mp4", "source.mp4", &source, None)
            .unwrap();
        let input = artifacts.video_file_path(&imported.uri, None).unwrap();
        let output = staging.path().join("trim.mp4");
        let make_command = |output: &Path, realtime: bool| {
            let mut command = std::process::Command::new(&ffmpeg);
            command.args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-nostdin",
                "-y",
                "-progress",
                "pipe:1",
                "-nostats",
            ]);
            if realtime {
                command.arg("-re");
            }
            command
                .args(["-ss", "1"])
                .arg("-i")
                .arg(&input)
                .args([
                    "-t",
                    "2",
                    "-map",
                    "0:v:0",
                    "-map",
                    "0:a?",
                    "-c",
                    "copy",
                    "-avoid_negative_ts",
                    "make_zero",
                    "-movflags",
                    "+faststart",
                ])
                .arg(output);
            command
        };
        let cancelled = AtomicBool::new(false);
        run_ffmpeg_with_progress(&cancelled, make_command(&output, false), 2.0, |_| {}).unwrap();
        let probe = ffmpeg.parent().unwrap().join(if cfg!(windows) {
            "ffprobe.exe"
        } else {
            "ffprobe"
        });
        let result = std::process::Command::new(&probe)
            .args([
                "-v",
                "error",
                "-show_entries",
                "format=duration",
                "-of",
                "json",
            ])
            .arg(&output)
            .output()
            .unwrap();
        assert!(result.status.success());
        let info: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
        let seconds: f64 = info["format"]["duration"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        assert!(seconds.is_finite() && seconds > 0.0);
        println!(
            "real_trim duration_seconds={seconds} output_bytes={}",
            std::fs::metadata(&output).unwrap().len()
        );
        let exported = artifacts
            .import_video_file("video/mp4", "trim.mp4", &output, None)
            .unwrap();
        assert_ne!(imported.uri, exported.uri);
        assert!(artifacts
            .video_file_path(&exported.uri, None)
            .unwrap()
            .is_file());
        let decoded = std::process::Command::new(&ffmpeg)
            .args(["-v", "error", "-nostdin", "-i"])
            .arg(&output)
            .args(["-f", "null", "-"])
            .output()
            .unwrap();
        assert!(
            decoded.status.success(),
            "exported media must decode successfully"
        );
        let cancelled_dir = tempfile::tempdir_in(staging.path()).unwrap();
        let cancelled_path = cancelled_dir.path().to_path_buf();
        let error = run_ffmpeg_with_progress(
            &cancelled,
            make_command(&cancelled_path.join("partial.mp4"), true),
            2.0,
            |_| {
                cancelled.store(true, Ordering::Relaxed);
            },
        )
        .unwrap_err();
        assert!(error.contains("已取消视频导出"));
        drop(cancelled_dir);
        assert!(
            !cancelled_path.exists(),
            "Windows child must exit and release output handles"
        );
        assert_eq!(
            std::fs::read(&source).unwrap(),
            original,
            "source must be unchanged"
        );
    }

    #[test]
    fn video_trim_uses_container_extension_before_ambiguous_mime() {
        assert_eq!(
            video_trim_output_format(std::path::Path::new("source.mkv"), Some("video/webm"))
                .unwrap(),
            ("mkv", "video/x-matroska")
        );
        assert_eq!(
            video_trim_output_format(
                std::path::Path::new("source.webm"),
                Some("video/x-matroska")
            )
            .unwrap(),
            ("webm", "video/webm")
        );
        assert_eq!(
            video_trim_output_format(std::path::Path::new("source.mov"), None).unwrap(),
            ("mov", "video/quicktime")
        );
    }

    #[test]
    fn video_trim_rejects_unknown_container_instead_of_labeling_it_mp4() {
        let error = video_trim_output_format(std::path::Path::new("source.avi"), None).unwrap_err();
        assert!(error.contains("无法识别视频容器"));
    }

    #[test]
    fn list_plugins_for_display_does_not_prepare_runtime_payload() {
        let tmp = tempfile::tempdir().unwrap();
        let plugin_root = tmp.path().join("builtin").join("runtime-demo");
        fs::create_dir_all(plugin_root.join(".codex-plugin")).unwrap();
        fs::create_dir_all(plugin_root.join("skills")).unwrap();
        fs::write(
            plugin_root.join(".codex-plugin").join("plugin.json"),
            r#"{"name":"runtime-demo","version":"0.1.0","runtime":{"node":">=20"},"skills":"skills"}"#,
        )
        .unwrap();
        fs::write(
            plugin_root.join("skills").join("SKILL.md"),
            "---\nname: demo\n---\nDemo",
        )
        .unwrap();
        let runtime_zip = fs::File::create(plugin_root.join("runtime.zip")).unwrap();
        let mut zip = zip::ZipWriter::new(runtime_zip);
        let opts = zip::write::FileOptions::default();
        zip.start_file("package.json", opts).unwrap();
        std::io::Write::write_all(
            &mut zip,
            br#"{"name":"runtime-demo","bin":{"runtime-demo":"dist/cli.js"}}"#,
        )
        .unwrap();
        zip.start_file("dist/cli.js", opts).unwrap();
        std::io::Write::write_all(&mut zip, b"console.log('ok')\n").unwrap();
        zip.finish().unwrap();

        let roots = PluginRoots {
            session: Vec::new(),
            builtin: tmp.path().join("builtin"),
            workspace: None,
            personal: tmp.path().join("personal"),
        };
        let plugin_service = PluginService::new(roots, tmp.path().join("app-data"));

        let plugins = list_plugins_for_display(&plugin_service).unwrap();

        assert_eq!(plugins.len(), 1);
        assert_eq!(plugins[0].id, "runtime-demo@builtin");
        let serialized = serde_json::to_value(&plugins[0]).unwrap();
        assert!(serialized.get("health_status").is_none());
        assert!(serialized.get("runtime_available").is_none());
        assert!(serialized.get("entrypoints").is_none());
        assert!(
            !tmp.path().join("app-data").join("plugins").join("data").exists(),
            "displaying the plugin list must not create plugin data dirs or unpack runtime payloads"
        );
    }

    /// Build a zip whose single top-level directory holds `entries` files of
    /// `size` bytes each, and return its path.
    fn write_fixture_zip(
        dir: &Path,
        name: &str,
        entries: usize,
        size: usize,
    ) -> std::io::Result<std::path::PathBuf> {
        let path = dir.join(name);
        let file = fs::File::create(&path)?;
        let mut writer = zip::ZipWriter::new(file);
        let options = zip::write::FileOptions::default();
        for index in 0..entries {
            writer.start_file(format!("pkg/file-{index}.txt"), options)?;
            writer.write_all(&vec![b'x'; size])?;
        }
        writer.finish()?;
        Ok(path)
    }

    #[test]
    fn extract_zip_rejects_archive_over_entry_limit() {
        let tmp = tempfile::tempdir().unwrap();
        let archive = write_fixture_zip(tmp.path(), "many.zip", 5, 4).unwrap();
        let dest = tmp.path().join("out");
        fs::create_dir_all(&dest).unwrap();

        let err = extract_zip_limited(archive.to_str().unwrap(), &dest, 3, u64::MAX).unwrap_err();
        assert!(
            err.to_string().contains("exceeding the 3 limit"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn extract_zip_rejects_archive_over_byte_budget() {
        let tmp = tempfile::tempdir().unwrap();
        let archive = write_fixture_zip(tmp.path(), "big.zip", 4, 100).unwrap();
        let dest = tmp.path().join("out");
        fs::create_dir_all(&dest).unwrap();

        let err = extract_zip_limited(archive.to_str().unwrap(), &dest, 100, 250).unwrap_err();
        assert!(
            err.to_string().contains("byte limit"),
            "unexpected error: {err}"
        );
    }

    /// The budget must stop the write, not merely report afterwards: the entry
    /// that trips the cap is limited to the remaining budget plus the one probe
    /// byte, so total bytes on disk stay within budget + 1 regardless of what
    /// the archive's headers claim.
    #[test]
    fn extract_zip_does_not_write_beyond_the_budget() {
        let tmp = tempfile::tempdir().unwrap();
        let archive = write_fixture_zip(tmp.path(), "spill.zip", 4, 100).unwrap();
        let dest = tmp.path().join("out");
        fs::create_dir_all(&dest).unwrap();

        assert!(extract_zip_limited(archive.to_str().unwrap(), &dest, 100, 250).is_err());
        let pkg = dest.join("pkg");
        let total = fs::read_dir(&pkg)
            .unwrap()
            .flatten()
            .filter_map(|entry| entry.path().metadata().ok())
            .filter(|meta| meta.is_file())
            .map(|meta| meta.len())
            .sum::<u64>();
        assert!(
            total <= 251,
            "extraction wrote {total} bytes to disk against a 250 byte budget"
        );
        let capped = fs::read(pkg.join("file-2.txt")).unwrap();
        assert_eq!(
            capped.len(),
            51,
            "entry 2 should hold the 50 remaining budget bytes plus one probe byte"
        );
    }

    #[test]
    fn extract_zip_accepts_archive_within_budget() {
        let tmp = tempfile::tempdir().unwrap();
        let archive = write_fixture_zip(tmp.path(), "ok.zip", 3, 10).unwrap();
        let dest = tmp.path().join("out");
        fs::create_dir_all(&dest).unwrap();

        let root = extract_zip_limited(archive.to_str().unwrap(), &dest, 10, 1024).unwrap();
        assert_eq!(root, dest.join("pkg"));
        assert_eq!(fs::read(root.join("file-0.txt")).unwrap().len(), 10);
    }
}
