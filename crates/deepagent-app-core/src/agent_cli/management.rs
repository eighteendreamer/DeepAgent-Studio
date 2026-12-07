//! One management entry point for settings and approved tool invocations.
use super::*;
use deepagent_tools::ToolExecutionContext;
use std::collections::HashMap;
use std::time::Instant;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentCliManagementOperation {
    #[default]
    Install,
    Update,
    Uninstall,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentCliRemoveScope {
    #[default]
    KeepData,
    Full,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentCliManagementRequest {
    pub cli_id: String,
    pub operation: AgentCliManagementOperation,
    #[serde(default)]
    pub installation_id: Option<String>,
    #[serde(default)]
    pub remove_scope: AgentCliRemoveScope,
    #[serde(default)]
    pub include_shared_data: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentCliManagementItem {
    pub path: String,
    pub kind: String,
    pub shared: bool,
    pub selected: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AgentCliManagementPreview {
    pub id: String,
    pub cli_id: String,
    pub operation: AgentCliManagementOperation,
    pub version: Option<String>,
    pub source: Option<String>,
    pub items: Vec<AgentCliManagementItem>,
    pub blockers: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AgentCliManagementOutcome {
    #[serde(default)]
    pub logs: Vec<AgentCliManagementLog>,
    pub installed: Vec<AgentCliInstallation>,
    pub removed_paths: Vec<String>,
    pub removed: Vec<String>,
    pub preserved: Vec<String>,
    pub failed: Vec<String>,
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentCliManagementLog {
    pub sequence: u64,
    pub timestamp_ms: i64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AgentCliManagementProgress {
    pub cli_id: String,
    pub phase: String,
    pub downloaded: u64,
    pub total: Option<u64>,
    pub logs: Vec<AgentCliManagementLog>,
}

impl AgentCliManagementProgress {
    fn record(&mut self, message: &str) {
        let sequence = self.logs.last().map_or(1, |line| line.sequence + 1);
        let message = deepagent_core::redaction::scrub_secret_literals(
            &message.chars().take(2000).collect::<String>(),
        );
        self.logs.push(AgentCliManagementLog {
            sequence,
            timestamp_ms: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_millis()
                .min(i64::MAX as u128) as i64,
            message,
        });
        if self.logs.len() > 128 {
            self.logs.drain(..self.logs.len() - 128);
        }
    }

    fn update(&mut self, mut incoming: Self) {
        if self.phase != incoming.phase {
            self.record(match incoming.phase.as_str() {
                "downloading" => "开始下载依赖",
                "verifying_version" => "校验 CLI 版本",
                "verifying_protocol" => "验证代理协议",
                "verifying_command" => "验证命令入口",
                "publishing" => "保存安装记录",
                "removing" => "开始卸载",
                _ => "更新操作状态",
            });
        }
        if incoming.phase == "downloading"
            && incoming.downloaded > self.downloaded
            && (incoming.downloaded / (8 * 1048576) != self.downloaded / (8 * 1048576)
                || incoming.total == Some(incoming.downloaded))
        {
            self.record(&format!(
                "已下载 {:.1} MB{}",
                incoming.downloaded as f64 / 1048576.0,
                incoming
                    .total
                    .map(|total| format!(" / {:.1} MB", total as f64 / 1048576.0))
                    .unwrap_or_default()
            ));
        }
        for line in incoming.logs.drain(..) {
            self.record(&line.message);
        }
        self.phase = incoming.phase;
        self.downloaded = incoming.downloaded;
        self.total = incoming.total;
    }
}

pub type AgentCliManagementProgressFn = Arc<dyn Fn(AgentCliManagementProgress) + Send + Sync>;

#[async_trait]
pub trait AgentCliPreparedManagement: Send {
    fn preview(&self) -> AgentCliManagementPreview;
    fn set_progress(&mut self, _progress: AgentCliManagementProgressFn) {}
    async fn apply(
        self: Box<Self>,
        context: ToolExecutionContext,
    ) -> Result<AgentCliManagementOutcome>;
}

#[async_trait]
pub trait AgentCliManagementBackend: Send + Sync {
    async fn prepare(
        &self,
        request: AgentCliManagementRequest,
        installations: Vec<AgentCliInstallation>,
        context: ToolExecutionContext,
    ) -> Result<Box<dyn AgentCliPreparedManagement>>;
    async fn after_publish(&self, _cli_id: &str) -> Result<Vec<String>> {
        Ok(vec![])
    }
}

pub(super) struct ToolManagementOperation {
    pub progress: AgentCliManagementProgress,
    cancel: tokio_util::sync::CancellationToken,
}
struct Ticket {
    prepared: Box<dyn AgentCliPreparedManagement>,
    epoch: (u64, u64),
    created: Instant,
}
pub(super) struct ManagementState {
    backend: Arc<dyn AgentCliManagementBackend>,
    tickets: Mutex<HashMap<String, Ticket>>,
}
struct ManagementGuard {
    service: Arc<AgentCliService>,
    id: String,
}
impl Drop for ManagementGuard {
    fn drop(&mut self) {
        let op = self
            .service
            .state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .managing
            .remove(&self.id);
        if let Some(op) = op {
            op.cancel.cancel();
        }
        self.service
            .changes
            .send_modify(|revision| *revision = revision.wrapping_add(1));
    }
}
struct CallerGuard(tokio_util::sync::CancellationToken);
impl Drop for CallerGuard {
    fn drop(&mut self) {
        self.0.cancel();
    }
}

impl AgentCliService {
    pub(crate) fn management_available(&self) -> bool {
        self.management.is_some()
    }
    pub fn with_management(mut self, backend: Arc<dyn AgentCliManagementBackend>) -> Self {
        self.management = Some(Arc::new(ManagementState {
            backend,
            tickets: Mutex::new(HashMap::new()),
        }));
        self
    }
    pub fn subscribe_changes(&self) -> tokio::sync::watch::Receiver<u64> {
        self.changes.subscribe()
    }

    /// Attach host-generated paths to the existing approval/audit arguments.
    /// This is read-only and does not consume or execute the preview.
    pub fn management_review(&self, ticket_id: &str) -> Result<AgentCliManagementPreview> {
        let manager = self
            .management
            .as_ref()
            .ok_or_else(|| CoreError::invalid("CLI management unavailable"))?;
        let tickets = manager.tickets.lock().unwrap_or_else(|p| p.into_inner());
        let ticket = tickets
            .get(ticket_id)
            .ok_or_else(|| CoreError::invalid("CLI preview expired or already used"))?;
        let mut preview = ticket.prepared.preview();
        self.check_management(&preview.cli_id)?;
        if ticket.created.elapsed() >= Duration::from_secs(300)
            || self.execution_epoch(&preview.cli_id) != ticket.epoch
        {
            return Err(CoreError::invalid("CLI preview revoked or expired"));
        }
        preview.id = ticket_id.into();
        Ok(preview)
    }

    pub async fn prepare_management(
        self: &Arc<Self>,
        request: AgentCliManagementRequest,
        context: ToolExecutionContext,
    ) -> Result<AgentCliManagementPreview> {
        self.check_management(&request.cli_id)?;
        if context.is_cancelled() {
            return Err(CoreError::other("CLI management cancelled"));
        }
        let manager = self
            .management
            .as_ref()
            .ok_or_else(|| CoreError::invalid("CLI management backend unavailable"))?;
        let epoch = self.execution_epoch(&request.cli_id);
        let expected_id = request.cli_id.clone();
        let expected_operation = request.operation;
        let service = self.clone();
        let id = request.cli_id.clone();
        let instances = tokio::task::spawn_blocking(move || {
            Ok::<_, CoreError>(
                AgentCliStore::new(&service.db)
                    .snapshot()?
                    .installations
                    .into_iter()
                    .filter(|row| row.cli_id == id)
                    .collect(),
            )
        })
        .await
        .map_err(|e| CoreError::other(format!("management snapshot worker: {e}")))??;
        let prepared = tokio::select! {
            biased;
            _=context.cancelled()=>return Err(CoreError::other("CLI management preview cancelled")),
            result=tokio::time::timeout(context.timeout(), manager.backend.prepare(request,instances,context.clone()))=>result.map_err(|_|CoreError::other("CLI management preview timed out"))??,
        };
        let mut preview = prepared.preview();
        if preview.cli_id != expected_id || preview.operation != expected_operation {
            return Err(CoreError::invalid(
                "CLI management backend returned a different operation",
            ));
        }
        self.check_management(&preview.cli_id)?;
        if self.execution_epoch(&preview.cli_id) != epoch {
            return Err(CoreError::other("CLI management preview was revoked"));
        }
        let mut tickets = manager.tickets.lock().unwrap_or_else(|p| p.into_inner());
        tickets.retain(|_, ticket| ticket.created.elapsed() < Duration::from_secs(300));
        if tickets.len() >= 32 {
            return Err(CoreError::invalid("too many outstanding CLI previews"));
        }
        preview.id = uuid::Uuid::new_v4().to_string();
        tracing::info!(cli_id=%preview.cli_id,operation=?preview.operation,"CLI management preview prepared");
        tickets.insert(
            preview.id.clone(),
            Ticket {
                prepared,
                epoch,
                created: Instant::now(),
            },
        );
        Ok(preview)
    }

    fn check_management(&self, id: &str) -> Result<()> {
        if !self.is_active() {
            return Err(CoreError::invalid("子代理管理插件未启用"));
        }
        if !self.catalog.iter().any(|entry| entry.id == id) {
            return Err(CoreError::invalid("unknown managed CLI"));
        }
        Ok(())
    }

    pub fn cancel_management(&self, id: &str) -> Result<bool> {
        self.check_management(id)?;
        let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(op) = state.managing.get(id) {
            op.cancel.cancel();
            return Ok(true);
        }
        Ok(false)
    }

    pub async fn apply_management(
        self: &Arc<Self>,
        ticket_id: &str,
        context: ToolExecutionContext,
    ) -> Result<AgentCliManagementOutcome> {
        let child = context.child();
        let _caller = CallerGuard(child.cancellation_token());
        let service = self.clone();
        let ticket_id = ticket_id.to_owned();
        // The existing per-CLI operation owns its cleanup even if an IPC or
        // tool future is dropped. No new operation may race the old worker.
        tokio::spawn(async move { service.apply_owned(&ticket_id, context, child).await })
            .await
            .map_err(|e| CoreError::other(format!("CLI management owner: {e}")))?
    }

    async fn apply_owned(
        self: Arc<Self>,
        ticket_id: &str,
        context: ToolExecutionContext,
        child: ToolExecutionContext,
    ) -> Result<AgentCliManagementOutcome> {
        let manager = self
            .management
            .as_ref()
            .ok_or_else(|| CoreError::invalid("CLI management backend unavailable"))?;
        let mut ticket = manager
            .tickets
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(ticket_id)
            .ok_or_else(|| {
                CoreError::invalid("CLI preview expired or already used; preview again")
            })?;
        let preview = ticket.prepared.preview();
        let id = preview.cli_id.clone();
        self.check_management(&id)?;
        if ticket.created.elapsed() >= Duration::from_secs(300)
            || self.execution_epoch(&id) != ticket.epoch
        {
            return Err(CoreError::invalid(
                "CLI preview changed or expired; preview again",
            ));
        }
        if !preview.blockers.is_empty() {
            return Err(CoreError::invalid(preview.blockers.join("; ")));
        }
        if context.is_cancelled() || child.is_cancelled() {
            return Err(CoreError::other("CLI management cancelled"));
        }
        {
            let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            if !self.is_active()
                || (
                    state.generation,
                    state.disabled_generations.get(&id).copied().unwrap_or(0),
                ) != ticket.epoch
            {
                return Err(CoreError::invalid(
                    "CLI management was revoked before admission",
                ));
            }
            if state.refreshing || state.managing.contains_key(&id) {
                return Err(CoreError::invalid("CLI discovery or management is busy"));
            }
            let revision = state.disabled_generations.entry(id.clone()).or_default();
            *revision = revision.wrapping_add(1);
            state.managing.insert(
                id.clone(),
                ToolManagementOperation {
                    progress: AgentCliManagementProgress {
                        cli_id: id.clone(),
                        phase: "waiting_for_tasks".into(),
                        downloaded: 0,
                        total: None,
                        logs: vec![AgentCliManagementLog {
                            sequence: 1,
                            timestamp_ms: SystemTime::now()
                                .duration_since(UNIX_EPOCH)
                                .unwrap_or_default()
                                .as_millis() as i64,
                            message: "等待现有任务退出".into(),
                        }],
                    },
                    cancel: child.cancellation_token(),
                },
            );
            self.changes
                .send_modify(|revision| *revision = revision.wrapping_add(1));
        }
        let _guard = ManagementGuard {
            service: self.clone(),
            id: id.clone(),
        };
        tracing::info!(cli_id=%id,operation=?preview.operation,"CLI management admitted; revoking active tasks");
        let epoch = self.execution_epoch(&id);
        let idle = async {
            loop {
                let notify = self.idle.notified();
                if self
                    .state
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .running
                    .get(&id)
                    .copied()
                    .unwrap_or(0)
                    == 0
                {
                    return;
                }
                notify.await;
            }
        };
        tokio::select! {
            biased;
            _=child.cancelled()=>return Err(CoreError::other("CLI management cancelled while waiting for tasks")),
            result=tokio::time::timeout(Duration::from_secs(10),idle)=>result.map_err(|_|CoreError::other("CLI tasks did not stop; files left unchanged"))?,
        }
        self.check_management(&id)?;
        if self.execution_epoch(&id) != epoch {
            return Err(CoreError::other(
                "CLI management revoked while waiting for tasks",
            ));
        }
        let weak = Arc::downgrade(&self);
        let progress_id = id.clone();
        ticket.prepared.set_progress(Arc::new(move |progress| {
            if progress.cli_id != progress_id {
                return;
            }
            if let Some(service) = weak.upgrade() {
                if let Some(op) = service
                    .state
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .managing
                    .get_mut(&progress_id)
                {
                    op.progress.update(progress);
                }
                service
                    .changes
                    .send_modify(|revision| *revision = revision.wrapping_add(1));
            }
        }));
        let mut changes = self.changes.subscribe();
        let future = ticket.prepared.apply(child.clone());
        tokio::pin!(future);
        let deadline = tokio::time::sleep(context.timeout());
        tokio::pin!(deadline);
        let mut outcome = loop {
            tokio::select! {
                biased;
                _=context.cancelled()=>{child.cancellation_token().cancel();break stop_management(future.as_mut(),"CLI management cancelled").await;},
                _=child.cancelled()=>break stop_management(future.as_mut(),"CLI management cancelled").await,
                _=&mut deadline=>{child.cancellation_token().cancel();break stop_management(future.as_mut(),"CLI management timed out").await;},
                changed=changes.changed()=>{if changed.is_err()||self.execution_epoch(&id)!=epoch||!self.is_active(){child.cancellation_token().cancel();break stop_management(future.as_mut(),"CLI management revoked").await;}},
                result=&mut future=>break result,
            }
        }?;
        let service = self.clone();
        let published_id = id.clone();
        let persisted = outcome.clone();
        tokio::task::spawn_blocking(move || {
            AgentCliStore::new(&service.db).apply_management(
                &id,
                &persisted.installed,
                &persisted.removed_paths,
                preview.operation == AgentCliManagementOperation::Uninstall
                    && persisted.failed.is_empty(),
            )
        })
        .await
        .map_err(|e| CoreError::other(format!("CLI management projection worker: {e}")))??;
        if preview.operation != AgentCliManagementOperation::Uninstall {
            match manager.backend.after_publish(&published_id).await {
                Ok(notes) => outcome.notes.extend(notes),
                Err(error) => outcome
                    .notes
                    .push(format!("新版本已保存，旧版本清理未完成：{error}")),
            }
        }
        tracing::info!(cli_id=%published_id,installed=outcome.installed.len(),removed=outcome.removed.len(),failed=outcome.failed.len(),"CLI management outcome persisted");
        if let Some(op) = self
            .state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .managing
            .get_mut(&published_id)
        {
            op.progress.record(if outcome.failed.is_empty() {
                "操作完成"
            } else {
                "部分内容未完成，请查看详情"
            });
            outcome.logs = op.progress.logs.clone();
        }
        Ok(outcome)
    }
}

async fn stop_management<F: std::future::Future<Output = Result<AgentCliManagementOutcome>>>(
    future: std::pin::Pin<&mut F>,
    reason: &str,
) -> Result<AgentCliManagementOutcome> {
    // Filesystem cleanup is not preemptible. Keep the management lease until
    // the worker actually stops, so cancellation cannot race a new CLI task.
    match future.await {
        Ok(outcome) => Ok(outcome),
        Err(error) => Err(CoreError::other(format!("{reason}: {error}"))),
    }
}

#[cfg(test)]
mod progress_tests {
    use super::*;
    #[test]
    fn progress_logs_survive_coalesced_updates_and_have_a_bounded_ordered_history() {
        let mut current = AgentCliManagementProgress {
            cli_id: "fixture".into(),
            phase: "downloading".into(),
            downloaded: 0,
            total: None,
            logs: vec![],
        };
        for index in 0..200 {
            current.update(AgentCliManagementProgress {
                cli_id: "fixture".into(),
                phase: "downloading".into(),
                downloaded: index * 1048576,
                total: None,
                logs: vec![AgentCliManagementLog {
                    sequence: 0,
                    timestamp_ms: 0,
                    message: format!("source {index} {}", "x".repeat(3000)),
                }],
            });
        }
        current.update(AgentCliManagementProgress {
            cli_id: "fixture".into(),
            phase: "verifying_version".into(),
            downloaded: 0,
            total: None,
            logs: vec![],
        });
        assert_eq!(current.logs.len(), 128);
        assert!(current
            .logs
            .iter()
            .all(|line| line.message.chars().count() <= 2000));
        assert!(current
            .logs
            .windows(2)
            .all(|lines| lines[0].sequence < lines[1].sequence));
        assert_eq!(current.logs.last().unwrap().message, "校验 CLI 版本");
        assert!(current
            .logs
            .iter()
            .any(|line| line.message.starts_with("source 199")));
    }
}
