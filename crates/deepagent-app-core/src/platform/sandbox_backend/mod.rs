//! Unified sandbox backend boundary for one-shot command execution.
//!
//! Existing tools still consume [`deepagent_builtins::bash_tool::CommandExecutor`].
//! This layer makes the sandbox choice explicit for Harness/CLI/server code and
//! adapts back to the existing command-executor contract instead of introducing
//! another tool runtime.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use deepagent_builtins::bash_tool::{
    CommandExecutor, CommandOutcome, CommandShell, SystemExecutor,
};
use deepagent_core::error::{CoreError, Result};
use deepagent_tools::ToolExecutionContext;
use serde::{Deserialize, Serialize};

use crate::sandboxie_service::SandboxieControlledRequest;

mod code;
#[cfg(test)]
#[path = "git_read_tests.rs"]
mod git_read_tests;
mod platform;
use crate::settings::SandboxMode;
use crate::settings::{ApprovalPrompt, EffectivePermissionProfile};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SandboxBackendKind {
    Direct,
    WindowsMxc,
    WindowsRestrictedToken,
    LinuxBubblewrap,
    MacosSeatbelt,
    Sandboxie,
    WindowsSandbox,
}

impl SandboxBackendKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::WindowsMxc => "windows_mxc",
            Self::WindowsRestrictedToken => "windows_restricted_token",
            Self::LinuxBubblewrap => "linux_bubblewrap",
            Self::MacosSeatbelt => "macos_seatbelt",
            Self::Sandboxie => "sandboxie",
            Self::WindowsSandbox => "windows_sandbox",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "direct" | "system" => Some(Self::Direct),
            "windows_mxc" | "windows-mxc" | "mxc" => Some(Self::WindowsMxc),
            "windows_restricted_token" | "windows-restricted-token" | "restricted_token" => {
                Some(Self::WindowsRestrictedToken)
            }
            "linux_bubblewrap" | "linux-bubblewrap" | "bubblewrap" | "bwrap" => {
                Some(Self::LinuxBubblewrap)
            }
            "macos_seatbelt" | "macos-seatbelt" | "seatbelt" => Some(Self::MacosSeatbelt),
            // Legacy product backends are deliberately rejected. Existing
            // configuration must surface an invalid-backend error instead of
            // being rewritten to a native backend or Direct execution.
            "sandboxie" | "sandboxie_preferred" | "windows_sandbox" | "windows-sandbox" | "wsb" => {
                None
            }
            _ => None,
        }
    }
}

/// Immutable set of backends available to a host.
///
/// A `ChatService` may serve several sessions concurrently.  Keeping the
/// selected backend in this registry, rather than mutating one process-wide
/// executor for every turn, makes the backend choice part of the run's
/// immutable execution context.
#[derive(Clone)]
pub struct SandboxBackendRegistry {
    default_kind: SandboxBackendKind,
    backends: Arc<HashMap<SandboxBackendKind, Arc<dyn SandboxBackend>>>,
}

impl SandboxBackendRegistry {
    pub fn new(
        default_kind: SandboxBackendKind,
        backends: impl IntoIterator<Item = Arc<dyn SandboxBackend>>,
    ) -> Self {
        let mut indexed = HashMap::new();
        for backend in backends {
            indexed.insert(backend.capabilities().kind, backend);
        }
        Self {
            default_kind,
            backends: Arc::new(indexed),
        }
    }

    pub fn default_kind(&self) -> SandboxBackendKind {
        self.default_kind
    }

    pub fn capabilities(&self, kind: SandboxBackendKind) -> Option<SandboxCapabilities> {
        self.backends
            .get(&kind)
            .map(|backend| backend.capabilities())
    }

    /// Resolve a requested backend and reject an unavailable explicit choice.
    /// There is intentionally no fallback here: a caller that requests an
    /// isolated backend must not silently execute through another backend.
    pub fn resolve(
        &self,
        requested: Option<SandboxBackendKind>,
    ) -> Result<(SandboxBackendKind, Arc<dyn SandboxBackend>)> {
        let kind = requested.unwrap_or(self.default_kind);
        let backend = self.backends.get(&kind).cloned().ok_or_else(|| {
            sandbox_error(
                SandboxErrorCode::InvalidBackend,
                format!("sandbox backend is not configured: {}", kind.label()),
            )
        })?;
        let capabilities = backend.capabilities();
        if !capabilities.available {
            return Err(sandbox_error(
                SandboxErrorCode::SandboxUnavailable,
                format!(
                    "sandbox backend '{}' unavailable: {}",
                    kind.label(),
                    capabilities.message
                ),
            ));
        }
        Ok((kind, backend))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SandboxNetworkPolicy {
    Enabled,
    Disabled,
}

/// Stable failure classes shared by planning, launch and cleanup.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SandboxErrorCode {
    SandboxUnavailable,
    SetupRequired,
    UnsupportedPolicy,
    InvalidBackend,
    ApprovalRequired,
    AccessDenied,
    LaunchFailed,
    Timeout,
    Cancelled,
    ReapFailed,
}

impl SandboxErrorCode {
    pub const fn label(self) -> &'static str {
        match self {
            Self::SandboxUnavailable => "sandbox_unavailable",
            Self::SetupRequired => "setup_required",
            Self::UnsupportedPolicy => "unsupported_policy",
            Self::InvalidBackend => "invalid_backend",
            Self::ApprovalRequired => "approval_required",
            Self::AccessDenied => "access_denied",
            Self::LaunchFailed => "launch_failed",
            Self::Timeout => "timeout",
            Self::Cancelled => "cancelled",
            Self::ReapFailed => "reap_failed",
        }
    }
}

fn sandbox_error(code: SandboxErrorCode, message: impl std::fmt::Display) -> CoreError {
    CoreError::other(format!("{}: {message}", code.label()))
}

/// Immutable, run-scoped policy derived from the effective permission profile.
///
/// The policy is created before a process is started and is never mutated by
/// the backend. Platform adapters in later phases consume this same snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SandboxPolicy {
    pub workspace_root: PathBuf,
    pub cwd: PathBuf,
    pub sandbox_mode: SandboxMode,
    pub network: SandboxNetworkPolicy,
    pub approval_prompt: ApprovalPrompt,
    pub readable_roots: Vec<PathBuf>,
    pub writable_roots: Vec<PathBuf>,
    pub max_processes: u32,
    pub interactive: bool,
}

impl SandboxPolicy {
    pub fn from_profile(
        workspace_root: impl AsRef<Path>,
        cwd: impl AsRef<Path>,
        profile: EffectivePermissionProfile,
        network: SandboxNetworkPolicy,
        interactive: bool,
    ) -> Result<Self> {
        let workspace_root = canonical_existing_dir(workspace_root.as_ref(), "workspace root")?;
        let cwd = canonical_existing_dir(cwd.as_ref(), "cwd")?;
        if !cwd.starts_with(&workspace_root) {
            return Err(sandbox_error(
                SandboxErrorCode::UnsupportedPolicy,
                format!("cwd is outside workspace: {}", cwd.display()),
            ));
        }
        let writable_roots = match profile.sandbox_mode {
            SandboxMode::ReadOnly => Vec::new(),
            SandboxMode::WorkspaceWrite => vec![workspace_root.clone()],
            SandboxMode::FullAccess => Vec::new(),
        };
        let readable_roots = if profile.sandbox_mode == SandboxMode::FullAccess {
            Vec::new()
        } else {
            vec![workspace_root.clone()]
        };
        Ok(Self {
            workspace_root,
            cwd,
            sandbox_mode: profile.sandbox_mode,
            network,
            approval_prompt: profile.approval_prompt,
            readable_roots,
            writable_roots,
            max_processes: 256,
            interactive,
        })
    }

    pub fn permits_write(&self, path: &Path) -> bool {
        if self.sandbox_mode == SandboxMode::FullAccess {
            return path.exists() || path.parent().is_some();
        }
        self.writable_roots
            .iter()
            .any(|root| path_within_root(path, root))
    }

    pub fn permits_read(&self, path: &Path) -> bool {
        if self.sandbox_mode == SandboxMode::FullAccess {
            return path.exists() || path.parent().is_some();
        }
        self.readable_roots
            .iter()
            .any(|root| path_within_root(path, root))
    }
}

fn path_within_root(path: &Path, root: &Path) -> bool {
    let normalized = path
        .canonicalize()
        .or_else(|_| {
            path.parent()
                .and_then(|parent| parent.canonicalize().ok())
                .map(|parent| parent.join(path.file_name().unwrap_or_default()))
                .ok_or_else(|| std::io::Error::other("path has no parent"))
        })
        .unwrap_or_else(|_| path.to_path_buf());
    normalized.starts_with(root)
}

impl SandboxNetworkPolicy {
    const fn wsb_value(self) -> &'static str {
        match self {
            Self::Enabled => "Enable",
            Self::Disabled => "Disable",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SandboxCapabilities {
    pub kind: SandboxBackendKind,
    pub available: bool,
    pub supports_one_shot: bool,
    pub supports_interactive_pty: bool,
    pub supports_network_toggle: bool,
    pub supports_readonly_mapping: bool,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct SandboxExecutionRequest {
    pub command: String,
    pub cwd: PathBuf,
    pub workspace_root: PathBuf,
    pub shell: CommandShell,
    pub timeout: Duration,
    pub cancel: Arc<std::sync::atomic::AtomicBool>,
    pub environment: Vec<(String, String)>,
    pub sandbox_mode: SandboxMode,
    pub network: SandboxNetworkPolicy,
    pub allow_writable_host_workspace: bool,
}

impl SandboxExecutionRequest {
    pub fn policy(&self, interactive: bool) -> Result<SandboxPolicy> {
        self.policy_from_profile(
            EffectivePermissionProfile::from_parts(
                crate::settings::ApprovalPolicy::AlwaysAsk,
                self.sandbox_mode,
            ),
            interactive,
        )
    }

    pub fn policy_from_profile(
        &self,
        profile: EffectivePermissionProfile,
        interactive: bool,
    ) -> Result<SandboxPolicy> {
        SandboxPolicy::from_profile(
            &self.workspace_root,
            &self.cwd,
            profile,
            self.network,
            interactive,
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SandboxExecutionResult {
    pub outcome: CommandOutcome,
    pub backend: SandboxBackendKind,
    pub artifacts: Vec<PathBuf>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SandboxLifecyclePhase {
    Planned,
    Prepared,
    Started,
    Terminated,
    Reaped,
    Completed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SandboxExecutionAudit {
    pub backend: SandboxBackendKind,
    pub phases: Vec<SandboxLifecyclePhase>,
    pub terminal: Option<SandboxErrorCode>,
}

impl SandboxExecutionAudit {
    pub fn planned(backend: SandboxBackendKind) -> Self {
        Self {
            backend,
            phases: vec![SandboxLifecyclePhase::Planned],
            terminal: None,
        }
    }

    fn push(&mut self, phase: SandboxLifecyclePhase) {
        self.phases.push(phase);
    }
}

/// Strict code profile, separate from shell-command text. A backend must start
/// the selected SDK without a host shell, with no ambient workspace/network
/// grant, bounded process resources/output and the Kernel invocation controls.
/// Unsupported profiles fail closed; approval never authorizes host fallback.
#[derive(Clone)]
pub struct SandboxCodeRequest {
    pub code: deepagent_runtime::workflow::code::CodeRequest,
    pub runtime: crate::runtime_service::RuntimeResolution,
    pub context: ToolExecutionContext,
}

#[async_trait]
pub trait SandboxBackend: Send + Sync {
    fn capabilities(&self) -> SandboxCapabilities;

    async fn execute(&self, request: SandboxExecutionRequest) -> Result<SandboxExecutionResult>;

    async fn execute_with_audit(
        &self,
        request: SandboxExecutionRequest,
    ) -> Result<(SandboxExecutionResult, SandboxExecutionAudit)> {
        let backend = self.capabilities().kind;
        let mut audit = SandboxExecutionAudit::planned(backend);
        audit.push(SandboxLifecyclePhase::Prepared);
        audit.push(SandboxLifecyclePhase::Started);
        let result = self.execute(request).await?;
        audit.push(SandboxLifecyclePhase::Terminated);
        audit.push(SandboxLifecyclePhase::Reaped);
        audit.push(SandboxLifecyclePhase::Completed);
        Ok((result, audit))
    }

    async fn execute_captured(
        &self,
        request: SandboxExecutionRequest,
    ) -> Result<deepagent_builtins::bash_tool::CapturedCommand> {
        self.execute(request)
            .await
            .map(|result| deepagent_builtins::bash_tool::CapturedCommand::plain(result.outcome))
    }

    async fn execute_code(
        &self,
        _request: SandboxCodeRequest,
    ) -> Result<deepagent_runtime::workflow::code::CodeResponse> {
        Err(CoreError::invalid(
            "CodeIsolationUnavailable: selected backend has no strict SDK code profile; host fallback is forbidden",
        ))
    }
}

#[derive(Debug, Clone, Default)]
pub struct DirectSandboxBackend {
    executor: SystemExecutor,
}

pub use platform::{host_default_sandbox_backend, host_sandbox_backends, PlatformSandboxBackend};

impl DirectSandboxBackend {
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait]
impl SandboxBackend for DirectSandboxBackend {
    async fn execute_captured(
        &self,
        request: SandboxExecutionRequest,
    ) -> Result<deepagent_builtins::bash_tool::CapturedCommand> {
        self.executor
            .run_captured(
                &request.command,
                &request.cwd.to_string_lossy(),
                request.shell,
                ToolExecutionContext::new(request.cancel).with_timeout(request.timeout),
                &request.environment,
            )
            .await
    }
    async fn execute_code(
        &self,
        request: SandboxCodeRequest,
    ) -> Result<deepagent_runtime::workflow::code::CodeResponse> {
        code::execute(request).await
    }

    fn capabilities(&self) -> SandboxCapabilities {
        SandboxCapabilities {
            kind: SandboxBackendKind::Direct,
            available: true,
            supports_one_shot: true,
            supports_interactive_pty: true,
            supports_network_toggle: false,
            supports_readonly_mapping: false,
            message: "direct host execution".to_string(),
        }
    }

    async fn execute(&self, request: SandboxExecutionRequest) -> Result<SandboxExecutionResult> {
        let cwd = request.cwd.to_string_lossy().to_string();
        let outcome = self
            .executor
            .run_controlled_with_environment(
                &request.command,
                &cwd,
                request.shell,
                request.cancel,
                request.timeout,
                &request.environment,
            )
            .await?;
        Ok(SandboxExecutionResult {
            outcome,
            backend: SandboxBackendKind::Direct,
            artifacts: Vec::new(),
        })
    }
}

#[derive(Clone)]
pub struct SandboxieBackend {
    executor: Arc<crate::sandboxie_service::SandboxieExecutor>,
}

impl SandboxieBackend {
    pub fn new(executor: Arc<crate::sandboxie_service::SandboxieExecutor>) -> Self {
        Self { executor }
    }
}

#[async_trait]
impl SandboxBackend for SandboxieBackend {
    fn capabilities(&self) -> SandboxCapabilities {
        SandboxCapabilities {
            kind: SandboxBackendKind::Sandboxie,
            available: self.executor.is_available(),
            supports_one_shot: true,
            supports_interactive_pty: false,
            supports_network_toggle: false,
            supports_readonly_mapping: true,
            message: if self.executor.is_available() {
                "Sandboxie command execution".to_string()
            } else {
                "Sandboxie tools are unavailable; legacy executor fallback is not represented by this backend"
                    .to_string()
            },
        }
    }

    async fn execute(&self, request: SandboxExecutionRequest) -> Result<SandboxExecutionResult> {
        let cwd = request.cwd.to_string_lossy().to_string();
        let outcome = self
            .executor
            .run_controlled_with_environment_at_mode(
                SandboxieControlledRequest {
                    command: &request.command,
                    cwd: &cwd,
                    shell: request.shell,
                    cancel: request.cancel,
                    timeout: request.timeout,
                    environment: &request.environment,
                },
                request.sandbox_mode,
            )
            .await?;
        Ok(SandboxExecutionResult {
            outcome,
            backend: SandboxBackendKind::Sandboxie,
            artifacts: Vec::new(),
        })
    }
}

#[derive(Debug, Clone)]
pub struct WindowsSandboxBackend {
    availability: WindowsSandboxAvailability,
    task_root: PathBuf,
}

#[derive(Debug, Clone)]
enum WindowsSandboxAvailability {
    Auto,
    Unavailable(String),
}

impl WindowsSandboxBackend {
    pub fn new(task_root: impl Into<PathBuf>) -> Self {
        Self {
            availability: WindowsSandboxAvailability::Auto,
            task_root: task_root.into(),
        }
    }

    pub fn unavailable(message: impl Into<String>) -> Self {
        Self {
            availability: WindowsSandboxAvailability::Unavailable(message.into()),
            task_root: std::env::temp_dir().join("deepagent-windows-sandbox"),
        }
    }

    fn availability_message(&self) -> Option<String> {
        match &self.availability {
            WindowsSandboxAvailability::Unavailable(message) => Some(message.clone()),
            WindowsSandboxAvailability::Auto => detect_windows_sandbox_unavailable_reason(),
        }
    }
}

#[async_trait]
impl SandboxBackend for WindowsSandboxBackend {
    fn capabilities(&self) -> SandboxCapabilities {
        let unavailable = self.availability_message();
        SandboxCapabilities {
            kind: SandboxBackendKind::WindowsSandbox,
            available: unavailable.is_none(),
            supports_one_shot: true,
            supports_interactive_pty: false,
            supports_network_toggle: true,
            supports_readonly_mapping: true,
            message: unavailable.unwrap_or_else(|| "Windows Sandbox is available".to_string()),
        }
    }

    async fn execute(&self, request: SandboxExecutionRequest) -> Result<SandboxExecutionResult> {
        if let Some(reason) = self.availability_message() {
            return Err(CoreError::other(format!(
                "Windows Sandbox backend unavailable: {reason}"
            )));
        }

        let nonce = format!(
            "{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or_default()
        );
        let task_dir = self.task_root.join(&nonce).join("task");
        let staging_dir = self.task_root.join(&nonce).join("staging");
        let output_dir = self.task_root.join(&nonce).join("output");
        std::fs::create_dir_all(&task_dir).map_err(|error| {
            CoreError::other(format!("create Windows Sandbox task dir: {error}"))
        })?;
        std::fs::create_dir_all(&staging_dir).map_err(|error| {
            CoreError::other(format!("create Windows Sandbox staging dir: {error}"))
        })?;
        std::fs::create_dir_all(&output_dir).map_err(|error| {
            CoreError::other(format!("create Windows Sandbox output dir: {error}"))
        })?;

        let plan = WindowsSandboxTaskPlan::new(WindowsSandboxTaskPlanRequest {
            command: request.command,
            cwd: request.cwd,
            workspace_root: request.workspace_root,
            task_dir: task_dir.clone(),
            staging_dir: staging_dir.clone(),
            output_dir: output_dir.clone(),
            sandbox_mode: request.sandbox_mode,
            network: request.network,
            allow_writable_host_workspace: request.allow_writable_host_workspace,
            shell: request.shell,
            environment: request.environment,
        })?;
        std::fs::write(task_dir.join("run.ps1"), plan.task_script()).map_err(|error| {
            CoreError::other(format!("write Windows Sandbox task script: {error}"))
        })?;
        std::fs::write(task_dir.join("task.wsb"), plan.wsb_xml())
            .map_err(|error| CoreError::other(format!("write Windows Sandbox config: {error}")))?;

        let outcome = launch_windows_sandbox(
            &task_dir.join("task.wsb"),
            &output_dir,
            request.cancel,
            request.timeout,
        )
        .await?;
        let artifacts_dir = self.task_root.join(&nonce).join("artifacts");
        let artifacts = collect_artifacts(&output_dir, &artifacts_dir)?;
        Ok(SandboxExecutionResult {
            outcome,
            backend: SandboxBackendKind::WindowsSandbox,
            artifacts,
        })
    }
}

pub struct WindowsSandboxTaskPlanRequest {
    pub command: String,
    pub cwd: PathBuf,
    pub workspace_root: PathBuf,
    pub task_dir: PathBuf,
    pub staging_dir: PathBuf,
    pub output_dir: PathBuf,
    pub sandbox_mode: SandboxMode,
    pub network: SandboxNetworkPolicy,
    pub allow_writable_host_workspace: bool,
    pub shell: CommandShell,
    pub environment: Vec<(String, String)>,
}

#[derive(Debug, Clone)]
pub struct WindowsSandboxTaskPlan {
    command: String,
    sandbox_cwd: String,
    task_dir: PathBuf,
    staging_dir: PathBuf,
    output_dir: PathBuf,
    workspace_root: PathBuf,
    workspace_read_only: bool,
    network: SandboxNetworkPolicy,
    shell: CommandShell,
    environment: Vec<(String, String)>,
}

impl WindowsSandboxTaskPlan {
    pub fn new(request: WindowsSandboxTaskPlanRequest) -> Result<Self> {
        let workspace_root = canonical_existing_dir(&request.workspace_root, "workspace root")?;
        let cwd = canonical_existing_dir(&request.cwd, "cwd")?;
        if !cwd.starts_with(&workspace_root) {
            return Err(CoreError::invalid(format!(
                "Windows Sandbox cwd is outside workspace: {}",
                cwd.display()
            )));
        }
        if matches!(request.sandbox_mode, SandboxMode::FullAccess)
            && !request.allow_writable_host_workspace
        {
            return Err(CoreError::invalid(
                "Windows Sandbox full-access writable host mapping requires approval",
            ));
        }
        let task_dir = ensure_host_dir(&request.task_dir, "task dir")?;
        let staging_dir = ensure_host_dir(&request.staging_dir, "staging dir")?;
        let output_dir = ensure_host_dir(&request.output_dir, "output dir")?;
        let workspace_read_only = !matches!(request.sandbox_mode, SandboxMode::FullAccess);
        let sandbox_cwd = sandbox_workspace_path(&workspace_root, &cwd)?;
        Ok(Self {
            command: request.command,
            sandbox_cwd,
            task_dir,
            staging_dir,
            output_dir,
            workspace_root,
            workspace_read_only,
            network: request.network,
            shell: request.shell,
            environment: request.environment,
        })
    }

    pub fn wsb_xml(&self) -> String {
        format!(
            concat!(
                "<Configuration>\n",
                "  <Networking>{network}</Networking>\n",
                "  <MappedFolders>\n",
                "{workspace}",
                "{task}",
                "{staging}",
                "{output}",
                "  </MappedFolders>\n",
                "  <LogonCommand>\n",
                "    <Command>powershell.exe -ExecutionPolicy Bypass -File C:\\DeepAgent\\task\\run.ps1</Command>\n",
                "  </LogonCommand>\n",
                "</Configuration>\n"
            ),
            network = self.network.wsb_value(),
            workspace = mapped_folder(
                &self.workspace_root,
                "C:\\DeepAgent\\workspace",
                self.workspace_read_only
            ),
            task = mapped_folder(&self.task_dir, "C:\\DeepAgent\\task", true),
            staging = mapped_folder(&self.staging_dir, "C:\\DeepAgent\\staging", false),
            output = mapped_folder(&self.output_dir, "C:\\DeepAgent\\output", false),
        )
    }

    pub fn task_script(&self) -> String {
        let env = self
            .environment
            .iter()
            .map(|(key, value)| {
                format!("$env:{} = {}\n", powershell_env_name(key), ps_quote(value))
            })
            .collect::<String>();
        let command = shell_command_for_guest(self.shell, &self.command);
        format!(
            concat!(
                "$ErrorActionPreference = 'Continue'\n",
                "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8\n",
                "{env}",
                "Set-Location -LiteralPath {cwd}\n",
                "$stdout = 'C:\\DeepAgent\\output\\stdout.txt'\n",
                "$stderr = 'C:\\DeepAgent\\output\\stderr.txt'\n",
                "{command} 1> $stdout 2> $stderr\n",
                "$code = if ($LASTEXITCODE -ne $null) {{ $LASTEXITCODE }} else {{ 0 }}\n",
                "Set-Content -LiteralPath 'C:\\DeepAgent\\output\\exit_code.txt' -Value $code -Encoding UTF8\n",
                "Set-Content -LiteralPath 'C:\\DeepAgent\\output\\done.txt' -Value 'done' -Encoding UTF8\n",
                "shutdown.exe /s /t 0 /f\n"
            ),
            env = env,
            cwd = ps_quote(&self.sandbox_cwd),
            command = command,
        )
    }
}

#[derive(Clone)]
pub struct SandboxBackendCommandExecutor {
    backend: Arc<dyn SandboxBackend>,
    workspace_root: PathBuf,
    /// Immutable policy captured when this run's executor is assembled.
    sandbox_mode: SandboxMode,
    network: SandboxNetworkPolicy,
    allow_writable_host_workspace: bool,
}

impl SandboxBackendCommandExecutor {
    pub fn new(
        backend: Arc<dyn SandboxBackend>,
        workspace_root: impl Into<PathBuf>,
        sandbox_mode: SandboxMode,
    ) -> Self {
        Self {
            backend,
            workspace_root: workspace_root.into(),
            sandbox_mode,
            network: SandboxNetworkPolicy::Disabled,
            allow_writable_host_workspace: false,
        }
    }

    pub fn with_network(mut self, network: SandboxNetworkPolicy) -> Self {
        self.network = network;
        self
    }

    pub fn with_writable_host_workspace(mut self, allowed: bool) -> Self {
        self.allow_writable_host_workspace = allowed;
        self
    }

    fn current_mode(&self) -> SandboxMode {
        self.sandbox_mode
    }
}

#[async_trait]
impl CommandExecutor for SandboxBackendCommandExecutor {
    async fn run_captured(
        &self,
        command: &str,
        cwd: &str,
        shell: CommandShell,
        context: ToolExecutionContext,
        environment: &[(String, String)],
    ) -> Result<deepagent_builtins::bash_tool::CapturedCommand> {
        self.backend
            .execute_captured(SandboxExecutionRequest {
                command: command.into(),
                cwd: cwd.into(),
                workspace_root: self.workspace_root.clone(),
                shell,
                timeout: context.timeout(),
                cancel: context.cancel_flag(),
                environment: environment.to_vec(),
                sandbox_mode: self.current_mode(),
                network: self.network,
                allow_writable_host_workspace: self.allow_writable_host_workspace,
            })
            .await
    }
    fn native_git(&self) -> bool {
        self.backend.capabilities().kind == SandboxBackendKind::Direct
            && self.current_mode() == SandboxMode::FullAccess
    }
    async fn write_git(
        &self,
        request: deepagent_workspace::git_sdk::WriteRequest,
        cwd: &str,
    ) -> Result<CommandOutcome> {
        if self.native_git() {
            return SystemExecutor.write_git(request, cwd).await;
        }
        if self.current_mode() == SandboxMode::ReadOnly {
            return Err(CoreError::invalid(
                "Git writes are disabled in read-only mode",
            ));
        }
        let command = request
            .command()
            .map_err(|e| CoreError::invalid(e.to_string()))?;
        self.run(&command, cwd).await
    }
    async fn read_git(
        &self,
        request: deepagent_workspace::git_sdk::ReadRequest,
        cwd: &str,
    ) -> Result<CommandOutcome> {
        if self.backend.capabilities().kind == SandboxBackendKind::Direct
            && self.current_mode() == SandboxMode::FullAccess
        {
            return SystemExecutor.read_git(request, cwd).await;
        }
        // Preserve the selected backend's view and guards for confined modes.
        let command = request
            .command()
            .map_err(|e| CoreError::invalid(e.to_string()))?;
        self.run(&command, cwd).await
    }

    async fn run(&self, command: &str, cwd: &str) -> Result<CommandOutcome> {
        self.run_with_options(command, cwd, CommandShell::Auto)
            .await
    }

    async fn run_with_options(
        &self,
        command: &str,
        cwd: &str,
        shell: CommandShell,
    ) -> Result<CommandOutcome> {
        self.run_controlled_with_environment(
            command,
            cwd,
            shell,
            Arc::new(std::sync::atomic::AtomicBool::new(false)),
            ToolExecutionContext::DEFAULT_TIMEOUT,
            &[],
        )
        .await
    }

    async fn run_with_environment(
        &self,
        command: &str,
        cwd: &str,
        shell: CommandShell,
        environment: &[(String, String)],
    ) -> Result<CommandOutcome> {
        self.run_controlled_with_environment(
            command,
            cwd,
            shell,
            Arc::new(std::sync::atomic::AtomicBool::new(false)),
            ToolExecutionContext::DEFAULT_TIMEOUT,
            environment,
        )
        .await
    }

    async fn run_controlled(
        &self,
        command: &str,
        cwd: &str,
        shell: CommandShell,
        cancel: Arc<std::sync::atomic::AtomicBool>,
        timeout: Duration,
    ) -> Result<CommandOutcome> {
        self.run_controlled_with_environment(command, cwd, shell, cancel, timeout, &[])
            .await
    }

    async fn run_controlled_with_environment(
        &self,
        command: &str,
        cwd: &str,
        shell: CommandShell,
        cancel: Arc<std::sync::atomic::AtomicBool>,
        timeout: Duration,
        environment: &[(String, String)],
    ) -> Result<CommandOutcome> {
        let result = self
            .backend
            .execute_captured(SandboxExecutionRequest {
                command: command.to_string(),
                cwd: PathBuf::from(cwd),
                workspace_root: self.workspace_root.clone(),
                shell,
                timeout,
                cancel,
                environment: environment.to_vec(),
                sandbox_mode: self.current_mode(),
                network: self.network,
                allow_writable_host_workspace: self.allow_writable_host_workspace,
            })
            .await?;
        if result.cancelled {
            return Err(sandbox_error(
                SandboxErrorCode::Cancelled,
                "process tree terminated after cancellation",
            ));
        }
        if result.timed_out {
            return Err(sandbox_error(
                SandboxErrorCode::Timeout,
                "process tree terminated after deadline",
            ));
        }
        Ok(result.outcome)
    }
}

fn canonical_existing_dir(path: &Path, label: &str) -> Result<PathBuf> {
    let canonical = path.canonicalize().map_err(|error| {
        CoreError::invalid(format!("{label} is not an existing directory: {error}"))
    })?;
    if !canonical.is_dir() {
        return Err(CoreError::invalid(format!(
            "{label} is not a directory: {}",
            canonical.display()
        )));
    }
    Ok(canonical)
}

fn ensure_host_dir(path: &Path, label: &str) -> Result<PathBuf> {
    std::fs::create_dir_all(path)
        .map_err(|error| CoreError::other(format!("create {label}: {error}")))?;
    canonical_existing_dir(path, label)
}

fn sandbox_workspace_path(workspace_root: &Path, cwd: &Path) -> Result<String> {
    let relative = cwd
        .strip_prefix(workspace_root)
        .map_err(|_| CoreError::invalid(format!("cwd is outside workspace: {}", cwd.display())))?;
    if relative.as_os_str().is_empty() {
        return Ok("C:\\DeepAgent\\workspace".to_string());
    }
    Ok(format!(
        "C:\\DeepAgent\\workspace\\{}",
        relative.to_string_lossy().replace('/', "\\")
    ))
}

fn mapped_folder(host: &Path, sandbox: &str, read_only: bool) -> String {
    format!(
        concat!(
            "    <MappedFolder>\n",
            "      <HostFolder>{}</HostFolder>\n",
            "      <SandboxFolder>{}</SandboxFolder>\n",
            "      <ReadOnly>{}</ReadOnly>\n",
            "    </MappedFolder>\n"
        ),
        xml_escape(&host.to_string_lossy()),
        xml_escape(sandbox),
        if read_only { "true" } else { "false" }
    )
}

fn shell_command_for_guest(shell: CommandShell, command: &str) -> String {
    match shell {
        CommandShell::Cmd => format!("cmd.exe /D /S /C {}", ps_quote(command)),
        CommandShell::Bash | CommandShell::Sh | CommandShell::Zsh | CommandShell::Wsl => {
            format!("bash.exe -lc {}", ps_quote(command))
        }
        CommandShell::Auto | CommandShell::Powershell => {
            format!(
                "powershell.exe -NoProfile -ExecutionPolicy Bypass -Command {}",
                ps_quote(command)
            )
        }
    }
}

fn powershell_env_name(key: &str) -> String {
    key.chars()
        .filter(|ch| ch.is_ascii_alphanumeric() || *ch == '_')
        .collect::<String>()
}

fn ps_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

pub fn collect_artifacts(output_dir: &Path, artifacts_dir: &Path) -> Result<Vec<PathBuf>> {
    if !output_dir.exists() {
        return Ok(Vec::new());
    }
    std::fs::create_dir_all(artifacts_dir)
        .map_err(|error| CoreError::other(format!("create artifacts dir: {error}")))?;
    let mut copied = Vec::new();
    collect_artifacts_inner(output_dir, output_dir, artifacts_dir, &mut copied)?;
    Ok(copied)
}

fn collect_artifacts_inner(
    root: &Path,
    current: &Path,
    artifacts_dir: &Path,
    copied: &mut Vec<PathBuf>,
) -> Result<()> {
    for entry in std::fs::read_dir(current)
        .map_err(|error| CoreError::other(format!("read artifacts dir: {error}")))?
    {
        let entry =
            entry.map_err(|error| CoreError::other(format!("read artifact entry: {error}")))?;
        let path = entry.path();
        let relative = path
            .strip_prefix(root)
            .map_err(|error| CoreError::other(format!("artifact path escape: {error}")))?;
        let target = artifacts_dir.join(relative);
        if path.is_dir() {
            std::fs::create_dir_all(&target)
                .map_err(|error| CoreError::other(format!("create artifact subdir: {error}")))?;
            collect_artifacts_inner(root, &path, artifacts_dir, copied)?;
        } else if path.is_file() {
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent).map_err(|error| {
                    CoreError::other(format!("create artifact parent: {error}"))
                })?;
            }
            std::fs::copy(&path, &target)
                .map_err(|error| CoreError::other(format!("copy artifact: {error}")))?;
            copied.push(target);
        }
    }
    Ok(())
}

fn detect_windows_sandbox_unavailable_reason() -> Option<String> {
    if !cfg!(windows) {
        return Some("Windows Sandbox is supported on Windows only".to_string());
    }
    if std::env::var_os("DEEPAGENT_ENABLE_WINDOWS_SANDBOX").is_none() {
        return Some("set DEEPAGENT_ENABLE_WINDOWS_SANDBOX=1 to opt in".to_string());
    }
    None
}

async fn launch_windows_sandbox(
    wsb_path: &Path,
    output_dir: &Path,
    cancel: Arc<std::sync::atomic::AtomicBool>,
    timeout: Duration,
) -> Result<CommandOutcome> {
    if cancel.load(std::sync::atomic::Ordering::Acquire) {
        return Err(CoreError::other("command cancelled before start"));
    }
    let command = format!(
        "Start-Process -FilePath {}",
        ps_quote(&wsb_path.to_string_lossy())
    );
    SystemExecutor
        .run_controlled(
            &command,
            ".",
            CommandShell::Powershell,
            cancel.clone(),
            timeout,
        )
        .await?;

    let done = output_dir.join("done.txt");
    let deadline = tokio::time::Instant::now() + timeout;
    loop {
        if cancel.load(std::sync::atomic::Ordering::Acquire) {
            return Err(CoreError::other(
                "Windows Sandbox command cancelled before completion",
            ));
        }
        if done.is_file() {
            return Ok(read_windows_sandbox_output(output_dir));
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(CoreError::other(
                "Windows Sandbox command timed out waiting for completion marker",
            ));
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

fn read_windows_sandbox_output(output_dir: &Path) -> CommandOutcome {
    let stdout = std::fs::read_to_string(output_dir.join("stdout.txt")).unwrap_or_default();
    let stderr = std::fs::read_to_string(output_dir.join("stderr.txt")).unwrap_or_default();
    let exit_code = std::fs::read_to_string(output_dir.join("exit_code.txt"))
        .ok()
        .and_then(|value| value.trim().parse::<i32>().ok());
    CommandOutcome {
        exit_code,
        stdout,
        stderr,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deepagent_builtins::bash_tool::CommandShell;

    #[test]
    fn p5_windows_sandbox_capture_baseline_returns_entire_file() {
        // Characterize the existing collector without launching a VM. WSB
        // MemoryInMB governs the guest; it does not bound these host strings.
        let root = tempfile::tempdir().unwrap();
        let text = format!("HEAD{}TAIL", "x".repeat(2 * 1024 * 1024));
        std::fs::write(root.path().join("stdout.txt"), &text).unwrap();
        std::fs::write(root.path().join("stderr.txt"), "诊断").unwrap();
        std::fs::write(root.path().join("exit_code.txt"), "7").unwrap();
        let result = read_windows_sandbox_output(root.path());
        assert_eq!(result.stdout, text);
        assert_eq!(result.stderr, "诊断");
        assert_eq!(result.exit_code, Some(7));
        eprintln!(
            "p5_windows_sandbox_capture returned_bytes={} bounded_64k={}",
            result.stdout.len(),
            result.stdout.len() <= 64 * 1024
        );
        assert!(
            result.stdout.len() > 64 * 1024,
            "baseline changed: re-evaluate collector"
        );
    }

    #[test]
    fn backend_profile_parses_stable_labels() {
        assert_eq!(
            SandboxBackendKind::parse("direct"),
            Some(SandboxBackendKind::Direct)
        );
        assert_eq!(SandboxBackendKind::parse("sandboxie"), None);
        assert_eq!(SandboxBackendKind::parse("windows_sandbox"), None);
        assert_eq!(SandboxBackendKind::parse("unknown"), None);
    }

    #[test]
    fn p1_policy_snapshot_keeps_workspace_boundary_and_prompt_independent() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let child = root.path().join("src");
        std::fs::create_dir_all(&child).unwrap();
        let profile = crate::settings::PermissionPreset::Default
            .to_effective_profile()
            .with_approval_prompt(crate::settings::ApprovalPrompt::Never);
        let policy = SandboxPolicy::from_profile(
            root.path(),
            &child,
            profile,
            SandboxNetworkPolicy::Disabled,
            false,
        )
        .unwrap();
        assert_eq!(
            policy.approval_prompt,
            crate::settings::ApprovalPrompt::Never
        );
        assert!(policy.permits_read(&child.join("file.txt")));
        assert!(policy.permits_write(&child.join("file.txt")));
        assert!(!policy.permits_write(&outside.path().join("outside.txt")));
        assert_eq!(policy.network, SandboxNetworkPolicy::Disabled);
        assert!(!policy.interactive);
    }

    #[test]
    fn p1_policy_rejects_cwd_outside_workspace_before_launch() {
        let workspace = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let error = SandboxPolicy::from_profile(
            workspace.path(),
            outside.path(),
            crate::settings::PermissionPreset::Default.to_effective_profile(),
            SandboxNetworkPolicy::Disabled,
            false,
        )
        .unwrap_err();
        assert!(error.to_string().contains("unsupported_policy"));
    }

    #[test]
    fn p2_lifecycle_audit_has_single_ordered_terminal_path() {
        let mut audit = SandboxExecutionAudit::planned(SandboxBackendKind::Direct);
        audit.push(SandboxLifecyclePhase::Prepared);
        audit.push(SandboxLifecyclePhase::Started);
        audit.push(SandboxLifecyclePhase::Terminated);
        audit.push(SandboxLifecyclePhase::Reaped);
        audit.push(SandboxLifecyclePhase::Completed);
        assert_eq!(
            audit.phases,
            vec![
                SandboxLifecyclePhase::Planned,
                SandboxLifecyclePhase::Prepared,
                SandboxLifecyclePhase::Started,
                SandboxLifecyclePhase::Terminated,
                SandboxLifecyclePhase::Reaped,
                SandboxLifecyclePhase::Completed,
            ]
        );
        assert!(audit.terminal.is_none());
    }

    #[test]
    fn windows_sandbox_wsb_maps_workspace_read_only_and_outputs_writable() {
        let temp = tempfile::tempdir().unwrap();
        let workspace = temp.path().join("workspace");
        let task = temp.path().join("task");
        let staging = temp.path().join("staging");
        let output = temp.path().join("output");
        std::fs::create_dir_all(&workspace).unwrap();
        std::fs::create_dir_all(&task).unwrap();
        std::fs::create_dir_all(&staging).unwrap();
        std::fs::create_dir_all(&output).unwrap();

        let plan = WindowsSandboxTaskPlan::new(WindowsSandboxTaskPlanRequest {
            command: "cargo test".into(),
            cwd: workspace.clone(),
            workspace_root: workspace.clone(),
            task_dir: task.clone(),
            staging_dir: staging.clone(),
            output_dir: output.clone(),
            sandbox_mode: crate::settings::SandboxMode::WorkspaceWrite,
            network: SandboxNetworkPolicy::Disabled,
            allow_writable_host_workspace: false,
            shell: CommandShell::Powershell,
            environment: Vec::new(),
        })
        .unwrap();

        let wsb = plan.wsb_xml();
        assert!(wsb.contains("<Networking>Disable</Networking>"));
        assert!(wsb.contains("<ReadOnly>true</ReadOnly>"));
        assert!(wsb.contains("<SandboxFolder>C:\\DeepAgent\\workspace</SandboxFolder>"));
        assert!(wsb.contains("<SandboxFolder>C:\\DeepAgent\\staging</SandboxFolder>"));
        assert!(wsb.contains("<SandboxFolder>C:\\DeepAgent\\output</SandboxFolder>"));
        assert!(wsb.contains("<Command>powershell.exe -ExecutionPolicy Bypass -File C:\\DeepAgent\\task\\run.ps1</Command>"));
        assert!(plan.task_script().contains("cargo test"));
    }

    #[test]
    fn windows_sandbox_network_policy_is_explicit() {
        let plan = minimal_windows_plan(SandboxNetworkPolicy::Enabled).unwrap();
        assert!(plan.wsb_xml().contains("<Networking>Enable</Networking>"));
        let plan = minimal_windows_plan(SandboxNetworkPolicy::Disabled).unwrap();
        assert!(plan.wsb_xml().contains("<Networking>Disable</Networking>"));
    }

    #[test]
    fn windows_sandbox_full_access_requires_writable_host_approval() {
        let temp = tempfile::tempdir().unwrap();
        let workspace = temp.path().join("workspace");
        let task = temp.path().join("task");
        let staging = temp.path().join("staging");
        let output = temp.path().join("output");
        std::fs::create_dir_all(&workspace).unwrap();
        std::fs::create_dir_all(&task).unwrap();
        std::fs::create_dir_all(&staging).unwrap();
        std::fs::create_dir_all(&output).unwrap();

        let denied = WindowsSandboxTaskPlan::new(WindowsSandboxTaskPlanRequest {
            command: "echo hi".into(),
            cwd: workspace.clone(),
            workspace_root: workspace.clone(),
            task_dir: task.clone(),
            staging_dir: staging.clone(),
            output_dir: output.clone(),
            sandbox_mode: crate::settings::SandboxMode::FullAccess,
            network: SandboxNetworkPolicy::Disabled,
            allow_writable_host_workspace: false,
            shell: CommandShell::Powershell,
            environment: Vec::new(),
        });
        assert!(denied.unwrap_err().to_string().contains("approval"));

        let approved = WindowsSandboxTaskPlan::new(WindowsSandboxTaskPlanRequest {
            command: "echo hi".into(),
            cwd: workspace.clone(),
            workspace_root: workspace,
            task_dir: task,
            staging_dir: staging,
            output_dir: output,
            sandbox_mode: crate::settings::SandboxMode::FullAccess,
            network: SandboxNetworkPolicy::Disabled,
            allow_writable_host_workspace: true,
            shell: CommandShell::Powershell,
            environment: Vec::new(),
        })
        .unwrap();
        assert!(approved.wsb_xml().contains("<ReadOnly>false</ReadOnly>"));
    }

    #[test]
    fn windows_sandbox_rejects_cwd_outside_workspace() {
        let temp = tempfile::tempdir().unwrap();
        let workspace = temp.path().join("workspace");
        let outside = temp.path().join("outside");
        let task = temp.path().join("task");
        let staging = temp.path().join("staging");
        let output = temp.path().join("output");
        for dir in [&workspace, &outside, &task, &staging, &output] {
            std::fs::create_dir_all(dir).unwrap();
        }

        let err = WindowsSandboxTaskPlan::new(WindowsSandboxTaskPlanRequest {
            command: "echo hi".into(),
            cwd: outside,
            workspace_root: workspace,
            task_dir: task,
            staging_dir: staging,
            output_dir: output,
            sandbox_mode: crate::settings::SandboxMode::WorkspaceWrite,
            network: SandboxNetworkPolicy::Disabled,
            allow_writable_host_workspace: false,
            shell: CommandShell::Powershell,
            environment: Vec::new(),
        })
        .unwrap_err();
        assert!(err.to_string().contains("outside workspace"));
    }

    #[test]
    fn collects_windows_sandbox_artifacts() {
        let temp = tempfile::tempdir().unwrap();
        let output = temp.path().join("output");
        let artifacts = temp.path().join("artifacts");
        std::fs::create_dir_all(output.join("nested")).unwrap();
        std::fs::write(output.join("stdout.txt"), "hello").unwrap();
        std::fs::write(output.join("nested").join("report.txt"), "ok").unwrap();

        let copied = collect_artifacts(&output, &artifacts).unwrap();
        assert_eq!(copied.len(), 2);
        assert_eq!(
            std::fs::read_to_string(artifacts.join("nested").join("report.txt")).unwrap(),
            "ok"
        );
    }

    #[tokio::test]
    async fn windows_sandbox_unavailable_does_not_fallback_to_direct() {
        let backend = WindowsSandboxBackend::unavailable("Windows Sandbox is not installed");
        let request = SandboxExecutionRequest {
            command: "echo should-not-run".into(),
            cwd: std::env::current_dir().unwrap(),
            workspace_root: std::env::current_dir().unwrap(),
            shell: CommandShell::Powershell,
            timeout: std::time::Duration::from_secs(1),
            cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            environment: Vec::new(),
            sandbox_mode: crate::settings::SandboxMode::WorkspaceWrite,
            network: SandboxNetworkPolicy::Disabled,
            allow_writable_host_workspace: false,
        };

        let err = backend.execute(request).await.unwrap_err();
        assert!(err.to_string().contains("unavailable"));
    }

    #[tokio::test]
    async fn p2_cancelled_command_is_rejected_with_stable_error_code() {
        let backend: Arc<dyn SandboxBackend> = Arc::new(DirectSandboxBackend::new());
        let executor = SandboxBackendCommandExecutor::new(
            backend,
            std::env::current_dir().unwrap(),
            crate::settings::SandboxMode::WorkspaceWrite,
        );
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let error = executor
            .run_controlled(
                "echo must-not-run",
                ".",
                CommandShell::Auto,
                cancel,
                Duration::from_secs(1),
            )
            .await
            .unwrap_err();
        assert!(error.to_string().contains("cancelled"));
    }

    #[test]
    fn registry_rejects_unavailable_explicit_backend_without_fallback() {
        let direct: Arc<dyn SandboxBackend> = Arc::new(DirectSandboxBackend::new());
        let windows: Arc<dyn SandboxBackend> =
            Arc::new(WindowsSandboxBackend::unavailable("test fixture disabled"));
        let registry =
            SandboxBackendRegistry::new(SandboxBackendKind::Direct, vec![direct, windows]);
        let error = match registry.resolve(Some(SandboxBackendKind::WindowsSandbox)) {
            Ok(_) => panic!("unavailable explicit backend unexpectedly resolved"),
            Err(error) => error,
        };
        assert!(error.to_string().contains("windows_sandbox"));
        assert!(error.to_string().contains("unavailable"));
        let (_, selected) = registry.resolve(None).unwrap();
        assert_eq!(selected.capabilities().kind, SandboxBackendKind::Direct);
    }

    fn minimal_windows_plan(
        network: SandboxNetworkPolicy,
    ) -> deepagent_core::error::Result<WindowsSandboxTaskPlan> {
        let root = tempfile::tempdir().unwrap().keep();
        let workspace = root.join("workspace");
        let task = root.join("task");
        let staging = root.join("staging");
        let output = root.join("output");
        for dir in [&workspace, &task, &staging, &output] {
            std::fs::create_dir_all(dir).unwrap();
        }
        WindowsSandboxTaskPlan::new(WindowsSandboxTaskPlanRequest {
            command: "echo hi".into(),
            cwd: workspace.clone(),
            workspace_root: workspace,
            task_dir: task,
            staging_dir: staging,
            output_dir: output,
            sandbox_mode: crate::settings::SandboxMode::WorkspaceWrite,
            network,
            allow_writable_host_workspace: false,
            shell: CommandShell::Powershell,
            environment: Vec::new(),
        })
    }
}
