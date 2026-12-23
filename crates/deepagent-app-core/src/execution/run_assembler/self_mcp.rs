//! Main-chat MCP management. Search and resolution are run-local. The model can
//! only submit an opaque plan; the target, template and revision stay host-side.
use crate::mcp_service::management::Revision;
use crate::plugin_runtime::PluginRuntimeProjection;
use crate::{McpServerDto, McpService};
use deepagent_builtins::{
    http_request::HttpRequestClient, Question, QuestionOption, QuestionResponder,
};
use deepagent_core::error::{CoreError, Result};
use deepagent_tools::{
    Permission, PermissionSet, RiskLevel, Tool, ToolApprovalConstraint, ToolDescriptor,
    ToolExecutionContext, ToolOutput,
};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};
use uuid::Uuid;

#[path = "self_mcp/catalog.rs"]
mod catalog;
use catalog::Candidate;

pub(super) fn inventory(
    global: &McpService,
    project: Option<&McpService>,
    plugins: Option<&PluginRuntimeProjection>,
) -> Result<Vec<McpServerDto>> {
    let mut rows = global.inspection_entries(plugins)?;
    if let Some(project) = project {
        project.check_management_access()?;
        for mut row in project.inspection_entries(None)? {
            row.source = "project".into();
            for shadowed in rows
                .iter_mut()
                .filter(|s| s.name == row.name && row.enabled)
            {
                shadowed.conflict = Some("project override".into());
            }
            rows.push(row);
        }
    }
    Ok(rows)
}

struct Plan {
    id: String,
    binding: String,
    action: String,
    scope: String,
    service: Arc<McpService>,
    revision: Revision,
    target: McpServerDto,
    candidate: Option<Candidate>,
}

impl Plan {
    fn prompt(&self) -> String {
        let area = if self.scope == "global" {
            "所有项目"
        } else {
            "仅当前项目"
        };
        let effect = match self.action.as_str() {
            "remove" => "删除已保存的配置".to_owned(),
            "test" => format!("启动或连接已保存的 {} 服务并测试", self.target.transport),
            _ => {
                let verb = if self.action == "add" {
                    "新增"
                } else {
                    "替换全部配置并启用，原参数、环境变量和请求头将被覆盖"
                };
                let package = self.candidate.as_ref().expect("resolved package");
                let source = if package.offline {
                    "本地目录固定版本，未在线核对"
                } else {
                    "npm 已核对"
                };
                format!(
                    "{verb}，通过 npx 下载并运行 {}（{source}），验证后保存",
                    package.label()
                )
            }
        };
        format!("MCP · {area} · {} · {effect}", self.target.name)
    }

    fn check(&self) -> Result<()> {
        self.service.check_management_access()?;
        if self.revision
            != self
                .service
                .revision()
                .map_err(|_| CoreError::other("MCP read failed"))?
        {
            return Err(CoreError::invalid(
                "MCP configuration changed; resolve again",
            ));
        }
        Ok(())
    }
}

struct Manager {
    global: Arc<McpService>,
    project: Option<Arc<McpService>>,
    plugins: Option<Arc<PluginRuntimeProjection>>,
    responder: Arc<dyn QuestionResponder>,
    http: Arc<dyn HttpRequestClient>,
    search: Mutex<Option<(String, Vec<Candidate>)>>,
    pending: Mutex<Option<Plan>>,
}

const SEARCH: &str = "self_mcp_search";
const RESOLVE: &str = "self_mcp_resolve";
const INSPECT: &str = "self_mcp_inspect";
const TOOLS: [(&str,&str);7] = [
    (SEARCH,"搜索 MCP。Use the user's short public package name or capability (e.g. 浏览器, Playwright, Context7). If unspecified, use MCP and let the user choose. No URLs, credentials or private text. Only catalog candidates can be installed. Report bundled pins as unverified online. Pass search_id to self_mcp_resolve."),
    (RESOLVE,"生成 MCP 操作计划。For add/update use the latest search_id, for test/remove use the saved name. Omit scope unless the user specified global or project. Ambiguous choices are asked here. Execute the returned tool with plan_id only. Stop on decline."),
    (INSPECT,"检查指定名称的 MCP 配置、来源、作用域与冲突，不连接。Inspect saved metadata without secrets."),
    ("self_mcp_add","审批后安装并启用 MCP，先验证连接再保存。Requires the current self_mcp_resolve add plan."),
    ("self_mcp_update","审批后替换并启用已有 MCP 配置，先验证再保存。Requires an update plan from self_mcp_resolve."),
    ("self_mcp_remove","单次审批后删除指定作用域的 MCP 配置。Requires a remove plan from self_mcp_resolve."),
    ("self_mcp_test","单次审批后连接已保存的 MCP 并验证 initialize 和 tools/list，不改配置。Requires a test plan from self_mcp_resolve."),
];

pub(super) fn tools(
    global: Arc<McpService>,
    project: Option<Arc<McpService>>,
    plugins: Option<Arc<PluginRuntimeProjection>>,
    responder: Arc<dyn QuestionResponder>,
    http: Arc<dyn HttpRequestClient>,
) -> impl Iterator<Item = Arc<dyn Tool>> {
    let manager = Arc::new(Manager {
        global,
        project,
        plugins,
        responder,
        http,
        search: Default::default(),
        pending: Default::default(),
    });
    TOOLS.into_iter().map(move |(name, description)| {
        Arc::new(ManagementTool {
            manager: manager.clone(),
            name,
            description,
        }) as Arc<dyn Tool>
    })
}

fn text<'a>(args: &'a Value, key: &str) -> Result<&'a str> {
    args[key]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| CoreError::invalid(format!("missing MCP {key}")))
}

fn valid_name(name: &str) -> bool {
    name.len() <= 80
        && !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || "-_. ".contains(c))
}

fn question(header: &str, question: &str, labels: &[&str]) -> Question {
    Question {
        header: header.into(),
        question: question.into(),
        multi_select: false,
        options: labels
            .iter()
            .map(|s| QuestionOption {
                label: s.to_string(),
                description: String::new(),
            })
            .collect(),
    }
}

impl Manager {
    fn rows(&self) -> Result<Vec<McpServerDto>> {
        inventory(
            &self.global,
            self.project.as_deref(),
            self.plugins.as_deref(),
        )
        .map_err(|_| CoreError::other("MCP inventory unavailable"))
    }

    async fn resolve(&self, args: &Value, ctx: &ToolExecutionContext) -> Result<Value> {
        *self.pending.lock().unwrap() = None;
        let action = text(args, "operation")?;
        let candidates = match action {
            "add" | "update" => {
                let search_id = text(args, "search_id")?;
                self.search
                    .lock()
                    .unwrap()
                    .as_ref()
                    .filter(|(id, _)| id == search_id)
                    .map(|(_, c)| c.clone())
                    .ok_or_else(|| CoreError::invalid("search first; missing or stale search_id"))?
            }
            "remove" | "test" => vec![],
            _ => return Err(CoreError::invalid("unknown MCP operation")),
        };
        let mut questions = Vec::new();
        const WHICH: &str = "要使用哪个 MCP 服务？";
        const WHERE: &str = "MCP 操作应用到哪个范围？";
        if candidates.len() > 1 {
            questions.push(question(
                "MCP",
                WHICH,
                &candidates
                    .iter()
                    .map(|c| c.package.title)
                    .collect::<Vec<_>>(),
            ));
        }
        // Providers can fill optional enum fields even when the user supplied
        // no scope. Resolve both choices together for ambiguous installations.
        let ask_scope = args.get("scope").is_none() || candidates.len() > 1;
        if ask_scope {
            questions.push(question("作用域", WHERE, &["仅当前项目", "所有项目"]));
        }
        let answers = if questions.is_empty() {
            Default::default()
        } else {
            self.responder
                .ask(&questions)
                .await
                .map_err(|_| CoreError::other("MCP question unavailable"))?
                .ok_or_else(|| CoreError::invalid("MCP selection declined; stop"))?
        };
        let scope = if ask_scope {
            match answers.get(WHERE).map(String::as_str) {
                Some("仅当前项目") => "project",
                Some("所有项目") => "global",
                _ => return Err(CoreError::invalid("explicit MCP scope required")),
            }
        } else {
            text(args, "scope")?
        };
        let service = match scope {
            "global" => self.global.clone(),
            "project" => self.project.clone().ok_or_else(|| {
                CoreError::invalid("trusted local project required; do not fall back to global")
            })?,
            _ => return Err(CoreError::invalid("invalid MCP scope")),
        };
        service.check_management_access()?;
        let candidate = match candidates.len() {
            0 => None,
            1 => candidates.into_iter().next(),
            _ => Some(
                candidates
                    .into_iter()
                    .find(|c| answers.get(WHICH).is_some_and(|s| s == c.package.title))
                    .ok_or_else(|| CoreError::invalid("unrecognized MCP choice; stop"))?,
            ),
        };
        let name = match (args["name"].as_str(), &candidate) {
            (None, Some(c)) if action == "add" => c.package.id,
            (Some(name), _) if valid_name(name) => name,
            _ => return Err(CoreError::invalid("saved MCP name required")),
        };
        let revision = service
            .revision()
            .map_err(|_| CoreError::other("MCP read failed"))?;
        let current = revision.entry(name)?;
        if action == "add" && current.is_some() {
            return Err(CoreError::invalid(
                "MCP already configured; inspect before updating",
            ));
        }
        if action != "add" && current.is_none() {
            return Err(CoreError::invalid("user MCP not found in requested scope"));
        }
        let target = if let Some(c) = &candidate {
            if let Some(saved) = &current {
                catalog::check_update(saved, c)?;
            }
            if self.rows()?.iter().any(|s| {
                s.read_only
                    && (s.name.eq_ignore_ascii_case(name)
                        || s.declared_name
                            .as_deref()
                            .is_some_and(|d| d.eq_ignore_ascii_case(name)))
            }) {
                return Err(CoreError::invalid(
                    "built-in or plugin MCP name is reserved",
                ));
            }
            c.server(name)?
        } else {
            current.ok_or_else(|| CoreError::invalid("missing MCP server"))?
        };
        if ctx.is_cancelled() {
            return Err(CoreError::other("MCP cancelled"));
        }
        let plan = Plan {
            id: Uuid::new_v4().to_string(),
            binding: Uuid::new_v4().to_string(),
            action: action.into(),
            scope: scope.into(),
            service,
            revision,
            target,
            candidate,
        };
        let result = json!({
            "plan_id": plan.id, "tool": format!("self_mcp_{action}"),
            "scope": scope, "name": name, "state": "approval_required",
            "candidate": plan.candidate.as_ref().map(Candidate::descriptor),
        });
        *self.pending.lock().unwrap() = Some(plan);
        Ok(result)
    }
}

struct ManagementTool {
    manager: Arc<Manager>,
    name: &'static str,
    description: &'static str,
}

impl ManagementTool {
    fn matches(&self, plan: &Plan, args: &Value) -> bool {
        args == &json!({"plan_id":plan.id})
            && self.name.strip_prefix("self_mcp_") == Some(plan.action.as_str())
    }
    async fn execute(&self, args: Value, ctx: ToolExecutionContext) -> Result<Value> {
        if ctx.is_cancelled() {
            return Err(CoreError::other("MCP cancelled"));
        }
        let m = &self.manager;
        match self.name {
            SEARCH => {
                *m.search.lock().unwrap() = None;
                *m.pending.lock().unwrap() = None;
                let query = text(&args, "query")?;
                if !valid_name(query) && !catalog::known(query) {
                    return Err(CoreError::invalid(
                        "use a short public MCP name or capability only",
                    ));
                }
                let (candidates, mut result) =
                    catalog::search(m.http.as_ref(), query, &ctx).await?;
                if !candidates.is_empty() {
                    let id = Uuid::new_v4().to_string();
                    result["search_id"] = json!(id);
                    *m.search.lock().unwrap() = Some((id, candidates));
                }
                Ok(result)
            }
            INSPECT => {
                let name = text(&args, "name")?;
                let rows = m.rows()?.into_iter().filter(|s| s.name == name).map(|s| {
                    let scope = match s.source.as_str() {
                        "user" => "global",
                        other => other,
                    };
                    json!({
                        "name": s.name, "source": s.source, "scope": scope,
                        "catalogPackage": catalog::installed(&s).map(|(npm, version)| json!({"npm":npm,"version":version})),
                        "transport": s.transport, "enabled": s.enabled,
                        "readOnly": s.read_only, "conflict": s.conflict.is_some(),
                        "hasHeaders": !s.headers.is_empty(), "hasEnvironment": !s.env.is_empty(),
                    })
                }).collect::<Vec<_>>();
                Ok(json!({"configured":rows,"connection":"not_tested"}))
            }
            RESOLVE => {
                tokio::select! {
                    biased;
                    _ = ctx.cancelled() => Err(CoreError::other("MCP cancelled")),
                    result = m.resolve(&args, &ctx) => result,
                }
            }
            _ => {
                let plan = {
                    let mut pending = m.pending.lock().unwrap();
                    if !pending.as_ref().is_some_and(|plan| {
                        self.matches(plan, &args)
                            && (ctx.internal_approval()
                                || ctx.approval_binding() == Some(plan.binding.as_str()))
                    }) {
                        return Err(CoreError::invalid("single-use MCP approval required"));
                    }
                    pending.take().unwrap()
                };
                plan.check()?;
                let name = &plan.target.name;
                let (state, count) = if plan.action == "test" {
                    let result = tokio::select! {
                        biased;
                        _ = ctx.cancelled() => return Err(CoreError::other("MCP test cancelled")),
                        result = plan.service.test_server(plan.target.clone()) => result,
                    };
                    let status = result.map_err(|_| CoreError::other("MCP test failed"))?;
                    plan.check()?;
                    if status.status != "connected" {
                        return Err(CoreError::other("MCP connection or tools/list failed"));
                    }
                    ("connected", Some(status.tools.len()))
                } else {
                    let replacement = plan.candidate.as_ref().map(|_| &plan.target);
                    let count = plan
                        .service
                        .apply_verified(&plan.revision, name, replacement, &ctx)
                        .await?;
                    (
                        if replacement.is_some() {
                            "verified_and_saved"
                        } else {
                            "removed"
                        },
                        count,
                    )
                };
                Ok(
                    json!({"name":name,"scope":plan.scope,"state":state,"toolCount":count,"currentRunUnchanged":true}),
                )
            }
        }
    }
}

#[async_trait::async_trait]
impl Tool for ManagementTool {
    fn descriptor(&self) -> ToolDescriptor {
        let read = PermissionSet::read_only();
        let network = read.clone().with(Permission::Network);
        let (parameters, risk, required_permissions) = match self.name {
            SEARCH => (
                json!({"type":"object","properties":{"query":{"type":"string","maxLength":80}},"required":["query"],"additionalProperties":false}),
                RiskLevel::High,
                network,
            ),
            INSPECT => (
                json!({"type":"object","properties":{"name":{"type":"string"}},"required":["name"],"additionalProperties":false}),
                RiskLevel::Safe,
                read,
            ),
            RESOLVE => (
                json!({
                    "type":"object", "required":["operation"], "additionalProperties":false,
                    "properties":{
                        "operation":{"type":"string","enum":["add","update","test","remove"]},
                        "scope":{"type":"string","enum":["project","global"],"description":"Omit unless the user explicitly selected a scope. A multi-candidate selection always asks the user to confirm scope."},
                        "name":{"type":"string","description":"Saved name. Required except for add."},
                        "search_id":{"type":"string","description":"From self_mcp_search for add/update"}
                    }
                }),
                RiskLevel::Low,
                read,
            ),
            _ => {
                let perms = match self.name {
                    "self_mcp_remove" => read.with(Permission::WorkspaceWrite),
                    "self_mcp_test" => network.with(Permission::ShellSafe),
                    _ => network
                        .with(Permission::ShellSafe)
                        .with(Permission::WorkspaceWrite),
                };
                (
                    json!({"type":"object","properties":{"plan_id":{"type":"string"}},"required":["plan_id"],"additionalProperties":false}),
                    RiskLevel::High,
                    perms,
                )
            }
        };
        ToolDescriptor {
            name: self.name.into(),
            description: self.description.into(),
            parameters,
            risk,
            required_permissions,
        }
    }
    fn approval_constraint(&self, args: &Value) -> Result<Option<ToolApprovalConstraint>> {
        if matches!(self.name, SEARCH | RESOLVE | INSPECT) {
            return Ok(None);
        }
        let pending = self.manager.pending.lock().unwrap();
        let plan = pending
            .as_ref()
            .filter(|p| self.matches(p, args))
            .ok_or_else(|| CoreError::invalid("missing or stale MCP plan; resolve again"))?;
        plan.check()?;
        Ok(Some(ToolApprovalConstraint {
            binding: plan.binding.clone(),
            prompt: Some(plan.prompt()),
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
        Ok(match self.execute(args, ctx).await {
            Ok(value) => ToolOutput::success(value),
            Err(error) => ToolOutput::failure(error.to_string()),
        })
    }
    fn bounded_by_run_timeout(&self) -> bool {
        self.name != RESOLVE
    }
    fn should_defer(&self) -> bool {
        true
    }
    fn discovery_source(&self) -> Option<&str> {
        Some("self_management / MCP 服务安装与配置")
    }
}

#[cfg(test)]
#[path = "self_mcp/tests.rs"]
mod tests;
