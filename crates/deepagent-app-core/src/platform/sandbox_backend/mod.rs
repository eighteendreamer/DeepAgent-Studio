//! Unified sandbox backend boundary for captured commands and terminal sessions.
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
    CommandExecutor, CommandOutcome, CommandShell, NativeProgram, SystemExecutor,
};
use deepagent_core::error::{CoreError, Result};
use deepagent_tools::ToolExecutionContext;
use serde::{Deserialize, Serialize};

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
}

impl SandboxBackendKind {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Direct => "direct",
            Self::WindowsMxc => "windows_mxc",
            Self::WindowsRestrictedToken => "windows_restricted_token",
            Self::LinuxBubblewrap => "linux_bubblewrap",
            Self::MacosSeatbelt => "macos_seatbelt",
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

    pub fn supported(&self, kind: SandboxBackendKind) -> Option<bool> {
        self.backends
            .get(&kind)
            .map(|backend| backend.is_supported())
    }

    pub fn ready(&self, kind: SandboxBackendKind) -> Option<bool> {
        self.backends.get(&kind).map(|backend| backend.is_ready())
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
        if !backend.is_ready() {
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

    /// Native launches must be implemented by the selected backend itself.
    async fn execute_program(
        &self,
        _request: SandboxExecutionRequest,
        _program: &NativeProgram,
        _context: ToolExecutionContext,
    ) -> Result<deepagent_builtins::bash_tool::CapturedCommand> {
        Err(sandbox_error(
            SandboxErrorCode::UnsupportedPolicy,
            "native process unavailable",
        ))
    }

    /// Allow the typed workflow HTTP broker to make an explicitly approved
    /// public request on behalf of this backend.
    ///
    /// Platform sandboxes keep this disabled because the broker is a host
    /// network capability. A backend must opt in only when it provides the
    /// separate containment and audit guarantees required by that workflow.
    fn allows_workflow_http_broker(&self) -> bool {
        false
    }

    fn is_supported(&self) -> bool {
        self.capabilities().available
    }

    fn is_ready(&self) -> bool {
        self.capabilities().available
    }

    /// Produce a launcher for the existing PTY owner. Never open a host shell
    /// when an isolated backend cannot provide a command session.
    fn prepare_pty(
        &self,
        _policy: &SandboxPolicy,
        _command: &str,
        _shell: CommandShell,
        _environment: &std::collections::BTreeMap<String, String>,
    ) -> Result<portable_pty::CommandBuilder> {
        Err(sandbox_error(
            SandboxErrorCode::UnsupportedPolicy,
            "selected backend does not support command sessions",
        ))
    }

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

pub use platform::{
    host_default_sandbox_backend, host_sandbox_backends, host_sandbox_backends_async_probe,
    PlatformSandboxBackend,
};

impl DirectSandboxBackend {
    pub fn new() -> Self {
        Self::default()
    }
}

#[async_trait]
impl SandboxBackend for DirectSandboxBackend {
    async fn execute_program(
        &self,
        request: SandboxExecutionRequest,
        program: &NativeProgram,
        context: ToolExecutionContext,
    ) -> Result<deepagent_builtins::bash_tool::CapturedCommand> {
        if request.sandbox_mode != SandboxMode::FullAccess {
            return Err(sandbox_error(
                SandboxErrorCode::UnsupportedPolicy,
                "direct processes require full access",
            ));
        }
        self.executor
            .run_program(
                program,
                &request.cwd.to_string_lossy(),
                context,
                &request.environment,
            )
            .await
    }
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
    async fn run_program(
        &self,
        program: &NativeProgram,
        cwd: &str,
        context: ToolExecutionContext,
        environment: &[(String, String)],
    ) -> Result<deepagent_builtins::bash_tool::CapturedCommand> {
        self.backend
            .execute_program(
                SandboxExecutionRequest {
                    command: String::new(),
                    cwd: cwd.into(),
                    workspace_root: self.workspace_root.clone(),
                    shell: CommandShell::Auto,
                    timeout: context.timeout(),
                    cancel: context.cancel_flag(),
                    environment: environment.to_vec(),
                    sandbox_mode: self.current_mode(),
                    network: self.network,
                    allow_writable_host_workspace: self.allow_writable_host_workspace,
                },
                program,
                context,
            )
            .await
    }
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
    fn backend_kind(&self) -> &'static str {
        self.backend.capabilities().kind.label()
    }
    fn environment_policy(&self) -> &'static str {
        "sandbox_overlay"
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

#[cfg(test)]
pub(crate) fn test_isolated_backend_registry() -> Arc<SandboxBackendRegistry> {
    #[derive(Debug, Clone, Copy)]
    struct TestIsolatedBackend;

    #[async_trait]
    impl SandboxBackend for TestIsolatedBackend {
        fn capabilities(&self) -> SandboxCapabilities {
            SandboxCapabilities {
                kind: SandboxBackendKind::LinuxBubblewrap,
                available: true,
                supports_one_shot: true,
                supports_interactive_pty: false,
                supports_network_toggle: true,
                supports_readonly_mapping: true,
                message: "test isolated sandbox backend".to_string(),
            }
        }

        fn allows_workflow_http_broker(&self) -> bool {
            true
        }

        async fn execute(
            &self,
            _request: SandboxExecutionRequest,
        ) -> Result<SandboxExecutionResult> {
            Err(CoreError::other(
                "test isolated sandbox backend must not execute commands",
            ))
        }
    }

    Arc::new(SandboxBackendRegistry::new(
        SandboxBackendKind::LinuxBubblewrap,
        vec![
            Arc::new(TestIsolatedBackend) as Arc<dyn SandboxBackend>,
            Arc::new(DirectSandboxBackend::new()) as Arc<dyn SandboxBackend>,
        ],
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use deepagent_builtins::bash_tool::CommandShell;

    #[test]
    fn backend_profile_parses_native_labels_and_rejects_removed_backends() {
        assert_eq!(
            SandboxBackendKind::parse("direct"),
            Some(SandboxBackendKind::Direct)
        );
        assert_eq!(
            SandboxBackendKind::parse("windows_mxc"),
            Some(SandboxBackendKind::WindowsMxc)
        );
        assert_eq!(SandboxBackendKind::parse("sandboxie"), None);
        assert_eq!(SandboxBackendKind::parse("windows_sandbox"), None);
    }

    #[test]
    fn policy_snapshot_keeps_workspace_boundary_and_prompt_independent() {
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
    }

    #[test]
    fn policy_rejects_cwd_outside_workspace_before_launch() {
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

    #[tokio::test]
    async fn cancelled_command_is_rejected_with_stable_error_code() {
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
        let registry = SandboxBackendRegistry::new(SandboxBackendKind::Direct, vec![direct]);
        let error = match registry.resolve(Some(SandboxBackendKind::WindowsMxc)) {
            Ok(_) => panic!("unconfigured backend unexpectedly resolved"),
            Err(error) => error,
        };
        assert!(error.to_string().contains("not configured"));
        let (_, selected) = registry.resolve(None).unwrap();
        assert_eq!(selected.capabilities().kind, SandboxBackendKind::Direct);
    }

    #[test]
    fn registry_distinguishes_supported_from_ready_without_fallback() {
        #[derive(Debug, Clone, Copy)]
        struct PendingBackend;

        #[async_trait]
        impl SandboxBackend for PendingBackend {
            fn capabilities(&self) -> SandboxCapabilities {
                SandboxCapabilities {
                    kind: SandboxBackendKind::WindowsMxc,
                    available: false,
                    supports_one_shot: true,
                    supports_interactive_pty: false,
                    supports_network_toggle: true,
                    supports_readonly_mapping: true,
                    message: "Windows MXC strict isolation probe is still running".to_string(),
                }
            }

            fn is_supported(&self) -> bool {
                true
            }

            async fn execute(
                &self,
                _request: SandboxExecutionRequest,
            ) -> Result<SandboxExecutionResult> {
                Err(CoreError::other("pending backend must not execute"))
            }
        }

        let registry = SandboxBackendRegistry::new(
            SandboxBackendKind::WindowsMxc,
            [Arc::new(PendingBackend) as Arc<dyn SandboxBackend>],
        );
        assert_eq!(
            registry.supported(SandboxBackendKind::WindowsMxc),
            Some(true)
        );
        assert_eq!(registry.ready(SandboxBackendKind::WindowsMxc), Some(false));
        assert!(registry.resolve(None).is_err());
    }
}
