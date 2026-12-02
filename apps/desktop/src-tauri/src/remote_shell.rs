//! Prepare commands for an independent remote shell, never the user's PTY.

pub(crate) fn supports_profiles(shell: Option<&str>) -> bool {
    matches!(
        shell.and_then(|value| value.rsplit('/').next()),
        Some("bash" | "zsh")
    )
}

pub(crate) fn prepare_command(command: &str) -> String {
    let quoted = format!("'{}'", command.replace('\'', "'\\''"));
    format!(
        "case \"${{SHELL##*/}}\" in bash|zsh) exec \"$SHELL\" -lic {quoted} ;; *) exec sh -c {quoted} ;; esac"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profiles_are_loaded_by_the_remote_shell_and_commands_are_one_literal_argument() {
        assert!(supports_profiles(Some("/bin/bash")));
        assert!(!supports_profiles(Some("powershell.exe")));
        assert!(!supports_profiles(None));
        let command = "printf '%s' \"quoted ; $HOME\"";
        let prepared = prepare_command(command);
        assert!(prepared.contains("exec \"$SHELL\" -lic"));
        assert!(prepared.contains("case \"${SHELL##*/}\""));
        assert!(prepared.contains("bash|zsh"));
        assert!(
            prepared.contains("'\\''"),
            "single quotes in the script must be shell-escaped"
        );
    }

    #[test]
    #[ignore = "set DEEPAGENT_TEST_BASH to an installed Bash; uses only a synthetic profile"]
    fn real_bash_loads_an_existing_alias_without_touching_the_user_profile() {
        let bash = std::env::var("DEEPAGENT_TEST_BASH").expect("test Bash path");
        let directory = std::env::temp_dir().join(format!(
            "deepagent-remote-shell-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir(&directory).unwrap();
        std::fs::write(
            directory.join(".bash_profile"),
            "alias up='printf existing-entry-ok'\n",
        )
        .unwrap();
        let output = std::process::Command::new(bash)
            .args(["--noprofile", "--norc", "-c", &prepare_command("up")])
            .env("HOME", &directory)
            .env("SHELL", "/bin/bash")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(String::from_utf8_lossy(&output.stdout).contains("existing-entry-ok"));
        std::fs::remove_file(directory.join(".bash_profile")).unwrap();
        std::fs::remove_dir(directory).unwrap();
    }
}
