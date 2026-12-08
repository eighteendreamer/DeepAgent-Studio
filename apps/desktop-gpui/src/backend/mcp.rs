use super::{Result, Services};
pub use deepagent_app_core::{McpConnectionStatusDto as Status, McpServerDto as Server};
pub fn list(s: &Services) -> Result<Vec<Server>> {
    let p = s
        .ext
        .plugins()?
        .configured_projection()
        .map_err(|e| e.to_string())?;
    s.ext
        .mcp
        .list_with_plugin_overlay(p.mcp_config, &p.mcp_server_sources)
        .map_err(|e| e.to_string())
}
fn writable(s: &Services, name: &str) -> Result<()> {
    if list(s)?.iter().any(|v| v.name == name && v.read_only) {
        Err("此服务器由插件管理，请在插件页修改".into())
    } else {
        Ok(())
    }
}
pub fn save(s: &Services, value: Server) -> Result<Server> {
    writable(s, &value.name)?;
    let value = s.ext.mcp.upsert(value).map_err(|e| e.to_string())?;
    prepare(s);
    Ok(value)
}
pub fn remove(s: &Services, name: &str) -> Result<()> {
    writable(s, name)?;
    s.ext.mcp.remove(name).map_err(|e| e.to_string())?;
    prepare(s);
    Ok(())
}
pub fn enable(s: &Services, name: &str, on: bool) -> Result<()> {
    writable(s, name)?;
    s.ext.mcp.set_enabled(name, on).map_err(|e| e.to_string())?;
    prepare(s);
    Ok(())
}
pub fn initialize(s: &Services) -> Result<Vec<Server>> {
    let servers = list(s)?;
    prepare(s);
    Ok(servers)
}
fn prepare(s: &Services) {
    let mcp = s.ext.mcp.clone();
    s.async_runtime.spawn(async move {
        mcp.start_preparation();
    });
}
pub fn status(s: &Services) -> Result<Vec<Status>> {
    let p = s
        .ext
        .plugins()?
        .configured_projection()
        .map_err(|e| e.to_string())?;
    s.async_runtime
        .block_on(
            s.ext
                .mcp
                .connection_status_with_plugin_overlay(p.mcp_config, &p.mcp_server_sources),
        )
        .map_err(|e| e.to_string())
}
pub fn test(s: &Services, value: Server) -> Result<Status> {
    s.async_runtime
        .block_on(s.ext.mcp.test_server(value))
        .map_err(|e| e.to_string())
}
pub fn empty() -> Server {
    serde_json::from_value(serde_json::json!({"name":"","transport":"stdio","enabled":true}))
        .expect("original optional DTO defaults")
}
