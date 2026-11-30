//! Direct projection of the same generation-scoped SshService forwarding API used by Tauri.
use super::{Result, Services};
pub use deepagent_ssh::{
    SshForwardKind as Kind, SshForwardRequest as Request, SshForwardStatus as Status,
    SshForwardTask as Task,
};
pub struct Snapshot {
    pub details: deepagent_ssh::SshConnectionDetails,
    pub tasks: Vec<Task>,
}
pub fn read(s: &Services, id: String, generation: u64) -> Result<Snapshot> {
    s.async_runtime.block_on(async {
        let ssh = s.ext.ssh();
        let details = ssh
            .connection_details(&id)
            .await
            .map_err(|e| e.to_string())?;
        if details.transport_generation != generation {
            return Err("SSH 连接已更换，请重新选择连接".into());
        }
        let tasks = ssh
            .list_forwards(&id, generation)
            .await
            .map_err(|e| e.to_string())?;
        if tasks
            .iter()
            .any(|t| t.connection_id != id || t.transport_generation != generation)
        {
            return Err("转发任务连接不一致".into());
        }
        Ok(Snapshot { details, tasks })
    })
}
pub fn start(s: &Services, id: String, generation: u64, request: Request) -> Result<Task> {
    s.async_runtime
        .block_on(s.ext.ssh().start_forward(&id, generation, request))
        .map_err(|e| e.to_string())
}
pub fn stop(s: &Services, id: String, generation: u64, task: String) -> Result<Task> {
    s.async_runtime
        .block_on(s.ext.ssh().stop_forward(&id, generation, &task))
        .map_err(|e| e.to_string())
}
