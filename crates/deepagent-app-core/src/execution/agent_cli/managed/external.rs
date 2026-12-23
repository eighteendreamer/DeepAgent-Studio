//! Recognize exact official native locations or verified npm global shims.
use super::*;
use deepagent_builtins::bash_tool::{CommandExecutor, CommandShell, SystemExecutor};

pub(super) struct NpmRemoval {
    prefix: PathBuf,
    package: &'static str,
}
pub(super) fn targets(
    host: &LocalAgentCliManagementBackend,
    id: &str,
    program: &Path,
) -> Result<Option<(Vec<Target>, Option<NpmRemoval>)>> {
    let native = match id {
        "grok-build" => Some(".grok/bin/grok.exe"),
        "kimi-code" => Some(".kimi-code/bin/kimi.exe"),
        "mimo-code" => Some(".mimocode/bin/mimo.exe"),
        _ => None,
    };
    if native.is_some_and(|relative| host.home.join(relative) == program) {
        return Ok(Some((
            vec![Target::new(
                program.to_path_buf(),
                host.home.clone(),
                false,
                true,
                "external_program",
            )?],
            None,
        )));
    }
    let (package, command) = match id {
        "codex" => ("@openai/codex", "codex"),
        "claude-code" => ("@anthropic-ai/claude-code", "claude"),
        "gemini" => ("@google/gemini-cli", "gemini"),
        "qwen-code" => ("@qwen-code/qwen-code", "qwen"),
        "kimi-code" => ("@moonshot-ai/kimi-code", "kimi"),
        _ => return Ok(None),
    };
    let Some(prefix) = program.parent() else {
        return Ok(None);
    };
    // A project or npx cache can have identical node_modules + shim names.
    // It is not a proven global prefix and must not be uninstalled as one.
    if prefix.join("package.json").exists() {
        return Ok(None);
    }
    if program.file_name().and_then(|x| x.to_str()) != Some(&format!("{command}.cmd")) {
        return Ok(None);
    }
    let package_dir = prefix.join("node_modules").join(package);
    checked(&package_dir, prefix)?;
    checked(program, prefix)?;
    let metadata = package_dir.join("package.json");
    if !metadata.is_file() || std::fs::metadata(&metadata).map_err(io)?.len() > 1024 * 1024 {
        return Ok(None);
    }
    let meta: serde_json::Value = serde_json::from_slice(&std::fs::read(metadata).map_err(io)?)?;
    if meta["name"] != package {
        return Ok(None);
    }
    let mut paths = vec![Target::new(
        package_dir,
        prefix.to_path_buf(),
        false,
        true,
        "npm_program",
    )?];
    for extension in ["cmd", "ps1", ""] {
        let path = prefix.join(if extension.is_empty() {
            command.into()
        } else {
            format!("{command}.{extension}")
        });
        if !path.is_file() {
            continue;
        }
        if std::fs::metadata(&path).map_err(io)?.len() > 64 * 1024 {
            return Ok(None);
        }
        let text = std::fs::read_to_string(&path)
            .map_err(io)?
            .replace('\\', "/");
        if !text.contains(&format!("node_modules/{package}/")) {
            return Ok(None);
        }
        paths.push(Target::new(
            path,
            prefix.to_path_buf(),
            false,
            true,
            "npm_program",
        )?);
    }
    Ok(Some((
        paths,
        Some(NpmRemoval {
            prefix: prefix.to_path_buf(),
            package,
        }),
    )))
}
impl NpmRemoval {
    pub(super) async fn apply(
        &self,
        host: &LocalAgentCliManagementBackend,
        context: &ToolExecutionContext,
    ) -> Result<()> {
        let node = host
            .runtime
            .resolve(
                &crate::runtime_service::RuntimeRequirement::prefer_local(
                    crate::runtime_service::RuntimeKind::Node,
                    ">=20.19",
                ),
                None,
                None,
            )?
            .executable;
        let npm = node
            .parent()
            .ok_or_else(|| CoreError::invalid("Node directory unavailable"))?
            .join("node_modules/npm/bin/npm-cli.js");
        if !npm.is_file() {
            return Err(CoreError::invalid(
                "匹配的 npm-cli.js 不可用，未删除外部安装",
            ));
        }
        let quote = |value: &str| format!("'{}'", value.replace('\'', "''"));
        let command = format!(
            "& {} {} uninstall --global --prefix {} --ignore-scripts --no-audit --no-fund {}",
            quote(&node.to_string_lossy()),
            quote(&npm.to_string_lossy()),
            quote(&self.prefix.to_string_lossy()),
            quote(self.package)
        );
        let environment: Vec<_> = host
            .runtime
            .build_process_environment(None)
            .into_iter()
            .collect();
        let cwd = self.prefix.to_string_lossy();
        let cancel = Arc::new(AtomicBool::new(false));
        let future = SystemExecutor.run_controlled_with_environment(
            &command,
            &cwd,
            CommandShell::Powershell,
            cancel.clone(),
            context.timeout(),
            &environment,
        );
        tokio::pin!(future);
        let outcome = tokio::select! {biased;_=context.cancelled()=>{cancel.store(true,Ordering::Release);let _=future.await;return Err(CoreError::other("npm uninstall cancelled; refresh actual files"));},outcome=&mut future=>outcome?};
        if outcome.exit_code != Some(0) {
            return Err(CoreError::other(format!(
                "npm uninstall failed: {}",
                deepagent_core::redaction::scrub_secret_literals(
                    &outcome.stderr.chars().take(1000).collect::<String>()
                )
            )));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn arbitrary_cmd_files_and_mismatched_package_names_are_not_owned() {
        let (_dir, host, _) = super::super::tests::fixture();
        let prefix = host.home.join("npm");
        let package = prefix.join("node_modules/@google/gemini-cli");
        std::fs::create_dir_all(&package).unwrap();
        let shim = prefix.join("gemini.cmd");
        std::fs::write(&shim, "@echo node unrelated.js").unwrap();
        std::fs::write(
            package.join("package.json"),
            r#"{"name":"@google/gemini-cli"}"#,
        )
        .unwrap();
        assert!(targets(&host, "gemini", &shim).unwrap().is_none());
        std::fs::write(
            &shim,
            "node %dp0%/node_modules/@google/gemini-cli/bundle/gemini.js",
        )
        .unwrap();
        assert!(targets(&host, "gemini", &shim).unwrap().is_some());
        std::fs::write(prefix.join("package.json"), r#"{"name":"user-project"}"#).unwrap();
        assert!(targets(&host, "gemini", &shim).unwrap().is_none());
        std::fs::remove_file(prefix.join("package.json")).unwrap();
        std::fs::write(package.join("package.json"), r#"{"name":"wrong-package"}"#).unwrap();
        assert!(targets(&host, "gemini", &shim).unwrap().is_none());
    }
}
