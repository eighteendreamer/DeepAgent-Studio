//! Main-chat maintenance. The model supplies opaque IDs, never paths, commands,
//! URLs, package bytes, preferences or credentials.
use super::RunAssembler;
use crate::{
    settings::backup::Restore, McpService, PluginService, RunCoordinator, RuntimeService,
    SettingsService, SkillsService,
};
use deepagent_core::error::{CoreError, Result};
use deepagent_tools::{
    Permission, PermissionSet, RiskLevel, Tool, ToolApprovalConstraint, ToolDescriptor,
    ToolExecutionContext, ToolOutput,
};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpdateInfo {
    pub id: Uuid,
    pub version: String,
    pub downloaded: bool,
}

/// An ID identifies exactly one host-owned release. The host must reject stale
/// IDs, verify downloads and keep installation separate from downloading.
#[async_trait::async_trait]
pub trait DesktopUpdater: Send + Sync {
    fn current_version(&self) -> String;
    fn staged(&self) -> Option<UpdateInfo>;
    async fn check(&self) -> Result<Option<UpdateInfo>>;
    async fn download(&self, id: Uuid) -> Result<usize>;
    fn install(&self, id: Uuid) -> Result<()>;
}

const LIST: &str = "self_backup_list";
const CREATE: &str = "self_backup_create";
const VALIDATE: &str = "self_backup_validate";
const RESTORE: &str = "self_backup_restore";
const CHECK: &str = "self_update_check";
const DOWNLOAD: &str = "self_update_download";
const INSTALL: &str = "self_update_install";
const CONFIG_SET: &str = "self_config_set";
const CONFIG_EXPORT: &str = "self_config_export";
const CONFIG_IMPORT: &str = "self_config_import";
const CONFIG_RESET: &str = "self_config_reset";
const RESOURCE_INSTALL: &str = "self_resource_install";
const RESOURCE_UNINSTALL: &str = "self_resource_uninstall";
const RESOURCE_REPAIR: &str = "self_resource_repair";
const ACTIONS: [(&str,&str);14] = [
    (LIST,"列出本机最近 50 个恢复点，默认全局。仅明确要求时选择当前可信项目。"),
    (CREATE,"创建本机加密备份。默认全局，包含偏好、模型选择、MCP 和清单。project 仅备份当前可信项目的 MCP。"),
    (VALIDATE,"用 backup_id 校验本机备份、范围和模型可用性，不启动服务。"),
    (RESTORE,"从 backup_id 恢复配置，先自动备份。需要单次审批。变更的 MCP 默认停用，不恢复权限或重装资源。"),
    (CHECK,"通过桌面官方更新源检查 DeepAgent Studio 更新或查询已下载的更新。失败时不得报告为无更新。"),
    (DOWNLOAD,"用 self_update_check 返回的 update_id 下载并验证签名，不安装。"),
    (INSTALL,"仅用户明确要求安装时，使用已下载的 update_id 发起单次审批。安装可能立即退出桌面程序。"),
    (CONFIG_SET,"按脱敏白名单修改系统设置。先说明作用域和变更，再请求单次审批并回读验证。"),
    (CONFIG_EXPORT,"导出脱敏的系统设置快照。不会包含 API Key、Token、Cookie、私有提示词或文件内容。"),
    (CONFIG_IMPORT,"导入脱敏的系统设置快照。只接受 self_config_export 返回的白名单字段，覆盖前自动保留现状。"),
    (CONFIG_RESET,"恢复系统设置的默认值。不会删除 MCP、资源、私有提示词或用户数据，修改前自动创建恢复点。"),
    (RESOURCE_INSTALL,"安装一个受管资源。资源 ID 必须来自 self_resource_list，下载、校验、安装后回读状态。"),
    (RESOURCE_UNINSTALL,"卸载一个受管资源。只操作资源注册表记录的托管路径，不接受路径或命令。"),
    (RESOURCE_REPAIR,"重新下载并校验一个受管资源，替换损坏的托管副本并回读状态。"),
];
struct Host {
    settings: Arc<SettingsService>,
    global: Arc<McpService>,
    project: Option<Arc<McpService>>,
    skills: Option<Arc<Mutex<SkillsService>>>,
    plugins: Option<Arc<PluginService>>,
    runtime: Option<Arc<RuntimeService>>,
    updater: Option<Arc<dyn DesktopUpdater>>,
    coordinator: Arc<RunCoordinator>,
    db: Arc<deepagent_persistence::Database>,
}
impl Host {
    fn sync_runtime_settings(&self, config: &Value) {
        let Some(runtime) = &self.runtime else {
            return;
        };
        if let Some(enabled) = config
            .get("workspace_tools_enabled")
            .and_then(Value::as_bool)
        {
            let changed = runtime.workspace_tools_enabled() != enabled;
            runtime.apply_workspace_tools_enabled(enabled);
            if changed {
                if let Some(plugins) = &self.plugins {
                    plugins.workspace_tools_changed();
                }
                self.global.start_preparation();
            }
        }
    }

    fn inventory(&self, project: bool) -> Result<Value> {
        if project {
            return Ok(json!({}));
        }
        let skills = self.skills.as_ref().map(|s| {
            s.lock()
                .unwrap_or_else(|e| e.into_inner())
                .list()
                .into_iter()
                .filter(|v| v.origin != "workspace")
                .map(|v| json!({"id":v.id,"version":v.version,"origin":v.origin}))
                .collect::<Vec<_>>()
        });
        let plugins = self
            .plugins
            .as_ref()
            .map(|p| p.list_summaries())
            .transpose()?
            .map(|rows| {
                rows.into_iter()
                    .filter(|v| v.installed)
                    .map(|v| json!({"id":v.id,"enabled":v.enabled}))
                    .collect::<Vec<_>>()
            });
        let resources = self
            .runtime
            .as_ref()
            .map(|r| r.inspect_managed_resources())
            .transpose()?;
        let models = self.db.active_harness_models()?.into_iter().map(|(p,m)|json!({"provider":p.id,"model":m.model_name,
            "protocol":m.protocol.unwrap_or(p.protocol),"contextWindow":m.context_window,"outputLimit":m.output_limit})).collect::<Vec<_>>();
        Ok(json!({"skills":skills,"plugins":plugins,"resources":resources,"models":models}))
    }
}

pub(super) fn tools(
    a: &RunAssembler<'_>,
    global: Arc<McpService>,
    project: Option<Arc<McpService>>,
) -> impl Iterator<Item = Arc<dyn Tool>> {
    let host = Arc::new(Host {
        settings: a.settings.clone(),
        global,
        project,
        skills: a.skills.clone(),
        plugins: a.plugins.clone(),
        runtime: a.runtime_broker.as_ref().map(|b| b.service().clone()),
        updater: a.service.updater.clone(),
        coordinator: a.coordinator.clone(),
        db: a.db.clone(),
    });
    registry(host)
}
fn registry(host: Arc<Host>) -> impl Iterator<Item = Arc<dyn Tool>> {
    ACTIONS.into_iter().filter_map(move |(name, description)| {
        if name.starts_with("self_update_") && host.updater.is_none() {
            return None;
        }
        if name.starts_with("self_resource_") && host.runtime.is_none() {
            return None;
        }
        Some(Arc::new(Action {
            host: host.clone(),
            name,
            description,
            pending: Mutex::new(None),
        }) as Arc<dyn Tool>)
    })
}
struct Approval {
    binding: String,
    args: Value,
    restore: Option<Restore>,
}
struct Action {
    host: Arc<Host>,
    name: &'static str,
    description: &'static str,
    pending: Mutex<Option<Approval>>,
}
fn invalid() -> CoreError {
    CoreError::invalid("invalid maintenance arguments or unavailable scope")
}
fn id(args: &Value, field: &str) -> Result<Uuid> {
    Uuid::parse_str(args[field].as_str().ok_or_else(invalid)?).map_err(|_| invalid())
}
impl Action {
    fn scope(&self, args: &Value) -> Result<(&Arc<McpService>, bool)> {
        match args.get("scope").map(Value::as_str) {
            None | Some(Some("global")) => Ok((&self.host.global, false)),
            Some(Some("project")) => Ok((self.host.project.as_ref().ok_or_else(invalid)?, true)),
            _ => Err(invalid()),
        }
    }
    fn validate(&self, args: &Value) -> Result<()> {
        let object = args.as_object().ok_or_else(invalid)?;
        let mut size = 0;
        if self.name.starts_with("self_backup_") {
            self.scope(args)?.0.check_management_access()?;
            size += usize::from(object.contains_key("scope"));
        }
        if matches!(self.name, VALIDATE | RESTORE) {
            id(args, "backup_id")?;
            size += 1;
        }
        if matches!(self.name, DOWNLOAD | INSTALL) {
            id(args, "update_id")?;
            size += 1;
        }
        if matches!(self.name, CONFIG_SET | CONFIG_IMPORT) {
            if !object
                .get("config")
                .is_some_and(|value| value.is_object() && !value.as_object().unwrap().is_empty())
            {
                return Err(invalid());
            }
            size += 1;
        }
        if matches!(
            self.name,
            RESOURCE_INSTALL | RESOURCE_UNINSTALL | RESOURCE_REPAIR
        ) {
            let resource_id = object
                .get("resource_id")
                .and_then(Value::as_str)
                .ok_or_else(invalid)?;
            if resource_id.trim().is_empty() || resource_id.len() > 160 {
                return Err(invalid());
            }
            size += 1;
        }
        if size != object.len() {
            return Err(invalid());
        }
        Ok(())
    }
    fn consume(&self, args: &Value, ctx: &ToolExecutionContext) -> Result<Option<Restore>> {
        let mut pending = self.pending.lock().unwrap();
        if ctx.internal_approval() {
            pending.take();
            return Ok(None);
        }
        if !pending
            .as_ref()
            .is_some_and(|p| &p.args == args && ctx.approval_binding() == Some(p.binding.as_str()))
        {
            return Err(CoreError::invalid("single-use approval required"));
        }
        Ok(pending.take().unwrap().restore)
    }
    async fn execute(&self, args: Value, ctx: ToolExecutionContext) -> Result<Value> {
        self.validate(&args)?;
        if ctx.is_cancelled() {
            return Err(CoreError::other("cancelled"));
        }
        let h = &self.host;
        if self.name.starts_with("self_backup_") {
            let (mcp, project) = self.scope(&args)?;
            let settings = &h.settings;
            return match self.name {
                LIST => settings.recovery_points(mcp),
                VALIDATE => settings.validate_point(mcp, &id(&args, "backup_id")?.to_string()),
                CREATE | RESTORE => {
                    let plan = if self.name == RESTORE {
                        match self.consume(&args, &ctx)? {
                            Some(plan) => Some(plan),
                            None => Some(
                                settings.plan_restore(mcp, &id(&args, "backup_id")?.to_string())?,
                            ),
                        }
                    } else {
                        self.consume(&args, &ctx)?
                    };
                    let inventory = h.inventory(project)?;
                    if ctx.is_cancelled() {
                        return Err(CoreError::other("cancelled"));
                    }
                    if let Some(plan) = plan {
                        settings.restore_point(mcp, plan, inventory, &ctx)
                    } else {
                        settings.create_point(mcp, inventory)
                    }
                }
                _ => Err(invalid()),
            };
        }
        if self.name.starts_with("self_config_") {
            return match self.name {
                CONFIG_EXPORT => Ok(json!({
                    "state":"exported",
                    "config":h.settings.management_config()?,
                    "sensitiveFieldsExcluded":true
                })),
                CONFIG_SET | CONFIG_IMPORT => {
                    let _ = self.consume(&args, &ctx)?;
                    let before = h.settings.management_config()?;
                    let rollback = h.settings.create_point(&h.global, h.inventory(false)?)?;
                    let config = args.get("config").ok_or_else(invalid)?;
                    let after = h.settings.apply_management_config(config)?;
                    h.sync_runtime_settings(&after);
                    if before == after {
                        return Ok(json!({
                            "state":"unchanged",
                            "backup_id":rollback["backup"]["backup_id"],
                            "config":after,
                            "verified":true
                        }));
                    }
                    let verified = h.settings.management_config()?;
                    if verified != after {
                        return Err(CoreError::other(
                            "configuration read-back verification failed",
                        ));
                    }
                    Ok(json!({
                        "state":"updated",
                        "backup_id":rollback["backup"]["backup_id"],
                        "config":verified,
                        "verified":true
                    }))
                }
                CONFIG_RESET => {
                    let _ = self.consume(&args, &ctx)?;
                    let before = h.settings.management_config()?;
                    let backup = h.settings.create_point(&h.global, h.inventory(false)?)?;
                    let after = h.settings.reset_management_config()?;
                    h.sync_runtime_settings(&after);
                    let verified = h.settings.management_config()?;
                    if verified != after {
                        return Err(CoreError::other(
                            "configuration reset read-back verification failed",
                        ));
                    }
                    Ok(json!({
                        "state":"reset",
                        "backup_id":backup["backup"]["backup_id"],
                        "changed":before != verified,
                        "config":verified,
                        "verified":true
                    }))
                }
                _ => Err(invalid()),
            };
        }
        if matches!(
            self.name,
            RESOURCE_INSTALL | RESOURCE_UNINSTALL | RESOURCE_REPAIR
        ) {
            let _ = self.consume(&args, &ctx)?;
            let runtime = h.runtime.as_ref().ok_or_else(invalid)?;
            let resource_id = args["resource_id"].as_str().ok_or_else(invalid)?;
            let result = match self.name {
                RESOURCE_UNINSTALL => {
                    let removed = runtime.uninstall(resource_id)?;
                    json!({"state":if removed {"uninstalled"} else {"unchanged"},"resource_id":resource_id})
                }
                RESOURCE_INSTALL | RESOURCE_REPAIR => {
                    let progress: Arc<crate::runtime_service::ProgressFn> = Arc::new(|_, _| {});
                    let status = runtime.install(resource_id, progress).await?;
                    json!({"state":if self.name == RESOURCE_REPAIR {"repaired"} else {"installed"},
                        "resource_id":resource_id,"status":serde_json::to_value(status)?})
                }
                _ => return Err(invalid()),
            };
            let observed = runtime
                .inspect_managed_resources()?
                .into_iter()
                .find(|row| row["id"].as_str() == Some(resource_id))
                .ok_or_else(|| CoreError::invalid("resource disappeared from managed registry"))?;
            let state = observed["state"].as_str().unwrap_or("unknown");
            let verified = match self.name {
                RESOURCE_UNINSTALL => matches!(state, "missing"),
                RESOURCE_INSTALL | RESOURCE_REPAIR => {
                    matches!(
                        state,
                        "file_present" | "directory_present" | "current" | "update"
                    )
                }
                _ => false,
            };
            if !verified {
                return Err(CoreError::other("resource read-back verification failed"));
            }
            let mut result = result;
            result["observed"] = observed;
            result["verified"] = Value::Bool(true);
            return Ok(result);
        }
        let updater = h.updater.as_ref().ok_or_else(invalid)?;
        self.consume(&args, &ctx)?;
        if self.name == CHECK {
            let result = tokio::select! { biased; _=ctx.cancelled()=>return Err(CoreError::other("cancelled")),r=updater.check()=>r? };
            return Ok(match result {
                None => json!({"state":"up_to_date","currentVersion":updater.current_version()}),
                Some(info) => {
                    json!({"state":if info.downloaded {"downloaded"} else {"available"},"currentVersion":updater.current_version(),
                    "version":info.version,"update_id":info.id.to_string()})
                }
            });
        }
        let update = id(&args, "update_id")?;
        if self.name == DOWNLOAD {
            let bytes = tokio::select! {biased; _=ctx.cancelled()=>return Err(CoreError::other("cancelled")),r=updater.download(update)=>r?};
            return Ok(
                json!({"state":"downloaded","signatureVerified":true,"bytes":bytes,"update_id":update.to_string(),"installed":false}),
            );
        }
        if h.coordinator.readiness()?.active_runs > 1 || ctx.is_cancelled() {
            return Err(CoreError::other("other runs active or cancelled"));
        }
        updater.install(update)?;
        Ok(json!({"state":"installer_started","restartMayBeRequired":true}))
    }
}
#[async_trait::async_trait]
impl Tool for Action {
    fn descriptor(&self) -> ToolDescriptor {
        let mut properties = json!({});
        let mut required = vec![];
        if self.name.starts_with("self_backup_") {
            properties["scope"] =
                json!({"type":"string","enum":["global","project"],"default":"global"});
        }
        let field = match self.name {
            VALIDATE | RESTORE => Some("backup_id"),
            DOWNLOAD | INSTALL => Some("update_id"),
            CONFIG_SET | CONFIG_IMPORT => Some("config"),
            RESOURCE_INSTALL | RESOURCE_UNINSTALL | RESOURCE_REPAIR => Some("resource_id"),
            _ => None,
        };
        if let Some(field) = field {
            properties[field] = if matches!(field, "config") {
                json!({"type":"object","additionalProperties":true})
            } else {
                json!({"type":"string","maxLength":160})
            };
            required.push(field);
        }
        let read = PermissionSet::read_only();
        let (risk, required_permissions) = match self.name {
            LIST | VALIDATE | CONFIG_EXPORT => (RiskLevel::Safe, read),
            CHECK => (RiskLevel::High, read.with(Permission::Network)),
            DOWNLOAD => (
                RiskLevel::High,
                read.with(Permission::Network)
                    .with(Permission::WorkspaceWrite),
            ),
            INSTALL => (
                RiskLevel::High,
                read.with(Permission::WorkspaceWrite)
                    .with(Permission::ShellSafe),
            ),
            _ => (RiskLevel::High, read.with(Permission::WorkspaceWrite)),
        };
        ToolDescriptor {
            name: self.name.into(),
            description: self.description.into(),
            parameters: json!({"type":"object","additionalProperties":false,"properties":properties,"required":required}),
            risk,
            required_permissions,
        }
    }
    fn approval_constraint(&self, args: &Value) -> Result<Option<ToolApprovalConstraint>> {
        self.validate(args)?;
        let mut restore = None;
        let prompt = match self.name {
            LIST | VALIDATE | CONFIG_EXPORT => return Ok(None),
            CREATE | RESTORE => {
                let (mcp, project) = self.scope(args)?;
                let area = if project {
                    "当前项目的 MCP"
                } else {
                    "所有项目的全局 MCP、应用偏好和模型选择"
                };
                if self.name == CREATE {
                    format!("在本机加密备份{area}")
                } else {
                    let backup = id(args, "backup_id")?.to_string();
                    restore =
                        Some(self.host.settings.plan_restore(mcp, &backup).map_err(|_| {
                            CoreError::invalid("backup unavailable; validate first")
                        })?);
                    format!("从 {backup} 恢复{area}，覆盖前自动备份。新增或变更的 MCP 将停用，不恢复权限")
                }
            }
            CHECK => "访问桌面官方更新源检查版本".into(),
            CONFIG_SET | CONFIG_IMPORT => {
                let fields = args["config"]
                    .as_object()
                    .map(|object| object.keys().cloned().collect::<Vec<_>>().join(", "))
                    .unwrap_or_default();
                format!("修改本机脱敏系统设置字段：{fields}，修改后回读验证")
            }
            CONFIG_RESET => {
                restore = None;
                "恢复本机系统设置默认值，先创建加密恢复点并保留 MCP、资源和私有数据".into()
            }
            RESOURCE_INSTALL => format!(
                "安装受管资源 {}，下载并校验后回读资源状态",
                args["resource_id"].as_str().unwrap_or("unknown")
            ),
            RESOURCE_UNINSTALL => format!(
                "卸载受管资源 {}，仅删除注册表记录的托管内容并回读确认",
                args["resource_id"].as_str().unwrap_or("unknown")
            ),
            RESOURCE_REPAIR => format!(
                "重新下载、校验并替换受管资源 {}，完成后回读状态",
                args["resource_id"].as_str().unwrap_or("unknown")
            ),
            _ => {
                let requested = id(args, "update_id")?;
                let info = self
                    .host
                    .updater
                    .as_ref()
                    .and_then(|u| u.staged())
                    .filter(|v| v.id == requested && v.downloaded == (self.name == INSTALL))
                    .ok_or_else(|| {
                        CoreError::invalid("update unavailable or stale; check first")
                    })?;
                if self.name == DOWNLOAD {
                    format!("下载并验证 DeepAgent Studio {}，不安装", info.version)
                } else {
                    format!(
                        "立即安装已验证的 DeepAgent Studio {}，应用可能立即退出，请先保存工作",
                        info.version
                    )
                }
            }
        };
        let binding = Uuid::new_v4().to_string();
        *self.pending.lock().unwrap() = Some(Approval {
            binding: binding.clone(),
            args: args.clone(),
            restore,
        });
        Ok(Some(ToolApprovalConstraint {
            binding,
            prompt: Some(prompt),
            revoked: Default::default(),
        }))
    }
    async fn invoke(&self, args: Value) -> Result<ToolOutput> {
        self.invoke_with_context(args, Default::default()).await
    }
    async fn invoke_with_context(
        &self,
        args: Value,
        ctx: ToolExecutionContext,
    ) -> Result<ToolOutput> {
        let result = self.execute(args, ctx).await;
        tracing::info!(
            tool = self.name,
            ok = result.is_ok(),
            "self maintenance completed"
        );
        Ok(match result {
            Ok(value)=>ToolOutput::success(value),
            Err(_)=>ToolOutput::failure(match self.name {
                CHECK=>"update check failed or cancelled; update availability unknown",
                DOWNLOAD=>"download or signature verification failed, stale or cancelled; not installed",
                INSTALL=>"installation failed, stale, cancelled or other runs active",
                VALIDATE=>"backup missing, invalid, incompatible or saved model unavailable",
                RESTORE=>"restore rejected or failed; configuration unchanged; validate backup and request approval again",
                _=>"backup operation unavailable, cancelled or not approved",
            }),
        })
    }
    fn should_defer(&self) -> bool {
        true
    }
    fn discovery_source(&self) -> Option<&str> {
        Some("self_management / 系统更新与备份恢复")
    }
}

#[cfg(test)]
#[path = "maintenance/tests.rs"]
mod tests;
