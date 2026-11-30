//! Native projection of the original durable transfer queue and external editor.
mod planning;
#[cfg(test)]
mod tests;
use super::{Result, Services};
use deepagent_app_core::{
    external_editor::{EditorSession, ExternalEditorService},
    file_transfer_service::{TransferCoordinator, TransferState, TransferTask},
};
pub use planning::*;
use std::{path::PathBuf, sync::Arc, time::Duration};
use tokio_util::sync::CancellationToken;

pub struct NativeFiles {
    pub queue: TransferCoordinator,
    pub editor: ExternalEditorService,
}
impl NativeFiles {
    pub fn new(
        db: Arc<deepagent_persistence::Database>,
        ssh: Arc<deepagent_ssh::SshService>,
        root: PathBuf,
    ) -> Result<Self> {
        let queue = TransferCoordinator::new(db, ssh.clone()).map_err(|e| e.to_string())?;
        let editor = ExternalEditorService::new(root.join("external-edits"), ssh, queue.clone());
        Ok(Self { queue, editor })
    }
    pub async fn shutdown(&self) -> Result<()> {
        loop {
            let mut paused = true;
            for editor in self.editor.list().await {
                if editor.auto_upload || editor.task_id.is_some() || editor.state == "resolving" {
                    paused = false;
                    if editor.task_id.is_none() && editor.state != "resolving" {
                        self.editor.resolve(&editor.id, "pause", None).await?;
                    }
                }
            }
            let tasks = self.queue.snapshot().await.map_err(|e| e.to_string())?;
            if paused && tasks.iter().all(|t| t.state.terminal()) {
                return Ok(());
            }
            for task in tasks {
                if !task.state.terminal() && task.state != TransferState::Cancelling {
                    self.queue
                        .cancel(&task.id)
                        .await
                        .map_err(|e| e.to_string())?;
                }
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }
}
pub struct Update {
    pub tasks: Vec<TransferTask>,
    pub editors: Vec<EditorSession>,
}
pub struct Observation(pub CancellationToken);
impl Drop for Observation {
    fn drop(&mut self) {
        self.0.cancel();
    }
}
pub fn observe(s: &Services) -> Result<(Observation, async_channel::Receiver<Result<Update>>)> {
    let files = s.ext.files()?;
    let stop = CancellationToken::new();
    let token = stop.clone();
    let (tx, rx) = async_channel::bounded(1);
    s.async_runtime.spawn(async move {
        let mut revision: Option<String> = None;
        let mut editor_revision = String::new();
        loop {
            let snapshot = tokio::select! {
                _ = token.cancelled() => break,
                result = files.queue.watch(revision.as_deref(), Duration::from_secs(3)) => result,
            };
            let update = match snapshot {
                Ok(snapshot) => {
                    let mut editors = files.editor.list().await;
                    editors.sort_by(|a, b| a.id.cmp(&b.id));
                    let signature = match serde_json::to_string(&editors) {
                        Ok(value) => value,
                        Err(error) => {
                            tokio::select! {
                                _ = token.cancelled() => {},
                                _ = tx.send(Err(format!("读取外部编辑状态失败：{error}"))) => {},
                            }
                            break;
                        }
                    };
                    if revision.as_deref() == Some(snapshot.revision.as_str())
                        && signature == editor_revision
                    {
                        continue;
                    }
                    revision = Some(snapshot.revision);
                    editor_revision = signature;
                    Ok(Update {
                        tasks: snapshot.tasks,
                        editors,
                    })
                }
                Err(error) => Err(error.to_string()),
            };
            let failed = update.is_err();
            tokio::select! {
                _ = token.cancelled() => break,
                result = tx.send(update) => if result.is_err() { break; },
            }
            let delay = if failed {
                Duration::from_secs(3)
            } else {
                Duration::from_millis(100)
            };
            tokio::select! {
                _ = token.cancelled() => break,
                _ = tokio::time::sleep(delay) => {},
            }
        }
    });
    Ok((Observation(stop), rx))
}
pub fn involves(task: &TransferTask, id: &str) -> bool {
    use deepagent_app_core::file_transfer_service::FileOperationRequest;
    match &task.request {
        FileOperationRequest::Workbench(op) => op.connections().iter().any(|c| c == id),
        other => other.connection_id() == id,
    }
}
pub fn task_path(task: &TransferTask) -> String {
    use deepagent_app_core::{
        file_operations::WorkbenchOperation as O, file_transfer_service::FileOperationRequest as R,
    };
    match &task.request {
        R::Transfer(r) => format!("{} ↔ {}", r.transfer.local_path, r.transfer.remote_path),
        R::Workbench(O::Copy { request }) => format!(
            "{} → {}",
            request.spec.source_path, request.spec.destination_path
        ),
        R::Workbench(O::Chmod { request }) => request.path.clone(),
        R::Workbench(O::Extract { request }) => format!(
            "{} → {}",
            request.spec.archive_path, request.spec.destination_path
        ),
        R::Workbench(O::EditUpload { request }) => request.remote_path.clone(),
        R::Removal(_) => "删除任务".into(),
    }
}
pub fn state_label(state: TransferState) -> &'static str {
    match state {
        TransferState::Queued => "排队中",
        TransferState::Running => "传输中",
        TransferState::Cancelling => "正在取消",
        TransferState::Completed => "已完成",
        TransferState::Failed => "失败",
        TransferState::Cancelled => "已取消",
    }
}
