//! Host-owned read-only views. Admission binds metadata once. Only an explicit
//! tool invocation reads live inventory, and no tool accepts paths or commands.
use super::management_plan;
use super::{prepared_chat::PreparedChatEnvironment, RunAssembler};
use crate::knowledge_service::{KnowledgeDraftDto, KnowledgeService};
use crate::plugin_runtime::PluginRuntimeProjection;
use crate::runtime_service::inspection::inspect_storage;
use crate::tool_runtime::MainRunToolset;
use crate::{McpService, RuntimeService, SandboxBackendKind, SettingsService};
use deepagent_core::clock::Clock;
use deepagent_core::error::{CoreError, Result};
use deepagent_persistence::run_store::RunStore;
use deepagent_tools::{
    PermissionSet, RiskLevel, Tool, ToolDescriptor, ToolExecutionContext, ToolOutput, ToolRegistry,
};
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
    Control,
}

const QUERIES: [(Query, &str, &str); 9] = [
    (Query::Status,"self_status", "查询 DeepAgent Studio 自身系统状态、当前模型和权限。For read-only details use self_config_get, self_mcp_list, self_resource_list, self_diagnosis_run, self_storage_inspect or self_capabilities. If hidden, use tool_search with select:<tool name>. For MCP 安装、配置、更新、删除、连接测试 use self_mcp_search and self_mcp_resolve, then the returned action. For 系统更新 use self_update_check, self_update_download and self_update_install separately. For 配置变更 use self_config_set, self_config_export, self_config_import and self_config_reset. For 资源变更 use self_resource_install, self_resource_uninstall and self_resource_repair. For 本机备份恢复 use self_backup_list, self_backup_create, self_backup_validate, self_backup_restore. Never infer installation or changes from a query or use shell as a fallback."),
    (Query::Capabilities,"self_capabilities", "查看本轮可发现的工具与自管理能力。List run tools and read-only management capabilities. Visibility does not authorize execution."),
    (Query::Config,"self_config_get", "查询系统设置、全局偏好、当前生效配置、来源和作用域。Read effective model, permissions, sandbox and tool search settings."),
    (Query::Mcp,"self_mcp_list", "列出 MCP 服务、启用状态、来源、冲突及本轮连接状态。List configured MCP servers and run snapshot without connecting."),
    (Query::Resources,"self_resource_list", "查询托管资源、工作区工具、Node.js、Python、模型、驱动和下载状态。List managed resources. Presence does not verify usability or system PATH."),
    (Query::Diagnosis,"self_diagnosis_run", "系统诊断、排障。Passive checks for settings, MCP, storage and incomplete resources. No repairs, network or binary probes."),
    (Query::Storage,"self_storage_inspect", "查看应用存储、运行时、缓存、附件占用和磁盘可用空间。Inspect storage usage in bytes. No cleanup."),
    (Query::Plan,"self_management_plan", "为系统管理任务生成可恢复的多步骤计划。只读规划，不执行变更。缺少目标时返回需要澄清的字段。"),
    (Query::Control,"self_management_control", "推进已批准的系统管理计划。支持审批、步骤回读、暂停、恢复、取消、重试和回滚，所有状态写入当前 run_events。"),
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
    knowledge: Option<Arc<KnowledgeService>>,
    registry: ToolRegistry,
}

impl Inspection {
    pub(super) fn for_local_run(
        mode: Option<&str>,
        backend: Option<SandboxBackendKind>,
    ) -> Option<Self> {
        // Like other host metadata, this does not need a local shell. Never
        // substitute the host for a remote project or a separate Windows VM.
        (mode != Some("remote") && backend != Some(SandboxBackendKind::WindowsMxc))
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
                knowledge: host.knowledge.clone(),
                registry: tools.registry.clone(),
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
        let scope = arguments.get("scope").and_then(Value::as_str);
        let request = arguments
            .get("request")
            .cloned()
            .unwrap_or_else(|| json!({}));
        let allowed_operations = management_plan::allowed_operations();
        if operation.is_empty() {
            return json!({
                "state":"needs_clarification",
                "missing":["operation"],
                "allowedOperations":allowed_operations,
                "allowedScopes":management_plan::allowed_scopes(),
            });
        }
        let related_memories = self
            .knowledge
            .as_ref()
            .map(|knowledge| {
                let query = format!("{} {}", operation, scope.unwrap_or("global"));
                knowledge
                    .search(&query, Some("memory"), 5)
                    .into_iter()
                    .map(|hit| {
                        json!({
                            "id": hit.id,
                            "title": hit.title,
                            "scope": hit.scope,
                            "score": hit.score,
                            "excerpt": hit.excerpt,
                        })
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let plan = match management_plan::build_plan_with_request(
            operation,
            scope,
            Uuid::new_v4().to_string(),
            related_memories.clone(),
            request,
        ) {
            Ok(plan) => plan,
            Err(_) => {
                return json!({
                    "state":"invalid",
                    "allowedOperations":allowed_operations,
                    "allowedScopes":management_plan::allowed_scopes(),
                });
            }
        };
        let value = management_plan::plan_to_value(&plan, related_memories);
        if operation == "diagnosis" {
            let mut value = value;
            value["state"] = json!("proposed");
            let _ = RunStore::new(&self.db).append_event(
                &self.run_id,
                deepagent_core::clock::SystemClock.now().as_millis(),
                "planning",
                "proposed",
                "management_plan_proposed",
                &value,
            );
            return value;
        }
        if plan.scope.label().is_empty() {
            return json!({
                "state":"invalid",
                "allowedOperations":allowed_operations,
                "allowedScopes":management_plan::allowed_scopes(),
            });
        }
        let value = value;
        // The plan is part of the existing run ledger so it can be replayed
        // and correlated with later tool, approval and terminal events.
        let _ = RunStore::new(&self.db).append_event(
            &self.run_id,
            deepagent_core::clock::SystemClock.now().as_millis(),
            "planning",
            "proposed",
            "management_plan_proposed",
            &value,
        );
        value
    }

    fn append_transition(&self, plan: &management_plan::ManagementPlan) -> Result<Value> {
        let value = management_plan::plan_to_value(plan, Vec::new());
        RunStore::new(&self.db).append_event(
            &self.run_id,
            deepagent_core::clock::SystemClock.now().as_millis(),
            "management",
            plan.state.label(),
            "management_plan_transition",
            &value,
        )?;
        Ok(value)
    }

    fn scope_argument(scope: &management_plan::ManagementScope) -> Option<Value> {
        match scope {
            management_plan::ManagementScope::Project => Some(json!("project")),
            management_plan::ManagementScope::Global => Some(json!("global")),
            _ => Some(json!("global")),
        }
    }

    fn invocation_for_step(
        &self,
        plan: &management_plan::ManagementPlan,
        step_id: &str,
    ) -> Result<Option<(String, Value)>> {
        let request = plan.request.as_object();
        let request_tool = request
            .and_then(|object| object.get("tool"))
            .and_then(Value::as_str);
        let request_arguments = request
            .and_then(|object| object.get("arguments"))
            .cloned()
            .filter(Value::is_object)
            .or_else(|| {
                request.map(|object| {
                    Value::Object(
                        object
                            .iter()
                            .filter(|(key, _)| key.as_str() != "tool")
                            .map(|(key, value)| (key.clone(), value.clone()))
                            .collect(),
                    )
                })
            })
            .unwrap_or_else(|| json!({}));

        let read_tool = match plan.operation.as_str() {
            "config" => "self_config_get",
            "mcp" => "self_mcp_list",
            "resource" => "self_resource_list",
            "backup" => "self_backup_list",
            "update" => "self_update_check",
            "diagnosis" => "self_diagnosis_run",
            _ => return Err(CoreError::invalid("unsupported management operation")),
        };
        match step_id {
            "inspect" | "verify" => {
                if step_id == "verify" && plan.operation == "mcp" {
                    let name = request
                        .and_then(|object| object.get("name"))
                        .and_then(Value::as_str)
                        .ok_or_else(|| {
                            CoreError::invalid("MCP plan requires request.name for verification")
                        })?;
                    return Ok(Some(("self_mcp_inspect".into(), json!({"name":name}))));
                }
                Ok(Some((read_tool.into(), json!({}))))
            }
            "snapshot" => {
                let Some(scope) = Self::scope_argument(&plan.scope) else {
                    return Ok(None);
                };
                Ok(Some(("self_backup_create".into(), json!({"scope":scope}))))
            }
            "apply" => {
                if plan.operation == "backup" && request_tool.is_none() {
                    return Ok(None);
                }
                let tool = request_tool
                    .map(ToOwned::to_owned)
                    .or_else(|| match plan.operation.as_str() {
                        "config" if request.and_then(|object| object.get("config")).is_some() => {
                            Some("self_config_set".into())
                        }
                        "resource"
                            if request
                                .and_then(|object| object.get("resource_id"))
                                .is_some() =>
                        {
                            Some("self_resource_install".into())
                        }
                        "update" => Some("self_update_check".into()),
                        "diagnosis" => Some("self_diagnosis_run".into()),
                        _ => None,
                    })
                    .ok_or_else(|| {
                        CoreError::invalid(
                            "management plan request must specify a tool or operation parameters",
                        )
                    })?;
                let allowed = match plan.operation.as_str() {
                    "mcp" => [
                        "self_mcp_search",
                        "self_mcp_resolve",
                        "self_mcp_add",
                        "self_mcp_update",
                        "self_mcp_remove",
                        "self_mcp_test",
                    ]
                    .contains(&tool.as_str()),
                    "config" => [
                        "self_config_set",
                        "self_config_import",
                        "self_config_reset",
                        "self_config_export",
                    ]
                    .contains(&tool.as_str()),
                    "resource" => [
                        "self_resource_install",
                        "self_resource_uninstall",
                        "self_resource_repair",
                    ]
                    .contains(&tool.as_str()),
                    "backup" => [
                        "self_backup_create",
                        "self_backup_validate",
                        "self_backup_restore",
                    ]
                    .contains(&tool.as_str()),
                    "update" => [
                        "self_update_check",
                        "self_update_download",
                        "self_update_install",
                    ]
                    .contains(&tool.as_str()),
                    "diagnosis" => tool == "self_diagnosis_run",
                    _ => false,
                };
                if !allowed {
                    return Err(CoreError::invalid(
                        "management plan tool does not match operation",
                    ));
                }
                Ok(Some((tool, request_arguments)))
            }
            "memory" => Ok(None),
            "rollback" => {
                let Some(backup_id) = &plan.checkpoint_id else {
                    return Ok(None);
                };
                Ok(Some((
                    "self_backup_restore".into(),
                    json!({"backup_id":backup_id, "scope":"global"}),
                )))
            }
            _ => Err(CoreError::invalid("unknown management step")),
        }
    }

    async fn invoke_plan_tool(&self, name: &str, arguments: Value) -> Result<ToolOutput> {
        let context = ToolExecutionContext::default().with_internal_approval(true);
        self.registry
            .invoke_with_context(name, arguments, &PermissionSet::developer(), true, context)
            .await
    }

    async fn execute_plan(&self, mut plan: management_plan::ManagementPlan) -> Result<Value> {
        if plan.state != management_plan::ManagementState::Running {
            return Err(CoreError::invalid(
                "management plan must be approved and running before execute",
            ));
        }
        let ordered_steps = plan
            .steps
            .iter()
            .map(|step| step.id.clone())
            .collect::<Vec<_>>();
        for step_id in ordered_steps {
            let state = plan
                .steps
                .iter()
                .find(|step| step.id == step_id)
                .map(|step| step.state.as_str())
                .unwrap_or("unknown");
            if matches!(state, "succeeded" | "skipped") {
                continue;
            }
            management_plan::mark_running(&mut plan, &step_id)?;
            self.append_transition(&plan)?;
            let invocation = self.invocation_for_step(&plan, &step_id)?;
            let outcome = if let Some((tool, arguments)) = invocation {
                let output = self.invoke_plan_tool(&tool, arguments).await?;
                plan.outputs.push(json!({
                    "stepId":step_id,
                    "tool":tool,
                    "ok":output.ok,
                    "value":deepagent_core::redaction::scrub_secrets_value(output.value.clone())
                }));
                if step_id == "snapshot" && output.ok {
                    plan.checkpoint_id = output.value["backup"]["backup_id"]
                        .as_str()
                        .map(ToOwned::to_owned);
                }
                output
            } else {
                ToolOutput::success(json!({"state":"skipped"}))
            };
            if !outcome.ok {
                let error = outcome.value["error"]
                    .as_str()
                    .unwrap_or("management tool failed");
                management_plan::mark_step_failed(&mut plan, &step_id, error)?;
                self.append_transition(&plan)?;
                if plan.checkpoint_id.is_some() {
                    if let Some((tool, arguments)) = self.invocation_for_step(&plan, "rollback")? {
                        if self.invoke_plan_tool(&tool, arguments).await?.ok {
                            management_plan::rollback(&mut plan)?;
                            self.append_transition(&plan)?;
                        }
                    }
                }
                return Ok(json!({
                    "state":plan.state.label(),
                    "plan":management_plan::plan_to_value(&plan, Vec::new()),
                    "replayedFrom":"run_events"
                }));
            }
            let before = (step_id == "inspect").then(|| outcome.value.clone());
            let after = (step_id == "verify").then(|| outcome.value.clone());
            management_plan::mark_step_succeeded(&mut plan, &step_id, before, after)?;
            self.append_transition(&plan)?;
        }
        if plan.state != management_plan::ManagementState::Succeeded {
            return Ok(json!({
                "state":"updated",
                "plan":management_plan::plan_to_value(&plan, Vec::new()),
                "replayedFrom":"run_events"
            }));
        }
        let draft =
            management_plan::memory_candidate(&plan, "管理计划已完成并通过回读验证", true, None)
                .and_then(|candidate| {
                    self.knowledge.as_ref().and_then(|knowledge| {
                        knowledge
                            .save_draft(KnowledgeDraftDto {
                                title: candidate.title,
                                body: candidate.body,
                                kind: Some("memory".into()),
                                tags: candidate.tags,
                                scope: Some(candidate.scope),
                                source_session: None,
                                tier: Some(candidate.tier),
                                importance: Some(candidate.importance),
                            })
                            .ok()
                            .and_then(|draft| serde_json::to_value(draft).ok())
                    })
                });
        if let Some(draft) = &draft {
            let _ = RunStore::new(&self.db).append_event(
                &self.run_id,
                deepagent_core::clock::SystemClock.now().as_millis(),
                "management",
                "draft",
                "management_memory_draft",
                draft,
            );
        }
        Ok(json!({
            "state":"succeeded",
            "plan":management_plan::plan_to_value(&plan, Vec::new()),
            "memoryDraft":draft,
            "replayedFrom":"run_events"
        }))
    }

    async fn control(&self, arguments: &Value) -> Result<Value> {
        let plan_id = arguments
            .get("plan_id")
            .and_then(Value::as_str)
            .filter(|id| !id.trim().is_empty())
            .ok_or_else(|| CoreError::invalid("plan_id is required"))?;
        let action = arguments
            .get("action")
            .and_then(Value::as_str)
            .ok_or_else(|| CoreError::invalid("action is required"))?;
        let events = RunStore::new(&self.db).events_after(&self.run_id, None)?;
        let mut latest = None;
        for event in events.iter().rev().filter(|event| {
            matches!(
                event.event_type.as_str(),
                "management_plan_proposed" | "management_plan_transition"
            )
        }) {
            if event.data.get("plan_id").and_then(Value::as_str) == Some(plan_id) {
                latest = Some(management_plan::plan_from_value(&event.data)?);
                break;
            }
        }
        let latest =
            latest.ok_or_else(|| CoreError::invalid("management plan not found in this run"))?;
        let mut plan = latest;
        if action == "status" {
            tracing::info!(
                plan_id = %plan.plan_id,
                state = plan.state.label(),
                "self-management plan status replayed"
            );
            return Ok(json!({
                "state":"unchanged",
                "plan":management_plan::plan_to_value(&plan, Vec::new()),
                "replayedFrom":"run_events"
            }));
        }
        if action == "execute" {
            return self.execute_plan(plan).await;
        }
        match action {
            "approve" | "start" => {
                management_plan::transition(&mut plan, management_plan::ManagementState::Running)?
            }
            "start_step" => management_plan::mark_running(
                &mut plan,
                arguments
                    .get("step_id")
                    .and_then(Value::as_str)
                    .ok_or_else(|| CoreError::invalid("step_id is required"))?,
            )?,
            "step_succeeded" => management_plan::mark_step_succeeded(
                &mut plan,
                arguments
                    .get("step_id")
                    .and_then(Value::as_str)
                    .ok_or_else(|| CoreError::invalid("step_id is required"))?,
                arguments.get("before").cloned(),
                arguments.get("after").cloned(),
            )?,
            "step_failed" => management_plan::mark_step_failed(
                &mut plan,
                arguments
                    .get("step_id")
                    .and_then(Value::as_str)
                    .ok_or_else(|| CoreError::invalid("step_id is required"))?,
                arguments
                    .get("error")
                    .and_then(Value::as_str)
                    .ok_or_else(|| CoreError::invalid("error is required"))?,
            )?,
            "pause" => management_plan::pause(&mut plan)?,
            "resume" => management_plan::resume(&mut plan)?,
            "cancel" => management_plan::cancel(&mut plan)?,
            "retry" => management_plan::retry(&mut plan)?,
            "rollback" => management_plan::rollback(&mut plan)?,
            _ => return Err(CoreError::invalid("unsupported management control action")),
        }
        tracing::info!(
            plan_id = %plan.plan_id,
            action,
            state = plan.state.label(),
            current_step = ?plan.current_step,
            "self-management plan transition"
        );
        let value = management_plan::plan_to_value(&plan, Vec::new());
        RunStore::new(&self.db).append_event(
            &self.run_id,
            deepagent_core::clock::SystemClock.now().as_millis(),
            "management",
            plan.state.label(),
            "management_plan_transition",
            &value,
        )?;

        let memory_draft = if matches!(
            plan.state,
            management_plan::ManagementState::Succeeded
                | management_plan::ManagementState::Failed
                | management_plan::ManagementState::RolledBack
        ) {
            management_plan::memory_candidate(
                &plan,
                arguments
                    .get("outcome")
                    .and_then(Value::as_str)
                    .unwrap_or(plan.error.as_deref().unwrap_or("management plan completed")),
                arguments
                    .get("verified")
                    .and_then(Value::as_bool)
                    .unwrap_or(plan.state == management_plan::ManagementState::Succeeded),
                plan.error.as_deref(),
            )
            .and_then(|candidate| {
                self.knowledge.as_ref().and_then(|knowledge| {
                    knowledge
                        .save_draft(KnowledgeDraftDto {
                            title: candidate.title,
                            body: candidate.body,
                            kind: Some("memory".into()),
                            tags: candidate.tags,
                            scope: Some(candidate.scope),
                            source_session: None,
                            tier: Some(candidate.tier),
                            importance: Some(candidate.importance),
                        })
                        .ok()
                        .and_then(|draft| serde_json::to_value(draft).ok())
                })
            })
        } else {
            None
        };
        if let Some(draft) = &memory_draft {
            let _ = RunStore::new(&self.db).append_event(
                &self.run_id,
                deepagent_core::clock::SystemClock.now().as_millis(),
                "management",
                "draft",
                "management_memory_draft",
                draft,
            );
        }
        Ok(json!({
            "state":"updated",
            "plan":value,
            "memoryDraft":memory_draft,
            "replayedFrom":"run_events"
        }))
    }

    fn query(&self, query: Query) -> Value {
        match query {
            Query::Status => {
                let run = &self.config["effectiveRun"];
                json!({"product":"DeepAgent Studio","coreVersion":env!("CARGO_PKG_VERSION"),
                    "os":std::env::consts::OS,"arch":std::env::consts::ARCH,"scope":"local_main_run",
                    "model":run["model"],"provider":run["provider"],"permissionProfile":run["permissionProfile"],
                    "sandboxBackend":run["sandboxBackend"],"mcpService":self.mcp.is_some(),"resourceService":self.runtime.is_some(),
                    "readOnlyQueries":QUERIES.iter().filter(|q| q.0 != Query::Control).map(|q|q.1).collect::<Vec<_>>(),
                    "managementControls":["self_management_control"]})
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
            Query::Control => {
                json!({"state":"requires_arguments","actions":["status","approve","start_step","step_succeeded","step_failed","pause","resume","cancel","retry","rollback"]})
            }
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
                    "scope":{
                        "type":"string",
                        "default":"global",
                        "description":"global、project、all_projects、system、resource:<id> 或 projects:<id1,id2>"
                    },
                    "request":{"type":"object","description":"操作目标和参数，必须使用已注册自管理工具的字段"}
                }
            })
        } else if self.query == Query::Control {
            json!({
                "type":"object",
                "additionalProperties":false,
                "required":["plan_id","action"],
                "properties":{
                    "plan_id":{"type":"string","minLength":1},
                    "action":{"type":"string","enum":["status","approve","start","execute","start_step","step_succeeded","step_failed","pause","resume","cancel","retry","rollback"]},
                    "step_id":{"type":"string"},
                    "before":{"type":"object"},
                    "after":{"type":"object"},
                    "error":{"type":"string"},
                    "outcome":{"type":"string"},
                    "verified":{"type":"boolean"},
                    "tool":{"type":"string"},
                    "arguments":{"type":"object"}
                }
            })
        } else {
            json!({"type":"object","properties":{},"additionalProperties":false})
        };
        let mut required_permissions = PermissionSet::read_only();
        let risk = if self.query == Query::Control {
            required_permissions =
                required_permissions.with(deepagent_tools::Permission::WorkspaceWrite);
            RiskLevel::High
        } else {
            RiskLevel::Safe
        };
        ToolDescriptor {
            name: self.name.into(),
            description: self.description.into(),
            parameters,
            risk,
            required_permissions,
        }
    }
    async fn invoke(&self, arguments: Value) -> Result<ToolOutput> {
        if self.query == Query::Plan {
            let valid = arguments.as_object().is_some_and(|object| {
                object.len() <= 3
                    && object
                        .keys()
                        .all(|key| key == "operation" || key == "scope" || key == "request")
                    && object
                        .get("request")
                        .is_none_or(|request| request.is_object())
            });
            if !valid {
                return Ok(ToolOutput::failure(
                    "self_management_plan accepts operation, optional scope and request",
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
        if self.query == Query::Control {
            let valid = arguments.as_object().is_some_and(|object| {
                object.keys().all(|key| {
                    matches!(
                        key.as_str(),
                        "plan_id"
                            | "action"
                            | "tool"
                            | "arguments"
                            | "step_id"
                            | "before"
                            | "after"
                            | "error"
                            | "outcome"
                            | "verified"
                    )
                })
            });
            if !valid {
                return Ok(ToolOutput::failure(
                    "self_management_control received unsupported fields",
                ));
            }
            let state = self.inspection.0.clone();
            let inspection = state
                .get()
                .ok_or_else(|| CoreError::invalid("inspection not bound"))?;
            return inspection
                .control(&arguments)
                .await
                .map(ToolOutput::success);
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
        matches!(self.query, Query::Status | Query::Plan | Query::Control)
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
    use async_trait::async_trait;
    use deepagent_core::clock::SystemClock;
    use deepagent_models::transport::MockTransport;
    use deepagent_persistence::Database;

    struct PlanFixtureTool {
        name: &'static str,
        value: Value,
    }

    #[async_trait]
    impl Tool for PlanFixtureTool {
        fn descriptor(&self) -> ToolDescriptor {
            ToolDescriptor {
                name: self.name.into(),
                description: "management plan fixture".into(),
                parameters: json!({
                    "type":"object",
                    "additionalProperties":true
                }),
                risk: RiskLevel::Safe,
                required_permissions: PermissionSet::read_only(),
            }
        }

        async fn invoke(&self, _arguments: Value) -> Result<ToolOutput> {
            Ok(ToolOutput::success(self.value.clone()))
        }
    }

    #[test]
    fn management_plan_requires_clarification_and_describes_recovery_steps() {
        let db = Arc::new(Database::open_in_memory().unwrap());
        let session_id = deepagent_session::Session::create(&db, &SystemClock, None)
            .unwrap()
            .id()
            .to_string();
        RunStore::new(&db)
            .create("plan-run", &session_id, None, 1)
            .unwrap();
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
            knowledge: None,
            registry: ToolRegistry::new(),
        };
        assert_eq!(state.plan(&json!({}))["state"], "needs_clarification");
        let plan = state.plan(&json!({"operation":"config","scope":"global"}));
        assert_eq!(plan["state"], "proposed");
        assert_eq!(plan["steps"][0]["kind"], "dependency_check");
        assert_eq!(plan["steps"][1]["kind"], "backup");
        assert_eq!(plan["steps"][4]["kind"], "restore_on_failure");
        assert_eq!(plan["supports"]["resume"], true);
        assert_eq!(plan["version"], 2);
        assert_eq!(plan["steps"][5]["kind"], "memory_candidate");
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
    async fn management_control_replays_plan_and_persists_transition() {
        let db = Arc::new(Database::open_in_memory().unwrap());
        let session_id = deepagent_session::Session::create(&db, &SystemClock, None)
            .unwrap()
            .id()
            .to_string();
        RunStore::new(&db)
            .create("control-run", &session_id, None, 1)
            .unwrap();
        let settings = Arc::new(SettingsService::new(
            db.clone(),
            Arc::new(MockTransport::with_get_json("{}")),
            Arc::new(MemorySecretStore::new()),
        ));
        let state = State {
            db: db.clone(),
            run_id: "control-run".into(),
            settings,
            config: json!({}),
            capabilities: json!({}),
            mcp: None,
            project_mcp: None,
            plugins: None,
            run_servers: Vec::new(),
            runtime: None,
            knowledge: None,
            registry: ToolRegistry::new(),
        };
        let proposed = state.plan(&json!({"operation":"config","scope":"global"}));
        let result = state
            .control(&json!({
                "plan_id": proposed["plan_id"],
                "action": "start_step",
                "step_id": "inspect"
            }))
            .await
            .unwrap();
        assert_eq!(result["plan"]["state"], "running");
        assert_eq!(result["plan"]["currentStep"], "inspect");
        let events = RunStore::new(&db)
            .events_after("control-run", None)
            .unwrap();
        assert!(events
            .iter()
            .any(|event| event.event_type == "management_plan_transition"));
    }

    #[tokio::test]
    async fn management_control_executes_registered_tools_and_reaches_memory_step() {
        let db = Arc::new(Database::open_in_memory().unwrap());
        let session_id = deepagent_session::Session::create(&db, &SystemClock, None)
            .unwrap()
            .id()
            .to_string();
        RunStore::new(&db)
            .create("execute-run", &session_id, None, 1)
            .unwrap();
        let settings = Arc::new(SettingsService::new(
            db.clone(),
            Arc::new(MockTransport::with_get_json("{}")),
            Arc::new(MemorySecretStore::new()),
        ));
        let mut registry = ToolRegistry::new();
        for (name, value) in [
            ("self_config_get", json!({"language":"zh"})),
            (
                "self_backup_create",
                json!({"backup":{"backup_id":"fixture-backup"}}),
            ),
            (
                "self_config_set",
                json!({"state":"updated","verified":true}),
            ),
        ] {
            registry
                .register(Arc::new(PlanFixtureTool { name, value }))
                .unwrap();
        }
        let state = State {
            db: db.clone(),
            run_id: "execute-run".into(),
            settings,
            config: json!({}),
            capabilities: json!({}),
            mcp: None,
            project_mcp: None,
            plugins: None,
            run_servers: Vec::new(),
            runtime: None,
            knowledge: None,
            registry,
        };
        let proposed = state.plan(&json!({
            "operation":"config",
            "scope":"global",
            "request":{
                "tool":"self_config_set",
                "arguments":{"config":{"language":"zh"}}
            }
        }));
        state
            .control(&json!({
                "plan_id": proposed["plan_id"],
                "action":"approve"
            }))
            .await
            .unwrap();
        let result = state
            .control(&json!({
                "plan_id": proposed["plan_id"],
                "action":"execute"
            }))
            .await
            .unwrap();
        assert_eq!(result["state"], "succeeded");
        assert_eq!(result["plan"]["state"], "succeeded");
        assert_eq!(result["plan"]["outputs"].as_array().unwrap().len(), 4);
        assert_eq!(result["plan"]["checkpointId"], "fixture-backup");
        assert!(
            RunStore::new(&db)
                .events_after("execute-run", None)
                .unwrap()
                .iter()
                .filter(|event| event.event_type == "management_plan_transition")
                .count()
                >= 10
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
        let chat =
            ChatService::new(db, settings.clone(), transport, workspace.path())
                .with_sandbox_backend_registry(
                    crate::sandbox_backend::test_isolated_backend_registry(),
                );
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
        for (_, name, _) in QUERIES
            .iter()
            .filter(|(query, _, _)| *query != Query::Control)
        {
            assert!(run.tools.tools.sub_registry.get(name).is_none());
            assert!(registry.check(name, &PermissionSet::empty(), true).is_err());
            assert!(registry.check(name, &read, false).is_ok());
            assert!(registry
                .validate_invocation(name, json!({"path":"../outside","action":"install"}))
                .is_err());
        }
        assert!(registry
            .check(
                "self_management_control",
                &read
                    .clone()
                    .with(deepagent_tools::Permission::WorkspaceWrite),
                true
            )
            .is_ok());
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
        assert!(Inspection::for_local_run(None, Some(SandboxBackendKind::WindowsMxc)).is_none());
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
            knowledge: None,
            registry: ToolRegistry::new(),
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
