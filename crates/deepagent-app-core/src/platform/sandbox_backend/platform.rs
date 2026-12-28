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
#[cfg(windows)]
use serde::{Deserialize, Serialize};
#[cfg(windows)]
use std::io::Write;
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
        let reason = match executable.as_ref() {
            None => Some(format!("{} sandbox helper is not configured", kind.label())),
            Some(path) if !path.is_file() => {
                Some(format!("sandbox helper does not exist: {}", path.display()))
            }
            Some(path) => {
                #[cfg(windows)]
                {
                    (kind == SandboxBackendKind::WindowsMxc)
                        .then(|| verify_windows_helper(path).err())
                        .flatten()
                }
                #[cfg(not(windows))]
                {
                    let _ = (kind, path);
                    None
                }
            }
        };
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
                    "Windows native helper execution must use the MXC request path",
                ))
            }
            _ => Err(sandbox_error(
                super::SandboxErrorCode::InvalidBackend,
                format!("{} is not a platform backend", self.kind.label()),
            )),
        }
    }

    #[cfg(windows)]
    async fn execute_windows_mxc(
        &self,
        request: SandboxExecutionRequest,
    ) -> Result<CapturedCommand> {
        let executable = self.available_path()?;
        let mut request_file = tempfile::NamedTempFile::new().map_err(|error| {
            sandbox_error(
                super::SandboxErrorCode::LaunchFailed,
                format!("create MXC request file failed: {error}"),
            )
        })?;
        let request_payload = WindowsMxcRequest {
            command: request.command,
            cwd: request.cwd.to_string_lossy().into_owned(),
            workspace_root: request.workspace_root.to_string_lossy().into_owned(),
            shell: request.shell.resolved_label().to_string(),
            timeout_ms: request.timeout.as_millis().try_into().unwrap_or(u32::MAX),
            environment: request.environment,
            sandbox_mode: match request.sandbox_mode {
                crate::settings::SandboxMode::ReadOnly => "read_only",
                crate::settings::SandboxMode::WorkspaceWrite => "workspace_write",
                crate::settings::SandboxMode::FullAccess => {
                    return Err(sandbox_error(
                        super::SandboxErrorCode::UnsupportedPolicy,
                        "Windows MXC does not accept FullAccess requests",
                    ));
                }
            }
            .to_string(),
            network: match request.network {
                SandboxNetworkPolicy::Enabled => "enabled",
                SandboxNetworkPolicy::Disabled => "disabled",
            }
            .to_string(),
        };
        serde_json::to_writer(&mut request_file, &request_payload).map_err(|error| {
            sandbox_error(
                super::SandboxErrorCode::LaunchFailed,
                format!("write MXC request file failed: {error}"),
            )
        })?;
        request_file.flush().map_err(|error| {
            sandbox_error(
                super::SandboxErrorCode::LaunchFailed,
                format!("flush MXC request file failed: {error}"),
            )
        })?;

        let command = format!(
            "{} --request-file {}",
            quote_windows_arg(executable.to_string_lossy().as_ref()),
            quote_windows_arg(request_file.path().to_string_lossy().as_ref())
        );
        self.executor
            .run_captured(
                &command,
                &request_payload.cwd,
                deepagent_builtins::bash_tool::CommandShell::Cmd,
                ToolExecutionContext::new(request.cancel).with_timeout(request.timeout),
                &[],
            )
            .await
    }
}

#[cfg(windows)]
#[derive(Debug, Serialize)]
struct WindowsMxcRequest {
    command: String,
    cwd: String,
    workspace_root: String,
    shell: String,
    timeout_ms: u32,
    environment: Vec<(String, String)>,
    sandbox_mode: String,
    network: String,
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
                SandboxBackendKind::WindowsMxc
                    | SandboxBackendKind::LinuxBubblewrap
                    | SandboxBackendKind::MacosSeatbelt
            ),
            supports_readonly_mapping: true,
            message: self
                .reason
                .clone()
                .unwrap_or_else(|| format!("{} platform sandbox", self.kind.label())),
        }
    }

    async fn execute_captured(&self, request: SandboxExecutionRequest) -> Result<CapturedCommand> {
        #[cfg(windows)]
        if self.kind == SandboxBackendKind::WindowsMxc {
            return self.execute_windows_mxc(request).await;
        }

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
        let windows_backend = match helper.as_deref() {
            Some(path) => match probe_windows_mxc(path) {
                None => PlatformSandboxBackend::new(SandboxBackendKind::WindowsMxc, helper),
                Some(reason) => {
                    PlatformSandboxBackend::unavailable(SandboxBackendKind::WindowsMxc, reason)
                }
            },
            None => PlatformSandboxBackend::new(SandboxBackendKind::WindowsMxc, helper),
        };
        backends.push(std::sync::Arc::new(windows_backend));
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

#[cfg(windows)]
#[derive(Debug, Deserialize)]
struct SandboxManifest {
    protocol: String,
    helpers: SandboxManifestHelpers,
    verification: SandboxManifestVerification,
}

#[cfg(windows)]
#[derive(Debug, Deserialize)]
struct SandboxManifestHelpers {
    windows: Vec<SandboxManifestHelper>,
}

#[cfg(windows)]
#[derive(Debug, Deserialize)]
struct SandboxManifestHelper {
    id: String,
    required: bool,
    bundled: bool,
    sha256: Option<String>,
}

#[cfg(windows)]
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SandboxManifestVerification {
    signature_required: bool,
    digest_required: bool,
    protocol_compatibility_required: bool,
}

#[cfg(windows)]
fn verify_windows_helper(helper: &Path) -> std::result::Result<(), String> {
    let manifest_path = helper
        .parent()
        .map(|parent| parent.join("manifest.json"))
        .ok_or_else(|| "sandbox helper has no resource directory".to_string())?;
    let manifest: SandboxManifest =
        serde_json::from_slice(&std::fs::read(&manifest_path).map_err(|error| {
            format!("read sandbox manifest {}: {error}", manifest_path.display())
        })?)
        .map_err(|error| {
            format!(
                "decode sandbox manifest {}: {error}",
                manifest_path.display()
            )
        })?;
    if manifest.verification.protocol_compatibility_required
        && manifest.protocol != "native-sandbox-v1"
    {
        return Err(format!(
            "sandbox manifest protocol mismatch: {}",
            manifest.protocol
        ));
    }
    let entry = manifest
        .helpers
        .windows
        .into_iter()
        .find(|entry| entry.id == "deepagent-command-runner")
        .ok_or_else(|| "sandbox manifest does not declare deepagent-command-runner".to_string())?;
    if entry.required && !entry.bundled {
        return Err("required Windows sandbox helper is not bundled".to_string());
    }
    if manifest.verification.digest_required {
        let expected = entry
            .sha256
            .filter(|digest| {
                digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit())
            })
            .ok_or_else(|| "sandbox manifest has no valid helper SHA-256".to_string())?;
        let actual = crate::runtime_service::sha256_file(helper)
            .map_err(|error| format!("hash Windows sandbox helper: {error}"))?;
        if !actual.eq_ignore_ascii_case(&expected) {
            return Err(format!(
                "Windows sandbox helper digest mismatch: expected {expected}, got {actual}"
            ));
        }
    }
    if manifest.verification.signature_required {
        verify_windows_authenticode(helper)?;
    }
    Ok(())
}

#[cfg(windows)]
fn verify_windows_authenticode(helper: &Path) -> std::result::Result<(), String> {
    let escaped = helper.to_string_lossy().replace('\'', "''");
    let script = format!(
        "$signature = Get-AuthenticodeSignature -LiteralPath '{}'; if ($signature.Status -ne 'Valid') {{ exit 1 }}",
        escaped
    );
    let output = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .map_err(|error| format!("verify Windows sandbox Authenticode signature: {error}"))?;
    if output.status.success() {
        Ok(())
    } else {
        let details = String::from_utf8_lossy(&output.stderr).trim().to_string();
        Err(if details.is_empty() {
            format!(
                "Windows sandbox helper Authenticode status is not Valid ({})",
                output.status
            )
        } else {
            format!("Windows sandbox helper Authenticode verification failed: {details}")
        })
    }
}

#[cfg(windows)]
fn probe_windows_mxc(helper: &Path) -> Option<String> {
    match std::process::Command::new(helper).arg("--probe").output() {
        Ok(output) if output.status.success() => None,
        Ok(output) => {
            let mut details = String::from_utf8_lossy(&output.stderr).trim().to_string();
            if details.is_empty() {
                details = format!("probe exited with {}", output.status);
            }
            Some(format!(
                "Windows MXC strict isolation probe failed: {details}"
            ))
        }
        Err(error) => Some(format!(
            "Windows MXC strict isolation probe could not start: {error}"
        )),
    }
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

#[cfg(windows)]
fn quote_windows_arg(value: &str) -> String {
    if value.is_empty() {
        return "\"\"".to_string();
    }
    let mut output = String::with_capacity(value.len() + 2);
    output.push('"');
    let mut backslashes = 0usize;
    for character in value.chars() {
        match character {
            '\\' => backslashes += 1,
            '"' => {
                output.push_str(&"\\".repeat(backslashes * 2 + 1));
                output.push('"');
                backslashes = 0;
            }
            _ => {
                output.push_str(&"\\".repeat(backslashes));
                backslashes = 0;
                output.push(character);
            }
        }
    }
    output.push_str(&"\\".repeat(backslashes * 2));
    output.push('"');
    output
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
