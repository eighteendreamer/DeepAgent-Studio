//! Saved connection metadata only; reading this page never connects to a host.
use super::{Result, Services};
pub fn list(s: &Services) -> Result<Vec<deepagent_ssh::SshConnectionDto>> {
    let ssh = s.ext.ssh();
    s.async_runtime.block_on(async {
        ssh.load().await.map_err(|e| e.to_string())?;
        Ok(ssh.list_connections().await)
    })
}
pub fn save(
    s: &Services,
    id: Option<String>,
    r: deepagent_ssh::CreateSshConnectionRequest,
) -> Result<deepagent_ssh::SshConnectionDto> {
    let ssh = s.ext.ssh();
    s.async_runtime.block_on(async {
        ssh.load().await.map_err(|e| e.to_string())?;
        if let Some(id) = id {
            ssh.update_connection(deepagent_ssh::UpdateSshConnectionRequest {
                id,
                name: r.name,
                host: r.host,
                port: r.port,
                username: r.username,
                auth_type: r.auth_type,
                agent_fingerprint: r.agent_fingerprint,
                authentication_factors: r.authentication_factors,
                proxy: r.proxy,
                jump: r.jump,
                timing: Some(r.timing),
                advanced: Some(r.advanced),
                key_path: r.key_path,
                key_content: r.key_content,
                certificate_path: r.certificate_path,
                known_hosts_path: r.known_hosts_path,
                host_key_policy: Some(r.host_key_policy),
                password: r.password,
            })
            .await
        } else {
            ssh.create_connection(r).await
        }
        .map_err(|e| e.to_string())
    })
}
