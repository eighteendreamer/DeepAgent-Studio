//! Windows native sandbox helper for captured commands and leased terminals.
//!
//! The desktop and CLI processes keep the existing `CommandExecutor` seam. This
//! small executable is the only component that links Microsoft MXC, which lets
//! the application ship and verify one native helper without duplicating the
//! Windows containment implementation in every host binary.

use anyhow::{Context, Result};
use serde::Deserialize;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

#[derive(Debug, Deserialize)]
struct RunRequest {
    command: String,
    #[serde(default)]
    readonly_runtime_paths: Vec<String>,
    cwd: String,
    workspace_root: String,
    shell: String,
    timeout_ms: Option<u32>,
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

    let interactive = std::env::args_os()
        .nth(1)
        .is_some_and(|arg| arg == "--session");
    let request: RunRequest = if interactive {
        // Keep stdin available to the child from its first byte. The session
        // envelope is launcher-only and never part of the workload environment.
        serde_json::from_str(&std::env::var("DEEPAGENT_MXC_SESSION")?)
            .context("decode MXC session")?
    } else {
        let path = parse_request_path()?;
        serde_json::from_slice(&fs::read(&path).context("read MXC request")?)
            .context("decode MXC request")?
    };
    anyhow::ensure!(
        interactive == request.timeout_ms.is_none(),
        "invalid timeout for MXC invocation mode"
    );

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
        self, policy::Containment, policy::NetworkAction, policy::NetworkEgressPolicy,
        policy::NetworkIngressPolicy, policy::NetworkPolicy, ContainerRequest, UiPolicy,
        WaitResult,
    };

    let probe = v1::probe(None).map_err(|error| anyhow::anyhow!("MXC probe failed: {error}"))?;
    if probe.error.is_some() || !probe.probes.base_container_api_present {
        anyhow::bail!("MXC ProcessContainer is unavailable: {:?}", probe.error);
    }
    let interactive = request.timeout_ms.is_none();
    let native = request.shell == "native_argv_v1" && !interactive;
    let command = if native {
        request.command
    } else {
        anyhow::ensure!(
            request.readonly_runtime_paths.is_empty(),
            "unexpected runtime mapping"
        );
        build_shell_command(&request.shell, &request.cwd, &request.command, interactive)?
    };
    let mut filesystem = match request.sandbox_mode.as_str() {
        "read_only" => strict_filesystem_policy(&request.workspace_root, false)?,
        "workspace_write" => strict_filesystem_policy(&request.workspace_root, true)?,
        other => anyhow::bail!("unsupported sandbox mode: {other}"),
    };
    for path in request.readonly_runtime_paths {
        let canonical = Path::new(&path)
            .canonicalize()
            .context("resolve runtime mapping")?;
        let canonical = canonical.to_str().context("non-Unicode runtime path")?;
        let canonical = canonical.strip_prefix(r"\\?\").unwrap_or(canonical);
        anyhow::ensure!(
            canonical.eq_ignore_ascii_case(&path)
                && volume_root(canonical).is_some()
                && Path::new(canonical).parent().is_some()
                && !filesystem
                    .denied_paths
                    .iter()
                    .any(
                        |deny| windows_path_is_inside(Path::new(deny), Path::new(canonical))
                            || windows_path_is_inside(Path::new(canonical), Path::new(deny))
                    ),
            "access_denied: invalid or denied runtime mapping"
        );
        filesystem.readonly_paths.push(canonical.to_string());
    }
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

    let mut container_request = ContainerRequest {
        filesystem: Some(filesystem),
        network,
        ui: Some(UiPolicy {
            disable: false,
            ..Default::default()
        }),
        timeout_ms: request.timeout_ms,
        containment: Containment::ProcessContainer(process_container_config()),
        working_directory: Some(request.cwd),
        ..ContainerRequest::new(command)
    };
    if interactive || !request.environment.is_empty() {
        // MXC receives only the caller-provided environment. Do not request
        // blind host-environment inheritance, which can reintroduce host
        // paths and credentials into a confined process.
        container_request.environment = Some(request.environment);
    }

    let outcome = if interactive {
        let mut options = v1::SpawnExtendedOptions::default();
        options.stdio = v1::SpawnStdio::Inherit;
        let mut child = v1::spawn_with_extended_options(container_request, options)
            .context("start MXC terminal")?;
        child.wait().context("wait for MXC terminal")?
    } else {
        let result =
            v1::run(container_request, Default::default()).context("execute MXC command")?;
        io::stdout().write_all(&result.stdout)?;
        io::stdout().flush()?;
        io::stderr().write_all(&result.stderr)?;
        io::stderr().flush()?;
        for warning in result.warnings {
            eprintln!("deepagent-command-runner: MXC warning: {warning}");
        }
        result.outcome
    };
    match outcome {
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
    use mxc_sdk::v1::policy::FilesystemPolicy;

    // On Windows, inherited AppData grants can still allow writes underneath
    // a read-only volume. Deny the ambient tree, then grant just the project.
    // A read-only carveout inside AppData cannot override those grants.
    let app_data = PathBuf::from(std::env::var_os("USERPROFILE").context("missing USERPROFILE")?)
        .join("AppData");
    let mut denied_paths = Vec::new();
    for path in std::iter::once(app_data).chain(
        ["LOCALAPPDATA", "APPDATA"]
            .into_iter()
            .filter_map(std::env::var_os)
            .map(PathBuf::from),
    ) {
        if !path.is_dir() {
            continue;
        }
        let path = path
            .canonicalize()
            .context("resolve Windows application data directory")?;
        let path = path
            .to_str()
            .context("non-Unicode application data directory")?;
        let path = path.strip_prefix(r"\\?\").unwrap_or(path);
        let inside = |root: &str, child: &str| {
            std::path::Path::new(&child.to_lowercase()).starts_with(root.to_lowercase())
        };
        anyhow::ensure!(
            !workspace_root.eq_ignore_ascii_case(path) && !inside(path, workspace_root),
            "MXC cannot enforce this workspace policy inside Windows AppData"
        );
        if !denied_paths.iter().any(|root: &String| inside(root, path)) {
            denied_paths.push(path.to_owned());
        }
    }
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
        denied_paths,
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

    let root = mxc_probe_tempdir().context("create MXC probe directory")?;
    let workspace = root.path().join("workspace");
    fs::create_dir_all(&workspace).context("create MXC probe workspace")?;
    let denied = root.path().join("denied");
    fs::create_dir_all(&denied).context("create MXC probe denied path")?;

    let cmd_request = ContainerRequest {
        filesystem: Some(strict_filesystem_policy(
            &workspace.to_string_lossy(),
            true,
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
            "cmd.exe /d /s /c echo inside>inside.txt & echo outside>..\\denied\\outside.txt & if exist ..\\denied\\outside.txt exit /b 9",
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
        let powershell = build_shell_command(
            shell,
            &powershell_workspace.to_string_lossy(),
            "$ErrorActionPreference='SilentlyContinue'; Set-Content -LiteralPath inside.txt -Value inside; Set-Content -LiteralPath ..\\denied\\outside.txt -Value outside; if (Test-Path ..\\denied\\outside.txt) { exit 9 } else { exit 0 }",
            false,
        )?;
        let powershell_request = ContainerRequest {
            filesystem: Some(strict_filesystem_policy(
                &powershell_workspace.to_string_lossy(),
                true,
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
            || denied.join("outside.txt").exists()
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
fn mxc_probe_tempdir() -> Result<tempfile::TempDir> {
    // The installed desktop app commonly starts with its current directory
    // under %LOCALAPPDATA%\Programs. That directory is deliberately rejected
    // by strict_filesystem_policy because inherited AppData grants can weaken
    // containment. Keep the self-test independent from the process cwd.
    let parent = std::env::var_os("DEEPAGENT_MXC_PROBE_ROOT")
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("USERPROFILE")
                .map(|home| PathBuf::from(home).join(".deepagent").join("mxc-probe"))
        })
        .context("missing USERPROFILE for MXC probe directory")?;
    fs::create_dir_all(&parent)
        .with_context(|| format!("create MXC probe parent directory {}", parent.display()))?;
    let parent = parent
        .canonicalize()
        .with_context(|| format!("resolve MXC probe parent directory {}", parent.display()))?;
    let parent_string = parent.to_string_lossy();
    let parent = PathBuf::from(
        parent_string
            .strip_prefix(r"\\?\")
            .unwrap_or(parent_string.as_ref()),
    );
    for app_data in std::iter::once(
        PathBuf::from(std::env::var_os("USERPROFILE").context("missing USERPROFILE")?)
            .join("AppData"),
    )
    .chain(
        ["LOCALAPPDATA", "APPDATA"]
            .into_iter()
            .filter_map(std::env::var_os)
            .map(PathBuf::from),
    ) {
        if !app_data.is_dir() {
            continue;
        }
        let app_data = app_data.canonicalize().with_context(|| {
            format!(
                "resolve Windows application data directory {}",
                app_data.display()
            )
        })?;
        anyhow::ensure!(
            !windows_path_is_inside(&app_data, &parent),
            "MXC probe directory cannot be inside Windows AppData: {}",
            parent.display()
        );
    }
    tempfile::Builder::new()
        .prefix("deepagent-mxc-probe-")
        .tempdir_in(parent)
        .context("create MXC probe temporary directory")
}

#[cfg(windows)]
fn windows_path_is_inside(root: &Path, child: &Path) -> bool {
    fn normalized(path: &Path) -> String {
        let value = path.to_string_lossy();
        value
            .strip_prefix(r"\\?\")
            .unwrap_or(&value)
            .to_ascii_lowercase()
    }

    Path::new(&normalized(child)).starts_with(Path::new(&normalized(root)))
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
fn build_shell_command(shell: &str, cwd: &str, command: &str, interactive: bool) -> Result<String> {
    match shell {
        "auto" | "powershell" | "pwsh" => {
            use base64::Engine;
            // An inaccessible ancestor can leave the PowerShell drive at its
            // root. Initialize it from MXC's process cwd before resolving paths.
            let script = format!(
                r#"& {{
    if ($null -eq $PWD) {{
        $location = [Environment]::CurrentDirectory
        $volume = $ExecutionContext.SessionState.Drive.Current
        if ($volume.Root -ne [IO.Path]::GetPathRoot($location)) {{ throw 'Invalid MXC drive' }}
        $volume.CurrentLocation = $location.Substring($volume.Root.Length)
        Set-Variable -Scope Global -Name PWD -Value $ExecutionContext.SessionState.Path.CurrentLocation -Force
    }}
}}
if ($PWD.Path -ne {0}) {{ Set-Location -LiteralPath {0} -ErrorAction Stop }}
if ($PWD.Path -ne {0}) {{ throw 'Invalid MXC working directory' }}
{1}"#,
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
            let interaction = if interactive { "" } else { "-NonInteractive" };
            Ok(format!(
                "{program} -NoLogo -NoProfile {interaction} -ExecutionPolicy Bypass -EncodedCommand {}",
                base64::engine::general_purpose::STANDARD.encode(bytes)
            ))
        }
        "cmd" => Ok(format!(
            r#""cmd.exe" /d /s /c "cd /d {} && {}""#,
            windows_quote(cwd),
            command
        )),
        other => anyhow::bail!("shell '{other}' is not supported by the Windows MXC helper"),
    }
}
