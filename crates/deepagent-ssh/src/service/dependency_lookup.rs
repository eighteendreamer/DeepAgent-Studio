//! Explicit requirements are live lookups, not membership tests in the cached
//! fixed inventory. Keep execution on the selected SSH host and quote names as
//! data; no installation or host-wide filesystem scan occurs here.
use super::{parse_probe_output, shell_escape, RemoteProbeResult, SshError, SshResult};

pub(super) fn command_names(values: Vec<String>) -> SshResult<Vec<String>> {
    let mut names = Vec::new();
    for value in values {
        let value = value.trim();
        if value.is_empty() {
            continue;
        }
        if value.starts_with('-') || value.chars().any(char::is_control) {
            return Err(SshError::InvalidConfig(
                "invalid dependency command name".into(),
            ));
        }
        // Remote Unix filenames are case-sensitive. A command may also be an
        // explicit absolute path; do not lowercase or interpolate it as code.
        names.push(value.to_string());
    }
    names.sort();
    names.dedup();
    Ok(names)
}

pub(super) fn command_lookup_script(names: &[String]) -> String {
    let names = names
        .iter()
        .map(|name| shell_escape(name))
        .collect::<Vec<_>>()
        .join(" ");
    format!("# requested commands\nfor name in {names}; do\n  if command -v \"$name\" >/dev/null 2>&1; then printf 'cmd:%s=1\\n' \"$name\"; else printf 'cmd:%s=0\\n' \"$name\"; fi\ndone\nprintf '__cwd__=%s\\n' \"$(pwd)\"\n")
}

pub(super) fn apply_lookup(
    probe: &mut RemoteProbeResult,
    names: &[String],
    stdout: &str,
) -> SshResult<()> {
    let live = parse_probe_output(stdout)?;
    for name in names {
        let available = live.commands.get(name).ok_or_else(|| {
            SshError::Internal(format!(
                "remote dependency lookup returned no result for {name}"
            ))
        })?;
        probe.commands.insert(name.clone(), *available);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lookup_preserves_case_quotes_input_and_rejects_protocol_breaks() {
        let names =
            command_names(vec!["MyTool".into(), "MyTool".into(), "a'$(id)".into()]).unwrap();
        assert!(names.contains(&"MyTool".into()));
        let script = command_lookup_script(&names);
        assert!(script.contains("'MyTool'"));
        assert!(script.contains("'a'\"'\"'$(id)'"));
        assert!(command_names(vec!["x\ncmd:y=1".into()]).is_err());
        assert!(command_names(vec!["--help".into()]).is_err());
    }

    #[test]
    fn missing_lookup_output_is_unknown_not_a_missing_dependency() {
        assert!(apply_lookup(
            &mut RemoteProbeResult::default(),
            &["antiword".into()],
            "__cwd__=/fixture\n"
        )
        .is_err());
    }

    #[test]
    fn generated_lookup_runs_in_a_real_shell_without_executing_command_names() {
        let bash = std::env::var("DEEPAGENT_TEST_BASH").unwrap_or_else(|_| "bash".into());
        let names = vec![
            "MyTool".into(),
            "sh".into(),
            "absent$(printf injected)".into(),
        ];
        let script = format!("MyTool() {{ :; }}\n{}", command_lookup_script(&names));
        let output = match std::process::Command::new(bash)
            .args(["-c", &script])
            .output()
        {
            Ok(output) => output,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                eprintln!("Bash unavailable; real-shell dependency lookup not run");
                return;
            }
            Err(error) => panic!("start fixture shell: {error}"),
        };
        assert!(output.status.success());
        let mut probe = RemoteProbeResult::default();
        apply_lookup(
            &mut probe,
            &names,
            &String::from_utf8(output.stdout).unwrap(),
        )
        .unwrap();
        assert_eq!(probe.commands.get("MyTool"), Some(&true));
        assert_eq!(probe.commands.get("sh"), Some(&true));
        assert_eq!(probe.commands.get("absent$(printf injected)"), Some(&false));
    }
}
