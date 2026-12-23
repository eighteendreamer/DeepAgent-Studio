use super::*;
use deepagent_builtins::SubagentOutcome;
use deepagent_tools::ToolExecutionContext;
#[path = "local_backend/command.rs"]
mod command;
#[cfg(windows)]
use std::process::Stdio;
#[cfg(windows)]
use tokio::io::{AsyncReadExt, BufReader};

/// Fixed CLI launch recipes. The model supplies a prompt, never an executable,
/// command line, environment, approval bypass switch or installation path.
pub struct LocalAgentCliBackend {
    runtime: Arc<crate::RuntimeBroker>,
}

impl LocalAgentCliBackend {
    pub fn new(runtime: Arc<crate::RuntimeBroker>) -> Self {
        Self { runtime }
    }

    /// Establish the protocol only: no model request, session or login.
    pub async fn verify(
        &self,
        id: &str,
        program: std::path::PathBuf,
        cwd: std::path::PathBuf,
        context: ToolExecutionContext,
    ) -> Result<()> {
        if command::definition(id).is_some() {
            super::discovery::probe_version(&self.runtime, &program, &cwd, id, &context).await?;
            return Ok(());
        }
        #[cfg(windows)]
        {
            self.execute_windows(
                AgentCliExecution {
                    cli_id: id.into(),
                    program,
                    cwd,
                    prompt: String::new(),
                    model: None,
                },
                Arc::new(VerificationCallbacks),
                context,
                true,
            )
            .await
            .map(|_| ())
        }
        #[cfg(not(windows))]
        {
            let _ = (id, program, cwd, context);
            Err(CoreError::invalid(
                "CLI verification is currently Windows-only",
            ))
        }
    }
}

struct VerificationCallbacks;
#[async_trait]
impl AgentCliCallbacks for VerificationCallbacks {
    async fn approve(&self, _: &str, _: &str, _: serde_json::Value) -> bool {
        false
    }
    fn progress(&self, _: &str, _: &str) {}
}

#[async_trait]
impl AgentCliBackend for LocalAgentCliBackend {
    fn supports(&self, cli_id: &str) -> bool {
        cfg!(windows) && (launch::recipe(cli_id).is_some() || command::definition(cli_id).is_some())
    }

    async fn execute(
        &self,
        request: AgentCliExecution,
        callbacks: Arc<dyn AgentCliCallbacks>,
        context: ToolExecutionContext,
    ) -> Result<SubagentOutcome> {
        if !self.supports(&request.cli_id) {
            return Err(CoreError::invalid(
                "CLI backend not available on this platform",
            ));
        }
        #[cfg(windows)]
        {
            if command::definition(&request.cli_id).is_some() {
                return self.execute_command(request, callbacks, context).await;
            }
            self.execute_windows(request, callbacks, context, false)
                .await
        }
        #[cfg(not(windows))]
        {
            let _ = (request, callbacks, context, &self.runtime);
            unreachable!()
        }
    }
}

#[cfg(windows)]
struct Process {
    child: tokio::process::Child,
    job: deepagent_mcp::transports::stdio::ProcessJob,
    drain: Option<tokio::task::JoinHandle<()>>,
}

#[cfg(windows)]
impl Drop for Process {
    fn drop(&mut self) {
        if let Some(drain) = self.drain.take() {
            drain.abort();
        }
    }
}

#[cfg(windows)]
impl Process {
    async fn close(&mut self) -> Result<()> {
        self.job
            .shutdown()
            .await
            .map_err(|error| CoreError::other(format!("CLI process tree cleanup: {error}")))?;
        self.child
            .wait()
            .await
            .map_err(|error| CoreError::other(format!("CLI process reap: {error}")))?;
        Ok(())
    }
}

#[cfg(windows)]
impl LocalAgentCliBackend {
    async fn execute_windows(
        &self,
        request: AgentCliExecution,
        callbacks: Arc<dyn AgentCliCallbacks>,
        context: ToolExecutionContext,
        verify_only: bool,
    ) -> Result<SubagentOutcome> {
        let started = std::time::Instant::now();
        let runtime = self.runtime.clone();
        let cwd = request.cwd.clone();
        let program = request.program.clone();
        let (protocol, args) = launch::recipe(&request.cli_id)
            .ok_or_else(|| CoreError::invalid("unknown CLI launch recipe"))?;
        let model = request.model.clone();
        let cli_id = request.cli_id.clone();
        let launch = context.clone();
        let worker = tokio::task::spawn_blocking(move || {
            let mut environment = runtime.build_process_environment(Some(&cwd));
            if verify_only {
                // A protocol check must not load the user's saved credentials,
                // hooks or persistent sessions from their actual CLI profile.
                for key in [
                    "HOME",
                    "USERPROFILE",
                    "CODEX_HOME",
                    "CLAUDE_CONFIG_DIR",
                    "GEMINI_CLI_HOME",
                    "QWEN_HOME",
                    "KIMI_CODE_HOME",
                    "MIMOCODE_HOME",
                    "XDG_CONFIG_HOME",
                    "XDG_DATA_HOME",
                    "XDG_STATE_HOME",
                    "XDG_CACHE_HOME",
                ] {
                    environment.insert(key.into(), cwd.to_string_lossy().into_owned());
                }
            }
            let (program, prefix) = launch::program(&runtime, &program, &cwd, &cli_id)?;
            if launch.is_cancelled() {
                return Err(CoreError::other("CLI cancelled before spawn"));
            }
            let mut command = tokio::process::Command::new(program);
            command.args(prefix);
            command.args(args);
            if protocol == launch::CliProtocol::Claude {
                if let Some(model) = model {
                    command.args(["--model", &model]);
                }
            }
            command
                .current_dir(cwd)
                .envs(environment)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .kill_on_drop(true);
            // Reuse the native suspended-spawn + kill-on-close owner already
            // used by MCP/LSP. No uncontained descendant window or hidden shell.
            let (child, job) = deepagent_mcp::transports::stdio::ProcessJob::spawn(&mut command)
                .map_err(|error| CoreError::other(format!("launch selected CLI: {error}")))?;
            Ok::<_, CoreError>(Process {
                child,
                job,
                drain: None,
            })
        });
        let mut process = tokio::select! {
            biased;
            _=context.cancelled()=>return Err(CoreError::other("CLI cancelled during launch")),
            result=worker=>result.map_err(|error|CoreError::other(format!("CLI launch worker: {error}")))??,
        };
        let stdin = process
            .child
            .stdin
            .take()
            .ok_or_else(|| CoreError::other("CLI stdin unavailable"))?;
        let stdout = process
            .child
            .stdout
            .take()
            .ok_or_else(|| CoreError::other("CLI stdout unavailable"))?;
        let mut stderr = process
            .child
            .stderr
            .take()
            .ok_or_else(|| CoreError::other("CLI stderr unavailable"))?;
        // Bound diagnostics in memory, drain the rest so a full pipe cannot
        // stall the protocol, and redact before returning any diagnostic text.
        let diagnostics = Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));
        let diagnostic_writer = diagnostics.clone();
        process.drain = Some(tokio::spawn(async move {
            let mut buffer = [0u8; 4096];
            loop {
                match stderr.read(&mut buffer).await {
                    Ok(0) => break,
                    Ok(count) => {
                        let mut bytes = diagnostic_writer.lock().unwrap_or_else(|p| p.into_inner());
                        let keep = (8192usize.saturating_sub(bytes.len())).min(count);
                        bytes.extend_from_slice(&buffer[..keep]);
                    }
                    Err(error) => {
                        tracing::debug!(%error,"CLI stderr read ended");
                        break;
                    }
                }
            }
        }));
        let protocol = async {
            if verify_only {
                protocols::verify(protocol, BufReader::new(stdout), stdin, callbacks.as_ref())
                    .await?;
                return Ok(SubagentOutcome::default());
            }
            if protocol == launch::CliProtocol::Acp {
                protocols::run_acp(BufReader::new(stdout), stdin, &request, callbacks.clone()).await
            } else {
                let mut wire = protocols::Wire::new(BufReader::new(stdout), stdin);
                match protocol {
                    launch::CliProtocol::Codex => {
                        protocols::run_codex(&mut wire, &request, callbacks.as_ref()).await
                    }
                    launch::CliProtocol::Claude => {
                        protocols::run_claude(&mut wire, &request, callbacks.as_ref()).await
                    }
                    launch::CliProtocol::Acp => unreachable!(),
                }
            }
        };
        let result = tokio::select! {
            biased;
            _=context.cancelled()=>Err(CoreError::other("CLI execution cancelled")),
            result=tokio::time::timeout(context.timeout(),protocol)=>match result {Ok(result)=>result,Err(_)=>Err(CoreError::other("CLI protocol deadline exceeded"))},
        };
        let cleanup = process.close().await;
        if let Some(mut drain) = process.drain.take() {
            if tokio::time::timeout(Duration::from_millis(100), &mut drain)
                .await
                .is_err()
            {
                drain.abort();
                let _ = drain.await;
            }
        }
        cleanup?;
        let result = result.map_err(|error| {
            let bytes = diagnostics.lock().unwrap_or_else(|p| p.into_inner());
            let stderr =
                deepagent_core::redaction::scrub_secret_literals(&String::from_utf8_lossy(&bytes));
            if stderr.trim().is_empty() {
                error
            } else {
                CoreError::other(format!("{error}; stderr: {}", stderr.trim()))
            }
        });
        result.map(|mut outcome| {
            outcome.duration_ms = started.elapsed().as_millis() as u64;
            outcome
        })
    }
}
