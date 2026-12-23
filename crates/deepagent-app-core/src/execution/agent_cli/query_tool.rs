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
            description: "查询本机 CLI 能力目录，按建模、邮件、办公、图像影音、云盘或编程需求筛选。优先已启用且匹配的候选；inspect/plan 需要 cli_id。只读取持久快照，不探测、不安装、不启用、不执行；推荐不代表授权。can_request_execution=true 时使用 task.cli_id。protocol=command 是普通 CLI：task.prompt 必须为 JSON 字符串 {\"args\":[\"--help\"],\"stdin\":可选文本}，先查帮助，按帮助构造参数，不能直接传自然语言或 model；邮件等对外操作需要用户授权，每次命令走统一审批。其他协议接受自然语言任务。当前执行均要求本机 FullAccess、Direct、无显式沙箱及自定义权限规则。install_mode=official_site 从 website 获取官方安装，来源不明不自动卸载。不要擅自启用禁用候选。".into(),
            parameters: json!({
                "type":"object", "additionalProperties":false,
                "properties": {
                    "action":{"type":"string","enum":["search","inspect","plan"]},
                    "query":{"type":"string","maxLength":512},
                    "cli_id":{"type":"string","maxLength":64},
                    "required_capabilities":{"type":"array","maxItems":16,"items":{"type":"string","minLength":1,"maxLength":64,"pattern":"^[a-z_]+$"},"description":"例如 modeling、send_email、read_email、convert_documents、typeset_documents、process_images、process_media、sync_files、edit_files；未声明能力返回待验证"},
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
