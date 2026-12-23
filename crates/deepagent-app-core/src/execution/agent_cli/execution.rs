//! External execution is a backend of the existing task lifecycle, not a task manager.
use super::*;
use deepagent_builtins::SubagentOutcome;
use deepagent_tools::ToolExecutionContext;
use std::path::{Path, PathBuf};

pub struct AgentCliExecution {
    pub cli_id: String,
    pub program: PathBuf,
    pub cwd: PathBuf,
    pub prompt: String,
    pub model: Option<String>,
}

#[async_trait]
pub trait AgentCliCallbacks: Send + Sync {
    async fn approve(&self, call_id: &str, tool: &str, arguments: serde_json::Value) -> bool;
    fn progress(&self, stage: &str, detail: &str);
}

#[async_trait]
pub trait AgentCliBackend: Send + Sync {
    fn supports(&self, cli_id: &str) -> bool;
    async fn execute(
        &self,
        request: AgentCliExecution,
        callbacks: Arc<dyn AgentCliCallbacks>,
        context: ToolExecutionContext,
    ) -> Result<SubagentOutcome>;
}

struct ExecutionLease {
    state: Arc<Mutex<DiscoveryState>>,
    idle: Arc<tokio::sync::Notify>,
    id: String,
}
impl Drop for ExecutionLease {
    fn drop(&mut self) {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(count) = state.running.get_mut(&self.id) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                state.running.remove(&self.id);
            }
        }
        self.idle.notify_waiters();
    }
}

impl AgentCliService {
    pub(super) fn execution_epoch(&self, cli_id: &str) -> (u64, u64) {
        let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        (
            state.generation,
            state.disabled_generations.get(cli_id).copied().unwrap_or(0),
        )
    }
    pub fn with_backend(mut self, backend: Arc<dyn AgentCliBackend>) -> Self {
        self.backend = Some(backend);
        self
    }

    pub(crate) fn backend_available(&self, cli_id: &str) -> bool {
        self.backend
            .as_ref()
            .is_some_and(|backend| backend.supports(cli_id))
    }

    fn execution_program(&self, cli_id: &str) -> Result<PathBuf> {
        if !self.is_active() {
            return Err(CoreError::invalid("子代理管理插件未启用"));
        }
        if !self.backend_available(cli_id) {
            return Err(CoreError::invalid("该 CLI 的执行适配器尚未接入"));
        }
        if self
            .state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .managing
            .contains_key(cli_id)
        {
            return Err(CoreError::invalid(
                "CLI management is in progress; execution is temporarily unavailable",
            ));
        }
        let snapshot = AgentCliStore::new(&self.db).snapshot()?;
        let command_cli = self
            .catalog
            .iter()
            .any(|entry| entry.id == cli_id && entry.protocol == "command");
        if snapshot.enabled.get(cli_id) != Some(&true) {
            return Err(CoreError::invalid("该 CLI 未启用；不会自动覆盖用户选择"));
        }
        let mut installations: Vec<_> = snapshot
            .installations
            .iter()
            .filter(|installation| {
                installation.cli_id == cli_id
                    && installation.probe_status == "detected"
                    && (!command_cli
                        || !cfg!(windows)
                        || launch::is_native_command(Path::new(&installation.path)))
            })
            .collect();
        installations.sort_by_key(|installation| installation.source == "managed");
        installations
            .into_iter()
            .map(|installation| PathBuf::from(&installation.path))
            .find(|path| path.is_absolute() && path.is_file())
            .ok_or_else(|| {
                CoreError::invalid(
                    "已验证的 CLI 安装不可用，请手动刷新环境；不会改用 PATH 中的其他程序",
                )
            })
    }

    async fn checked_program(self: &Arc<Self>, cli_id: &str) -> Result<PathBuf> {
        let service = self.clone();
        let cli_id = cli_id.to_owned();
        tokio::task::spawn_blocking(move || service.execution_program(&cli_id))
            .await
            .map_err(|error| CoreError::other(format!("CLI preflight worker: {error}")))?
    }

    /// The caller must first admit the existing task's permission/sandbox profile.
    /// This method cannot authorize a task or change any user preference.
    pub async fn execute(
        self: &Arc<Self>,
        cli_id: &str,
        cwd: &Path,
        prompt: &str,
        model: Option<String>,
        callbacks: Arc<dyn AgentCliCallbacks>,
        context: ToolExecutionContext,
    ) -> Result<SubagentOutcome> {
        if prompt.trim().is_empty() || prompt.len() > 1024 * 1024 {
            return Err(CoreError::invalid(
                "CLI prompt must contain 1–1048576 bytes",
            ));
        }
        if model.as_ref().is_some_and(|model| {
            model.is_empty()
                || model.len() > 128
                || !model
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._:/-".contains(&b))
        }) {
            return Err(CoreError::invalid("invalid external CLI model selector"));
        }
        let mut changes = self.changes.subscribe();
        let epoch = self.execution_epoch(cli_id);
        let deadline = tokio::time::sleep(context.timeout());
        tokio::pin!(deadline);
        let program = tokio::select! {
            biased;
            _ = context.cancelled() => return Err(CoreError::other("CLI cancelled before preflight")),
            _ = &mut deadline => return Err(CoreError::other("CLI preflight timed out")),
            result = self.checked_program(cli_id) => result?,
        };
        if epoch != self.execution_epoch(cli_id) {
            return Err(CoreError::other(
                "CLI configuration revoked during preflight",
            ));
        }
        let _lease = {
            let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            if !self.is_active()
                || state.managing.contains_key(cli_id)
                || epoch
                    != (
                        state.generation,
                        state.disabled_generations.get(cli_id).copied().unwrap_or(0),
                    )
            {
                return Err(CoreError::other("CLI execution revoked before admission"));
            }
            *state.running.entry(cli_id.into()).or_default() += 1;
            ExecutionLease {
                state: self.state.clone(),
                idle: self.idle.clone(),
                id: cli_id.into(),
            }
        };
        let child = context.child();
        let backend = self
            .backend
            .as_ref()
            .ok_or_else(|| CoreError::invalid("CLI backend unavailable"))?;
        let request = AgentCliExecution {
            cli_id: cli_id.into(),
            program,
            cwd: cwd.into(),
            prompt: prompt.into(),
            model,
        };
        let execution = backend.execute(request, callbacks, child.clone());
        tokio::pin!(execution);
        loop {
            tokio::select! {
                biased;
                _ = context.cancelled() => {
                    child.cancellation_token().cancel();
                    return Err(stopped(execution.as_mut(), "CLI execution cancelled").await);
                }
                _ = &mut deadline => {
                    child.cancellation_token().cancel();
                    return Err(stopped(execution.as_mut(), "CLI execution timed out").await);
                }
                changed = changes.changed() => {
                    if changed.is_err() || epoch!=self.execution_epoch(cli_id) {
                        context.cancellation_token().cancel();
                        child.cancellation_token().cancel();
                        return Err(stopped(execution.as_mut(), "CLI execution revoked by plugin or enablement change").await);
                    }
                }
                result = &mut execution => return result,
            }
        }
    }
}

async fn stopped<F: std::future::Future<Output = Result<SubagentOutcome>>>(
    execution: std::pin::Pin<&mut F>,
    reason: &str,
) -> CoreError {
    match tokio::time::timeout(Duration::from_secs(5), execution).await {
        Ok(Ok(_)) => CoreError::other(reason),
        Ok(Err(error)) => CoreError::other(format!("{reason}; backend shutdown: {error}")),
        Err(_) => CoreError::other(format!(
            "{reason}; cleanup deadline exceeded; owned process is dropped"
        )),
    }
}
