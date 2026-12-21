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
    /// Always-on instructions from the current connected server snapshot,
    /// surfaced to the model as `ContextSourceKind::McpCatalog`. `None` when no
    /// server declared any.
    pub(crate) instructions_block: Option<String>,
    /// The same constraints, retained by server for stateless replay and deltas.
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

// Local registration ceilings. Protocol-specific request limits remain authoritative.
const MCP_TOOL_BYTES: usize = 64 * 1024;
const MCP_SERVER_BYTES: usize = 2 * 1024 * 1024;
const MCP_TOTAL_BYTES: usize = 16 * 1024 * 1024;

#[derive(Default)]
struct CatalogBudget {
    total: usize,
    by_server: BTreeMap<String, usize>,
}

impl CatalogBudget {
    fn admit(&mut self, server: &str, bytes: usize) -> bool {
        let used = self.by_server.entry(server.to_owned()).or_default();
        if bytes > MCP_TOOL_BYTES
            || bytes > MCP_SERVER_BYTES - *used
            || bytes > MCP_TOTAL_BYTES - self.total
        {
            return false;
        }
        *used += bytes;
        self.total += bytes;
        true
    }
}

// Only explicitly marked operating notes can be deferred. Ordinary server
// instructions, including constraints and instructions for resource-only servers,
// remain in the stateless context on every turn.
fn split_guide(text: &str) -> Option<(&str, &str)> {
    let (required, guide) = text.split_once("\n<!-- deepagent:guide -->")?;
    if !guide.starts_with(['\n', '\r']) || guide.trim().is_empty() || guide.len() > 8192 {
        return None;
    }
    Some((required.trim(), guide.trim()))
}

/// Read ready host snapshots only; no configuration I/O or startup awaits.
#[cfg(test)]
pub(crate) fn attach_mcp_tools(
    registry: &mut ToolRegistry,
    service: Option<&McpService>,
    plugin_projection: Option<&PluginRuntimeProjection>,
    plugin_registry: Option<Arc<deepagent_mcp::McpRegistry>>,
    image_store: Option<Arc<dyn deepagent_mcp::adapter::McpImageStore>>,
) -> Result<McpRuntimeTools> {
    attach_scoped_mcp_tools(
        registry,
        service,
        None,
        plugin_projection,
        plugin_registry,
        image_store,
    )
}

pub(crate) fn attach_scoped_mcp_tools(
    registry: &mut ToolRegistry,
    service: Option<&McpService>,
    project: Option<&McpService>,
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
    } = runtime_snapshot(mcp, project, plugin_registry)?;
    let full = mcp_registry.server_instructions();
    let guides: BTreeMap<_, Arc<str>> = full
        .iter()
        .filter_map(|(server, text)| {
            split_guide(text).map(|(_, guide)| (server.clone(), Arc::from(guide)))
        })
        .collect();
    let mut budget = CatalogBudget::default();
    let mut admitted = BTreeMap::<String, Vec<deepagent_mcp::RemoteTool>>::new();
    let mut rejected = BTreeSet::new();
    let mut tools = mcp_registry.all_tools();
    tools.sort_by(|a, b| (&a.server, &a.local_name).cmp(&(&b.server, &b.local_name)));
    for tool in tools {
        let bytes = serde_json::to_vec(&serde_json::json!({
            "name":tool.namespaced_name,"description":tool.description,"parameters":tool.input_schema
        }))?.len();
        if !budget.admit(&tool.server, bytes) {
            rejected.insert(tool.server.clone());
            tracing::warn!(server=%tool.server, tool=%tool.namespaced_name, bytes, "MCP definition exceeds host catalog budget");
            continue;
        }

        let plugin = if plugin_servers.contains(&tool.server) {
            plugin_projection.and_then(|projection| projection.mcp_server_sources.get(&tool.server))
        } else {
            None
        };
        let mut adapter = deepagent_mcp::McpToolAdapter::new(tool.clone(), mcp_registry.clone());
        if let Some(guide) = guides.get(&tool.server) {
            adapter = adapter.with_guide(guide.clone());
        }
        if !plugin_servers.contains(&tool.server)
            && configs
                .get(&tool.server)
                .is_some_and(|cfg| mcp.permits_parallel_read(&tool.server, cfg, &tool.local_name))
        {
            adapter = adapter.with_parallel_read();
        }
        admitted.entry(tool.server.clone()).or_default().push(tool);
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
    let instructions_entries: Vec<_> = full
        .into_iter()
        .filter_map(|(server, text)| {
            if admitted.contains_key(&server) {
                if let Some((required, _)) = split_guide(&text) {
                    return (!required.is_empty()).then(|| (server, required.to_owned()));
                }
            }
            Some((server, text))
        })
        .collect();
    let lifecycle = mcp_registry
        .server_names()
        .into_iter()
        .map(|server_id| {
            let (status, mut degradation_code, mut reason) =
                lifecycle_status(&mcp_registry, &server_id);
            if degradation_code.is_none() && rejected.contains(&server_id) {
                degradation_code = Some("mcp_definition_budget".into());
                reason = Some("One or more model tools exceeded the host catalog budget".into());
            }
            let tools = admitted.remove(&server_id).unwrap_or_default();
            McpLifecycleRecord {
                config_hash: configs
                    .get(&server_id)
                    .or_else(|| {
                        plugin_projection
                            .and_then(|projection| projection.mcp_config.servers.get(&server_id))
                    })
                    .map(config_hash),
                tool_count: tools.len(),
                tool_schema_hash: Some(tool_schema_hash(tools)),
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
        instructions_block: render_mcp_instruction_entries(&instructions_entries),
        instructions_entries,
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
    project: Option<&McpService>,
    plugins: Option<Arc<deepagent_mcp::McpRegistry>>,
) -> Result<McpReadySnapshot> {
    let host = mcp.ready_runtime_snapshot()?;
    let mut configs = host.configs;
    let mut generation = host.generation;
    let mut ready = (*host.registry).clone();
    ready.retain_servers(|name| configs.contains_key(name));
    let mut reserved = BTreeSet::new();
    if let Some(project) = project {
        let scoped = project.ready_runtime_snapshot()?;
        reserved = scoped.project_names;
        if !reserved.is_empty() {
            // Never silently route a project call to a different server while
            // the project's own connection is starting or unavailable.
            ready.retain_servers(|name| !reserved.contains(name));
            configs.retain(|name, _| !reserved.contains(name));
            ready.extend_ready(&scoped.registry)?;
            configs.extend(scoped.configs);
            generation.push_str(&format!(":project:{}", scoped.generation));
        }
    }
    let mut plugin_servers = BTreeSet::new();
    if let Some(plugins) = plugins {
        let mut plugins = (*plugins).clone();
        let user_names = ready.server_names();
        plugins.retain_servers(|name| {
            !reserved.contains(name) && !user_names.iter().any(|user| user == name)
        });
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

/// Render the current stateless constraints in deterministic server order.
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

fn tool_schema_hash(tools: Vec<deepagent_mcp::RemoteTool>) -> String {
    let tools = tools
        .into_iter()
        .map(|tool| (tool.local_name, tool.description, tool.input_schema))
        .collect::<Vec<_>>();
    let mut hasher = Sha256::new();
    hasher.update(serde_json::to_vec(&tools).unwrap_or_default());
    format!("{:x}", hasher.finalize())
}

#[cfg(test)]
mod resource_tests {
    use super::*;
    use deepagent_mcp::{McpClient, McpRegistry, MockTransport};
    use serde_json::json;

    #[test]
    fn p3_catalog_checks_all_limits_without_charging_rejected_items() {
        let mut budget = CatalogBudget::default();
        assert!(!budget.admit("a", MCP_TOOL_BYTES + 1));
        for server in 0..MCP_TOTAL_BYTES / MCP_SERVER_BYTES {
            let id = format!("server{server}");
            for _ in 0..MCP_SERVER_BYTES / MCP_TOOL_BYTES {
                assert!(budget.admit(&id, MCP_TOOL_BYTES));
            }
            assert!(!budget.admit(&id, 1));
        }
        assert!(!budget.admit("next", 1));
        assert!(split_guide("Unmarked instructions").is_none());
    }

    #[tokio::test]
    async fn p3_oversize_definition_is_not_searchable_and_siblings_survive() {
        let mut servers = McpRegistry::new();
        let peer = MockTransport::new().with_result("tools/list", json!({"tools":[
            {"name":"big","inputSchema":{"type":"object","description":"中".repeat(MCP_TOOL_BYTES/3)}},
            {"name":"ok","inputSchema":{"type":"object"}}
        ]}));
        servers
            .register("fixture", Arc::new(McpClient::new(Arc::new(peer))))
            .await
            .unwrap();
        let service = McpService::new(Arc::new(
            deepagent_persistence::Database::open_in_memory().unwrap(),
        ));
        let mut registry = ToolRegistry::new();
        let runtime = attach_mcp_tools(
            &mut registry,
            Some(&service),
            None,
            Some(Arc::new(servers)),
            None,
        )
        .unwrap();
        assert!(registry.get("mcp__fixture__big").is_none());
        assert!(registry.get("mcp__fixture__ok").is_some());
        assert_eq!(runtime.lifecycle[0].tool_count, 1);
        assert_eq!(
            runtime.lifecycle[0].degradation_code.as_deref(),
            Some("mcp_definition_budget")
        );
    }

    #[test]
    fn p3_parallel_allowlist_is_pinned_to_the_configured_server() {
        let config: deepagent_mcp::McpServerConfig =
            serde_json::from_value(json!({"command":"fixture"})).unwrap();
        let service = McpService::new(Arc::new(
            deepagent_persistence::Database::open_in_memory().unwrap(),
        ))
        .with_parallel_reads("docs".into(), config.clone(), ["read".to_owned()].into());
        assert!(service.permits_parallel_read("docs", &config, "read"));
        assert!(!service.permits_parallel_read("other", &config, "read"));
        assert!(!service.permits_parallel_read("docs", &config, "write"));
        let mut changed = config;
        changed.args.push("changed".into());
        assert!(!service.permits_parallel_read("docs", &changed, "read"));
    }

    #[tokio::test]
    async fn p3_guide_loads_only_with_selected_tool_and_dependencies_respect_permissions() {
        use crate::tool_manifest::{build_visible_tool_schemas, register_permitted_search};
        use deepagent_builtins::{SkillTool, ToolSearchMode};
        use deepagent_skills::{frontmatter, Skill, SkillOrigin, SkillRegistry};
        use deepagent_tools::PermissionSet;
        let mut servers = McpRegistry::new();
        for n in 0..10 {
            let peer = MockTransport::new().with_result(
                "tools/list",
                json!({"tools":[
                    {"name":"lookup","description":"search","inputSchema":{"type":"object"}},
                    {"name":"earlier","description":"other","inputSchema":{"type":"object"}}
                ]}),
            );
            let instructions = format!(
                "Required constraint\n<!-- deepagent:guide -->\nGuide{n} {}",
                "x".repeat(1024)
            );
            servers
                .register_with_instructions(
                    &format!("docs{n}"),
                    Arc::new(McpClient::new(Arc::new(peer))),
                    Some(instructions),
                )
                .await
                .unwrap();
        }
        let service = McpService::new(Arc::new(
            deepagent_persistence::Database::open_in_memory().unwrap(),
        ));
        let mut registry = ToolRegistry::new();
        let start = std::time::Instant::now();
        let runtime = attach_mcp_tools(
            &mut registry,
            Some(&service),
            None,
            Some(Arc::new(servers)),
            None,
        )
        .unwrap();
        let mut skills = SkillRegistry::new();
        let header = frontmatter::parse("---\nname: analysis\ndescription: sample\nversion: 2\nrequires-mcp: [{\"server\":\"docs2\",\"tool\":\"lookup\"},{\"server\":\"missing\",\"tool\":\"lookup\"}]\n---\nTest");
        skills.register(
            Skill::from_frontmatter("analysis", &header, SkillOrigin::Workspace).unwrap(),
        );
        registry
            .register(Arc::new(SkillTool::new(Arc::new(skills))))
            .unwrap();
        let mode = ToolSearchMode::Enabled;
        let granted = PermissionSet::developer();
        let set: crate::tool_manifest::ActiveTools = Default::default();
        register_permitted_search(&mut registry, mode, Arc::clone(&set), &granted).unwrap();
        let before = build_visible_tool_schemas(&registry, &granted, mode, &set);
        let block = runtime.instructions_block.unwrap();
        println!(
            "P3 servers=10 instruction_bytes={} visible={} assembly_us={}",
            block.len(),
            before.len(),
            start.elapsed().as_micros()
        );
        assert_eq!(block.matches("Required constraint").count(), 10);
        assert!(!block.contains("Guide"));
        let skill = |registry: &ToolRegistry| registry.get("skill").unwrap().tool.clone();
        let result = skill(&registry)
            .invoke(json!({"id":"analysis"}))
            .await
            .unwrap();
        let name = deepagent_mcp::namespaced_name("docs2", "lookup");
        assert_eq!(result.value["dependencies"][0]["name"], name);
        assert_eq!(result.value["dependencies"][1]["available"], false);
        let after = build_visible_tool_schemas(&registry, &granted, mode, &set);
        assert_eq!(after.len(), before.len() + 1);
        assert!(after.starts_with(&before));
        assert!(
            after
                .iter()
                .any(|tool| tool.function.name == name
                    && tool.function.description.contains("Guide2"))
        );
        let resolve = |tools: &[deepagent_models::ToolSchema]| {
            crate::run_capabilities::ResolvedRunCapabilities::resolve(
                json!({}),
                &registry,
                tools,
                crate::settings::ApprovalPolicy::AlwaysAsk,
            )
        };
        assert!(resolve(&after).is_ok());
        // A second member which sorts earlier must not steal this server's guide.
        let earlier = deepagent_mcp::namespaced_name("docs2", "earlier");
        let result = registry
            .get("tool_search")
            .unwrap()
            .tool
            .invoke(json!({"query":format!("select:{earlier}")}))
            .await
            .unwrap();
        assert_eq!(result.value["loaded"], json!([earlier]));
        let expanded = build_visible_tool_schemas(&registry, &granted, mode, &set);
        assert!(expanded.starts_with(&after));
        assert_eq!(expanded.len(), after.len() + 1);
        assert_eq!(expanded.last().unwrap().function.name, earlier);
        assert!(!expanded
            .last()
            .unwrap()
            .function
            .description
            .contains("Guide2"));
        assert!(resolve(&expanded).is_ok());
        for wire in [
            deepagent_models::WireMode::Responses,
            deepagent_models::WireMode::ChatCompletions,
            deepagent_models::WireMode::Messages,
        ] {
            let client = deepagent_models::ModelClient::new(
                Arc::new(deepagent_models::MockTransport::default()),
                deepagent_models::ModelConfig::new("https://example.invalid", "fixture", wire),
            );
            for (source, expected) in [(&before, 0), (&after, 1), (&expanded, 1)] {
                let projection = client.project_tool_schemas("fixture", source).unwrap();
                let json = serde_json::to_string(&projection.tools).unwrap();
                assert_eq!(json.matches("Guide2").count(), expected, "{wire:?}");
                assert!(!json.contains("Guide3"));
            }
        }
        let mut altered = after.clone();
        let entry = altered
            .iter_mut()
            .find(|t| t.function.name == name)
            .unwrap();
        entry.function.description.push_str("unadmitted addition");
        assert!(resolve(&altered).is_err());
        let mut child = registry.clone();
        register_permitted_search(
            &mut child,
            mode,
            Default::default(),
            &PermissionSet::read_only(),
        )
        .unwrap();
        *set.lock().unwrap() = Default::default();
        let denied = skill(&child)
            .invoke(json!({"id":"analysis"}))
            .await
            .unwrap();
        assert_eq!(denied.value["dependencies"][0]["available"], false);
        assert!(set.lock().unwrap().names().is_empty());
    }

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
