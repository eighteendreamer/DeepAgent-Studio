//! Host-owned recipes verified against upstream CLI entry points. No shell strings.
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
            let (_, args) = recipe(&entry.id).expect("catalog entry has a launch recipe");
            assert!(!args.is_empty());
            assert!(!args
                .iter()
                .any(|arg| matches!(*arg, "--yolo" | "--auto" | "--dangerously-skip-permissions")));
        }
        assert_eq!(recipe("grok-build").unwrap().1, ["agent", "stdio"]);
        assert!(recipe("untrusted-cli").is_none());
    }
}
