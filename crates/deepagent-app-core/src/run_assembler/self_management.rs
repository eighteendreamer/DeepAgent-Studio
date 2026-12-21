//! Host-owned read-only views. Admission binds metadata once. Only an explicit
//! tool invocation reads live inventory, and no tool accepts paths or commands.
use super::{prepared_chat::PreparedChatEnvironment, RunAssembler};
use crate::plugin_runtime::PluginRuntimeProjection;
use crate::runtime_service::inspection::inspect_storage;
use crate::tool_runtime::MainRunToolset;
use crate::{McpService, RuntimeService, SandboxBackendKind, SettingsService};
use deepagent_core::clock::Clock;
use deepagent_core::error::{CoreError, Result};
use deepagent_persistence::run_store::RunStore;
use deepagent_tools::{PermissionSet, RiskLevel, Tool, ToolDescriptor, ToolOutput};
use serde_json::{json, Value};
use std::sync::{Arc, OnceLock};
use uuid::Uuid;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Query {
    Status,
    Capabilities,
    Config,
    Mcp,
    Resources,
    Diagnosis,
    Storage,
    Plan,
}

const QUERIES: [(Query, &str, &str); 8] = [
    (Query::Status,"self_status", "查询 DeepAgent Studio 自身系统状态、当前模型和权限。For read-only details use self_config_get, self_mcp_list, self_resource_list, self_diagnosis_run, self_storage_inspect or self_capabilities. If hidden, use tool_search with select:<tool name>. For MCP 安装、配置、更新、删除、连接测试 use self_mcp_search and self_mcp_resolve, then the returned action. For 系统更新 use self_update_check, self_update_download and self_update_install separately. For 配置变更 use self_config_set, self_config_export, self_config_import and self_config_reset. For 资源变更 use self_resource_install, self_resource_uninstall and self_resource_repair. For 本机备份恢复 use self_backup_list, self_backup_create, self_backup_validate, self_backup_restore. Never infer installation or changes from a query or use shell as a fallback."),
    (Query::Capabilities,"self_capabilities", "查看本轮可发现的工具与自管理能力。List run tools and read-only management capabilities. Visibility does not authorize execution."),
    (Query::Config,"self_config_get", "查询系统设置、全局偏好、当前生效配置、来源和作用域。Read effective model, permissions, sandbox and tool search settings."),
    (Query::Mcp,"self_mcp_list", "列出 MCP 服务、启用状态、来源、冲突及本轮连接状态。List configured MCP servers and run snapshot without connecting."),
    (Query::Resources,"self_resource_list", "查询托管资源、工作区工具、Node.js、Python、模型、驱动和下载状态。List managed resources. Presence does not verify usability or system PATH."),
    (Query::Diagnosis,"self_diagnosis_run", "系统诊断、排障。Passive checks for settings, MCP, storage and incomplete resources. No repairs, network or binary probes."),
    (Query::Storage,"self_storage_inspect", "查看应用存储、运行时、缓存、附件占用和磁盘可用空间。Inspect storage usage in bytes. No cleanup."),
    (Query::Plan,"self_management_plan", "为系统管理任务生成可恢复的多步骤计划。只读规划，不执行变更。缺少目标时返回需要澄清的字段。"),
];

#[derive(Clone, Default)]
pub(super) struct Inspection(Arc<OnceLock<State>>);

struct State {
    db: Arc<deepagent_persistence::Database>,
    run_id: String,
    settings: Arc<SettingsService>,
    config: Value,
    capabilities: Value,
    mcp: Option<Arc<McpService>>,
    project_mcp: Option<Arc<McpService>>,
    plugins: Option<Arc<PluginRuntimeProjection>>,
    run_servers: Vec<Value>,
    runtime: Option<Arc<RuntimeService>>,
}

impl Inspection {
    pub(super) fn for_local_run(
        mode: Option<&str>,
        backend: Option<SandboxBackendKind>,
    ) -> Option<Self> {
        // Like other host metadata, this does not need a local shell. Never
        // substitute the host for a remote project or a separate Windows VM.
        (mode != Some("remote") && backend != Some(SandboxBackendKind::WindowsSandbox))
            .then(Self::default)
    }

    pub(super) fn tools(&self) -> impl Iterator<Item = Arc<dyn Tool>> + '_ {
        QUERIES.iter().map(|&(query, name, description)| {
            Arc::new(SelfTool {
                inspection: self.clone(),
                query,
                name,
                description,
            }) as Arc<dyn Tool>
        })
    }

    pub(super) fn bind(
        &self,
        host: &RunAssembler<'_>,
        run_id: &str,
        prepared: &PreparedChatEnvironment,
        tools: &MainRunToolset,
        project_mcp: Option<Arc<McpService>>,
    ) -> Result<()> {
        let config = &prepared.configuration;
        let initial = tools
            .manifest
            .tools
            .iter()
            .map(|t| &t.function.name)
            .collect::<Vec<_>>();
        let deferred = tools
            .manifest
            .deferred_tool_names
            .iter()
            .filter(|name| !initial.contains(name))
            .collect::<Vec<_>>();
        let run_servers = tools
            .lifecycle
            .iter()
            .map(|r| {
                json!({
                    "name": r.server_id, "status": r.status,
                    "toolCount": r.tool_count, "degraded": r.degradation_code.is_some()
                })
            })
            .collect();
        self.0
            .set(State {
                db: host.db.clone(),
                run_id: run_id.to_owned(),
                settings: host.settings.clone(),
                config: json!({
                    "globalPreferences": config.global_preferences,
                    "effectiveRun": effective_config(config),
                }),
                capabilities: json!({
                    "initiallyVisible": initial, "deferredAtStart": deferred,
                    "selfManagement": if tools.registry.get("self_mcp_resolve").is_some() {"mcp_single_approval"} else {"read_only"}, "authorization": "checked_at_invocation",
                    "backups":tools.registry.get("self_backup_create").is_some(), "desktopUpdates":tools.registry.get("self_update_check").is_some(),
                    "configManagement":tools.registry.get("self_config_set").is_some(),
                    "resourceManagement":tools.registry.get("self_resource_install").is_some(),
                    "managementPlan":tools.registry.get("self_management_plan").is_some(),
                }),
                mcp: host.mcp.clone(),
                project_mcp,
                plugins: prepared.plugin_projection.clone(),
                run_servers,
                runtime: host
                    .runtime_broker
                    .as_ref()
                    .map(|broker| broker.service().clone()),
            })
            .map_err(|_| CoreError::invalid("inspection already bound"))
    }
}

fn effective_config(config: &super::execution_config::ResolvedExecutionConfig) -> Value {
    let mut result: Value = [
        "resolutionStatus",
        "provider",
        "model",
        "protocol",
        "reasoningEffort",
        "modelOverrideApplied",
        "permissionProfile",
        "sandboxBackend",
        "projectTrusted",
        "sources",
        "loadErrorCount",
        "toolSearch",
    ]
    .into_iter()
    .map(|key| (key.to_owned(), config.snapshot[key].clone()))
    .collect();
    // A layer can declare a preference without winning precedence or being
    // trusted to grant access. Never expose arbitrary keys, values or paths.
    if let Some(sources) = result["sources"].as_array_mut() {
        for (source, layer) in sources.iter_mut().zip(&config.environment.config.layers) {
            let declared = [
                "provider",
                "model",
                "reasoning_effort",
                "reasoningEffort",
                "permission_profile",
                "permissionProfile",
                "permission_preset",
                "active_permission_preset",
                "approval_policy",
                "approvalPolicy",
                "sandbox_mode",
                "sandboxMode",
                "permissions",
                "permission_rules",
            ]
            .into_iter()
            .filter(|key| !layer.value[*key].is_null())
            .collect::<Vec<_>>();
            source["declaredFields"] = json!(declared);
        }
    }
    result
}

impl State {
    fn servers(&self) -> Value {
        let Some(mcp) = &self.mcp else {
            return json!({"state":"service_unavailable"});
        };
        let list =
            super::self_mcp::inventory(mcp, self.project_mcp.as_deref(), self.plugins.as_deref());
        // Configuration can change after admission. Keep the actual run catalog
        // separate, including servers since removed or shadowed by a conflict.
        let Ok(list) = list else {
            return json!({"state":"read_failed","runSnapshot":self.run_servers});
        };
        let servers = list.into_iter().map(|server| json!({
            "name":server.name,"transport":server.transport,"enabled":server.enabled,
            "source":server.source,"pluginId":server.source_plugin_id,
            "scope":match server.source.as_str() {"builtin"=>"builtin", "plugin"=>"plugin_overlay", "project"=>"project", _=>"user_global"},
            "readOnly":server.read_only,"conflict":server.conflict.is_some(),
        })).collect::<Vec<_>>();
        json!({"state":"available","configured":servers,"runSnapshot":self.run_servers,
            "absentFromRun":"connection_unknown"})
    }

    fn resources(&self) -> Value {
        let Some(runtime) = &self.runtime else {
            return json!({"state":"service_unavailable"});
        };
        match runtime.inspect_managed_resources() {
            Ok(items) => json!({"state":"available","scope":"managed_only","resources":items,
                "workspaceToolsEnabled":runtime.workspace_tools_enabled(),"verification":"metadata_only_no_execution_or_PATH"}),
            Err(_) => json!({"state":"read_failed"}),
        }
    }

    fn storage(&self) -> Value {
        let paths = crate::data_root::UserPaths::under(self.db.data_root());
        let mut categories = json!({});
        for (name, path) in [
            ("cache", paths.cache),
            ("attachments", paths.attachments),
            ("recordings", paths.recordings),
            ("toolResults", paths.tool_results),
            ("plugins", paths.plugin_state_root),
            ("skills", paths.skills),
            ("database", paths.database),
            ("runtimeLogs", paths.runtime_logs),
        ] {
            if let Ok(relative) = path.strip_prefix(self.db.data_root()) {
                categories[name] = inspect_storage(self.db.data_root(), relative);
            }
        }
        categories["managedRuntimes"] = self
            .runtime
            .as_ref()
            .map(|r| r.inspect_managed_storage())
            .unwrap_or_else(|| json!({"state":"service_unavailable"}));
        json!({"scope":"selected_app_categories","categories":categories,
            "dataVolumeAvailableBytes":fs2::available_space(self.db.data_root()).ok()})
    }

    fn diagnosis(&self) -> Value {
        let servers = self.servers();
        let resources = self.resources();
        let config = &self.config["effectiveRun"];
        let affected = |items: &Value, key: &str, predicate: fn(&Value) -> bool| {
            items.as_array().map(|rows| {
                rows.iter()
                    .filter(|r| predicate(r))
                    .map(|r| r[key].clone())
                    .collect::<Vec<_>>()
            })
        };
        json!({"mode":"passive", "configuration":config["resolutionStatus"],"configurationLoadErrors":config["loadErrorCount"],
            "mcp":servers["state"],"mcpConflicts":affected(&servers["configured"],"name",|s|s["conflict"]==true),
            "mcpDegradedInRun":affected(&servers["runSnapshot"],"name",|s|s["status"]!="ready" || s["degraded"]==true),
            "managedResources":resources["state"], "incompleteResources":affected(&resources["resources"],"id",|r|r["state"]=="incomplete" && r["downloadActive"]!=true),
            "unknownResources":affected(&resources["resources"],"id",|r|r["state"]=="unknown"),
            "dataVolumeAvailableBytes":fs2::available_space(self.db.data_root()).ok(),
            "notChecked":["credentials","connectivity","executable_versions","integrity","system_PATH"]})
    }

    fn plan(&self, arguments: &Value) -> Value {
        let operation = arguments
            .get("operation")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim();
        let scope = arguments
            .get("scope")
            .and_then(Value::as_str)
            .unwrap_or("global");
        let allowed_operations = ["mcp", "config", "resource", "backup", "update", "diagnosis"];
        if operation.is_empty() {
            return json!({
                "state":"needs_clarification",
                "missing":["operation"],
                "allowedOperations":allowed_operations,
                "allowedScopes":["global","project"],
            });
        }
        if !allowed_operations.contains(&operation)
            || !["global", "project"].contains(&scope)
        {
            return json!({
                "state":"invalid",
                "allowedOperations":allowed_operations,
                "allowedScopes":["global","project"],
            });
        }
        let mut steps = vec![
            json!({"id":"inspect","state":"pending","kind":"dependency_check","retryable":true}),
            json!({"id":"snapshot","state":"pending","kind":"backup","retryable":false}),
            json!({"id":"apply","state":"pending","kind":operation,"retryable":true}),
            json!({"id":"verify","state":"pending","kind":"readback","retryable":true}),
            json!({"id":"rollback","state":"pending","kind":"restore_on_failure","retryable":true}),
        ];
        if operation == "diagnosis" {
            steps.remove(1);
            steps.pop();
        }
        let plan = json!({
            "state":"proposed",
            "plan_id":Uuid::new_v4().to_string(),
            "operation":operation,
            "scope":scope,
            "steps":steps,
            "supports":{"pause":"clarification_or_approval","cancel":true,"retry":true,"resume":true,"diff":true},
            "execution":"existing self-management tools must execute each step and report its state",
        });
        // The plan is part of the existing run ledger so it can be replayed
        // and correlated with later tool, approval and terminal events.
        let _ = RunStore::new(&self.db).append_event(
            &self.run_id,
            deepagent_core::clock::SystemClock.now().as_millis(),
            "planning",
            "proposed",
            "management_plan_proposed",
            &plan,
        );
        plan
    }

    fn query(&self, query: Query) -> Value {
        match query {
            Query::Status => {
                let run = &self.config["effectiveRun"];
                json!({"product":"DeepAgent Studio","coreVersion":env!("CARGO_PKG_VERSION"),
                    "os":std::env::consts::OS,"arch":std::env::consts::ARCH,"scope":"local_main_run",
                    "model":run["model"],"provider":run["provider"],"permissionProfile":run["permissionProfile"],
                    "sandboxBackend":run["sandboxBackend"],"mcpService":self.mcp.is_some(),"resourceService":self.runtime.is_some(),
                    "readOnlyQueries":QUERIES.iter().map(|q|q.1).collect::<Vec<_>>()})
            }
            Query::Capabilities => self.capabilities.clone(),
            Query::Config => {
                let mut config = self.config.clone();
                // The UI getter can seed defaults and access the secret store.
                // Project only identifiers from the existing read-only query.
                config["activeModelsNow"] = self
                    .db
                    .active_harness_models()
                    .map(|rows| {
                        Value::Array(
                            rows.into_iter()
                                .map(|(provider, model)| {
                                    json!({
                                        "provider":provider.id, "model":model.model_name,
                                    })
                                })
                                .collect(),
                        )
                    })
                    .unwrap_or(Value::Null);
                config["managedSettings"] =
                    self.settings.management_config().unwrap_or(Value::Null);
                config
            }
            Query::Mcp => self.servers(),
            Query::Resources => self.resources(),
            Query::Diagnosis => self.diagnosis(),
            Query::Storage => self.storage(),
            Query::Plan => self.plan(&json!({})),
        }
    }
}

struct SelfTool {
    inspection: Inspection,
    query: Query,
    name: &'static str,
    description: &'static str,
}

#[async_trait::async_trait]
impl Tool for SelfTool {
    fn descriptor(&self) -> ToolDescriptor {
        let parameters = if self.query == Query::Plan {
            json!({
                "type":"object",
                "additionalProperties":false,
                "properties":{
                    "operation":{"type":"string","enum":["mcp","config","resource","backup","update","diagnosis"]},
                    "scope":{"type":"string","enum":["global","project"],"default":"global"}
                }
            })
        } else {
            json!({"type":"object","properties":{},"additionalProperties":false})
        };
        ToolDescriptor {
            name: self.name.into(),
            description: self.description.into(),
            parameters,
            risk: RiskLevel::Safe,
            required_permissions: PermissionSet::read_only(),
        }
    }
    async fn invoke(&self, arguments: Value) -> Result<ToolOutput> {
        if self.query == Query::Plan {
            let valid = arguments.as_object().is_some_and(|object| {
                object.len() <= 2
                    && object
                        .keys()
                        .all(|key| key == "operation" || key == "scope")
            });
            if !valid {
                return Ok(ToolOutput::failure(
                    "self_management_plan accepts operation and optional scope",
                ));
            }
            let state = self.inspection.0.clone();
            return tokio::task::spawn_blocking(move || {
                state
                    .get()
                    .map(|s| ToolOutput::success(s.plan(&arguments)))
                    .ok_or_else(|| CoreError::invalid("inspection not bound"))
            })
            .await
            .map_err(|_| CoreError::other("management plan failed"))?;
        }
        if !arguments.as_object().is_some_and(|o| o.is_empty()) {
            return Ok(ToolOutput::failure(
                "self-management queries accept no arguments",
            ));
        }
        let state = self.inspection.0.clone();
        let query = self.query;
        tokio::task::spawn_blocking(move || {
            state
                .get()
                .map(|s| ToolOutput::success(s.query(query)))
                .ok_or_else(|| CoreError::invalid("inspection not bound"))
        })
        .await
        .map_err(|_| CoreError::other("inspection failed"))?
    }
    fn should_defer(&self) -> bool {
        !self.always_load()
    }
    fn always_load(&self) -> bool {
        matches!(self.query, Query::Status | Query::Plan)
    }
    fn discovery_source(&self) -> Option<&str> {
        Some("self_management / DeepAgent Studio 系统管理")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::run_assembler::{HarnessRunOverrides, PreparedChatContents};
    use crate::{ChatService, MemorySecretStore, SettingsService};
    use deepagent_core::clock::SystemClock;
    use deepagent_models::transport::MockTransport;
    use deepagent_persistence::Database;

    #[test]
    fn management_plan_requires_clarification_and_describes_recovery_steps() {
        let db = Arc::new(Database::open_in_memory().unwrap());
        let session_id = deepagent_session::Session::create(&db, &SystemClock, None)
            .unwrap()
            .id()
            .to_string();
        RunStore::new(&db).create("plan-run", &session_id, None, 1).unwrap();
        let state = State {
            db: db.clone(),
            run_id: "plan-run".into(),
            settings: Arc::new(SettingsService::new(
                Arc::new(Database::open_in_memory().unwrap()),
                Arc::new(MockTransport::with_get_json("{}")),
                Arc::new(MemorySecretStore::new()),
            )),
            config: json!({}),
            capabilities: json!({}),
            mcp: None,
            project_mcp: None,
            plugins: None,
            run_servers: Vec::new(),
            runtime: None,
        };
        assert_eq!(state.plan(&json!({}))["state"], "needs_clarification");
        let plan = state.plan(&json!({"operation":"config","scope":"global"}));
        assert_eq!(plan["state"], "proposed");
        assert_eq!(plan["steps"][0]["kind"], "dependency_check");
        assert_eq!(plan["steps"][1]["kind"], "backup");
        assert_eq!(plan["steps"][4]["kind"], "restore_on_failure");
        assert_eq!(plan["supports"]["resume"], true);
        let events = RunStore::new(&db).events_after("plan-run", None).unwrap();
        assert_eq!(
            events
                .iter()
                .filter(|event| event.event_type == "management_plan_proposed")
                .count(),
            1
        );
    }

    #[tokio::test]
    async fn main_only_queries_require_read_permission_and_reject_extra_input() {
        let workspace = tempfile::tempdir().unwrap();
        let project_settings = workspace.path().join(".deepagent");
        std::fs::create_dir(&project_settings).unwrap();
        std::fs::write(
            project_settings.join("settings.local.json"),
            r#"{"sandboxMode":"read_only","PRIVATE_KEY":"PRIVATE_VALUE"}"#,
        )
        .unwrap();
        let db = Arc::new(Database::open_in_memory().unwrap());
        let transport = Arc::new(MockTransport::with_get_json("{}"));
        let settings = Arc::new(SettingsService::new(
            db.clone(),
            transport.clone(),
            Arc::new(MemorySecretStore::new()),
        ));
        settings.set_workspace_tools_enabled(false).unwrap();
        let session = deepagent_session::Session::create(&db, &SystemClock, None)
            .unwrap()
            .id()
            .to_string();
        let chat = ChatService::new(db, settings.clone(), transport, workspace.path());
        let prepared = chat
            .run_assembler()
            .prepare_chat_run(
                "inspection-test",
                &session,
                HarnessRunOverrides::default(),
                None,
                None,
            )
            .unwrap();
        let PreparedChatContents::Model(run) = prepared.contents else {
            panic!("expected model run")
        };
        let registry = &run.tools.tools.toolset.registry;
        let read = PermissionSet::read_only();
        for (_, name, _) in QUERIES {
            assert!(run.tools.tools.sub_registry.get(name).is_none());
            assert!(registry.check(name, &PermissionSet::empty(), true).is_err());
            assert!(registry.check(name, &read, false).is_ok());
            assert!(registry
                .validate_invocation(name, json!({"path":"../outside","action":"install"}))
                .is_err());
        }
        settings.set_workspace_tools_enabled(true).unwrap();
        let inspect = |name| registry.invoke(name, json!({}), &read, false);
        let config = inspect("self_config_get").await.unwrap().value;
        assert_eq!(config["globalPreferences"]["workspaceToolsEnabled"], false);
        assert_eq!(
            config["effectiveRun"]["permissionProfile"]["approvalPolicy"],
            run.environment.configuration.snapshot["permissionProfile"]["approvalPolicy"]
        );
        assert!(config["effectiveRun"].get("inputHash").is_none());
        assert!(config["effectiveRun"]["sources"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| {
                s["scope"] == "ProjectLocal" && s["declaredFields"] == json!(["sandboxMode"])
            }));
        assert!(!config.to_string().contains("PRIVATE_"));
        for name in ["self_resource_list", "self_mcp_list"] {
            assert_eq!(
                inspect(name).await.unwrap().value["state"],
                "service_unavailable"
            );
        }
        assert!(Inspection::for_local_run(Some("remote"), None).is_none());
        assert!(
            Inspection::for_local_run(None, Some(SandboxBackendKind::WindowsSandbox)).is_none()
        );
    }

    #[test]
    fn mcp_inventory_preserves_origins_and_conflicts_without_raw_configuration() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(
            root.path().join(".mcp.json"),
            r#"{"mcpServers":{"builtin":{"command":"PRIVATE_CMD"}}}"#,
        )
        .unwrap();
        let db = Arc::new(Database::open_in_memory().unwrap());
        let service = Arc::new(
            McpService::new(db.clone()).with_builtin_mcp(root.path().into(), root.path().into()),
        );
        let settings = Arc::new(SettingsService::new(
            db.clone(),
            Arc::new(MockTransport::with_get_json("{}")),
            Arc::new(MemorySecretStore::new()),
        ));
        service.upsert(serde_json::from_value(json!({"name":"overlap","transport":"stdio","enabled":false,
            "command":"PRIVATE_CMD","args":["PRIVATE_ARG"],"env":{"TOKEN":"PRIVATE_ENV"},"cwd":"PRIVATE_CWD"})).unwrap()).unwrap();
        let plugins = PluginRuntimeProjection {
            mcp_config: deepagent_mcp::McpConfig::parse(
                r#"{"mcpServers":{"overlap":{"command":"PRIVATE_PLUGIN"}}}"#,
            )
            .unwrap(),
            ..Default::default()
        };
        let state = State {
            db,
            run_id: "server-run".into(),
            settings,
            config: Value::Null,
            capabilities: Value::Null,
            mcp: Some(service),
            project_mcp: None,
            plugins: Some(Arc::new(plugins)),
            runtime: None,
            run_servers: vec![json!({"name":"previous","status":"recovering"})],
        };
        let output = state.servers();
        assert!(!output.to_string().contains("PRIVATE"));
        assert_eq!(output["configured"][0]["enabled"], false);
        assert_eq!(output["configured"][1]["scope"], "plugin_overlay");
        assert_eq!(output["configured"][1]["conflict"], true);
        assert_eq!(output["configured"][2]["scope"], "builtin");
        assert_eq!(state.diagnosis()["mcpDegradedInRun"], json!(["previous"]));
    }
}
