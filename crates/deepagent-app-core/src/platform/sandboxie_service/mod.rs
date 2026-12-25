//! Sandboxie-Plus integration for the Windows software sandbox.
//!
//! This is intentionally a runner layer, not a replacement for the existing
//! permission hooks. The app still decides what a tool may do; Sandboxie adds an
//! OS-level containment layer around local shell/git commands.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::Arc;

use async_trait::async_trait;
use deepagent_builtins::bash_tool::{
    CommandExecutor, CommandOutcome, CommandShell, PreparedShellCommand,
};
use deepagent_core::error::{CoreError, Result};
use deepagent_tools::ToolExecutionContext;
use serde::{Deserialize, Serialize};

use crate::settings::SandboxMode;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

mod invocation;

const DEFAULT_BOX_NAME: &str = "DeepAgentStudio";
const BOXED_CWD_ENV: &str = "_DEEPAGENT_SANDBOX_CWD";
/// Sandboxie-Plus uses Inno Setup's task switches. The application initializes
/// the runtime in the background, so its installer must not add its own shell
/// entry points to the user's desktop or Start menu.
const INSTALLER_TASK_EXCLUSIONS: &str = "!desktopicon,!startmenuicon,!quicklaunchicon";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SandboxieStatusDto {
    pub supported: bool,
    pub ready: bool,
    pub box_name: String,
    pub install_dir: Option<String>,
    pub start_exe: Option<String>,
    pub sbie_ini_exe: Option<String>,
    pub bundled_installer: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone)]
struct SandboxieTools {
    install_dir: PathBuf,
    start_exe: PathBuf,
    sbie_ini_exe: PathBuf,
}

#[derive(Debug, Clone)]
pub struct SandboxieService {
    box_name: String,
    bundled_installer: Option<PathBuf>,
}

impl SandboxieService {
    pub fn new(bundled_installer: Option<PathBuf>) -> Self {
        Self {
            box_name: DEFAULT_BOX_NAME.to_string(),
            bundled_installer,
        }
    }

    pub fn box_name(&self) -> &str {
        &self.box_name
    }

    pub fn status(&self) -> SandboxieStatusDto {
        if !cfg!(windows) {
            return SandboxieStatusDto {
                supported: false,
                ready: false,
                box_name: self.box_name.clone(),
                install_dir: None,
                start_exe: None,
                sbie_ini_exe: None,
                bundled_installer: self.display_installer(),
                message: "Sandboxie-Plus is only supported on Windows.".to_string(),
            };
        }

        match self.locate_tools() {
            Some(tools) => SandboxieStatusDto {
                supported: true,
                ready: true,
                box_name: self.box_name.clone(),
                install_dir: Some(display_path(&tools.install_dir)),
                start_exe: Some(display_path(&tools.start_exe)),
                sbie_ini_exe: Some(display_path(&tools.sbie_ini_exe)),
                bundled_installer: self.display_installer(),
                message: "Sandboxie-Plus is installed and ready.".to_string(),
            },
            None => SandboxieStatusDto {
                supported: true,
                ready: false,
                box_name: self.box_name.clone(),
                install_dir: None,
                start_exe: None,
                sbie_ini_exe: None,
                bundled_installer: self.display_installer(),
                message: if self.bundled_installer_exists() {
                    "Sandboxie-Plus is bundled but not installed yet.".to_string()
                } else {
                    "Sandboxie-Plus is not installed and no bundled installer was found."
                        .to_string()
                },
            },
        }
    }

    /// Install the bundled Sandboxie-Plus setup in silent mode, then return
    /// the refreshed status snapshot.
    pub fn install_bundled(&self) -> Result<SandboxieStatusDto> {
        if !cfg!(windows) {
            return Ok(self.status());
        }
        if self.locate_tools().is_some() {
            return Ok(self.status());
        }
        self.install_bundled_silent()?;
        Ok(self.status())
    }

    /// Check sandbox readiness without changing a shared project's permissions.
    pub fn initialize_for_project(
        &self,
        project_root: impl AsRef<Path>,
    ) -> Result<SandboxieStatusDto> {
        self.initialize_for_project_with_mode(project_root, SandboxMode::WorkspaceWrite)
    }

    /// Compatibility status probe. Project selection no longer mutates a shared
    /// sandbox. Each command applies and owns its effective policy at launch.
    pub fn initialize_for_project_with_mode(
        &self,
        _project_root: impl AsRef<Path>,
        _mode: SandboxMode,
    ) -> Result<SandboxieStatusDto> {
        let mut status = self.status();
        if status.ready {
            status.message = "Sandboxie-Plus is ready; isolation is prepared per execution.".into();
        }
        Ok(status)
    }

    fn display_installer(&self) -> Option<String> {
        self.bundled_installer
            .as_ref()
            .filter(|p| p.is_file())
            .map(|p| display_path(p))
    }

    fn bundled_installer_exists(&self) -> bool {
        self.bundled_installer
            .as_ref()
            .map(|p| p.is_file())
            .unwrap_or(false)
    }

    fn locate_tools(&self) -> Option<SandboxieTools> {
        if !cfg!(windows) {
            return None;
        }

        for dir in sandboxie_candidate_dirs() {
            let start_exe = dir.join("Start.exe");
            let sbie_ini_exe = dir.join("SbieIni.exe");
            if start_exe.is_file() && sbie_ini_exe.is_file() {
                return Some(SandboxieTools {
                    install_dir: dir,
                    start_exe,
                    sbie_ini_exe,
                });
            }
        }
        None
    }

    fn run_sbie_ini<const N: usize>(&self, tools: &SandboxieTools, args: [&str; N]) -> Result<()> {
        let mut cmd = Command::new(&tools.sbie_ini_exe);
        cmd.args(args);
        configure_hidden_process(&mut cmd);
        let output = cmd
            .output()
            .map_err(|e| CoreError::other(format!("failed to run SbieIni.exe: {e}")))?;
        if output.status.success() {
            return Ok(());
        }
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        Err(CoreError::other(format!(
            "SbieIni.exe failed: {}{}",
            stderr,
            if stdout.is_empty() {
                String::new()
            } else {
                format!("; stdout: {stdout}")
            }
        )))
    }

    /// Terminate every process running in the app sandbox.
    ///
    /// Official Sandboxie semantics (StartCommandLine docs, "Stop Programs"):
    /// `Start.exe /box:<name> /terminate` transmits the request to the
    /// SbieSvc service, which kills all boxed processes. This is the ONLY
    /// reliable way to stop a sandboxed command tree — killing our Start.exe
    /// child does not touch the programs inside the box.
    pub fn terminate_box_processes(&self) -> Result<()> {
        let Some(tools) = self.locate_tools() else {
            return Ok(());
        };
        let box_arg = format!("/box:{}", self.box_name);
        let mut cmd = Command::new(&tools.start_exe);
        cmd.args([box_arg.as_str(), "/terminate"]);
        configure_hidden_process(&mut cmd);
        let output = cmd
            .output()
            .map_err(|e| CoreError::other(format!("failed to run Start.exe /terminate: {e}")))?;
        if !output.status.success() {
            return Err(CoreError::other(format!(
                "Start.exe /terminate exited with {:?}",
                output.status.code()
            )));
        }
        Ok(())
    }

    fn install_bundled_silent(&self) -> Result<()> {
        let installer = self
            .bundled_installer
            .as_ref()
            .filter(|path| path.is_file())
            .ok_or_else(|| CoreError::not_found("bundled Sandboxie-Plus installer was not found"))?
            .clone();

        let script = sandboxie_install_script(&installer);
        let mut cmd = Command::new("powershell.exe");
        cmd.args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            &script,
        ]);
        configure_hidden_process(&mut cmd);
        let output = cmd
            .output()
            .map_err(|e| CoreError::other(format!("failed to launch Sandboxie installer: {e}")))?;
        let exit_code = output.status.code().unwrap_or(-1);
        if output.status.success() || exit_code == 3010 {
            return Ok(());
        }

        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        Err(CoreError::other(format!(
            "Sandboxie-Plus silent install failed with exit code {exit_code}: {}{}",
            stderr,
            if stdout.is_empty() {
                String::new()
            } else {
                format!("; stdout: {stdout}")
            }
        )))
    }
}

fn sandboxie_install_script(installer: &Path) -> String {
    format!(
        "$p = Start-Process -FilePath '{}' -ArgumentList '/VERYSILENT','/SUPPRESSMSGBOXES','/NORESTART','/SP-','/TASKS=\"{}\"' -Verb RunAs -WindowStyle Hidden -Wait -PassThru; exit $p.ExitCode",
        escape_powershell_single_quoted(&display_path(installer)),
        INSTALLER_TASK_EXCLUSIONS,
    )
}

#[derive(Clone)]
pub struct SandboxieExecutor {
    service: Arc<SandboxieService>,
    /// Atomic sandbox mode: 0=ReadOnly, 1=WorkspaceWrite, 2=FullAccess.
    /// Compatibility default only; run adapters pass their captured mode explicitly.
    sandbox_mode: Arc<AtomicU8>,
}

pub(crate) struct SandboxieControlledRequest<'a> {
    pub(crate) command: &'a str,
    pub(crate) cwd: &'a str,
    pub(crate) shell: CommandShell,
    pub(crate) cancel: Arc<AtomicBool>,
    pub(crate) timeout: std::time::Duration,
    pub(crate) environment: &'a [(String, String)],
}

impl SandboxieExecutor {
    pub fn new(service: Arc<SandboxieService>) -> Self {
        Self {
            service,
            sandbox_mode: Arc::new(AtomicU8::new(1)),
        }
    }

    /// The hard-fail error when Sandboxie cannot contain a command and direct
    /// fallback is not explicitly permitted.
    fn containment_error(reason: &str) -> CoreError {
        CoreError::other(format!(
            "Sandboxie containment unavailable ({reason}); refusing to run \
             uncontained on the host. Install Sandboxie-Plus, select the \
             Direct/WindowsSandbox backend, after reviewing the requested permissions."
        ))
    }

    /// Set the sandbox mode for OS-level file access configuration (builder).
    pub fn with_sandbox_mode(self, mode: SandboxMode) -> Self {
        self.set_sandbox_mode(mode);
        self
    }

    /// Dynamically update the sandbox mode (called per-chat-run).
    pub fn set_sandbox_mode(&self, mode: SandboxMode) {
        self.sandbox_mode
            .store(sandbox_mode_code(mode), Ordering::Relaxed);
    }

    /// Whether the underlying Sandboxie tools are available.
    ///
    /// Availability never authorizes fallback to host execution.
    pub fn is_available(&self) -> bool {
        self.service.locate_tools().is_some()
    }

    fn current_mode(&self) -> SandboxMode {
        sandbox_mode_from_code(self.sandbox_mode.load(Ordering::Relaxed))
    }
}

/// Encode a [`SandboxMode`] as the atomic code shared between the legacy
/// [`SandboxieExecutor`] and the unified `SandboxBackendCommandExecutor`.
/// Single source of truth so the two never drift.
pub(crate) const fn sandbox_mode_code(mode: SandboxMode) -> u8 {
    match mode {
        SandboxMode::ReadOnly => 0,
        SandboxMode::WorkspaceWrite => 1,
        SandboxMode::FullAccess => 2,
    }
}

/// Decode an atomic sandbox-mode code (see [`sandbox_mode_code`]). Unknown
/// values conservatively map to `WorkspaceWrite`.
pub(crate) fn sandbox_mode_from_code(code: u8) -> SandboxMode {
    match code {
        0 => SandboxMode::ReadOnly,
        2 => SandboxMode::FullAccess,
        _ => SandboxMode::WorkspaceWrite,
    }
}

#[async_trait]
impl CommandExecutor for SandboxieExecutor {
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
        self.run_with_environment(command, cwd, shell, &[]).await
    }

    async fn run_with_environment(
        &self,
        command: &str,
        cwd: &str,
        shell: CommandShell,
        environment: &[(String, String)],
    ) -> Result<CommandOutcome> {
        self.run_with_environment_at_mode(command, cwd, shell, environment, self.current_mode())
            .await
    }

    /// Kernel-owned cancellation/deadline for sandboxed commands (M-06).
    ///
    /// The boxed process tree lives OUTSIDE our Job Object, so the
    /// host job cannot reach it. Cancellation terminates the invocation-owned
    /// box through SbieSvc; no other execution shares that resource.
    async fn run_controlled(
        &self,
        command: &str,
        cwd: &str,
        shell: CommandShell,
        cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
        timeout: std::time::Duration,
    ) -> Result<CommandOutcome> {
        self.run_controlled_with_environment(command, cwd, shell, cancel, timeout, &[])
            .await
    }

    async fn run_controlled_with_environment(
        &self,
        command: &str,
        cwd: &str,
        shell: CommandShell,
        cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
        timeout: std::time::Duration,
        environment: &[(String, String)],
    ) -> Result<CommandOutcome> {
        self.run_controlled_with_environment_at_mode(
            SandboxieControlledRequest {
                command,
                cwd,
                shell,
                cancel,
                timeout,
                environment,
            },
            self.current_mode(),
        )
        .await
    }
}

impl SandboxieExecutor {
    /// Execute with an explicitly captured mode. Backend selection is
    /// per-run, so the unified sandbox adapter must not race on the shared
    /// compatibility atomic while another session is executing.
    pub(crate) async fn run_with_environment_at_mode(
        &self,
        command: &str,
        cwd: &str,
        shell: CommandShell,
        environment: &[(String, String)],
        mode: SandboxMode,
    ) -> Result<CommandOutcome> {
        self.run_controlled_with_environment_at_mode(
            SandboxieControlledRequest {
                command,
                cwd,
                shell,
                environment,
                cancel: Arc::new(AtomicBool::new(false)),
                timeout: ToolExecutionContext::DEFAULT_TIMEOUT,
            },
            mode,
        )
        .await
    }

    /// Controlled variant with an immutable per-run sandbox mode.
    pub(crate) async fn run_controlled_with_environment_at_mode(
        &self,
        request: SandboxieControlledRequest<'_>,
        mode: SandboxMode,
    ) -> Result<CommandOutcome> {
        invocation::execute(self.service.clone(), request, mode).await
    }
}

fn prepare_sandboxed_shell(
    shell: CommandShell,
    command: &str,
    scripts: &Path,
) -> Result<PreparedShellCommand> {
    let command = match shell {
        CommandShell::Auto | CommandShell::Powershell => {
            format!("Set-Location -LiteralPath $env:{BOXED_CWD_ENV} -ErrorAction Stop; {command}")
        }
        CommandShell::Cmd => format!("cd /D \"%{BOXED_CWD_ENV}%\" && {command}"),
        CommandShell::Wsl => {
            return Err(CoreError::invalid(
                "Sandboxie cannot enforce isolation inside WSL; select a supported local shell",
            ))
        }
        _ => format!("cd -- \"${BOXED_CWD_ENV}\" && {command}"),
    };
    PreparedShellCommand::new(shell, &command, Some(scripts))
}

/// Wrap `command` so the boxed shell writes stdout/stderr into capture files
/// (relative names, resolved against the working directory that Start.exe
/// inherits). Relative paths sidestep quoting and WSL path-translation issues.
fn wrap_command_with_capture(
    command: &str,
    shell: CommandShell,
    out_name: &str,
    err_name: &str,
) -> String {
    let output = |name: &str, prefix: &str| {
        if Path::new(name).is_absolute() {
            name.to_owned()
        } else {
            format!("{prefix}{name}")
        }
    };
    match shell {
        CommandShell::Powershell => {
            format!(
                "& {{ {command} }} 1> '{}' 2> '{}'",
                escape_powershell_single_quoted(&output(out_name, "./")),
                escape_powershell_single_quoted(&output(err_name, "./"))
            )
        }
        CommandShell::Auto | CommandShell::Cmd => {
            if shell == CommandShell::Auto && cfg!(windows) {
                return wrap_command_with_capture(
                    command,
                    CommandShell::Powershell,
                    out_name,
                    err_name,
                );
            }
            format!(
                "( {command} ) 1> \"{}\" 2> \"{}\"",
                output(out_name, ".\\"),
                output(err_name, ".\\")
            )
        }
        CommandShell::Wsl | CommandShell::Bash | CommandShell::Zsh | CommandShell::Sh => {
            format!(
                "{{ {command}\n}} 1> '{}' 2> '{}'",
                output(out_name, "./")
                    .replace('\\', "/")
                    .replace('\'', "'\\''"),
                output(err_name, "./")
                    .replace('\\', "/")
                    .replace('\'', "'\\''")
            )
        }
    }
}

/// Read a capture file back on the host and delete it. Looks in the real
/// working directory first (direct write via OpenFilePath), then in the
/// Sandboxie overlay copies for paths that were virtualized into the box.
fn collect_capture_file(cwd: &str, name: &str, box_name: &str) -> Option<String> {
    let host = Path::new(cwd).join(name);
    let content = read_capture_text(&host);
    let _ = std::fs::remove_file(&host);
    if content.is_some() {
        return content;
    }
    for overlay in box_overlay_dirs(cwd, box_name) {
        let candidate = overlay.join(name);
        let content = read_capture_text(&candidate);
        let _ = std::fs::remove_file(&candidate);
        if content.is_some() {
            return content;
        }
    }
    None
}

/// Decode capture-file bytes. Windows PowerShell 5 writes `>` redirection as
/// UTF-16LE with a BOM; PowerShell 7 / cmd / POSIX shells write UTF-8.
fn read_capture_text(path: &Path) -> Option<String> {
    let bytes = std::fs::read(path).ok()?;
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let units: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|pair| u16::from_le_bytes(*pair))
            .collect();
        Some(String::from_utf16_lossy(&units))
    } else {
        Some(String::from_utf8_lossy(&bytes).into_owned())
    }
}

/// Host-side directories where Sandboxie may have virtualized writes to
/// `cwd` (default box root `C:\Sandbox\<user>\<box>`): the user-profile
/// mapping (`user\current\...`) and the generic drive mapping
/// (`drive\<letter>\...`).
fn box_overlay_dirs(cwd: &str, box_name: &str) -> Vec<PathBuf> {
    let Ok(user) = std::env::var("USERNAME") else {
        return Vec::new();
    };
    let root = PathBuf::from(r"C:\Sandbox").join(user).join(box_name);
    let normalized = cwd.replace('/', "\\");
    let bytes = normalized.as_bytes();
    if bytes.len() < 2 || bytes[1] != b':' {
        return Vec::new();
    }
    let mut dirs = Vec::new();
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let profile = profile.replace('/', "\\");
        if !profile.is_empty()
            && normalized
                .to_ascii_lowercase()
                .starts_with(&profile.to_ascii_lowercase())
        {
            let rest = normalized[profile.len()..].trim_start_matches('\\');
            dirs.push(root.join("user").join("current").join(rest));
        }
    }
    let drive = (bytes[0] as char).to_ascii_uppercase().to_string();
    let rest = normalized[2..].trim_start_matches('\\');
    dirs.push(root.join("drive").join(drive).join(rest));
    dirs
}

fn sandboxie_candidate_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(home) = std::env::var("DEEPAGENT_SANDBOXIE_HOME") {
        if !home.trim().is_empty() {
            dirs.push(PathBuf::from(home));
        }
    }
    for env in ["ProgramFiles", "ProgramFiles(x86)"] {
        if let Ok(base) = std::env::var(env) {
            dirs.push(PathBuf::from(&base).join("Sandboxie-Plus"));
            dirs.push(PathBuf::from(&base).join("Sandboxie"));
        }
    }
    dirs
}

fn display_path(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn escape_powershell_single_quoted(value: &str) -> String {
    value.replace('\'', "''")
}

fn configure_hidden_process(_cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        _cmd.creation_flags(CREATE_NO_WINDOW);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silent_sandboxie_install_disables_installer_shortcuts() {
        let installer = Path::new(r"C:\DeepAgent\Sandboxie-Plus.exe");
        let script = sandboxie_install_script(installer);
        assert!(script.contains(r#"'/TASKS="!desktopicon,!startmenuicon,!quicklaunchicon"'"#));
        assert!(script.contains("/VERYSILENT"));
        assert!(script.contains("/NORESTART"));
    }

    #[test]
    fn unsupported_wsl_is_rejected_before_host_execution() {
        let directory = tempfile::tempdir().unwrap();
        let result =
            prepare_sandboxed_shell(CommandShell::Wsl, "echo must-not-run", directory.path());
        assert!(result
            .err()
            .unwrap()
            .to_string()
            .contains("cannot enforce isolation inside WSL"));
    }

    #[cfg(windows)]
    #[test]
    fn cmd_capture_preserves_quoted_paths_streams_and_exit_code() {
        let bootstrap = tempfile::Builder::new()
            .prefix("boxed cmd space ")
            .tempdir()
            .unwrap();
        let dir = bootstrap
            .path()
            .join("long nested directory".repeat(6))
            .join("literal %PATH% !bang!");
        std::fs::create_dir_all(&dir).unwrap();
        assert!(dir.to_string_lossy().encode_utf16().count() > 128);
        for (script, code) in [
            ("echo captured-out & echo captured-error 1>&2", 0),
            (
                "echo failed-out & echo failed-error 1>&2 & cmd /c exit 7",
                7,
            ),
        ] {
            let wrapped = wrap_command_with_capture(
                script,
                CommandShell::Cmd,
                "out file.txt",
                "err file.txt",
            );
            let (mut cmd, _script) =
                prepare_sandboxed_shell(CommandShell::Cmd, &wrapped, bootstrap.path())
                    .unwrap()
                    .into_command();
            configure_hidden_process(&mut cmd);
            let result = cmd
                .current_dir(bootstrap.path())
                .env(BOXED_CWD_ENV, &dir)
                .output()
                .unwrap();
            assert_eq!(result.status.code(), Some(code), "{:?}", result);
            assert!(std::fs::read_to_string(dir.join("out file.txt"))
                .unwrap()
                .contains("-out"));
            assert!(std::fs::read_to_string(dir.join("err file.txt"))
                .unwrap()
                .contains("-error"));
        }
    }

    #[test]
    fn capture_wrapping_redirects_both_streams_per_shell() {
        let ps = wrap_command_with_capture("node x.js", CommandShell::Powershell, "o.out", "e.err");
        assert_eq!(ps, "& { node x.js } 1> './o.out' 2> './e.err'");
        let cmd = wrap_command_with_capture("node x.js", CommandShell::Cmd, "o.out", "e.err");
        assert_eq!(cmd, "( node x.js ) 1> \".\\o.out\" 2> \".\\e.err\"");
        let auto = wrap_command_with_capture("a && b", CommandShell::Auto, "o.out", "e.err");
        assert_eq!(
            auto,
            wrap_command_with_capture(
                "a && b",
                if cfg!(windows) {
                    CommandShell::Powershell
                } else {
                    CommandShell::Cmd
                },
                "o.out",
                "e.err"
            )
        );
        // POSIX shells use a newline before `}` so trailing comments or `&`
        // in the user command cannot swallow the closing brace.
        let bash = wrap_command_with_capture("make # build", CommandShell::Bash, "o", "e");
        assert_eq!(bash, "{ make # build\n} 1> './o' 2> './e'");
    }

    #[test]
    fn capture_reader_decodes_utf16le_and_utf8() {
        let dir = std::env::temp_dir().join(format!("da-capture-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        // PS5-style UTF-16LE with BOM.
        let utf16 = dir.join("u16.out");
        let mut bytes = vec![0xFF, 0xFE];
        for unit in "Cannot find module 'docx'".encode_utf16() {
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        std::fs::write(&utf16, &bytes).unwrap();
        assert_eq!(
            read_capture_text(&utf16).unwrap(),
            "Cannot find module 'docx'"
        );
        // Plain UTF-8.
        let utf8 = dir.join("u8.out");
        std::fs::write(&utf8, "错误: 模块缺失").unwrap();
        assert_eq!(read_capture_text(&utf8).unwrap(), "错误: 模块缺失");
        // Missing file → None (degrades to old behaviour).
        assert!(read_capture_text(&dir.join("absent")).is_none());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn p5_sandboxie_capture_baseline_returns_entire_utf8_and_utf16_files() {
        let root = tempfile::tempdir().unwrap();
        let text = format!("HEAD{}TAIL", "x".repeat(2 * 1024 * 1024));
        for utf16 in [false, true] {
            let path = root
                .path()
                .join(if utf16 { "utf16.out" } else { "utf8.out" });
            if utf16 {
                use std::io::Write;
                let mut file = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
                file.write_all(&[0xff, 0xfe]).unwrap();
                for unit in text.encode_utf16() {
                    file.write_all(&unit.to_le_bytes()).unwrap();
                }
                file.flush().unwrap();
            } else {
                std::fs::write(&path, &text).unwrap();
            }
            let output = read_capture_text(&path).unwrap();
            assert_eq!(output, text);
            eprintln!(
                "p5_sandboxie_capture utf16={utf16} returned_bytes={} bounded_64k={}",
                output.len(),
                output.len() <= 64 * 1024
            );
            assert!(
                output.len() > 64 * 1024,
                "baseline changed: re-evaluate collector"
            );
        }
    }

    #[test]
    fn collect_reads_and_deletes_from_the_working_directory() {
        let dir = std::env::temp_dir().join(format!("da-collect-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("c.out"), "exit status detail").unwrap();
        let cwd = dir.to_string_lossy().to_string();
        assert_eq!(
            collect_capture_file(&cwd, "c.out", "DeepAgentBox").unwrap(),
            "exit status detail"
        );
        // The capture file must not survive (no litter in the workspace).
        assert!(!dir.join("c.out").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn sandboxie_unavailable_does_not_silently_run_on_host() {
        // Regression (D8): with the strict default, a missing/failing Sandboxie
        // must hard-fail rather than silently execute uncontained on the host.
        let service = Arc::new(SandboxieService::new(None));
        if service.locate_tools().is_some() {
            return; // Sandboxie actually installed here — skip the negative case.
        }
        let exec = SandboxieExecutor::new(service);
        let out = exec
            .run_with_environment("echo should-not-run", ".", CommandShell::Auto, &[])
            .await;
        assert!(
            out.is_err(),
            "must not silently fall back to uncontained host execution"
        );
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let controlled = exec
            .run_controlled_with_environment(
                "echo should-not-run",
                ".",
                CommandShell::Auto,
                cancel,
                std::time::Duration::from_secs(5),
                &[],
            )
            .await;
        assert!(
            controlled.is_err(),
            "controlled path must also refuse silent host fallback"
        );
    }

    #[test]
    fn overlay_candidates_map_drive_and_profile_paths() {
        if std::env::var("USERNAME").is_err() {
            return; // non-Windows CI
        }
        let dirs = box_overlay_dirs("G:\\managed-test", "DeepAgentBox");
        assert!(dirs.iter().any(|p| {
            let s = p.to_string_lossy().to_string();
            s.contains("\\DeepAgentBox\\drive\\G\\managed-test")
        }));
        if let Ok(profile) = std::env::var("USERPROFILE") {
            let cwd = format!("{profile}\\proj");
            let dirs = box_overlay_dirs(&cwd, "DeepAgentBox");
            assert!(dirs.iter().any(|p| {
                let s = p.to_string_lossy().to_string();
                s.contains("\\DeepAgentBox\\user\\current\\proj")
            }));
        }
    }
}
