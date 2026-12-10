use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

use deepagent_core::error::Result;
use deepagent_tools::{PluginToolOwner, ToolRegistry};
use sha2::{Digest, Sha256};

use crate::mcp_service::McpService;
use crate::plugin_runtime::PluginRuntimeProjection;

#[derive(Default)]
pub(crate) struct McpRuntimeTools {
    pub(crate) generation: Option<String>,
    pub(crate) hook_registry: Option<Arc<deepagent_mcp::McpRegistry>>,
    pub(crate) lifecycle: Vec<McpLifecycleRecord>,
    /// Aggregated `instructions` from every connected server (MCP `initialize`),
    /// surfaced to the model as `ContextSourceKind::McpCatalog`. `None` when no
    /// server declared any.
    pub(crate) instructions_block: Option<String>,
    /// Unrendered `(server_name, instructions)` pairs from every connected
    /// server that declared instructions. Kept so the run bound can render a
    /// per-session **delta** (only servers not yet announced) instead of
    /// re-sending the full block every turn; [`McpRuntimeTools::instructions_block`]
    /// remains the full-block fallback when delta mode is off.
    pub(crate) instructions_entries: Vec<(String, String)>,
}

#[derive(Debug, Clone)]
pub(crate) struct McpLifecycleRecord {
    pub(crate) server_id: String,
    pub(crate) status: String,
    pub(crate) transport: Option<String>,
    pub(crate) config_hash: Option<String>,
    pub(crate) tool_schema_hash: Option<String>,
    pub(crate) startup_attempt: u32,
    pub(crate) degradation_code: Option<String>,
    pub(crate) reason: Option<String>,
    pub(crate) tool_count: usize,
}

/// Read ready host snapshots only; no configuration I/O or startup awaits.
pub(crate) fn attach_mcp_tools(
    registry: &mut ToolRegistry,
    service: Option<&McpService>,
    plugin_projection: Option<&PluginRuntimeProjection>,
    plugin_registry: Option<Arc<deepagent_mcp::McpRegistry>>,
    image_store: Option<Arc<dyn deepagent_mcp::adapter::McpImageStore>>,
) -> Result<McpRuntimeTools> {
    let Some(mcp) = service else {
        return Ok(McpRuntimeTools::default());
    };

    let McpReadySnapshot {
        registry: mcp_registry,
        configs,
        generation,
        plugin_servers,
    } = runtime_snapshot(mcp, plugin_registry)?;
    for tool in mcp_registry.all_tools() {
        let plugin = if plugin_servers.contains(&tool.server) {
            plugin_projection.and_then(|projection| projection.mcp_server_sources.get(&tool.server))
        } else {
            None
        };
        let mut adapter = deepagent_mcp::McpToolAdapter::new(tool, mcp_registry.clone());
        if let Some(source) = plugin {
            adapter = adapter.with_plugin_owner(PluginToolOwner {
                plugin_id: source.plugin_id.clone(),
                origin: source.origin.clone(),
            });
        }
        if let Some(store) = image_store.as_ref() {
            adapter = adapter.with_image_store(store.clone());
        }
        registry.register(Arc::new(adapter))?;
    }
    for tool in deepagent_mcp::adapters::resources::resource_tools(mcp_registry.clone()) {
        registry.register(tool)?;
    }
    let lifecycle = mcp_registry
        .server_names()
        .into_iter()
        .map(|server_id| {
            let (status, degradation_code, reason) = lifecycle_status(&mcp_registry, &server_id);
            McpLifecycleRecord {
                config_hash: configs
                    .get(&server_id)
                    .or_else(|| {
                        plugin_projection
                            .and_then(|projection| projection.mcp_config.servers.get(&server_id))
                    })
                    .map(config_hash),
                tool_schema_hash: Some(tool_schema_hash(&mcp_registry, &server_id)),
                tool_count: mcp_registry
                    .all_tools()
                    .iter()
                    .filter(|tool| tool.server == server_id)
                    .count(),
                server_id,
                status: status.into(),
                transport: None,
                startup_attempt: 0,
                degradation_code,
                reason,
            }
        })
        .collect();
    Ok(McpRuntimeTools {
        generation: Some(generation),
        hook_registry: Some(mcp_registry.clone()),
        instructions_block: render_mcp_instructions(&mcp_registry),
        instructions_entries: mcp_registry.server_instructions(),
        lifecycle,
    })
}

/// Config/read and run assembly must identify the exact same host/plugin
/// catalog projection. This helper only reads already-published revisions.
pub(crate) struct McpReadySnapshot {
    registry: Arc<deepagent_mcp::McpRegistry>,
    configs: BTreeMap<String, deepagent_mcp::McpServerConfig>,
    pub(crate) generation: String,
    plugin_servers: BTreeSet<String>,
}

pub(crate) fn runtime_snapshot(
    mcp: &McpService,
    plugins: Option<Arc<deepagent_mcp::McpRegistry>>,
) -> Result<McpReadySnapshot> {
    let (registry, configs, generation) = mcp.ready_runtime_snapshot()?;
    let mut ready = (*registry).clone();
    ready.retain_servers(|name| configs.contains_key(name));
    let mut plugin_servers = BTreeSet::new();
    if let Some(plugins) = plugins {
        let mut plugins = (*plugins).clone();
        let user_names = ready.server_names();
        plugins.retain_servers(|name| !user_names.iter().any(|user| user == name));
        if let Err(error) = ready.extend_ready(&plugins) {
            tracing::warn!(%error, "MCP plugin snapshot conflict; excluding plugin capabilities from this run");
        } else {
            plugin_servers.extend(plugins.server_names());
        }
    }
    let registry = Arc::new(ready.discovery_snapshot());
    let generation = format!("{generation}:{}", registry.catalog_generation());
    Ok(McpReadySnapshot {
        registry,
        configs,
        generation,
        plugin_servers,
    })
}

fn lifecycle_status(
    registry: &deepagent_mcp::McpRegistry,
    server: &str,
) -> (&'static str, Option<String>, Option<String>) {
    if registry.server_catalog_error(server).is_some() {
        return (
            "unavailable",
            Some("mcp_catalog_refresh_failed".into()),
            Some("MCP catalog refresh failed; capabilities withdrawn until a later change or explicit retry".into()),
        );
    }
    match registry.server_status(server) {
        Some(deepagent_mcp::McpConnectionStatus::Unavailable { recovery_attempts, .. }) => (
            "unavailable",
            Some("mcp_recovery_exhausted".into()),
            // Durable reason, never arbitrary peer/handshake diagnostics.
            Some(format!("MCP local connection unavailable after {recovery_attempts} recovery attempts; explicit lifecycle retry required")),
        ),
        Some(deepagent_mcp::McpConnectionStatus::Closed) => (
            "unavailable",
            Some("mcp_connection_closed".into()),
            Some("MCP transport is closed".into()),
        ),
        Some(deepagent_mcp::McpConnectionStatus::Recovering) => ("recovering", None, None),
        _ => ("ready", None, None),
    }
}

/// Render the aggregated MCP `instructions` from every connected server into a
/// single context block, or `None` when no server declared any.
fn render_mcp_instructions(registry: &deepagent_mcp::McpRegistry) -> Option<String> {
    render_mcp_instruction_entries(&registry.server_instructions())
}

/// Render [`McpRuntimeTools::instructions_entries`] into a single context
/// block, or `None` when `entries` is empty. Shared by the full-block path
/// ([`render_mcp_instructions`]) and the per-session delta path (which passes
/// only the not-yet-announced servers) so both render identically.
pub(crate) fn render_mcp_instruction_entries(entries: &[(String, String)]) -> Option<String> {
    if entries.is_empty() {
        return None;
    }
    let mut out = String::from("# MCP server instructions\n");
    for (server, text) in entries {
        out.push_str(&format!("\n## {server}\n{}\n", text.trim()));
    }
    Some(out.trim_end().to_string())
}

fn config_hash(config: &deepagent_mcp::config::McpServerConfig) -> String {
    let value = serde_json::json!({
        "transport": config.transport,
        "command": config.command,
        "args": config.args,
        "envKeys": config.env.keys().collect::<Vec<_>>(),
        "cwd": config.cwd,
        "url": config.url,
        "headerKeys": config.headers.keys().collect::<Vec<_>>(),
    });
    let mut hasher = Sha256::new();
    hasher.update(serde_json::to_vec(&value).unwrap_or_default());
    format!("{:x}", hasher.finalize())
}

fn tool_schema_hash(registry: &deepagent_mcp::McpRegistry, server_id: &str) -> String {
    let mut tools = registry
        .all_tools()
        .into_iter()
        .filter(|tool| tool.server == server_id)
        .map(|tool| (tool.local_name, tool.description, tool.input_schema))
        .collect::<Vec<_>>();
    tools.sort_by(|a, b| a.0.cmp(&b.0));
    let mut hasher = Sha256::new();
    hasher.update(serde_json::to_vec(&tools).unwrap_or_default());
    format!("{:x}", hasher.finalize())
}

#[cfg(test)]
mod resource_tests {
    use super::*;
    use deepagent_mcp::{McpClient, McpRegistry, MockTransport};
    use serde_json::json;

    #[tokio::test]
    async fn run_catalog_marks_mcp_plugin_ownership_only_for_a_matched_route() {
        let mut plugin_registry = McpRegistry::new();
        for server in ["plugin__fixture__docs", "plain_docs"] {
            let client = Arc::new(McpClient::new(Arc::new(
                MockTransport::new()
                    .with_result(
                        "initialize",
                        json!({
                            "protocolVersion":"2025-11-25","capabilities":{"tools":{}},
                            "serverInfo":{"name":server,"version":"1"}
                        }),
                    )
                    .with_result(
                        "tools/list",
                        json!({"tools":[
                            {"name":"echo","description":"Fixture", "inputSchema":{"type":"object"}}
                        ]}),
                    ),
            )));
            client.initialize("r1-provenance").await.unwrap();
            plugin_registry.register(server, client).await.unwrap();
        }
        let projection = PluginRuntimeProjection {
            mcp_server_sources: [(
                "plugin__fixture__docs".into(),
                crate::plugin_runtime::PluginMcpServerSource {
                    plugin_id: "fixture@personal".into(),
                    plugin_name: "fixture".into(),
                    declared_name: "docs".into(),
                    runtime_name: "plugin__fixture__docs".into(),
                    origin: "personal".into(),
                    source_path: None,
                },
            )]
            .into_iter()
            .collect(),
            ..PluginRuntimeProjection::default()
        };
        let service = McpService::new(Arc::new(
            deepagent_persistence::Database::open_in_memory().unwrap(),
        ));
        let mut registry = ToolRegistry::new();
        attach_mcp_tools(
            &mut registry,
            Some(&service),
            Some(&projection),
            Some(Arc::new(plugin_registry)),
            None,
        )
        .unwrap();
        let provenance = |server| {
            let name = deepagent_mcp::namespaced_name(server, "echo");
            serde_json::to_value(registry.get(&name).unwrap().tool.provenance()).unwrap()
        };
        assert_eq!(
            provenance("plugin__fixture__docs"),
            json!({"kind":"mcp","server":"plugin__fixture__docs",
                "plugin":{"pluginId":"fixture@personal","origin":"personal"}})
        );
        assert_eq!(
            provenance("plain_docs"),
            json!({"kind":"mcp","server":"plain_docs"})
        );
    }

    #[tokio::test]
    async fn ready_resource_only_plugin_enters_the_real_run_registry_without_discovery_io() {
        let peer = Arc::new(
            MockTransport::new()
                .with_result(
                    "initialize",
                    json!({
                        "protocolVersion":"2025-11-25","capabilities":{"resources":{}},
                        "serverInfo":{"name":"resource-plugin","version":"1"}
                    }),
                )
                .with_result(
                    "resources/list",
                    json!({"resources":[{"uri":"fixture://docs","name":"docs"}]}),
                ),
        );
        let client = Arc::new(McpClient::new(peer.clone()));
        client.initialize("run-resources").await.unwrap();
        let mut plugins = McpRegistry::new();
        plugins.register("docs", client).await.unwrap();
        let service = McpService::new(Arc::new(
            deepagent_persistence::Database::open_in_memory().unwrap(),
        ));
        let mut registry = ToolRegistry::new();
        let calls = peer.sent_methods();
        let tools = attach_mcp_tools(
            &mut registry,
            Some(&service),
            None,
            Some(Arc::new(plugins)),
            None,
        )
        .unwrap();
        assert_eq!(
            peer.sent_methods(),
            calls,
            "run assembly must not perform resource discovery"
        );
        assert_eq!(tools.lifecycle.len(), 1);
        let resource = registry
            .get("list_mcp_resources")
            .expect("resource-only plugin is a usable capability");
        assert!(resource.tool.should_defer());
        let result = resource
            .tool
            .invoke(json!({"server":"docs"}))
            .await
            .unwrap();
        assert_eq!(result.value["resources"][0]["uri"], "fixture://docs");
    }
}
