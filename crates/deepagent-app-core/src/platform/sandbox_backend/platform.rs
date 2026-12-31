//! Platform sandboxes used by the production registry.
//!
//! The implementation deliberately keeps the existing `SandboxBackend` seam.
//! Linux and macOS launch the selected shell through their native policy tool.
//! Windows only advertises a helper that has been explicitly provisioned by the
//! application. A missing helper is an unavailable backend and never becomes
//! direct host execution.

use super::{
    sandbox_error, SandboxBackend, SandboxBackendKind, SandboxCapabilities,
    SandboxExecutionRequest, SandboxExecutionResult, SandboxNetworkPolicy, SandboxPolicy,
};
use async_trait::async_trait;
use deepagent_builtins::bash_tool::{
    CapturedCommand, CommandExecutor, CommandShell, NativeProgram, SystemExecutor,
};
use deepagent_core::error::Result;
use deepagent_tools::ToolExecutionContext;
#[cfg(windows)]
use serde::{Deserialize, Serialize};
#[cfg(windows)]
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

const MXC_PROBE_PENDING: &str = "Windows MXC strict isolation probe is still running";

impl SandboxCapabilities {
    /// Report the transient startup probe separately from a terminal failure.
    pub fn probe_pending(&self) -> bool {
        self.kind == SandboxBackendKind::WindowsMxc
            && !self.available
            && self.message == MXC_PROBE_PENDING
    }
}

#[derive(Debug, Clone)]
pub struct PlatformSandboxBackend {
    kind: SandboxBackendKind,
    executable: Option<PathBuf>,
    supported: bool,
    reason: Arc<RwLock<Option<String>>>,
    executor: SystemExecutor,
}

impl PlatformSandboxBackend {
    pub fn new(kind: SandboxBackendKind, executable: Option<PathBuf>) -> Self {
        let (supported, reason) = match executable.as_ref() {
            None => (
                false,
                Some(format!("{} sandbox helper is not configured", kind.label())),
            ),
            Some(path) if !path.is_file() => (
                false,
                Some(format!("sandbox helper does not exist: {}", path.display())),
            ),
            Some(path) => {
                #[cfg(windows)]
                {
                    if kind == SandboxBackendKind::WindowsMxc {
                        match verify_windows_helper(path) {
                            Ok(()) => (true, None),
                            Err(error) => (false, Some(error)),
                        }
                    } else {
                        (true, None)
                    }
                }
                #[cfg(not(windows))]
                {
                    let _ = (kind, path);
                    (true, None)
                }
            }
        };
        Self {
            kind,
            executable,
            supported,
            reason: Arc::new(RwLock::new(reason)),
            executor: SystemExecutor,
        }
    }

    pub fn unavailable(kind: SandboxBackendKind, reason: impl Into<String>) -> Self {
        Self {
            kind,
            executable: None,
            supported: false,
            reason: Arc::new(RwLock::new(Some(reason.into()))),
            executor: SystemExecutor,
        }
    }

    fn current_reason(&self) -> Option<String> {
        match self.reason.read() {
            Ok(reason) => reason.clone(),
            Err(poisoned) => poisoned.into_inner().clone(),
        }
    }

    fn set_reason(&self, reason: Option<String>) {
        match self.reason.write() {
            Ok(mut current) => *current = reason,
            Err(poisoned) => *poisoned.into_inner() = reason,
        }
    }

    #[cfg(windows)]
    fn mark_probe_pending(&self) {
        self.set_reason(Some(MXC_PROBE_PENDING.to_string()));
    }

    #[cfg(windows)]
    fn start_background_probe(self: &Arc<Self>) {
        let Some(helper) = self.executable.clone() else {
            return;
        };
        let reason = Arc::clone(&self.reason);
        let worker = std::thread::Builder::new()
            .name("deepagent-windows-mxc-probe".to_string())
            .spawn(move || {
                let result = probe_windows_mxc(&helper);
                match reason.write() {
                    Ok(mut current) => *current = result,
                    Err(poisoned) => *poisoned.into_inner() = result,
                }
            });
        if let Err(error) = worker {
            self.set_reason(Some(format!(
                "Windows MXC strict isolation probe worker could not start: {error}"
            )));
        }
    }

    fn available_path(&self) -> Result<&Path> {
        if self.current_reason().is_none() {
            if let Some(path) = self.executable.as_deref() {
                return Ok(path);
            }
        }
        Err(sandbox_error(
            super::SandboxErrorCode::SandboxUnavailable,
            self.current_reason()
                .unwrap_or_else(|| "platform sandbox helper is unavailable".to_string()),
        ))
    }

    fn unix_args(&self, request: &SandboxPolicy, command: &str) -> Result<Vec<String>> {
        let mut args = self.unix_launcher_args(request)?;
        args.extend(["/bin/sh".to_string(), "-lc".into(), command.into()]);
        Ok(args)
    }

    fn unix_launcher_args(&self, request: &SandboxPolicy) -> Result<Vec<String>> {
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
                        workspace.to_string(),
                        workspace.to_string(),
                    ]);
                }
                if request.network == SandboxNetworkPolicy::Disabled {
                    args.push("--unshare-net".to_string());
                }
                args.extend(["--chdir".to_string(), cwd.to_string(), "--".to_string()]);
                Ok(args)
            }
            SandboxBackendKind::MacosSeatbelt => {
                if !cfg!(target_os = "macos") {
                    return Err(sandbox_error(
                        super::SandboxErrorCode::SandboxUnavailable,
                        "Seatbelt backend requires macOS",
                    ));
                }
                Ok(vec!["-p".into(), seatbelt_policy(request)])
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
        native: Option<(&NativeProgram, ToolExecutionContext)>,
    ) -> Result<CapturedCommand> {
        let executable = self.available_path()?;
        let mut request_file = tempfile::NamedTempFile::new().map_err(|error| {
            sandbox_error(
                super::SandboxErrorCode::LaunchFailed,
                format!("create MXC request file failed: {error}"),
            )
        })?;
        let policy = request.policy(false)?;
        let mut request_payload = WindowsMxcRequest::new(
            &policy,
            request.command,
            request.shell,
            request.environment,
            Some(request.timeout.as_millis().try_into().unwrap_or(u32::MAX)),
        )?;
        let context = if let Some((program, context)) = native {
            // Unknown shell labels are refused by older helpers. Never interpret
            // argv as script text, even during an upgrade.
            request_payload.shell = "native_argv_v1".into();
            request_payload.command = std::iter::once(dos_path(&program.executable)?)
                .chain(program.args.iter().cloned())
                .map(|arg| quote_windows_arg(&arg))
                .collect::<Vec<_>>()
                .join(" ");
            request_payload.readonly_runtime_paths = program
                .readonly_runtime_paths
                .iter()
                .map(|p| dos_path(p))
                .collect::<Result<_>>()?;
            context
        } else {
            ToolExecutionContext::new(request.cancel).with_timeout(request.timeout)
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

        self.executor
            .run_program(
                &NativeProgram {
                    executable: executable
                        .canonicalize()
                        .map_err(|e| sandbox_error(super::SandboxErrorCode::LaunchFailed, e))?,
                    args: vec![
                        "--request-file".into(),
                        request_file.path().to_string_lossy().into_owned(),
                    ],
                    readonly_runtime_paths: vec![],
                },
                &request_payload.cwd,
                context,
                &[],
            )
            .await
    }
}

#[cfg(windows)]
#[derive(Debug, Serialize)]
struct WindowsMxcRequest {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    readonly_runtime_paths: Vec<String>,
    command: String,
    cwd: String,
    workspace_root: String,
    shell: String,
    timeout_ms: Option<u32>,
    environment: Vec<(String, String)>,
    sandbox_mode: String,
    network: String,
}

#[cfg(windows)]
fn dos_path(path: &Path) -> Result<String> {
    let path = path
        .to_str()
        .ok_or_else(|| deepagent_core::error::CoreError::invalid("MXC requires Unicode paths"))?;
    let path = path.strip_prefix(r"\\?\").unwrap_or(path);
    if !matches!(Path::new(path).components().next(), Some(std::path::Component::Prefix(prefix)) if matches!(prefix.kind(), std::path::Prefix::Disk(_)))
    {
        return Err(sandbox_error(
            super::SandboxErrorCode::UnsupportedPolicy,
            "MXC requires a local drive path",
        ));
    }
    Ok(path.to_owned())
}

#[cfg(windows)]
impl WindowsMxcRequest {
    fn new(
        policy: &SandboxPolicy,
        command: String,
        shell: CommandShell,
        mut environment: Vec<(String, String)>,
        timeout_ms: Option<u32>,
    ) -> Result<Self> {
        let sandbox_mode = match policy.sandbox_mode {
            crate::settings::SandboxMode::ReadOnly => "read_only",
            crate::settings::SandboxMode::WorkspaceWrite => "workspace_write",
            crate::settings::SandboxMode::FullAccess => {
                return Err(sandbox_error(
                    super::SandboxErrorCode::UnsupportedPolicy,
                    "Windows MXC does not accept FullAccess requests",
                ))
            }
        };
        // Rust canonicalization returns verbatim drive paths. MXC and the
        // PowerShell provider expect ordinary absolute DOS paths.
        if policy.interactive || !environment.is_empty() {
            // Explicit MXC environments require these keys. Keep host secrets
            // and the launcher envelope out of the workload.
            environment.retain(|(key, _)| !key.eq_ignore_ascii_case("DEEPAGENT_MXC_SESSION"));
            for key in [
                "SystemRoot",
                "LOCALAPPDATA",
                "PATH",
                "TEMP",
                "TMP",
                "PATHEXT",
                "ComSpec",
            ] {
                if !environment
                    .iter()
                    .any(|(name, _)| name.eq_ignore_ascii_case(key))
                {
                    if let Ok(value) = std::env::var(key) {
                        environment.push((key.into(), value));
                    }
                }
            }
        }
        Ok(Self {
            command,
            readonly_runtime_paths: Vec::new(),
            cwd: dos_path(&policy.cwd)?,
            workspace_root: dos_path(&policy.workspace_root)?,
            shell: shell.resolved_label().into(),
            timeout_ms,
            environment,
            sandbox_mode: sandbox_mode.into(),
            network: match policy.network {
                SandboxNetworkPolicy::Enabled => "enabled",
                SandboxNetworkPolicy::Disabled => "disabled",
            }
            .into(),
        })
    }
}

#[async_trait]
impl SandboxBackend for PlatformSandboxBackend {
    async fn execute_program(
        &self,
        request: SandboxExecutionRequest,
        program: &NativeProgram,
        context: ToolExecutionContext,
    ) -> Result<CapturedCommand> {
        #[cfg(windows)]
        if self.kind == SandboxBackendKind::WindowsMxc {
            return self
                .execute_windows_mxc(request, Some((program, context)))
                .await;
        }
        let executable = self
            .available_path()?
            .canonicalize()
            .map_err(|e| sandbox_error(super::SandboxErrorCode::LaunchFailed, e))?;
        let mut policy = request.policy(false)?;
        policy
            .readable_roots
            .extend(program.readonly_runtime_paths.iter().cloned());
        let mut args = self.unix_launcher_args(&policy)?;
        args.push(program.executable.to_string_lossy().into_owned());
        args.extend(program.args.iter().cloned());
        self.executor
            .run_program(
                &NativeProgram {
                    executable,
                    args,
                    readonly_runtime_paths: vec![],
                },
                &request.cwd.to_string_lossy(),
                context,
                &request.environment,
            )
            .await
    }

    fn is_supported(&self) -> bool {
        self.supported
    }

    fn is_ready(&self) -> bool {
        self.supported && self.current_reason().is_none()
    }

    fn capabilities(&self) -> SandboxCapabilities {
        let reason = self.current_reason();
        let ready = self.supported && reason.is_none();
        SandboxCapabilities {
            kind: self.kind,
            available: ready,
            supports_one_shot: true,
            supports_interactive_pty: ready
                && self.kind == host_default_sandbox_backend()
                && self.kind != SandboxBackendKind::Direct,
            supports_network_toggle: matches!(
                self.kind,
                SandboxBackendKind::WindowsMxc
                    | SandboxBackendKind::LinuxBubblewrap
                    | SandboxBackendKind::MacosSeatbelt
            ),
            supports_readonly_mapping: true,
            message: reason.unwrap_or_else(|| format!("{} platform sandbox", self.kind.label())),
        }
    }

    fn prepare_pty(
        &self,
        policy: &SandboxPolicy,
        command: &str,
        _shell: CommandShell,
        environment: &std::collections::BTreeMap<String, String>,
    ) -> Result<portable_pty::CommandBuilder> {
        let executable = self.available_path()?;
        if !policy.interactive || !self.capabilities().supports_interactive_pty {
            return Err(sandbox_error(
                super::SandboxErrorCode::UnsupportedPolicy,
                "backend cannot open a terminal",
            ));
        }
        let mut builder = portable_pty::CommandBuilder::new(executable);
        #[cfg(windows)]
        if self.kind == SandboxBackendKind::WindowsMxc {
            let payload = WindowsMxcRequest::new(
                policy,
                command.into(),
                _shell,
                environment.clone().into_iter().collect(),
                None,
            )?;
            builder.cwd(&payload.cwd);
            builder.arg("--session");
            builder.env(
                "DEEPAGENT_MXC_SESSION",
                serde_json::to_string(&payload)
                    .map_err(|error| sandbox_error(super::SandboxErrorCode::LaunchFailed, error))?,
            );
            return Ok(builder);
        }
        builder.cwd(&policy.cwd);
        builder.args(self.unix_args(policy, command)?);
        builder.env_clear();
        for key in ["PATH", "HOME", "LANG", "TERM", "TMPDIR"] {
            if let Some(value) = std::env::var_os(key) {
                builder.env(key, value);
            }
        }
        for (key, value) in environment {
            builder.env(key, value);
        }
        Ok(builder)
    }

    async fn execute_captured(&self, request: SandboxExecutionRequest) -> Result<CapturedCommand> {
        #[cfg(windows)]
        if self.kind == SandboxBackendKind::WindowsMxc {
            return self.execute_windows_mxc(request, None).await;
        }

        let executable = self.available_path()?;
        let policy = request.policy(false)?;
        let args = self.unix_args(&policy, &request.command)?;
        let wrapped = std::iter::once(quote_posix(&executable.to_string_lossy()))
            .chain(args.iter().map(|arg| quote_posix(arg)))
            .collect::<Vec<_>>()
            .join(" ");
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
    host_sandbox_backends_impl(task_root.as_ref(), false)
}

pub fn host_sandbox_backends_async_probe(
    task_root: impl AsRef<Path>,
) -> Vec<std::sync::Arc<dyn SandboxBackend>> {
    host_sandbox_backends_impl(task_root.as_ref(), true)
}

fn host_sandbox_backends_impl(
    task_root: &Path,
    background_windows_probe: bool,
) -> Vec<std::sync::Arc<dyn SandboxBackend>> {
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
        let windows_backend = Arc::new(PlatformSandboxBackend::new(
            SandboxBackendKind::WindowsMxc,
            helper,
        ));
        if let Ok(path) = windows_backend.available_path() {
            let path = path.to_path_buf();
            if background_windows_probe {
                windows_backend.mark_probe_pending();
            } else {
                windows_backend.set_reason(probe_windows_mxc(&path));
            }
        }
        if background_windows_probe && windows_backend.is_supported() {
            windows_backend.start_background_probe();
        }
        backends.push(windows_backend);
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
    signature: Option<String>,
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
    verify_windows_package(helper, option_env!("DEEPAGENT_SANDBOX_PUBLIC_KEY"))
}

#[cfg(windows)]
fn verify_windows_package(
    helper: &Path,
    pinned_key: Option<&str>,
) -> std::result::Result<(), String> {
    use base64::{engine::general_purpose, Engine};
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
    let policy = &manifest.verification;
    if !policy.protocol_compatibility_required || !policy.digest_required {
        return Err("sandbox manifest must require protocol and digest checks".into());
    }
    if manifest.protocol != "native-sandbox-v1" {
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
    if !entry.required || !entry.bundled {
        return Err("required Windows sandbox helper is not bundled".to_string());
    }
    let expected = entry.sha256.ok_or("sandbox manifest missing SHA-256")?;
    let actual = crate::runtime_service::sha256_file(helper)
        .map_err(|error| format!("hash Windows sandbox helper: {error}"))?;
    if !actual.eq_ignore_ascii_case(&expected) {
        return Err(format!(
            "Windows sandbox helper digest mismatch: expected {expected}, got {actual}"
        ));
    }
    // Trust the build-time pin only. A writable manifest cannot change the key,
    // select a different verifier, or opt a packaged binary out of verification.
    if let Some(pin) = pinned_key {
        if !policy.signature_required {
            return Err("packaged sandbox requires a signed helper".into());
        }
        let public_key = general_purpose::URL_SAFE_NO_PAD
            .decode(pin)
            .map_err(|_| "invalid compiled sandbox public key")?;
        let signature = general_purpose::STANDARD
            .decode(entry.signature.ok_or("missing sandbox helper signature")?)
            .map_err(|_| "invalid sandbox helper signature encoding")?;
        let message = format!("native-sandbox-v1:deepagent-command-runner:{actual}");
        ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, public_key)
            .verify(message.as_bytes(), &signature)
            .map_err(|_| "Windows sandbox helper signature verification failed")?;
    } else if !cfg!(debug_assertions) || policy.signature_required {
        // Standalone release binaries without a package pin retain OS trust.
        verify_windows_authenticode(helper)?;
    }
    Ok(())
}

#[cfg(all(test, windows))]
#[test]
fn pinned_sandbox_checks_the_actual_binary_and_rejects_policy_downgrades() {
    use base64::{engine::general_purpose, Engine};
    use ring::signature::{Ed25519KeyPair, KeyPair};
    let dir = tempfile::tempdir().unwrap();
    let helper = dir.path().join("deepagent-command-runner.exe");
    let manifest = dir.path().join("manifest.json");
    std::fs::write(&helper, b"fixture").unwrap();
    let hash = crate::runtime_service::sha256_file(&helper).unwrap();
    let pair = Ed25519KeyPair::from_seed_unchecked(&[42; 32]).unwrap();
    let pin = general_purpose::URL_SAFE_NO_PAD.encode(pair.public_key());
    let message = format!("native-sandbox-v1:deepagent-command-runner:{hash}");
    let sig = general_purpose::STANDARD.encode(pair.sign(message.as_bytes()));
    let mut meta = serde_json::json!({
        "protocol":"native-sandbox-v1",
        "helpers":{"windows":[{"id":"deepagent-command-runner","bundled":true,
            "required":true,"sha256":hash,"signature":sig}]},
        "verification":{"signatureRequired":true,"digestRequired":true,
            "protocolCompatibilityRequired":true}
    });
    let verify = |data: &serde_json::Value, key: &str| {
        std::fs::write(&manifest, data.to_string()).unwrap();
        verify_windows_package(&helper, Some(key))
    };
    verify(&meta, &pin).unwrap();
    assert!(verify(&meta, &general_purpose::URL_SAFE_NO_PAD.encode([0; 32])).is_err());
    for flag in [
        "signatureRequired",
        "digestRequired",
        "protocolCompatibilityRequired",
    ] {
        meta["verification"][flag] = false.into();
        assert!(verify(&meta, &pin).is_err());
        meta["verification"][flag] = true.into();
    }
    std::fs::write(&helper, b"changed").unwrap();
    assert!(verify(&meta, &pin).unwrap_err().contains("digest mismatch"));
    meta["helpers"]["windows"][0]["sha256"] =
        crate::runtime_service::sha256_file(&helper).unwrap().into();
    assert!(verify(&meta, &pin)
        .unwrap_err()
        .contains("signature verification failed"));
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
    use std::os::windows::process::CommandExt;
    use std::process::Stdio;
    use std::time::{Duration, Instant};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const PROBE_TIMEOUT: Duration = Duration::from_secs(15);

    let mut command = std::process::Command::new(helper);
    command
        .arg("--probe")
        .creation_flags(CREATE_NO_WINDOW)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            return Some(format!(
                "Windows MXC strict isolation probe could not start: {error}"
            ))
        }
    };
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if started.elapsed() >= PROBE_TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                return Some(format!(
                    "Windows MXC strict isolation probe timed out after {} seconds",
                    PROBE_TIMEOUT.as_secs()
                ));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(25)),
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Some(format!(
                    "Windows MXC strict isolation probe could not wait: {error}"
                ));
            }
        }
    }

    match child.wait_with_output() {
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
            "Windows MXC strict isolation probe could not collect output: {error}"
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

fn seatbelt_policy(request: &SandboxPolicy) -> String {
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
    for path in &request.readable_roots {
        if path != &request.workspace_root {
            policy.push_str(&format!(
                "(allow file-read* (subpath {}))\n",
                quote_sbpl_path(path)
            ));
        }
    }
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

#[cfg(all(test, windows))]
#[test]
fn sandbox_probe_pending_is_distinct_from_failure_and_readiness() {
    let mut backend =
        PlatformSandboxBackend::unavailable(SandboxBackendKind::WindowsMxc, "missing");
    assert!(!backend.capabilities().probe_pending());
    backend.supported = true;
    backend.mark_probe_pending();
    assert!(backend.capabilities().probe_pending());
    assert!(!backend.is_ready());
    backend.set_reason(Some("probe failed".into()));
    assert!(!backend.capabilities().probe_pending());
    assert!(!backend.is_ready());
    backend.set_reason(None);
    assert!(!backend.capabilities().probe_pending());
    assert!(backend.is_ready());
}
