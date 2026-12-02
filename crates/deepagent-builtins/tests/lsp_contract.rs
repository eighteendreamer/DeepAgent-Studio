use async_trait::async_trait;
use deepagent_builtins::{
    lsp_tools::{LspBackend, LspQuery, LspTool},
    WorkspaceRoot,
};
use deepagent_core::Result;
use deepagent_tools::{Permission, RiskLevel, Tool, ToolExecutionContext};
use serde_json::{json, Value};
use std::sync::{Arc, Mutex};

#[derive(Default)]
struct Backend(Mutex<Vec<LspQuery>>);
#[async_trait]
impl LspBackend for Backend {
    async fn query(&self, query: LspQuery, context: ToolExecutionContext) -> Result<Value> {
        assert!(!context.is_cancelled());
        self.0.lock().unwrap().push(query);
        Ok(json!({"contents":{"kind":"plaintext","value":"fixture hover"}}))
    }
}

#[tokio::test]
async fn lsp_tool_validates_workspace_and_utf16_position_before_calling_configured_backend() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("main.rs"), "let 示例 = 1;\n").unwrap();
    let backend = Arc::new(Backend::default());
    let tool = LspTool::new(WorkspaceRoot::new(dir.path()), backend.clone());
    let output = tool
        .invoke(json!({"operation":"hover","path":"main.rs","line":1,"character":5}))
        .await
        .unwrap();
    assert!(output.ok);
    assert_eq!(output.value["result"]["contents"]["value"], "fixture hover");
    {
        let calls = backend.0.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].line, 0);
        assert_eq!(calls[0].character, 4);
        assert!(calls[0].text.contains("示例"));
    }
    for args in [
        json!({"operation":"hover","path":"../outside.rs","line":1,"character":1}),
        json!({"operation":"hover","path":"main.rs","line":99,"character":1}),
        json!({"operation":"hover","path":"main.rs","line":1,"character":999}),
        json!({"operation":"rename","path":"main.rs","line":1,"character":1}),
    ] {
        let result = tool.invoke(args).await;
        assert!(result.is_err() || !result.unwrap().ok);
    }
    let token = tokio_util::sync::CancellationToken::new();
    token.cancel();
    let result = tool
        .invoke_with_context(
            json!({"operation":"hover","path":"main.rs","line":1,"character":1}),
            ToolExecutionContext::from_token(token),
        )
        .await;
    assert!(result.is_err() || !result.unwrap().ok);
    assert_eq!(backend.0.lock().unwrap().len(), 1);
    assert!(tool.should_defer());
    assert_eq!(tool.descriptor().risk, RiskLevel::High);
    assert!(tool
        .descriptor()
        .required_permissions
        .contains(Permission::ShellSafe));
}

struct ResultBackend(Value);
#[async_trait]
impl LspBackend for ResultBackend {
    async fn query(&self, _: LspQuery, _: ToolExecutionContext) -> Result<Value> {
        Ok(self.0.clone())
    }
}

#[tokio::test]
async fn lsp_filters_unauthorized_locations_and_rejects_surrogate_midpoints_and_large_results() {
    let dir = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("main.rs"), "😀x\n").unwrap();
    std::fs::write(outside.path().join("private.rs"), "private").unwrap();
    let allowed = url::Url::from_file_path(dir.path().join("main.rs")).unwrap();
    let denied = url::Url::from_file_path(outside.path().join("private.rs")).unwrap();
    let tool = LspTool::new(
        WorkspaceRoot::new(dir.path()),
        Arc::new(ResultBackend(json!([
            {"uri":allowed.as_str(),"range":{"start":{"line":0,"character":0},"end":{"line":0,"character":2}}},
            {"targetUri":denied.as_str()},{"uri":"https://example.com/private"}
        ]))),
    );
    let result = tool
        .invoke(json!({"operation":"definition","path":"main.rs","line":1,"character":3}))
        .await
        .unwrap();
    assert_eq!(result.value["result"].as_array().unwrap().len(), 1);
    assert!(tool
        .invoke(json!({"operation":"hover","path":"main.rs","line":1,"character":2}))
        .await
        .is_err());
    let huge = LspTool::new(
        WorkspaceRoot::new(dir.path()),
        Arc::new(ResultBackend(json!({"contents":"x".repeat(256*1024)}))),
    );
    assert!(huge
        .invoke(json!({"operation":"document_symbols","path":"main.rs"}))
        .await
        .is_err());
}
