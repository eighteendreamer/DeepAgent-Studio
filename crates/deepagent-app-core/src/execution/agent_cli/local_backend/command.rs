//! Conventional CLIs share the task admission, revocation and native job owner.
//! JSON argv is data; it is never evaluated as a shell or natural-language prompt.
use super::*;
use serde::Deserialize;

pub(super) fn definition(id: &str) -> Option<AgentCliDefinition> {
    catalog()
        .ok()?
        .into_iter()
        .find(|entry| entry.id == id && entry.protocol == "command")
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Input {
    args: Vec<String>,
    #[serde(default)]
    stdin: Option<String>,
}

impl Input {
    fn parse(prompt: &str) -> Result<Self> {
        let input: Self = serde_json::from_str(prompt).map_err(|error|
            CoreError::invalid(format!("命令型 CLI 的 task.prompt 必须是 JSON：{{\"args\":[...],\"stdin\":可选文本}}；{error}")))?;
        if input.args.len() > 256
            || input.args.iter().any(|arg| arg.contains('\0'))
            || input
                .stdin
                .as_ref()
                .is_some_and(|text| text.len() > 256 * 1024)
        {
            return Err(CoreError::invalid(
                "CLI argument count, NUL or stdin limit exceeded",
            ));
        }
        Ok(input)
    }
}

#[cfg(windows)]
async fn capture(mut stream: impl tokio::io::AsyncRead + Unpin) -> Result<(String, bool)> {
    use tokio::io::AsyncReadExt;
    let mut kept = Vec::new();
    let mut buffer = [0u8; 8192];
    let mut truncated = false;
    loop {
        let count = stream
            .read(&mut buffer)
            .await
            .map_err(|error| CoreError::other(format!("CLI output read: {error}")))?;
        if count == 0 {
            break;
        }
        let take = (256 * 1024usize - kept.len()).min(count);
        kept.extend_from_slice(&buffer[..take]);
        truncated |= take < count;
    }
    Ok((
        deepagent_core::redaction::scrub_secret_literals(&String::from_utf8_lossy(&kept)),
        truncated,
    ))
}

#[cfg(windows)]
impl LocalAgentCliBackend {
    pub(super) async fn execute_command(
        &self,
        request: AgentCliExecution,
        callbacks: Arc<dyn AgentCliCallbacks>,
        context: ToolExecutionContext,
    ) -> Result<SubagentOutcome> {
        use tokio::io::AsyncWriteExt;
        let started = std::time::Instant::now();
        let input = Input::parse(&request.prompt)?;
        if request.model.is_some() {
            return Err(CoreError::invalid("命令型 CLI 不接收模型选择"));
        }
        if !launch::is_native_command(&request.program) {
            return Err(CoreError::invalid(
                "命令型 CLI 需要原生 exe/com；请安装受管便携版或刷新本机安装",
            ));
        }
        let approved = tokio::select! {
            biased;
            _=context.cancelled()=>return Err(CoreError::other("CLI cancelled before approval")),
            result=callbacks.approve("command", "cli_command", serde_json::json!({
                "cli_id":request.cli_id,"program":request.program,"cwd":request.cwd,
                "args":input.args,"stdin":input.stdin,
            }))=>result,
        };
        if !approved {
            return Err(CoreError::invalid("CLI command approval denied"));
        }
        let runtime = self.runtime.clone();
        let launch = context.clone();
        let id = request.cli_id.clone();
        let worker = tokio::task::spawn_blocking(move || {
            let environment = runtime.build_process_environment(Some(&request.cwd));
            if launch.is_cancelled() {
                return Err(CoreError::other("CLI cancelled before spawn"));
            }
            let mut command = tokio::process::Command::new(&request.program);
            command
                .args(input.args)
                .current_dir(request.cwd)
                .envs(environment)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .kill_on_drop(true);
            let (child, job) = deepagent_mcp::transports::stdio::ProcessJob::spawn(&mut command)
                .map_err(|error| CoreError::other(format!("launch command CLI: {error}")))?;
            Ok::<_, CoreError>((
                Process {
                    child,
                    job,
                    drain: None,
                },
                input.stdin,
            ))
        });
        let (mut process, text) = tokio::select! {
            biased;
            _=context.cancelled()=>return Err(CoreError::other("CLI cancelled during launch")),
            result=worker=>result.map_err(|error|CoreError::other(format!("CLI launch worker: {error}")))??,
        };
        callbacks.progress("command", &format!("{id} 已启动"));
        let execution = async {
            let mut stdin = process
                .child
                .stdin
                .take()
                .ok_or_else(|| CoreError::other("CLI stdin unavailable"))?;
            let stdout = process
                .child
                .stdout
                .take()
                .ok_or_else(|| CoreError::other("CLI stdout unavailable"))?;
            let stderr = process
                .child
                .stderr
                .take()
                .ok_or_else(|| CoreError::other("CLI stderr unavailable"))?;
            let write = async {
                if let Some(text) = text {
                    stdin
                        .write_all(text.as_bytes())
                        .await
                        .map_err(|e| CoreError::other(format!("CLI input: {e}")))?;
                }
                drop(stdin);
                Ok::<_, CoreError>(())
            };
            let wait = async {
                process
                    .child
                    .wait()
                    .await
                    .map_err(|e| CoreError::other(format!("CLI wait: {e}")))
            };
            let ((stdout, stdout_truncated), (stderr, stderr_truncated), (), exit) =
                tokio::try_join!(capture(stdout), capture(stderr), write, wait)?;
            Ok::<_, CoreError>(SubagentOutcome {
                result: serde_json::json!({"cli_id":id,"exit_code":exit.code(),"stdout":stdout,"stderr":stderr,
                    "stdout_truncated":stdout_truncated,"stderr_truncated":stderr_truncated}).to_string(),
                tool_use_count: 1, duration_ms: started.elapsed().as_millis() as u64, tokens: 0,
            })
        };
        let result = tokio::select! {
            biased;
            _=context.cancelled()=>Err(CoreError::other("CLI command cancelled")),
            result=tokio::time::timeout(context.timeout(),execution)=>match result { Ok(result)=>result, Err(_)=>Err(CoreError::other("CLI command timed out")) },
        };
        // Always release descendants, including after timeout or a pipe error.
        process.close().await?;
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn command_arguments_are_data_and_never_accept_shell_or_prompt_fields() {
        let input =
            Input::parse(r#"{"args":["literal;$(whoami)","a b"],"stdin":"mail body"}"#).unwrap();
        assert_eq!(input.args, ["literal;$(whoami)", "a b"]);
        assert!(Input::parse("send an email").is_err());
        assert!(Input::parse(r#"{"args":[],"program":"cmd.exe"}"#).is_err());
        assert!(Input::parse(r#"{"args":["\u0000"]}"#).is_err());
        assert!(Input::parse(
            &serde_json::json!({"args":[],"stdin":"x".repeat(256*1024+1)}).to_string()
        )
        .is_err());
    }
}

#[cfg(all(test, windows))]
#[path = "command/process_tests.rs"]
mod process_tests;
