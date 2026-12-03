use async_trait::async_trait;
use deepagent_tools::{
    PermissionSet, RiskLevel, Tool, ToolDescriptor, ToolExecutionContext, ToolOutput,
};
use serde_json::{json, Value};

use super::query::Query;
use super::*;

pub struct AgentCliQueryTool {
    service: Arc<AgentCliService>,
}

impl AgentCliQueryTool {
    pub fn new(service: Arc<AgentCliService>) -> Self {
        Self { service }
    }
}

#[async_trait]
impl Tool for AgentCliQueryTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "subagent_discover".into(),
            description: "查询本机 CLI 子代理能力目录、按需求筛选、检查启用状态或生成缺口计划。委派任务时优先查询已启用且匹配的候选；query 可写名称或需求关键词，required_capabilities 精确筛选声明能力。inspect/plan 需要 cli_id。只读取已持久化快照，不探测、不安装、不启用、不执行；推荐不代表授权或执行就绪。can_request_execution=true 时可用 task 的 cli_id 请求执行；支持 Codex/Claude Code 及 Gemini/Grok/Qwen/Kimi/MiMo 的稳定 v1 ACP 后端。当前仍要求本机 FullAccess、Direct、无显式沙箱及自定义权限规则，并检查实际 CLI 的版本、登录和能力。不要用内部角色冒充外部 CLI，不要自行启用被禁用的候选。".into(),
            parameters: json!({
                "type":"object", "additionalProperties":false,
                "properties": {
                    "action":{"type":"string","enum":["search","inspect","plan"]},
                    "query":{"type":"string","maxLength":512},
                    "cli_id":{"type":"string","maxLength":64},
                    "required_capabilities":{"type":"array","maxItems":16,"items":{"type":"string","minLength":1,"maxLength":64,"pattern":"^[a-z_]+$"},"description":"目录当前声明 read_files、edit_files、run_commands；其他值返回未验证能力"},
                    "include_disabled":{"type":"boolean"},
                    "limit":{"type":"integer","minimum":1,"maximum":20}
                }
            }),
            risk: RiskLevel::Safe,
            required_permissions: PermissionSet::read_only(),
        }
    }

    fn validate_input(&self, args: Value) -> Result<Value> {
        Query::parse(args.clone())?;
        Ok(args)
    }

    async fn invoke(&self, args: Value) -> Result<ToolOutput> {
        self.invoke_with_context(args, ToolExecutionContext::default())
            .await
    }

    async fn invoke_with_context(
        &self,
        args: Value,
        context: ToolExecutionContext,
    ) -> Result<ToolOutput> {
        let query = Query::parse(args)?;
        if context.is_cancelled() {
            return Err(CoreError::other("subagent discovery cancelled"));
        }
        let service = self.service.clone();
        let result = tokio::select! {
            biased;
            _ = context.cancelled() => return Err(CoreError::other("subagent discovery cancelled")),
            result = tokio::time::timeout(context.timeout(), tokio::task::spawn_blocking(move || service.query(query))) => {
                result.map_err(|_| CoreError::other("subagent discovery query timed out"))?
                    .map_err(|error| CoreError::other(format!("subagent discovery query worker: {error}")))??
            }
        };
        if !self.service.is_active() || context.is_cancelled() {
            return Err(CoreError::other("subagent discovery revoked or cancelled"));
        }
        Ok(ToolOutput::success(serde_json::to_value(result).map_err(
            |error| CoreError::other(format!("subagent discovery result: {error}")),
        )?))
    }

    fn read_only_projection(self: Arc<Self>) -> Option<Arc<dyn Tool>> {
        Some(self)
    }

    fn always_load(&self) -> bool {
        true
    }
}
