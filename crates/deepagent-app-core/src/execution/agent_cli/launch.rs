//! Host-owned recipes verified against upstream CLI entry points. No shell strings.
use crate::RuntimeBroker;
use deepagent_core::Result;
use std::path::{Path, PathBuf};

pub(super) fn is_native_command(path: &Path) -> bool {
    !cfg!(windows)
        || path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe") || ext.eq_ignore_ascii_case("com"))
}

pub(super) fn program(
    runtime: &RuntimeBroker,
    path: &Path,
    cwd: &Path,
    cli_id: &str,
) -> Result<(PathBuf, Vec<String>)> {
    if matches!(
        path.extension().and_then(|value| value.to_str()),
        Some("js" | "mjs" | "cjs")
    ) {
        Ok((
            runtime
                .resolve(
                    &crate::runtime_service::RuntimeRequirement::prefer_local(
                        crate::runtime_service::RuntimeKind::Node,
                        if cli_id == "qwen-code" {
                            ">=22.0.0"
                        } else {
                            ">=20.19"
                        },
                    ),
                    Some(cwd),
                    None,
                )?
                .executable,
            vec![path.to_string_lossy().into_owned()],
        ))
    } else {
        Ok((path.to_path_buf(), vec![]))
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum CliProtocol {
    Codex,
    Claude,
    Acp,
}

pub(super) fn recipe(id: &str) -> Option<(CliProtocol, &'static [&'static str])> {
    match id {
        "codex" => Some((CliProtocol::Codex, &["app-server"])),
        "claude-code" => Some((
            CliProtocol::Claude,
            &[
                "--print",
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
                "--verbose",
                "--permission-prompt-tool",
                "stdio",
                "--permission-mode",
                "default",
                "--no-session-persistence",
            ],
        )),
        "gemini" | "qwen-code" => Some((CliProtocol::Acp, &["--acp"])),
        "grok-build" => Some((CliProtocol::Acp, &["agent", "stdio"])),
        "kimi-code" | "mimo-code" => Some((CliProtocol::Acp, &["acp"])),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn agent_cli_launch_recipes_match_catalog_and_do_not_bypass_permissions() {
        for entry in crate::agent_cli::catalog().unwrap() {
            if entry.protocol == "command" {
                assert!(recipe(&entry.id).is_none());
                continue;
            }
            let (_, args) = recipe(&entry.id).expect("catalog entry has a launch recipe");
            assert!(!args.is_empty());
            assert!(!args
                .iter()
                .any(|arg| matches!(*arg, "--yolo" | "--auto" | "--dangerously-skip-permissions")));
        }
        assert_eq!(recipe("grok-build").unwrap().1, ["agent", "stdio"]);
        assert!(recipe("untrusted-cli").is_none());
        assert!(is_native_command(Path::new("C:/fixture/soffice.com")));
        if cfg!(windows) {
            assert!(!is_native_command(Path::new("C:/fixture/script.cmd")));
        }
    }
}
