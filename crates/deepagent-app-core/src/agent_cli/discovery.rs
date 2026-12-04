use super::*;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use deepagent_builtins::bash_tool::{CommandExecutor, CommandShell, SystemExecutor};
use futures::{stream, StreamExt};

use crate::runtime_service::RuntimeService;

// Agent --version can load a complete Node/Python CLI, unlike node --version.
// Keep this management-only cold-start budget below the service's 30s deadline.
const VERSION_PROBE_TIMEOUT: Duration = Duration::from_secs(8);

pub struct LocalCliDiscovery {
    runtime: Arc<RuntimeService>,
    cwd: PathBuf,
    ledger_root: Option<PathBuf>,
}

impl LocalCliDiscovery {
    pub fn new(runtime: Arc<RuntimeService>, cwd: PathBuf) -> Self {
        Self {
            runtime,
            cwd,
            ledger_root: None,
        }
    }
    pub fn with_managed_root(mut self, root: PathBuf) -> Self {
        self.ledger_root = Some(root);
        self
    }
}

#[derive(Debug)]
struct Candidate {
    cli_id: String,
    path: PathBuf,
    source: &'static str,
}

fn candidates() -> Result<Vec<Candidate>> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let mut directories: Vec<_> = std::env::split_paths(&path)
        .filter(|path| path.is_absolute())
        .map(|path| (path, "path"))
        .take(128)
        .collect();
    if let Some(home) = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }) {
        let home = PathBuf::from(home);
        directories.extend(home_directories(&home));
    }
    #[cfg(windows)]
    {
        if let Some(root) = std::env::var_os("APPDATA") {
            directories.push((PathBuf::from(root).join("npm"), "known_location"));
        }
        if let Some(root) = std::env::var_os("LOCALAPPDATA") {
            let root = PathBuf::from(root);
            directories.push((root.join("Programs/OpenAI/Codex/bin"), "known_location"));
            directories.push((root.join("Microsoft/WinGet/Links"), "known_location"));
            directories.push((root.join("Pandoc"), "known_location"));
        }
        if let Some(root) = std::env::var_os("ProgramFiles") {
            let root = PathBuf::from(root);
            directories.extend(
                [
                    "OpenSCAD",
                    "GitHub CLI",
                    "Pandoc",
                    "LibreOffice/program",
                    "Godot",
                ]
                .map(|dir| (root.join(dir), "known_location")),
            );
            for (parent, prefix) in [
                (root.join("Blender Foundation"), "Blender"),
                (root.clone(), "ImageMagick-"),
            ] {
                if let Ok(children) = std::fs::read_dir(parent) {
                    directories.extend(
                        children
                            .filter_map(|child| child.ok())
                            .filter(|child| child.file_name().to_string_lossy().starts_with(prefix))
                            .take(16)
                            .map(|child| (child.path(), "known_location")),
                    );
                }
            }
        }
    }
    candidates_from(&directories)
}

fn home_directories(home: &Path) -> Vec<(PathBuf, &'static str)> {
    [
        ".local/bin",
        ".bun/bin",
        ".npm-global/bin",
        ".grok/bin",
        ".kimi-code/bin",
        ".mimocode/bin",
        ".kimi/bin",
        ".mimo/bin",
        ".cargo/bin",
    ]
    .into_iter()
    .map(|relative| (home.join(relative), "known_location"))
    .collect()
}

fn candidates_from(directories: &[(PathBuf, &'static str)]) -> Result<Vec<Candidate>> {
    let mut result = Vec::new();
    for entry in catalog()? {
        let mut seen = BTreeSet::new();
        for (directory, source) in directories {
            let extensions: &[&str] = if cfg!(windows) {
                if entry.id == "libreoffice" {
                    &["com", "exe"]
                } else {
                    &["exe", "cmd", "bat"]
                }
            } else {
                &[""]
            };
            for extension in extensions {
                let path = directory.join(if extension.is_empty() {
                    entry.command.clone()
                } else {
                    format!("{}.{extension}", entry.command)
                });
                if !path.is_file() {
                    continue;
                }
                let identity = std::fs::canonicalize(&path)
                    .unwrap_or_else(|_| path.clone())
                    .to_string_lossy()
                    .to_string();
                let identity = if cfg!(windows) {
                    identity.to_lowercase()
                } else {
                    identity
                };
                if seen.insert(identity) {
                    result.push(Candidate {
                        cli_id: entry.id.clone(),
                        path,
                        source,
                    });
                }
                if entry.id == "libreoffice" {
                    break;
                }
                if seen.len() >= 4 {
                    break;
                }
            }
            if seen.len() >= 4 {
                break;
            }
        }
    }
    Ok(result)
}

fn version_command(path: &Path, args: &[String]) -> (CommandShell, String) {
    let path = path.to_string_lossy();
    // Probe arguments come from the bundled catalog, never model input.
    let arguments = args.join(" ");
    if cfg!(windows) {
        (
            CommandShell::Powershell,
            format!("& '{}' {arguments}", path.replace('\'', "''")),
        )
    } else {
        (
            CommandShell::Sh,
            format!("'{}' {arguments}", path.replace('\'', "'\"'\"'")),
        )
    }
}

fn parse_version(text: &str) -> Option<String> {
    text.split_whitespace().find_map(|word| {
        let word = word.trim_matches(|ch: char| !ch.is_ascii_digit() && ch != '.');
        let numeric = word.split(['-', '+']).next().unwrap_or_default();
        let parts: Vec<_> = numeric.split('.').collect();
        (parts.len() >= 2
            && parts
                .iter()
                .all(|part| !part.is_empty() && part.chars().all(|ch| ch.is_ascii_digit()))
            && word
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '+')))
        .then(|| word.chars().take(80).collect())
    })
}

fn parse_version_for(id: &str, text: &str) -> Option<String> {
    if id != "godot" {
        return parse_version(text);
    }
    text.split_whitespace()
        .map(|word| word.trim_start_matches('v'))
        .find(|word| {
            word.len() <= 80
                && word
                    .split('.')
                    .take_while(|part| {
                        !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit())
                    })
                    .count()
                    >= 2
                && word
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b".-+".contains(&byte))
        })
        .map(str::to_owned)
}

pub(super) async fn probe_version(
    runtime: &crate::RuntimeBroker,
    path: &Path,
    cwd: &Path,
    cli_id: &str,
    context: &deepagent_tools::ToolExecutionContext,
) -> Result<String> {
    let (program, prefix) = super::launch::program(runtime, path, cwd, cli_id)?;
    let args = catalog()?
        .into_iter()
        .find(|entry| entry.id == cli_id)
        .ok_or_else(|| CoreError::invalid("unknown CLI version recipe"))?
        .version_args;
    let (_, mut command) = version_command(&program, &args);
    // version_command already appends --version; scripts must precede it.
    if !prefix.is_empty() {
        command = if cfg!(windows) {
            format!(
                "& '{}' '{}' {}",
                program.to_string_lossy().replace('\'', "''"),
                prefix[0].replace('\'', "''"),
                args.join(" ")
            )
        } else {
            format!(
                "'{}' '{}' {}",
                program.to_string_lossy().replace('\'', "'\"'\"'"),
                prefix[0].replace('\'', "'\"'\"'"),
                args.join(" ")
            )
        };
    }
    let environment: Vec<_> = runtime
        .build_process_environment(Some(cwd))
        .into_iter()
        .collect();
    let cancel = Arc::new(AtomicBool::new(false));
    let directory = cwd.to_string_lossy();
    let run = SystemExecutor.run_controlled_with_environment(
        &command,
        &directory,
        if cfg!(windows) {
            CommandShell::Powershell
        } else {
            CommandShell::Sh
        },
        cancel.clone(),
        VERSION_PROBE_TIMEOUT,
        &environment,
    );
    tokio::pin!(run);
    let result = tokio::select! {biased;_=context.cancelled()=>{cancel.store(true,Ordering::Release);let _=run.await;return Err(CoreError::other("CLI version probe cancelled"));},result=&mut run=>result?};
    checked_version(result, cli_id)
}

fn checked_version(
    result: deepagent_builtins::bash_tool::CommandOutcome,
    cli_id: &str,
) -> Result<String> {
    if result.exit_code != Some(0) {
        let diagnostic = if result.stderr.trim().is_empty() {
            &result.stdout
        } else {
            &result.stderr
        };
        let diagnostic = deepagent_core::redaction::scrub_secret_literals(
            &diagnostic.chars().take(2000).collect::<String>(),
        );
        return Err(CoreError::other(format!(
            "CLI --version failed (exit {:?}): {}",
            result.exit_code,
            diagnostic.trim()
        )));
    }
    parse_version_for(cli_id, &result.stdout)
        .or_else(|| parse_version_for(cli_id, &result.stderr))
        .ok_or_else(|| CoreError::other("CLI version not recognized"))
}

#[async_trait]
impl AgentCliDiscovery for LocalCliDiscovery {
    async fn discover(&self, cancel: Arc<AtomicBool>) -> Result<Vec<AgentCliInstallation>> {
        let ledger = self.ledger_root.clone();
        let resources = self.runtime.clone();
        let found = tokio::task::spawn_blocking(move || {
            let mut found = candidates()?;
            for id in ["ffmpeg", "pandoc", "libreoffice"] {
                if let Some(mut path) = resources.installed_executable(id) {
                    if id == "libreoffice" && cfg!(windows) && path.with_extension("com").is_file()
                    {
                        path.set_extension("com");
                    }
                    if !found
                        .iter()
                        .any(|candidate| candidate.cli_id == id && candidate.path == path)
                    {
                        found.push(Candidate {
                            cli_id: id.into(),
                            path,
                            source: "known_location",
                        });
                    }
                }
            }
            if let Some(root) = ledger {
                for row in super::managed::managed_rows(&root)? {
                    found.push(Candidate {
                        cli_id: row.cli_id,
                        path: PathBuf::from(row.path),
                        source: "managed",
                    });
                }
            }
            Ok::<_, CoreError>(found)
        })
        .await
        .map_err(|error| CoreError::other(format!("CLI path discovery: {error}")))??;
        if found.is_empty() {
            return Ok(Vec::new());
        }
        let runtime = self.runtime.clone();
        let environment =
            tokio::task::spawn_blocking(move || runtime.build_process_environment(None))
                .await
                .map_err(|error| CoreError::other(format!("CLI runtime environment: {error}")))?;
        let environment: Arc<Vec<_>> = Arc::new(environment.into_iter().collect());
        let broker = Arc::new(crate::RuntimeBroker::new(self.runtime.clone()));
        let probe_args: Arc<std::collections::HashMap<_, _>> = Arc::new(
            catalog()?
                .into_iter()
                .map(|entry| (entry.id, entry.version_args))
                .collect(),
        );
        let cwd = self.cwd.to_string_lossy().to_string();
        // Reuse the existing executor's deadline, cancellation and process-tree cleanup.
        let rows = stream::iter(found)
            .map(|candidate| {
                let cancel = cancel.clone();
                let environment = environment.clone();
                let cwd = cwd.clone();
                let broker = broker.clone();
                let probe_args = probe_args.clone();
                async move {
                    if candidate.source == "managed" {
                        let handle = tokio::runtime::Handle::current();
                        let id = candidate.cli_id.clone();
                        let path = candidate.path.clone();
                        let context = deepagent_tools::ToolExecutionContext::from_token_and_flag(
                            tokio_util::sync::CancellationToken::new(),
                            cancel,
                        );
                        let version = tokio::task::spawn_blocking(move || {
                            handle.block_on(probe_version(
                                &broker,
                                &path,
                                Path::new(&cwd),
                                &id,
                                &context,
                            ))
                        })
                        .await
                        .ok()
                        .and_then(|result| result.ok());
                        return AgentCliInstallation {
                            cli_id: candidate.cli_id,
                            path: candidate.path.to_string_lossy().into_owned(),
                            probe_status: if version.is_some() {
                                "detected"
                            } else {
                                "probe_failed"
                            }
                            .into(),
                            version,
                            source: "managed".into(),
                            checked_at: 0,
                        };
                    }
                    let args = probe_args
                        .get(&candidate.cli_id)
                        .cloned()
                        .unwrap_or_else(version_arguments);
                    let (shell, command) = version_command(&candidate.path, &args);
                    let result = SystemExecutor
                        .run_controlled_with_environment(
                            &command,
                            &cwd,
                            shell,
                            cancel,
                            VERSION_PROBE_TIMEOUT,
                            &environment,
                        )
                        .await;
                    let version =
                        result
                            .ok()
                            .filter(|out| out.exit_code == Some(0))
                            .and_then(|out| {
                                parse_version_for(&candidate.cli_id, &out.stdout)
                                    .or_else(|| parse_version_for(&candidate.cli_id, &out.stderr))
                            });
                    AgentCliInstallation {
                        cli_id: candidate.cli_id,
                        path: candidate.path.to_string_lossy().into_owned(),
                        probe_status: if version.is_some() {
                            "detected"
                        } else {
                            "probe_failed"
                        }
                        .into(),
                        version,
                        source: candidate.source.into(),
                        checked_at: 0,
                    }
                }
            })
            .buffer_unordered(4)
            .collect()
            .await;
        Ok(rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn version_failure_preserves_bounded_diagnostics_and_never_accepts_error_version() {
        let result = deepagent_builtins::bash_tool::CommandOutcome {
            exit_code: Some(1),
            stdout: String::new(),
            stderr: "Node.js v24.18.1 is not installed or cannot be found.".into(),
        };
        let error = checked_version(result, "codex").unwrap_err().to_string();
        assert!(error.contains("exit Some(1)"));
        assert!(error.contains("not installed"));
        let result = deepagent_builtins::bash_tool::CommandOutcome {
            exit_code: Some(1),
            stdout: "x".repeat(10000),
            stderr: String::new(),
        };
        assert!(
            checked_version(result, "codex")
                .unwrap_err()
                .to_string()
                .len()
                < 2200
        );
    }
    #[test]
    fn finds_official_release_installations_without_path_changes() {
        let home = tempfile::tempdir().unwrap();
        for (directory, binary) in [
            (".grok/bin", "grok"),
            (".kimi-code/bin", "kimi"),
            (".mimocode/bin", "mimo"),
        ] {
            let directory = home.path().join(directory);
            std::fs::create_dir_all(&directory).unwrap();
            let binary = if cfg!(windows) {
                format!("{binary}.exe")
            } else {
                binary.into()
            };
            std::fs::write(directory.join(binary), b"discovery fixture; never executed").unwrap();
        }
        let found = candidates_from(&home_directories(home.path())).unwrap();
        let ids: BTreeSet<_> = found
            .iter()
            .map(|candidate| candidate.cli_id.as_str())
            .collect();
        assert_eq!(
            ids,
            BTreeSet::from(["grok-build", "kimi-code", "mimo-code"])
        );
        assert!(found
            .iter()
            .all(|candidate| candidate.source == "known_location"));
    }

    #[test]
    fn parses_real_cli_versions_and_rejects_empty_output() {
        assert_eq!(parse_version("codex-cli 0.153.4\n"), Some("0.153.4".into()));
        assert_eq!(parse_version("2.1.0 (Claude Code)"), Some("2.1.0".into()));
        assert_eq!(
            parse_version("v0.35.0-preview.1"),
            Some("0.35.0-preview.1".into())
        );
        assert_eq!(parse_version("not installed"), None);
        assert_eq!(
            parse_version_for("godot", "4.5.1.stable.official.123abc\n"),
            Some("4.5.1.stable.official.123abc".into())
        );
        assert_eq!(parse_version_for("godot", "not installed"), None);
    }
    #[cfg(windows)]
    #[test]
    fn office_discovery_prefers_one_console_entry_for_each_installation() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("soffice.com"), b"console fixture").unwrap();
        std::fs::write(root.path().join("soffice.exe"), b"GUI fixture").unwrap();
        let found = candidates_from(&[
            (root.path().into(), "known_location"),
            (root.path().into(), "path"),
        ])
        .unwrap();
        let office: Vec<_> = found
            .iter()
            .filter(|row| row.cli_id == "libreoffice")
            .collect();
        assert_eq!(office.len(), 1);
        assert_eq!(office[0].path.extension().unwrap(), "com");
    }
    #[test]
    fn executable_paths_are_quoted_as_data() {
        let (_, command) =
            version_command(Path::new("/tools/a'b/$HOME`x`/codex"), &version_arguments());
        assert!(command.ends_with(" --version"));
        assert!(command.contains(if cfg!(windows) { "a''b" } else { "a'\"'\"'b" }));
    }
}
