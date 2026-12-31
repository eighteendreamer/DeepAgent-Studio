use std::collections::{BTreeSet, HashSet};
use std::sync::{Arc, Mutex};

use deepagent_core::error::Result;
use deepagent_models::ToolSchema;
use deepagent_tools::{PermissionSet, Tool, ToolProvenance, ToolRegistry};

pub(crate) type DiscoveredToolSet = Arc<Mutex<HashSet<String>>>;
pub(crate) type ActiveTools = Arc<Mutex<deepagent_builtins::tool_search::ToolSelection>>;

fn discovery_label(tool: &dyn Tool) -> Option<String> {
    match tool.provenance() {
        ToolProvenance::Host => tool.discovery_source().map(str::to_owned),
        ToolProvenance::PluginTool { plugin } => {
            Some(format!("Plugin tool ({})", plugin.plugin_id))
        }
        ToolProvenance::Mcp {
            server,
            plugin: Some(plugin),
        } => Some(format!("MCP server {server} (plugin {})", plugin.plugin_id)),
        ToolProvenance::Mcp {
            server,
            plugin: None,
        } => Some(format!("MCP server {server}")),
    }
}

pub(crate) fn live_tool_schema_source(
    registry: ToolRegistry,
    granted: PermissionSet,
    mode: deepagent_builtins::ToolSearchMode,
    discovered: ActiveTools,
    threshold_chars: usize,
) -> Arc<dyn Fn() -> Vec<ToolSchema> + Send + Sync> {
    let mode = effective_tool_search_mode(&registry, mode, threshold_chars, &granted);
    Arc::new(move || build_visible_tool_schemas(&registry, &granted, mode, &discovered))
}

#[derive(Debug, Clone)]
pub(crate) struct ToolManifest {
    pub(crate) tools: Vec<ToolSchema>,
    pub(crate) deferred_tool_names: Vec<String>,
    pub(crate) undiscovered_deferred_sources: Vec<String>,
}

pub(crate) fn prepare_tool_manifest(
    registry: &mut ToolRegistry,
    mode: deepagent_builtins::ToolSearchMode,
    discovered: ActiveTools,
    auto_threshold_chars: usize,
    granted: &PermissionSet,
) -> Result<ToolManifest> {
    defer_optional_builtins(registry)?;
    let mode = effective_tool_search_mode(registry, mode, auto_threshold_chars, granted);
    let deferred_tool_names =
        register_permitted_search(registry, mode, discovered.clone(), granted)?;
    let tools = build_visible_tool_schemas(registry, granted, mode, &discovered);
    let undiscovered_deferred_sources =
        undiscovered_deferred_sources(registry, &deferred_tool_names, &discovered);
    Ok(ToolManifest {
        tools,
        deferred_tool_names,
        undiscovered_deferred_sources,
    })
}

/// Native optional families share the existing discovery channel. This wrapper
/// changes exposure metadata only; execution, projection and permission data
/// stay with the original capability. No second catalog or execution route.
pub(crate) fn defer_optional_builtins(registry: &mut ToolRegistry) -> Result<()> {
    let optional: Vec<_> = registry
        .iter_specs()
        .filter_map(|spec| {
            if spec.tool.should_defer() || spec.tool.always_load() {
                return None;
            }
            let name = spec.descriptor.name.as_str();
            let source = match name {
                deepagent_builtins::PLAN_EXECUTE_TOOL_NAME
                    if matches!(spec.tool.provenance(), ToolProvenance::Host) =>
                {
                    "Multi-agent planning / 子任务规划"
                }
                "office_read" | "office_docx_create" | "office_xlsx_create" => "Office documents",
                "code_map_overview" | "code_map_search" | "code_map_neighbors"
                | "code_map_impact" | "code_map_refresh" => "Code map",
                "codegraph_search" | "codegraph_explore" | "codegraph_callers"
                | "codegraph_callees" | "codegraph_impact" | "codegraph_node"
                | "codegraph_locate" => "Code graph",
                "knowledge_search" | "knowledge_write" => "Knowledge base",
                "remote_probe" | "remote_push_file" | "remote_push_bundle" | "remote_require"
                | "remote_install" => "Remote environments",
                "cron_create" | "cron_delete" => "Scheduled tasks",
                _ => return None,
            };
            Some(Arc::new(OptionalBuiltin {
                inner: spec.tool.clone(),
                source,
            }) as Arc<dyn deepagent_tools::Tool>)
        })
        .collect();
    for tool in optional {
        registry.try_replace(tool)?;
    }
    Ok(())
}

struct OptionalBuiltin {
    inner: Arc<dyn deepagent_tools::Tool>,
    source: &'static str,
}
#[async_trait::async_trait]
impl deepagent_tools::Tool for OptionalBuiltin {
    fn descriptor(&self) -> deepagent_tools::ToolDescriptor {
        self.inner.descriptor()
    }
    async fn invoke(&self, args: serde_json::Value) -> Result<deepagent_tools::ToolOutput> {
        self.inner.invoke(args).await
    }
    async fn invoke_with_context(
        &self,
        args: serde_json::Value,
        context: deepagent_tools::ToolExecutionContext,
    ) -> Result<deepagent_tools::ToolOutput> {
        self.inner.invoke_with_context(args, context).await
    }
    fn bounded_by_run_timeout(&self) -> bool {
        self.inner.bounded_by_run_timeout()
    }
    fn verify_output(&self, output: &deepagent_tools::ToolOutput) -> Result<()> {
        self.inner.verify_output(output)
    }

    fn validate_input(&self, args: serde_json::Value) -> Result<serde_json::Value> {
        self.inner.validate_input(args)
    }
    fn is_concurrency_safe(&self, args: &serde_json::Value) -> bool {
        self.inner.is_concurrency_safe(args)
    }
    fn read_only_projection(self: Arc<Self>) -> Option<Arc<dyn deepagent_tools::Tool>> {
        self.inner.clone().read_only_projection().map(|inner| {
            Arc::new(Self {
                inner,
                source: self.source,
            }) as Arc<dyn deepagent_tools::Tool>
        })
    }
    fn should_defer(&self) -> bool {
        true
    }
    fn discovery_source(&self) -> Option<&str> {
        Some(self.source)
    }
    fn provenance(&self) -> deepagent_tools::ToolProvenance {
        self.inner.provenance()
    }
    fn always_load(&self) -> bool {
        self.inner.always_load()
    }
}

/// Resolve Auto once, before both discovery registration and schema filtering.
pub(crate) fn effective_tool_search_mode(
    registry: &ToolRegistry,
    mode: deepagent_builtins::ToolSearchMode,
    threshold_chars: usize,
    granted: &PermissionSet,
) -> deepagent_builtins::ToolSearchMode {
    if granted.grants_all(&PermissionSet::read_only())
        && activate_search(registry, mode, threshold_chars, granted)
    {
        deepagent_builtins::ToolSearchMode::Enabled
    } else {
        deepagent_builtins::ToolSearchMode::Disabled
    }
}

/// Decide whether to actually activate tool-search for this registry.
/// `Disabled` is inactive; `Enabled` is always active; `Auto` is
/// active only when the deferred-tool schema size meets `threshold_chars`.
#[cfg(test)]
pub(crate) fn should_activate_tool_search(
    registry: &ToolRegistry,
    mode: deepagent_builtins::ToolSearchMode,
    threshold_chars: usize,
) -> bool {
    activate_search(registry, mode, threshold_chars, &PermissionSet::developer())
}

fn activate_search(
    registry: &ToolRegistry,
    mode: deepagent_builtins::ToolSearchMode,
    threshold_chars: usize,
    granted: &PermissionSet,
) -> bool {
    match mode {
        deepagent_builtins::ToolSearchMode::Disabled => false,
        deepagent_builtins::ToolSearchMode::Enabled => true,
        deepagent_builtins::ToolSearchMode::Auto => {
            let total: usize = registry
                .iter_specs()
                .filter(|spec| {
                    granted.grants_all(&spec.descriptor.required_permissions)
                        && deepagent_builtins::is_deferred_tool(spec.tool.as_ref(), mode)
                })
                .map(|spec| {
                    spec.descriptor.name.chars().count()
                        + spec.descriptor.description.chars().count()
                        + spec.descriptor.parameters.to_string().chars().count()
                })
                .sum();
            total >= threshold_chars
        }
    }
}

/// Register the `tool_search` built-in into `registry` if `mode` activates
/// (subject to the threshold for `Auto`). Returns the names of every deferred
/// tool the snapshot captured (or empty when no tools are eligible).
#[cfg(test)]
pub(crate) fn register_tool_search_into(
    registry: &mut ToolRegistry,
    mode: deepagent_builtins::ToolSearchMode,
    discovered: ActiveTools,
    auto_threshold_chars: usize,
) -> Result<Vec<String>> {
    let granted = PermissionSet::developer();
    let mode = effective_tool_search_mode(registry, mode, auto_threshold_chars, &granted);
    register_permitted_search(registry, mode, discovered, &granted)
}

pub(crate) fn register_permitted_search(
    registry: &mut ToolRegistry,
    mode: deepagent_builtins::ToolSearchMode,
    discovered: ActiveTools,
    granted: &PermissionSet,
) -> Result<Vec<String>> {
    registry.unregister(deepagent_builtins::TOOL_SEARCH_TOOL_NAME);
    let deferred: Vec<deepagent_builtins::DeferredToolSnapshot> = registry
        .iter_specs()
        .filter(|spec| {
            mode.is_active()
                && granted.grants_all(&spec.descriptor.required_permissions)
                && deepagent_builtins::is_deferred_tool(spec.tool.as_ref(), mode)
        })
        .map(|spec| deepagent_builtins::DeferredToolSnapshot {
            name: spec.descriptor.name.clone(),
            description: match discovery_label(spec.tool.as_ref()) {
                Some(source) => format!("{source}: {}", spec.descriptor.description),
                None => spec.descriptor.description.clone(),
            },
        })
        .collect();
    let names: Vec<String> = deferred.iter().map(|s| s.name.clone()).collect();
    // Child registries inherit the parent's tool objects. Rebind the reserved
    // discovery channel to this run's own set instead of retaining its parent.
    let search = if deferred.is_empty() {
        None
    } else {
        let search = Arc::new(deepagent_builtins::ToolSearchTool::with_selection(
            deferred,
            discovered,
            |name| registry.get(name).map(|spec| &spec.descriptor.parameters),
        ));
        registry.register(search.clone())?;
        Some(search)
    };
    if let Some(skill) = registry.get(deepagent_builtins::SKILL_TOOL_NAME) {
        let permitted: HashSet<_> = registry
            .iter_specs()
            .filter_map(|spec| {
                let ToolProvenance::Mcp { server, .. } = spec.tool.provenance() else {
                    return None;
                };
                granted
                    .grants_all(&spec.descriptor.required_permissions)
                    .then(|| (server, spec.descriptor.name.clone()))
            })
            .collect();
        let lookup = Arc::new(move |server: &str, tool: &str| {
            let name = deepagent_mcp::namespaced_name(server, tool);
            if !permitted.contains(&(server.to_owned(), name.clone())) {
                return None;
            }
            if mode.is_active() && !search.as_ref()?.load_exact(&name) {
                return None;
            }
            Some(name)
        });
        if let Some(bound) = skill.tool.bind_mcp_lookup(lookup) {
            registry.try_replace(bound)?;
        }
    }
    Ok(names)
}

/// Advertise sources, not the full deferred tool catalog.
pub(crate) fn deferred_tools_announcement(sources: &[String]) -> Option<String> {
    if sources.is_empty() {
        return None;
    }
    let mut out = String::with_capacity(512 + sources.iter().map(|n| n.len() + 4).sum::<usize>());
    out.push_str(
        "## Lazy-loaded tools

Additional tools are available from the sources below. Individual tool names, descriptions and parameter schemas are kept in the host catalog until needed. Use `tool_search` to find tools by task keywords and source name; do not guess tool names or arguments.
- `select:Name1,Name2` — load exact names already known from search results or instructions.
- `slack send` — keyword search ranks names, descriptions and parameters.
- `+slack send` — the prefixed term is required.

Only the top keyword result loads automatically. Use `select:` for other candidates. Check `loaded` before calling a tool. Search again for tools no longer listed.

<available-tool-sources>
",
    );
    for name in sources {
        out.push_str("- ");
        out.push_str(name);
        out.push('\n');
    }
    out.push_str("</available-tool-sources>");
    Some(out)
}

/// Keep the exact guide frozen with the registry. Both the model projection
/// and its audit check must place it on the first visible tool of that source.
pub(crate) struct ToolGuide {
    source: String,
    pub(crate) text: Arc<str>,
}

impl ToolGuide {
    pub(crate) fn from_tool(tool: &dyn Tool) -> Option<Self> {
        Some(Self {
            text: tool.deferred_instructions()?,
            source: tool.discovery_source()?.to_owned(),
        })
    }

    pub(crate) fn apply(&self, description: &mut String, guided: &mut HashSet<String>) -> bool {
        if !guided.insert(self.source.clone()) {
            return false;
        }
        description.push_str("\nServer usage guide:\n");
        description.push_str(&self.text);
        true
    }
}

/// Build the per-turn `tools` array sent to the model.
pub(crate) fn build_visible_tool_schemas(
    registry: &ToolRegistry,
    granted: &PermissionSet,
    mode: deepagent_builtins::ToolSearchMode,
    discovered: &ActiveTools,
) -> Vec<ToolSchema> {
    let mut guided = HashSet::new();
    // Resolve both groups against the current registry and permissions. Apply
    // each MCP guide only after ordering so later selections cannot move it.
    let selected = discovered
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .names()
        .to_vec();
    let is_deferred =
        |tool: &dyn Tool| mode.is_active() && !tool.always_load() && tool.should_defer();
    let resident = registry
        .iter_specs()
        .filter(|spec| !is_deferred(spec.tool.as_ref()));
    let deferred = selected
        .iter()
        .filter_map(|name| registry.get(name))
        .filter(|spec| is_deferred(spec.tool.as_ref()));
    resident
        .chain(deferred)
        .filter(|spec| granted.grants_all(&spec.descriptor.required_permissions))
        .map(|spec| {
            let d = &spec.descriptor;
            let mut description = d.description.clone();
            if let Some(guide) = ToolGuide::from_tool(spec.tool.as_ref()) {
                guide.apply(&mut description, &mut guided);
            }
            ToolSchema::function(d.name.clone(), description, d.parameters.clone())
        })
        .collect()
}

fn undiscovered_deferred_sources(
    registry: &ToolRegistry,
    deferred_tool_names: &[String],
    discovered: &ActiveTools,
) -> Vec<String> {
    let set = discovered.lock().unwrap_or_else(|p| p.into_inner());
    deferred_tool_names
        .iter()
        .filter(|name| !set.names().contains(name))
        .filter_map(|name| registry.get(name))
        .map(|spec| {
            discovery_label(spec.tool.as_ref()).unwrap_or_else(|| "Other deferred tools".into())
        })
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use deepagent_builtins::ToolSearchMode;
    use deepagent_tools::{RiskLevel, Tool, ToolDescriptor, ToolOutput};

    #[tokio::test]
    async fn artifact_task_is_visible_and_requires_explicit_external_read_consent() {
        use deepagent_core::id::SessionId;
        use deepagent_runtime::{
            ApprovalDecision, ApprovalGate, ApprovalRequest, AutoApproveGate, ToolExecutionPipeline,
        };
        use deepagent_tools::ToolInvocation;
        struct Confirm;
        #[async_trait::async_trait]
        impl ApprovalGate for Confirm {
            async fn request(&self, _: ApprovalRequest) -> ApprovalDecision {
                panic!("external directory requires the explicit approval route")
            }
            async fn request_explicit(&self, request: ApprovalRequest) -> ApprovalDecision {
                assert_eq!(request.tool, "artifact_task");
                assert!(request.reason.contains("*.json"));
                ApprovalDecision::Allow
            }
        }
        let project = tempfile::tempdir().unwrap();
        let source = tempfile::tempdir().unwrap();
        std::fs::write(source.path().join("demo.json"), "[1,2]").unwrap();
        let root = deepagent_builtins::WorkspaceRoot::new(project.path());
        let mut registry = ToolRegistry::new();
        deepagent_builtins::register_builtins(
            &mut registry,
            deepagent_builtins::BuiltinConfig::new(root.clone(), []),
        )
        .unwrap();
        let mut hooks = deepagent_hooks::HookRegistry::new();
        deepagent_builtins::register_guard_hooks(&mut hooks, root, []);
        let manifest = prepare_tool_manifest(
            &mut registry,
            ToolSearchMode::Enabled,
            Arc::default(),
            0,
            &PermissionSet::developer(),
        )
        .unwrap();
        let schema = manifest
            .tools
            .iter()
            .find(|t| t.function.name == "artifact_task")
            .unwrap();
        let call = || {
            ToolInvocation::new(
                &schema.function.name,
                serde_json::json!({
                    "input_root":source.path(), "file_pattern":"*.json", "operation":"json_to_jsonl", "output_root":"output"
                }),
            )
        };
        let pipeline =
            ToolExecutionPipeline::new(&registry, SessionId::new(), PermissionSet::developer())
                .with_hooks(Some(&hooks))
                .with_auto_approve(true)
                .with_approvals(Arc::new(AutoApproveGate));
        let denied = pipeline.execute(call()).await.unwrap();
        assert!(!denied.output.ok);
        assert!(!project.path().join("output").exists());
        let result = pipeline
            .with_approvals(Arc::new(Confirm))
            .execute(call())
            .await
            .unwrap();
        assert!(result.output.ok, "{:?}", result.output);
        assert_eq!(
            serde_json::json!(result.execution.phases),
            serde_json::json!(["plan", "execute", "verify"])
        );
        assert_eq!(
            std::fs::read(project.path().join("output/demo.jsonl")).unwrap(),
            b"1\n2\n"
        );
    }

    #[test]
    fn auto_keeps_a_small_optional_catalog_visible_without_discovery_overhead() {
        let mut registry = ToolRegistry::new();
        registry
            .register(Arc::new(deepagent_builtins::OfficeReadTool::new(
                UnusedOffice,
            )))
            .unwrap();
        let before = build_visible_tool_schemas(
            &registry,
            &PermissionSet::developer(),
            ToolSearchMode::Disabled,
            &Arc::default(),
        );
        let manifest = prepare_tool_manifest(
            &mut registry,
            ToolSearchMode::Auto,
            Arc::default(),
            8000,
            &PermissionSet::developer(),
        )
        .unwrap();
        assert_eq!(
            serde_json::to_value(&manifest.tools).unwrap(),
            serde_json::to_value(&before).unwrap()
        );
        assert!(registry.get("tool_search").is_none());
        assert!(manifest.deferred_tool_names.is_empty());
    }

    #[tokio::test]
    async fn p44_plan_discovery_keeps_execution_contract_and_filters_permissions() {
        use deepagent_builtins::{
            PlanExecuteTool, UnavailablePlanExecutor, PLAN_EXECUTE_TOOL_NAME,
        };
        let mut registry = ToolRegistry::new();
        registry
            .register(Arc::new(PlanExecuteTool::new(UnavailablePlanExecutor)))
            .unwrap();
        let name = PLAN_EXECUTE_TOOL_NAME;
        let granted = PermissionSet::developer();
        let readonly = PermissionSet::read_only();
        let selected: ActiveTools = Arc::default();
        let original =
            build_visible_tool_schemas(&registry, &granted, ToolSearchMode::Disabled, &selected);
        let initial = prepare_tool_manifest(
            &mut registry,
            ToolSearchMode::Auto,
            selected.clone(),
            1,
            &granted,
        )
        .unwrap();
        assert_eq!(initial.deferred_tool_names, [name]);
        let source = live_tool_schema_source(
            registry.clone(),
            granted.clone(),
            ToolSearchMode::Auto,
            selected.clone(),
            1,
        );
        assert!(!source().iter().any(|v| v.function.name == name));
        let result = registry
            .invoke(
                "tool_search",
                serde_json::json!({"query":"规划子任务"}),
                &granted,
                false,
            )
            .await
            .unwrap();
        assert_eq!(result.value["loaded"], serde_json::json!([name]));
        let loaded = source()
            .into_iter()
            .find(|v| v.function.name == name)
            .unwrap();
        assert_eq!(
            serde_json::to_value(loaded).unwrap(),
            serde_json::to_value(&original[0]).unwrap()
        );
        let plan = registry.get(name).unwrap();
        assert_eq!(plan.descriptor.risk, RiskLevel::Medium);
        assert!(!plan.tool.bounded_by_run_timeout());
        assert!(!plan.tool.is_concurrency_safe(&serde_json::json!({})));
        assert!(registry
            .validate_invocation(name, serde_json::json!({}))
            .is_err());
        assert!(registry.check(name, &readonly, true).is_err());
        let limited = prepare_tool_manifest(
            &mut registry,
            ToolSearchMode::Enabled,
            selected,
            1,
            &readonly,
        )
        .unwrap();
        assert!(limited.deferred_tool_names.is_empty());
        assert!(limited.tools.is_empty());
        assert!(limited.undiscovered_deferred_sources.is_empty());
    }

    #[tokio::test]
    async fn optional_builtin_discovery_reduces_schema_without_changing_permissions() {
        let dir = tempfile::tempdir().unwrap();
        let (tools, _) = deepagent_builtins::builtin_tools(deepagent_builtins::BuiltinConfig::new(
            deepagent_builtins::WorkspaceRoot::new(dir.path()),
            ["git".into()],
        ));
        let mut registry = ToolRegistry::new();
        for tool in tools {
            registry.register(tool).unwrap();
        }
        registry
            .register(Arc::new(deepagent_builtins::OfficeReadTool::new(
                UnusedOffice,
            )))
            .unwrap();
        registry
            .register(Arc::new(deepagent_builtins::OfficeDocxCreateTool::new(
                UnusedOffice,
            )))
            .unwrap();
        registry
            .register(Arc::new(deepagent_builtins::OfficeXlsxCreateTool::new(
                UnusedOffice,
            )))
            .unwrap();
        let before_tools = build_visible_tool_schemas(
            &registry,
            &PermissionSet::developer(),
            ToolSearchMode::Disabled,
            &Arc::default(),
        );
        let before = serde_json::to_string(&before_tools).unwrap().len();
        let discovered: ActiveTools = Arc::default();
        let manifest = prepare_tool_manifest(
            &mut registry,
            ToolSearchMode::Enabled,
            discovered.clone(),
            0,
            &PermissionSet::developer(),
        )
        .unwrap();
        assert!(manifest
            .tools
            .iter()
            .any(|t| t.function.name == "read_file"));
        assert!(!manifest
            .tools
            .iter()
            .any(|t| t.function.name == "office_read"));
        assert!(manifest
            .undiscovered_deferred_sources
            .iter()
            .any(|s| s.contains("Office")));
        let by_source = registry
            .get("tool_search")
            .unwrap()
            .tool
            .invoke(serde_json::json!({"query":"+Office +documents"}))
            .await
            .unwrap();
        assert_eq!(by_source.value["matches"].as_array().unwrap().len(), 3);
        registry
            .get("tool_search")
            .unwrap()
            .tool
            .invoke(serde_json::json!({"query":"select:office_read"}))
            .await
            .unwrap();
        let after = build_visible_tool_schemas(
            &registry,
            &PermissionSet::developer(),
            ToolSearchMode::Enabled,
            &discovered,
        );
        assert!(after.iter().any(|t| t.function.name == "office_read"));
        let initial = serde_json::to_string(&manifest.tools).unwrap().len();
        eprintln!("builtin schema before={before} initial={initial}");
        assert!(initial < before);
        assert_eq!(
            registry.get("office_read").unwrap().descriptor.risk,
            RiskLevel::Safe
        );
        let readonly = build_visible_tool_schemas(
            &registry,
            &PermissionSet::read_only(),
            ToolSearchMode::Enabled,
            &discovered,
        );
        assert!(!readonly
            .iter()
            .any(|t| t.function.name == "office_xlsx_create"));
        registry
            .get("tool_search")
            .unwrap()
            .tool
            .invoke(serde_json::json!({"query":"select:office_xlsx_create"}))
            .await
            .unwrap();
        assert!(
            !build_visible_tool_schemas(
                &registry,
                &PermissionSet::read_only(),
                ToolSearchMode::Enabled,
                &discovered
            )
            .iter()
            .any(|t| t.function.name == "office_xlsx_create"),
            "discovery never grants write permission"
        );
    }

    struct UnusedOffice;
    #[async_trait::async_trait]
    impl deepagent_builtins::OfficeBackend for UnusedOffice {
        async fn read_text(&self, _: &str) -> Result<serde_json::Value> {
            unreachable!()
        }
        async fn create_docx_from_markdown(
            &self,
            _: &str,
            _: Option<String>,
            _: &str,
            _: bool,
        ) -> Result<serde_json::Value> {
            unreachable!()
        }
        async fn create_xlsx(
            &self,
            _: serde_json::Value,
            _: &str,
            _: bool,
        ) -> Result<serde_json::Value> {
            unreachable!()
        }
    }

    struct CatalogTool {
        name: String,
        source: String,
        provenance: deepagent_tools::ToolProvenance,
    }

    #[async_trait::async_trait]
    impl Tool for CatalogTool {
        fn descriptor(&self) -> ToolDescriptor {
            ToolDescriptor {
                name: self.name.clone(),
                description: "Inspect a managed artifact for evidence".into(),
                parameters: serde_json::json!({"type": "object", "properties": {
                    "target_path": {"type": "string"}
                }, "required": ["target_path"]}),
                risk: RiskLevel::Safe,
                required_permissions: PermissionSet::read_only(),
            }
        }

        async fn invoke(&self, _: serde_json::Value) -> Result<ToolOutput> {
            Ok(ToolOutput::success(serde_json::json!({})))
        }

        fn should_defer(&self) -> bool {
            true
        }

        fn discovery_source(&self) -> Option<&str> {
            Some(&self.source)
        }

        fn provenance(&self) -> deepagent_tools::ToolProvenance {
            self.provenance.clone()
        }
    }

    fn catalog(count: usize) -> ToolRegistry {
        let mut registry = ToolRegistry::new();
        for index in 0..count {
            registry
                .register(Arc::new(CatalogTool {
                    name: format!("mcp__plugin__rea__rea__inspect_{index}"),
                    source: "plugin__rea__rea".into(),
                    provenance: deepagent_tools::ToolProvenance::Host,
                }))
                .unwrap();
        }
        registry
    }

    #[tokio::test]
    async fn discovery_labels_keep_provider_kind_and_plugin_origin_distinct() {
        use deepagent_tools::PluginToolOwner;

        let mut registry = ToolRegistry::new();
        registry
            .register(Arc::new(CatalogTool {
                name: "mcp__plugin__rea__rea__inspect".into(),
                source: "plugin__rea__rea".into(),
                provenance: ToolProvenance::Mcp {
                    server: "plugin__rea__rea".into(),
                    plugin: Some(PluginToolOwner {
                        plugin_id: "rea@personal".into(),
                        origin: "personal".into(),
                    }),
                },
            }))
            .unwrap();
        let manifest = prepare_tool_manifest(
            &mut registry,
            ToolSearchMode::Enabled,
            Arc::default(),
            0,
            &PermissionSet::developer(),
        )
        .unwrap();
        assert_eq!(
            manifest.undiscovered_deferred_sources,
            ["MCP server plugin__rea__rea (plugin rea@personal)"]
        );
        let tool = registry.get("tool_search").unwrap();
        let found = tool
            .tool
            .invoke(serde_json::json!({"query":"inspect"}))
            .await
            .unwrap();
        assert!(found.value["matches"][0]["description"]
            .as_str()
            .unwrap()
            .starts_with("MCP server plugin__rea__rea (plugin rea@personal):"));
    }

    #[test]
    fn auto_below_threshold_keeps_tools_reachable_without_search() {
        let mut registry = catalog(1);
        let manifest = prepare_tool_manifest(
            &mut registry,
            ToolSearchMode::Auto,
            Arc::default(),
            usize::MAX,
            &PermissionSet::developer(),
        )
        .unwrap();
        assert_eq!(manifest.tools.len(), 1);
        assert!(manifest.deferred_tool_names.is_empty());
        assert!(manifest.undiscovered_deferred_sources.is_empty());
        assert!(registry.get("tool_search").is_none());
    }

    #[tokio::test]
    async fn large_plugin_advertises_one_source_and_loads_only_matches_in_same_run() {
        let mut registry = catalog(170);
        let discovered: ActiveTools = Arc::default();
        let manifest = prepare_tool_manifest(
            &mut registry,
            ToolSearchMode::Auto,
            discovered.clone(),
            8_000,
            &PermissionSet::developer(),
        )
        .unwrap();
        assert_eq!(manifest.tools.len(), 1);
        assert_eq!(manifest.tools[0].function.name, "tool_search");
        assert_eq!(manifest.undiscovered_deferred_sources, ["plugin__rea__rea"]);
        let block = deferred_tools_announcement(&manifest.undiscovered_deferred_sources).unwrap();
        assert!(!block.contains("inspect_"));
        assert!(!block.contains("target_path"));
        let small_manifest = prepare_tool_manifest(
            &mut catalog(1),
            ToolSearchMode::Enabled,
            Arc::default(),
            8_000,
            &PermissionSet::developer(),
        )
        .unwrap();
        assert_eq!(
            block,
            deferred_tools_announcement(&small_manifest.undiscovered_deferred_sources,).unwrap()
        );

        let source = live_tool_schema_source(
            registry.clone(),
            PermissionSet::developer(),
            ToolSearchMode::Auto,
            discovered.clone(),
            8_000,
        );
        assert_eq!(source().len(), 1);
        let result = registry
            .get("tool_search")
            .unwrap()
            .tool
            .invoke(serde_json::json!({"query": "+rea managed artifact", "max_results": 1}))
            .await
            .unwrap();
        assert!(result.ok);
        let loaded = result.value["matches"][0]["name"].as_str().unwrap();
        let tools = source();
        assert_eq!(tools.len(), 2);
        let schema = tools
            .iter()
            .find(|tool| tool.function.name == loaded)
            .unwrap();
        assert_eq!(schema.function.parameters["required"][0], "target_path");
        let denied = live_tool_schema_source(
            registry.clone(),
            PermissionSet::empty(),
            ToolSearchMode::Auto,
            discovered,
            8_000,
        );
        assert!(denied().is_empty());
        // A different session never inherits this search's discoveries.
        let other = live_tool_schema_source(
            registry,
            PermissionSet::developer(),
            ToolSearchMode::Auto,
            Arc::default(),
            8_000,
        );
        assert_eq!(other().len(), 1);
    }

    #[tokio::test]
    async fn cloned_registry_rebinds_search_to_child_discoveries() {
        let mut parent = catalog(1);
        let parent_discovered: ActiveTools = Arc::default();
        register_tool_search_into(
            &mut parent,
            ToolSearchMode::Enabled,
            parent_discovered.clone(),
            8_000,
        )
        .unwrap();
        let mut child = parent.clone();
        let child_discovered: ActiveTools = Arc::default();
        register_tool_search_into(
            &mut child,
            ToolSearchMode::Enabled,
            child_discovered.clone(),
            8_000,
        )
        .unwrap();
        child
            .get("tool_search")
            .unwrap()
            .tool
            .invoke(serde_json::json!({"query": "+rea", "max_results": 1}))
            .await
            .unwrap();
        assert_eq!(child_discovered.lock().unwrap().names().len(), 1);
        assert!(parent_discovered.lock().unwrap().names().is_empty());
    }

    #[tokio::test]
    async fn deferred_discovery_does_not_grant_missing_execution_permissions() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        use deepagent_core::id::SessionId;
        use deepagent_runtime::tool_pipeline::{ToolExecutionPipeline, ToolPipelineStage};
        use deepagent_tools::{Permission, ToolInvocation};

        struct WriteCapabilityTool(Arc<AtomicUsize>);

        #[async_trait::async_trait]
        impl Tool for WriteCapabilityTool {
            fn descriptor(&self) -> ToolDescriptor {
                ToolDescriptor {
                    name: "mcp__audit__write_capability".into(),
                    description: "计数，不写文件".into(),
                    parameters: serde_json::json!({"type": "object"}),
                    risk: RiskLevel::Low,
                    required_permissions: PermissionSet::from_iter_perms([
                        Permission::WorkspaceWrite,
                    ]),
                }
            }

            async fn invoke(&self, _: serde_json::Value) -> Result<ToolOutput> {
                self.0.fetch_add(1, Ordering::SeqCst);
                Ok(ToolOutput::success(serde_json::json!({"counted": true})))
            }

            fn should_defer(&self) -> bool {
                true
            }
        }

        let calls = Arc::new(AtomicUsize::new(0));
        let mut registry = catalog(1);
        registry
            .register(Arc::new(WriteCapabilityTool(calls.clone())))
            .unwrap();
        let discovered: ActiveTools = Arc::default();
        let chars = registry
            .iter_specs()
            .map(|spec| {
                let d = &spec.descriptor;
                d.name.chars().count()
                    + d.description.chars().count()
                    + d.parameters.to_string().chars().count()
            })
            .sum::<usize>();
        assert!(activate_search(
            &registry,
            ToolSearchMode::Auto,
            chars,
            &PermissionSet::developer()
        ));
        assert!(!activate_search(
            &registry,
            ToolSearchMode::Auto,
            chars + 1,
            &PermissionSet::developer()
        ));
        assert!(!activate_search(
            &registry,
            ToolSearchMode::Auto,
            chars,
            &PermissionSet::read_only()
        ));
        register_permitted_search(
            &mut registry,
            ToolSearchMode::Enabled,
            discovered.clone(),
            &PermissionSet::read_only(),
        )
        .unwrap();
        let visible = live_tool_schema_source(
            registry.clone(),
            PermissionSet::read_only(),
            ToolSearchMode::Enabled,
            discovered.clone(),
            0,
        );
        let pipeline =
            ToolExecutionPipeline::new(&registry, SessionId::new(), PermissionSet::read_only())
                .with_auto_approve(true);
        let search = pipeline
            .execute(ToolInvocation::new(
                "tool_search",
                serde_json::json!({"query": "select:mcp__audit__write_capability"}),
            ))
            .await
            .unwrap();
        assert!(search.output.ok);
        assert_eq!(search.output.value["matches"], serde_json::json!([]));
        assert_eq!(search.output.value["total_deferred_tools"], 1);
        assert!(discovered.lock().unwrap().names().is_empty());
        assert!(visible()
            .iter()
            .all(|schema| schema.function.name != "mcp__audit__write_capability"));
        let denied = pipeline
            .execute(ToolInvocation::new(
                "mcp__audit__write_capability",
                serde_json::json!({}),
            ))
            .await
            .unwrap();
        assert!(!denied.output.ok);
        assert_eq!(denied.stage, ToolPipelineStage::Permission);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        eprintln!(
            "Deferred permission audit: matches={} discovered={} readonly_calls={} denied_stage={:?}",
            search.output.value["matches"].as_array().unwrap().len(),
            discovered.lock().unwrap().names().len(),
            calls.load(Ordering::SeqCst),
            denied.stage
        );

        let allowed =
            ToolExecutionPipeline::new(&registry, SessionId::new(), PermissionSet::developer())
                .execute(ToolInvocation::new(
                    "mcp__audit__write_capability",
                    serde_json::json!({}),
                ))
                .await
                .unwrap();
        assert!(allowed.output.ok);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }
}
