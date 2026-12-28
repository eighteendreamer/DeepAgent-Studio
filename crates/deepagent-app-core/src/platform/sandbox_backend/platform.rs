//! Platform sandboxes used by the production registry.
//!
//! The implementation deliberately keeps the existing `SandboxBackend` seam.
//! Linux and macOS launch the selected shell through their native policy tool.
//! Windows only advertises a helper that has been explicitly provisioned by the
//! application. A missing helper is an unavailable backend and never becomes
//! direct host execution.

use super::{
    sandbox_error, SandboxBackend, SandboxBackendKind, SandboxCapabilities,
    SandboxExecutionRequest, SandboxExecutionResult, SandboxNetworkPolicy,
};
use async_trait::async_trait;
use deepagent_builtins::bash_tool::{CapturedCommand, CommandExecutor, SystemExecutor};
use deepagent_core::error::Result;
use deepagent_tools::ToolExecutionContext;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct PlatformSandboxBackend {
    kind: SandboxBackendKind,
    executable: Option<PathBuf>,
    reason: Option<String>,
    executor: SystemExecutor,
}

impl PlatformSandboxBackend {
    pub fn new(kind: SandboxBackendKind, executable: Option<PathBuf>) -> Self {
        let reason = executable.as_ref().and_then(|path| {
            if path.is_file() {
                None
            } else {
                Some(format!("sandbox helper does not exist: {}", path.display()))
            }
        });
        Self {
            kind,
            executable,
            reason,
            executor: SystemExecutor,
        }
    }

    pub fn unavailable(kind: SandboxBackendKind, reason: impl Into<String>) -> Self {
        Self {
            kind,
            executable: None,
            reason: Some(reason.into()),
            executor: SystemExecutor,
        }
    }

    fn available_path(&self) -> Result<&Path> {
        self.executable.as_deref().ok_or_else(|| {
            sandbox_error(
                super::SandboxErrorCode::SandboxUnavailable,
                self.reason
                    .clone()
                    .unwrap_or_else(|| "platform sandbox helper is unavailable".to_string()),
            )
        })
    }

    fn wrap_command(&self, request: &SandboxExecutionRequest, executable: &Path) -> Result<String> {
        match self.kind {
            SandboxBackendKind::LinuxBubblewrap => {
                if !cfg!(target_os = "linux") {
                    return Err(sandbox_error(
                        super::SandboxErrorCode::SandboxUnavailable,
                        "bubblewrap backend requires Linux",
                    ));
                }
                let workspace = request.workspace_root.to_string_lossy();
                let cwd = request.cwd.to_string_lossy();
                let mut args = vec![
                    quote_posix(executable.to_string_lossy().as_ref()),
                    "--die-with-parent".to_string(),
                    "--unshare-user".to_string(),
                    "--unshare-pid".to_string(),
                    "--proc".to_string(),
                    "/proc".to_string(),
                    "--dev".to_string(),
                    "/dev".to_string(),
                    "--tmpfs".to_string(),
                    "/tmp".to_string(),
                    "--ro-bind".to_string(),
                    "/".to_string(),
                    "/".to_string(),
                ];
                if request.sandbox_mode != crate::settings::SandboxMode::ReadOnly {
                    args.extend([
                        "--bind".to_string(),
                        quote_posix(workspace.as_ref()),
                        quote_posix(workspace.as_ref()),
                    ]);
                }
                if request.network == SandboxNetworkPolicy::Disabled {
                    args.push("--unshare-net".to_string());
                }
                args.extend([
                    "--chdir".to_string(),
                    quote_posix(cwd.as_ref()),
                    "--".to_string(),
                    "/bin/sh".to_string(),
                    "-lc".to_string(),
                    quote_posix(&request.command),
                ]);
                Ok(args.join(" "))
            }
            SandboxBackendKind::MacosSeatbelt => {
                if !cfg!(target_os = "macos") {
                    return Err(sandbox_error(
                        super::SandboxErrorCode::SandboxUnavailable,
                        "Seatbelt backend requires macOS",
                    ));
                }
                let policy = seatbelt_policy(request);
                Ok(format!(
                    "{} -p {} /bin/sh -lc {}",
                    quote_posix(executable.to_string_lossy().as_ref()),
                    quote_posix(&policy),
                    quote_posix(&request.command)
                ))
            }
            SandboxBackendKind::WindowsMxc | SandboxBackendKind::WindowsRestrictedToken => {
                Err(sandbox_error(
                    super::SandboxErrorCode::SandboxUnavailable,
                    "Windows native helper execution is not available in this build",
                ))
            }
            _ => Err(sandbox_error(
                super::SandboxErrorCode::InvalidBackend,
                format!("{} is not a platform backend", self.kind.label()),
            )),
        }
    }
}

#[async_trait]
impl SandboxBackend for PlatformSandboxBackend {
    fn capabilities(&self) -> SandboxCapabilities {
        SandboxCapabilities {
            kind: self.kind,
            available: self.reason.is_none(),
            supports_one_shot: true,
            supports_interactive_pty: false,
            supports_network_toggle: matches!(
                self.kind,
                SandboxBackendKind::LinuxBubblewrap | SandboxBackendKind::MacosSeatbelt
            ),
            supports_readonly_mapping: true,
            message: self
                .reason
                .clone()
                .unwrap_or_else(|| format!("{} platform sandbox", self.kind.label())),
        }
    }

    async fn execute_captured(&self, request: SandboxExecutionRequest) -> Result<CapturedCommand> {
        let executable = self.available_path()?;
        let wrapped = self.wrap_command(&request, executable)?;
        self.executor
            .run_captured(
                &wrapped,
                &request.cwd.to_string_lossy(),
                deepagent_builtins::bash_tool::CommandShell::Sh,
                ToolExecutionContext::new(request.cancel).with_timeout(request.timeout),
                &request.environment,
            )
            .await
    }

    async fn execute(&self, request: SandboxExecutionRequest) -> Result<SandboxExecutionResult> {
        let captured = self.execute_captured(request).await?;
        if captured.cancelled {
            return Err(sandbox_error(
                super::SandboxErrorCode::Cancelled,
                "platform sandbox process was cancelled",
            ));
        }
        if captured.timed_out {
            return Err(sandbox_error(
                super::SandboxErrorCode::Timeout,
                "platform sandbox process timed out",
            ));
        }
        Ok(SandboxExecutionResult {
            outcome: captured.outcome,
            backend: self.kind,
            artifacts: Vec::new(),
        })
    }
}

pub fn host_sandbox_backends(
    task_root: impl AsRef<Path>,
) -> Vec<std::sync::Arc<dyn SandboxBackend>> {
    let task_root = task_root.as_ref();
    let mut backends: Vec<std::sync::Arc<dyn SandboxBackend>> = Vec::new();
    #[cfg(target_os = "linux")]
    {
        let bwrap = std::env::var_os("DEEPAGENT_BWRAP")
            .map(PathBuf::from)
            .or_else(|| find_on_path("bwrap"));
        backends.push(std::sync::Arc::new(PlatformSandboxBackend::new(
            SandboxBackendKind::LinuxBubblewrap,
            bwrap,
        )));
    }
    #[cfg(target_os = "macos")]
    {
        backends.push(std::sync::Arc::new(PlatformSandboxBackend::new(
            SandboxBackendKind::MacosSeatbelt,
            Some(PathBuf::from("/usr/bin/sandbox-exec")),
        )));
    }
    #[cfg(windows)]
    {
        let helper = std::env::var_os("DEEPAGENT_WINDOWS_MXC_HELPER")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::current_exe().ok().and_then(|exe| {
                    exe.parent()
                        .map(|dir| dir.join("resources/sandbox/deepagent-command-runner.exe"))
                })
            });
        backends.push(std::sync::Arc::new(PlatformSandboxBackend::new(
            SandboxBackendKind::WindowsMxc,
            helper,
        )));
        backends.push(std::sync::Arc::new(PlatformSandboxBackend::unavailable(
            SandboxBackendKind::WindowsRestrictedToken,
            format!(
                "Restricted Token adapter requires explicit setup under {}",
                task_root.display()
            ),
        )));
    }
    backends
}

pub fn host_default_sandbox_backend() -> SandboxBackendKind {
    #[cfg(target_os = "linux")]
    {
        SandboxBackendKind::LinuxBubblewrap
    }
    #[cfg(target_os = "macos")]
    {
        SandboxBackendKind::MacosSeatbelt
    }
    #[cfg(windows)]
    {
        SandboxBackendKind::WindowsMxc
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        SandboxBackendKind::Direct
    }
}

#[cfg(target_os = "linux")]
fn find_on_path(name: &str) -> Option<PathBuf> {
    std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths).find_map(|dir| {
            let candidate = dir.join(name);
            candidate.is_file().then_some(candidate)
        })
    })
}

fn quote_posix(value: &str) -> String {
    format!("'{}'", value.replace('\'', "'\"'\"'"))
}

fn seatbelt_policy(request: &SandboxExecutionRequest) -> String {
    let workspace = quote_sbpl_path(&request.workspace_root);
    let cwd = quote_sbpl_path(&request.cwd);
    let mut policy = format!(
        "(version 1)\n\
         (deny default)\n\
         (allow process-exec)\n\
         (allow process-fork)\n\
         (allow signal)\n\
         (allow sysctl-read)\n\
         (allow file-read* (subpath \"/System\") (subpath \"/usr\") (subpath \"/bin\") (subpath \"/sbin\") (subpath \"/private/etc\"))\n\
         (allow file-read* (subpath {workspace}))\n\
         (allow file-read* (subpath {cwd}))\n\
         (allow file-write* (subpath \"/private/tmp\"))\n",
    );
    if request.sandbox_mode != crate::settings::SandboxMode::ReadOnly {
        policy.push_str(&format!("(allow file-write* (subpath {workspace}))\n"));
    }
    if request.network == SandboxNetworkPolicy::Enabled {
        policy.push_str("(allow network-outbound)\n(allow network-inbound)\n");
    }
    policy
}

fn quote_sbpl_path(path: &Path) -> String {
    format!(
        "\"{}\"",
        path.to_string_lossy()
            .replace('\\', "\\\\")
            .replace('"', "\\\"")
    )
}
