use async_trait::async_trait;
use deepagent_builtins::{SubagentRequest, SubagentRunner, TaskTool};
use deepagent_core::Result;
use deepagent_tools::{PermissionSet, Tool, ToolRegistry};
use serde_json::json;
use std::sync::{Arc, Mutex};

struct Runner(Arc<Mutex<Vec<SubagentRequest>>>);
#[async_trait]
impl SubagentRunner for Runner {
    async fn run(&self, request: SubagentRequest) -> Result<String> {
        self.0.lock().unwrap().push(request);
        Ok("done".into())
    }
}

#[tokio::test]
async fn cli_selection_is_independent_of_native_roles_and_requires_subagent_permission() {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let mut registry = ToolRegistry::new();
    registry
        .register(Arc::new(TaskTool::new(
            Runner(requests.clone()),
            ["explore".into()],
        )))
        .unwrap();
    let args = json!({"description":"fixture","prompt":"run","cli_id":"codex"});
    assert!(registry
        .invoke("task", args.clone(), &PermissionSet::read_only(), true)
        .await
        .is_err());
    assert!(
        registry
            .invoke("task", args, &PermissionSet::developer(), true)
            .await
            .unwrap()
            .ok
    );
    let captured = requests.lock().unwrap();
    assert_eq!(captured.len(), 1);
    assert_eq!(captured[0].cli_id.as_deref(), Some("codex"));
    assert!(captured[0].subagent_type.is_none());
}

#[tokio::test]
async fn external_cli_does_not_silently_ignore_native_execution_restrictions() {
    let requests = Arc::new(Mutex::new(Vec::new()));
    let tool = TaskTool::new(Runner(requests.clone()), ["explore".into()]);
    for extra in [
        json!({"subagent_type":"explore"}),
        json!({"allowed_tools":["read_file"]}),
        json!({"fork":true}),
        json!({"skills":["skill"]}),
        json!({"effort":"high"}),
        json!({"schema":{"type":"object"}}),
    ] {
        let mut args = json!({"prompt":"run","cli_id":"codex"});
        args.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        assert!(!tool.invoke(args).await.unwrap().ok);
    }
    assert!(requests.lock().unwrap().is_empty());
    let legacy: SubagentRequest =
        serde_json::from_value(json!({"description":"old","prompt":"old"})).unwrap();
    assert!(legacy.cli_id.is_none());
}
