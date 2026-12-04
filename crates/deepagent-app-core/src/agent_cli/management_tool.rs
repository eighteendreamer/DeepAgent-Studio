use super::*;
use deepagent_tools::{
    Permission, PermissionSet, RiskLevel, Tool, ToolDescriptor, ToolExecutionContext, ToolOutput,
};
use serde_json::{json, Value};

pub struct AgentCliManagementTool {
    service: Arc<AgentCliService>,
}
impl AgentCliManagementTool {
    pub fn new(service: Arc<AgentCliService>) -> Self {
        Self { service }
    }
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Input {
    Preview {
        #[serde(flatten)]
        request: AgentCliManagementRequest,
    },
    Apply {
        preview_id: String,
        #[serde(default, rename = "review")]
        _review: Option<Value>,
    },
    Cancel {
        cli_id: String,
    },
}
fn parse(value: Value) -> Result<Input> {
    serde_json::from_value(value)
        .map_err(|e| CoreError::invalid(format!("invalid CLI management input: {e}")))
}
#[async_trait]
impl Tool for AgentCliManagementTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "subagent_manage".into(),
            description: "管理本机 CLI 子代理。先 preview 获取官方版本、实际路径、共享数据和阻塞原因，再 apply 指定 preview_id；预览五分钟内单次有效。install/update 使用独立受管安装并验证版本和协议，失败保留旧版。uninstall 默认 keep_data；full 和 include_shared_data=true 会删除选中的用户数据，必须得到用户明确授权。来源不明不猜测删除。不会登录、发送模型请求或自动启用；安装后需用户在设置中启用。review 由宿主生成供权限审查，不要自行填写。cancel 取消管理操作。".into(),
            parameters: json!({
                "type":"object", "additionalProperties":false, "required":["action"],
                "properties": {
                    "action":{"type":"string","enum":["preview","apply","cancel"]},
                    "cli_id":{"type":"string","enum":catalog().expect("valid bundled CLI catalog").iter().map(|entry|entry.id.clone()).collect::<Vec<_>>()},
                    "operation":{"type":"string","enum":["install","update","uninstall"]},
                    "installation_id":{"type":"string","maxLength":32768},
                    "remove_scope":{"type":"string","enum":["keep_data","full"]},
                    "include_shared_data":{"type":"boolean"},
                    "preview_id":{"type":"string","maxLength":64},
                    "review":{"type":"object","description":"宿主根据 preview_id 覆写的审批上下文"}
                }
            }),
            risk: RiskLevel::High,
            required_permissions: PermissionSet::from_iter_perms([
                Permission::Subagent, Permission::Network,
                Permission::WorkspaceWrite, Permission::ShellSafe,
            ]),
        }
    }
    fn validate_input(&self, mut args: Value) -> Result<Value> {
        if let Input::Apply { preview_id, .. } = parse(args.clone())? {
            args["review"] = serde_json::to_value(self.service.management_review(&preview_id)?)?;
        }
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
        let result = match parse(args)? {
            Input::Preview { request } => {
                serde_json::to_value(self.service.prepare_management(request, context).await?)?
            }
            Input::Apply { preview_id, .. } => {
                serde_json::to_value(self.service.apply_management(&preview_id, context).await?)?
            }
            Input::Cancel { cli_id } => {
                json!({"cancelled":self.service.cancel_management(&cli_id)?})
            }
        };
        Ok(ToolOutput::success(result))
    }
}
