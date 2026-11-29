//! Read-only projection of the original file workspace service.
use super::{Result, Services};
pub use deepagent_app_core::file_workspace::{FileEndpoint, FilePanelEntry, FilePanelListing};

pub struct Listing {
    pub files: FilePanelListing,
    pub generation: Option<u64>,
}
pub fn initial_local_path(s: &Services) -> Result<String> {
    if let Some(path) = s
        .ext
        .projects
        .active()
        .map_err(|e| format!("读取当前项目失败：{e}"))?
        .filter(|p| !p.trim().is_empty())
    {
        return Ok(path);
    }
    std::env::current_dir()
        .map(|p| p.to_string_lossy().into_owned())
        .map_err(|e| format!("读取本地工作目录失败：{e}"))
}
pub fn list(s: &Services, endpoint: FileEndpoint, path: String) -> Result<Listing> {
    s.async_runtime.block_on(async {
        let ssh = s.ext.ssh();
        let generation = match &endpoint {
            FileEndpoint::Local => None,
            FileEndpoint::Ssh { connection_id } => Some(
                ssh.connection_details(connection_id)
                    .await
                    .map_err(|e| e.to_string())?
                    .transport_generation,
            ),
        };
        let files = deepagent_app_core::file_workspace::list_endpoint(&ssh, endpoint.clone(), path)
            .await
            .map_err(|e| e.to_string())?;
        if let FileEndpoint::Ssh { connection_id } = &endpoint {
            let current = ssh
                .connection_details(connection_id)
                .await
                .map_err(|e| e.to_string())?;
            if Some(current.transport_generation) != generation {
                return Err("SSH 连接已更换，请刷新目录".into());
            }
        }
        if files.endpoint != endpoint {
            return Err("文件列表端点不一致".into());
        }
        if files.entries.len() > 10_000 {
            return Err("目录超过 10000 项，请选择更小的目录".into());
        }
        Ok(Listing { files, generation })
    })
}
