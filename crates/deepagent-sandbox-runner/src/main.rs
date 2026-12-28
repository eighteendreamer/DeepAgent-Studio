//! One-shot Windows native sandbox helper.
//!
//! The desktop and CLI processes keep the existing `CommandExecutor` seam. This
//! small executable is the only component that links Microsoft MXC, which lets
//! the application ship and verify one native helper without duplicating the
//! Windows containment implementation in every host binary.

use anyhow::{Context, Result};
use serde::Deserialize;
use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;

#[derive(Debug, Deserialize)]
struct RunRequest {
    command: String,
    cwd: String,
    workspace_root: String,
    shell: String,
    timeout_ms: u32,
    #[serde(default)]
    environment: Vec<(String, String)>,
    sandbox_mode: String,
    network: String,
}

fn main() {
    if let Err(error) = run() {
        eprintln!("deepagent-command-runner: {error:#}");
        std::process::exit(70);
    }
}

fn run() -> Result<()> {
    if std::env::args_os()
        .skip(1)
        .any(|argument| argument == "--probe")
    {
        #[cfg(windows)]
        {
            return probe_windows();
        }
        #[cfg(not(windows))]
        {
            anyhow::bail!("the native command runner is only supported on Windows");
        }
    }

    let request_path = parse_request_path()?;
    let request: RunRequest = serde_json::from_slice(
        &fs::read(&request_path)
            .with_context(|| format!("read request file {}", request_path.display()))?,
    )
    .with_context(|| format!("decode request file {}", request_path.display()))?;

    #[cfg(windows)]
    {
        run_windows(request)
    }
    #[cfg(not(windows))]
    {
        let _ = request;
        anyhow::bail!("the native command runner is only supported on Windows")
    }
}

fn parse_request_path() -> Result<PathBuf> {
    let mut arguments = std::env::args_os().skip(1);
    while let Some(argument) = arguments.next() {
        if argument == "--request-file" {
            return arguments
                .next()
                .map(PathBuf::from)
                .context("--request-file requires a path");
        }
    }
    anyhow::bail!("usage: deepagent-command-runner --request-file <path>")
}

#[cfg(windows)]
fn run_windows(request: RunRequest) -> Result<()> {
    use mxc_sdk::v1::{
        self,
        configs::{ProcessContainerConfig, ProcessContainerUi, ProcessContainerUiIsolation},
        policy::Containment,
        policy::NetworkAction,
        policy::NetworkEgressPolicy,
        policy::NetworkIngressPolicy,
        policy::NetworkPolicy,
        ContainerRequest, UiPolicy, WaitResult,
    };

    let probe = v1::probe(None).map_err(|error| anyhow::anyhow!("MXC probe failed: {error}"))?;
    if probe.error.is_some() || !probe.probes.base_container_api_present {
        anyhow::bail!("MXC ProcessContainer is unavailable: {:?}", probe.error);
    }
    let command = build_shell_command(&request.shell, &request.cwd, &request.command)?;
    let filesystem = match request.sandbox_mode.as_str() {
        "read_only" => strict_filesystem_policy(&request.workspace_root, false)?,
        "workspace_write" => strict_filesystem_policy(&request.workspace_root, true)?,
        other => anyhow::bail!("unsupported sandbox mode: {other}"),
    };
    let network = match request.network.as_str() {
        "disabled" => Some(NetworkPolicy {
            egress: Some(NetworkEgressPolicy {
                default: Some(NetworkAction::Deny),
                ..Default::default()
            }),
            ingress: Some(NetworkIngressPolicy {
                default: Some(NetworkAction::Deny),
                host_loopback: Some(NetworkAction::Deny),
            }),
            ..Default::default()
        }),
        "enabled" => Some(NetworkPolicy {
            egress: Some(NetworkEgressPolicy {
                default: Some(NetworkAction::Allow),
                ..Default::default()
            }),
            ingress: Some(NetworkIngressPolicy {
                default: Some(NetworkAction::Allow),
                host_loopback: Some(NetworkAction::Allow),
            }),
            ..Default::default()
        }),
        other => anyhow::bail!("unsupported network policy: {other}"),
    };

    let mut process_container = ProcessContainerConfig::default();
    process_container.capabilities = vec!["registryRead".to_owned()];
    let mut process_container_ui = ProcessContainerUi::default();
    process_container_ui.isolation = ProcessContainerUiIsolation::Desktop;
    process_container.ui = Some(process_container_ui);

    let mut container_request = ContainerRequest {
        filesystem: Some(filesystem),
        network,
        ui: Some(UiPolicy {
            disable: false,
            ..Default::default()
        }),
        timeout_ms: Some(request.timeout_ms),
        containment: Containment::ProcessContainer(process_container),
        working_directory: Some(request.cwd),
        ..ContainerRequest::new(command)
    };
    if !request.environment.is_empty() {
        // MXC receives only the caller-provided environment. Do not request
        // blind host-environment inheritance, which can reintroduce host
        // paths and credentials into a confined process.
        container_request.environment = Some(request.environment);
    }

    let result = v1::run(container_request, Default::default())
        .map_err(|error| anyhow::anyhow!("MXC failed to start or wait: {error}"))?;
    io::stdout().write_all(&result.stdout)?;
    io::stdout().flush()?;
    io::stderr().write_all(&result.stderr)?;
    io::stderr().flush()?;
    for warning in result.warnings {
        eprintln!("deepagent-command-runner: MXC warning: {warning}");
    }

    match result.outcome {
        WaitResult::Exited(code) => {
            let code = u32::try_from(code).unwrap_or(1).min(255);
            std::process::exit(code as i32);
        }
        WaitResult::TimedOut => std::process::exit(124),
    }
}

#[cfg(windows)]
fn strict_filesystem_policy(
    workspace_root: &str,
    writable: bool,
) -> Result<mxc_sdk::v1::policy::FilesystemPolicy> {
    strict_filesystem_policy_with_denies(workspace_root, writable, &[])
}

#[cfg(windows)]
fn strict_filesystem_policy_with_denies(
    workspace_root: &str,
    writable: bool,
    denied_paths: &[String],
) -> Result<mxc_sdk::v1::policy::FilesystemPolicy> {
    use mxc_sdk::v1::policy::FilesystemPolicy;

    let mut readonly_paths = allowed_system_paths(workspace_root);
    if !writable {
        readonly_paths.push(workspace_root.to_string());
    }
    Ok(FilesystemPolicy {
        readwrite_paths: if writable {
            vec![workspace_root.to_string()]
        } else {
            Vec::new()
        },
        readonly_paths,
        // The volume-level read grant keeps traversal available, while the
        // workspace-specific write grant is the only writable location.
        // MXC rejects a denied ancestor as a process cwd, so sibling writes
        // are constrained by the read-only volume grant instead.
        denied_paths: denied_paths.to_vec(),
        clear_policy_on_exit: Some(true),
        ..Default::default()
    })
}

#[cfg(windows)]
fn probe_windows() -> Result<()> {
    use mxc_sdk::v1::{self, policy::Containment, ContainerRequest, UiPolicy, WaitResult};

    let probe = v1::probe(None).map_err(|error| anyhow::anyhow!("MXC probe failed: {error}"))?;
    if probe.error.is_some() || !probe.probes.base_container_api_present {
        anyhow::bail!("MXC ProcessContainer is unavailable: {:?}", probe.error);
    }

    let root = tempfile::tempdir().context("create MXC probe directory")?;
    let workspace = root.path().join("workspace");
    fs::create_dir_all(&workspace).context("create MXC probe workspace")?;
    let denied = workspace.join("denied");
    fs::create_dir_all(&denied).context("create MXC probe denied path")?;
    let denied_paths = vec![denied.to_string_lossy().into_owned()];

    let cmd_request = ContainerRequest {
        filesystem: Some(strict_filesystem_policy_with_denies(
            &workspace.to_string_lossy(),
            true,
            &denied_paths,
        )?),
        network: None,
        ui: Some(UiPolicy {
            disable: false,
            ..Default::default()
        }),
        timeout_ms: Some(10_000),
        containment: Containment::ProcessContainer(process_container_config()),
        working_directory: Some(workspace.to_string_lossy().into_owned()),
        ..ContainerRequest::new(
            "cmd.exe /d /s /c echo inside>inside.txt & echo outside>denied\\outside.txt & if exist denied\\outside.txt exit /b 9",
        )
    };
    let cmd_result = v1::run(cmd_request, Default::default())
        .map_err(|error| anyhow::anyhow!("MXC cmd probe failed to start: {error}"))?;
    if !matches!(cmd_result.outcome, WaitResult::Exited(0)) {
        anyhow::bail!("MXC cmd probe exited with {:?}", cmd_result.outcome);
    }
    if !workspace.join("inside.txt").is_file() || denied.join("outside.txt").exists() {
        anyhow::bail!("MXC cmd probe did not enforce the workspace boundary");
    }

    for shell in ["powershell", "pwsh"] {
        if !windows_command_available(shell) {
            continue;
        }
        let powershell_workspace = root.path().join(format!("{shell}-workspace"));
        fs::create_dir_all(&powershell_workspace)
            .with_context(|| format!("create {shell} probe workspace"))?;
        let powershell_denied = powershell_workspace.join("denied");
        fs::create_dir_all(&powershell_denied)
            .with_context(|| format!("create {shell} probe denied path"))?;
        let powershell_denied_paths = vec![powershell_denied.to_string_lossy().into_owned()];
        let powershell = build_shell_command(
            shell,
            &powershell_workspace.to_string_lossy(),
            "$ErrorActionPreference='SilentlyContinue'; Set-Content -LiteralPath inside.txt -Value inside; Set-Content -LiteralPath denied\\outside.txt -Value outside; if (Test-Path denied\\outside.txt) { exit 9 } else { exit 0 }",
        )?;
        let powershell_request = ContainerRequest {
            filesystem: Some(strict_filesystem_policy_with_denies(
                &powershell_workspace.to_string_lossy(),
                true,
                &powershell_denied_paths,
            )?),
            network: None,
            ui: Some(UiPolicy {
                disable: false,
                ..Default::default()
            }),
            timeout_ms: Some(10_000),
            containment: Containment::ProcessContainer(process_container_config()),
            working_directory: Some(powershell_workspace.to_string_lossy().into_owned()),
            ..ContainerRequest::new(powershell)
        };
        let powershell_result = v1::run(powershell_request, Default::default())
            .map_err(|error| anyhow::anyhow!("MXC {shell} probe failed to start: {error}"))?;
        if !matches!(powershell_result.outcome, WaitResult::Exited(0))
            || !powershell_workspace.join("inside.txt").is_file()
            || powershell_denied.join("outside.txt").exists()
        {
            anyhow::bail!(
                "MXC {shell} probe did not enforce the workspace boundary: {:?}",
                powershell_result.outcome
            );
        }
    }
    Ok(())
}

#[cfg(windows)]
fn process_container_config() -> mxc_sdk::v1::configs::ProcessContainerConfig {
    use mxc_sdk::v1::configs::{
        ProcessContainerConfig, ProcessContainerUi, ProcessContainerUiIsolation,
    };

    let mut process_container = ProcessContainerConfig::default();
    process_container.capabilities = vec!["registryRead".to_owned()];
    let mut process_container_ui = ProcessContainerUi::default();
    process_container_ui.isolation = ProcessContainerUiIsolation::Desktop;
    process_container.ui = Some(process_container_ui);
    process_container
}

#[cfg(windows)]
fn windows_command_available(command: &str) -> bool {
    std::process::Command::new("where.exe")
        .arg(format!("{command}.exe"))
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

#[cfg(windows)]
fn allowed_system_paths(workspace_root: &str) -> Vec<String> {
    let mut paths = Vec::new();
    if let Some(root) = volume_root(workspace_root) {
        // Codex grants read traversal from the workspace volume before
        // applying the more-specific workspace and denied-path entries.
        // Without this root grant, MXC can start a child on C: but leave its
        // current directory at the system drive for a workspace on another
        // local volume.
        paths.push(root.clone());
        paths.push(format!(r"{root}Windows"));
        paths.push(format!(r"{root}Program Files"));
        paths.push(format!(r"{root}Program Files (x86)"));
    }
    paths
}

#[cfg(windows)]
fn volume_root(path: &str) -> Option<String> {
    let path = std::path::Path::new(path);
    let mut components = path.components();
    let prefix = components.next()?;
    let root = components.next()?;
    if matches!(root, std::path::Component::RootDir) {
        Some(format!(
            "{}\\",
            prefix.as_os_str().to_string_lossy().trim_end_matches('\\')
        ))
    } else {
        None
    }
}

#[cfg(windows)]
fn powershell_quote(value: &str) -> String {
    format!("'{}'", value.replace('\'', "''"))
}

#[cfg(windows)]
fn windows_quote(value: &str) -> String {
    format!("\"{}\"", value.replace('\"', "\\\""))
}

#[cfg(windows)]
fn build_shell_command(shell: &str, cwd: &str, command: &str) -> Result<String> {
    match shell {
        "auto" | "powershell" | "pwsh" => {
            use base64::Engine;
            // MXC can deny the cwd's ancestor before PowerShell initializes its
            // FileSystem provider. Codex seeds $PWD from the process cwd in
            // that case, which keeps relative paths inside the requested
            // workspace instead of letting PowerShell fall back to the drive
            // root.
            let script = format!(
                "{}\nSet-Location -LiteralPath {}\n{}",
                include_str!("../../../借鉴/codex/codex-rs/core/assets/tools/mxc_pwsh_cwd.ps1"),
                powershell_quote(cwd),
                command
            );
            let bytes = script
                .encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>();
            let program = if shell.eq_ignore_ascii_case("pwsh") {
                "pwsh.exe"
            } else {
                "powershell.exe"
            };
            let powershell = format!(
                "{program} -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -EncodedCommand {}",
                base64::engine::general_purpose::STANDARD.encode(bytes)
            );
            let _ = cwd;
            Ok(powershell)
        }
        "cmd" => Ok(format!(
            r#""cmd.exe" /d /s /c "cd /d {} && {}""#,
            windows_quote(cwd),
            command
        )),
        other => anyhow::bail!("shell '{other}' is not supported by the Windows MXC helper"),
    }
}
