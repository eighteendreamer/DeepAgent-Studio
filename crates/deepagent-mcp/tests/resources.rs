use async_trait::async_trait;
use deepagent_core::{CoreError, Result};
use deepagent_mcp::{
    protocol::{JsonRpcRequest, JsonRpcResponse},
    McpClient, McpRegistry, McpTransport,
};
use deepagent_tools::{Permission, PermissionSet, ToolExecutionContext, ToolRegistry};
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicU64, Ordering},
    Arc, Mutex,
};
use std::time::Duration;

#[derive(Default)]
struct Fixture {
    sent: Mutex<Vec<JsonRpcRequest>>,
    generation: AtomicU64,
    repeat: bool,
    change_generation: bool,
    oversize: bool,
    stall: bool,
}
#[async_trait]
impl McpTransport for Fixture {
    fn connection_generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }
    async fn initialize_session(&self, _: &str) -> Result<Option<Value>> {
        Ok(Some(
            json!({"capabilities":{"resources":{}},"protocolVersion":"2025-11-25","serverInfo":{"name":"fixture","version":"1"}}),
        ))
    }
    async fn send(&self, request: &JsonRpcRequest) -> Result<JsonRpcResponse> {
        self.sent.lock().unwrap().push(request.clone());
        if self.stall {
            std::future::pending::<()>().await;
        }
        let second = request
            .params
            .as_ref()
            .and_then(|p| p["cursor"].as_str())
            .is_some();
        if second && self.change_generation {
            self.generation.fetch_add(1, Ordering::AcqRel);
        }
        let result = match request.method.as_str() {
            "resources/list" => {
                if second {
                    json!({"resources":[{"uri":"fixture://second","name":"second"}],"nextCursor":if self.repeat {Some("next")}else{None}})
                } else {
                    json!({"resources":[{"uri":"fixture://first","name":"first","_meta":{"private":"host-only"}}],"nextCursor":"next","_meta":{"private":"host-only"}})
                }
            }
            "resources/templates/list" => {
                json!({"resourceTemplates":[{"uriTemplate":"fixture://item/{id}","name":"item"}]})
            }
            "resources/read" => {
                json!({"contents":[{"uri":"fixture://first","mimeType":"text/plain","text":if self.oversize {"x".repeat(1024*1024+1)}else{"resource text".into()}}],"_meta":{"private":"host-only"}})
            }
            _ => return Err(CoreError::invalid("fixture unexpected method")),
        };
        Ok(JsonRpcResponse {
            jsonrpc: "2.0".into(),
            id: request.id,
            result: Some(result),
            error: None,
        })
    }
}
async fn make_registry(fixture: Arc<Fixture>) -> Arc<McpRegistry> {
    let client = Arc::new(McpClient::new(fixture));
    client.initialize("resource-tests").await.unwrap();
    let mut registry = McpRegistry::new();
    registry.register("docs", client).await.unwrap();
    Arc::new(registry)
}

#[tokio::test]
async fn sdk_resources_paginate_and_read_through_the_owning_registry() {
    let fixture = Arc::new(Fixture::default());
    let registry = make_registry(fixture.clone()).await;
    let tools = deepagent_mcp::adapters::resources::resource_tools(registry);
    assert_eq!(tools.len(), 3);
    let tool = |name: &str| {
        tools
            .iter()
            .find(|t| t.descriptor().name == name)
            .unwrap()
            .clone()
    };
    let list = tool("list_mcp_resources")
        .invoke(json!({"server":"docs"}))
        .await
        .unwrap();
    assert_eq!(list.value["resources"].as_array().unwrap().len(), 2);
    assert_eq!(list.value["server"], "docs");
    assert!(!list.value.to_string().contains("host-only"));
    assert_eq!(
        fixture.sent.lock().unwrap()[1].params.as_ref().unwrap()["cursor"],
        "next"
    );
    let templates = tool("list_mcp_resource_templates")
        .invoke(json!({"server":"docs"}))
        .await
        .unwrap();
    assert_eq!(
        templates.value["resourceTemplates"][0]["uriTemplate"],
        "fixture://item/{id}"
    );
    let read = tool("read_mcp_resource")
        .invoke(json!({"server":"docs","uri":"fixture://first"}))
        .await
        .unwrap();
    assert_eq!(read.value["contents"][0]["text"], "resource text");
    assert!(!read.value.to_string().contains("host-only"));
    for tool in &tools {
        assert!(tool.should_defer());
        assert!(tool
            .descriptor()
            .required_permissions
            .contains(Permission::Network));
    }
    let mut runtime = ToolRegistry::new();
    for tool in tools {
        runtime.register(tool).unwrap();
    }
    assert!(runtime.visible_to(&PermissionSet::read_only()).is_empty());
}

#[tokio::test]
async fn resources_reject_repeated_cursors_generation_changes_and_unbounded_output() {
    for fixture in [
        Fixture {
            repeat: true,
            ..Default::default()
        },
        Fixture {
            change_generation: true,
            ..Default::default()
        },
    ] {
        let registry = make_registry(Arc::new(fixture)).await;
        assert!(registry
            .list_resources_with_context("docs", ToolExecutionContext::default())
            .await
            .is_err());
    }
    let registry = make_registry(Arc::new(Fixture {
        oversize: true,
        ..Default::default()
    }))
    .await;
    assert!(registry
        .read_resource_with_context("docs", "fixture://first", ToolExecutionContext::default())
        .await
        .is_err());
}

#[tokio::test]
async fn resource_calls_validate_server_cancel_and_timeout_before_dispatch_or_completion() {
    let fixture = Arc::new(Fixture::default());
    let registry = make_registry(fixture.clone()).await;
    assert!(registry
        .read_resource_with_context(
            "foreign",
            "file:///must-not-open",
            ToolExecutionContext::default()
        )
        .await
        .is_err());
    let token = tokio_util::sync::CancellationToken::new();
    token.cancel();
    assert!(registry
        .list_resources_with_context("docs", ToolExecutionContext::from_token(token))
        .await
        .is_err());
    assert!(fixture.sent.lock().unwrap().is_empty());
    let fixture = Arc::new(Fixture {
        stall: true,
        ..Default::default()
    });
    let registry = make_registry(fixture).await;
    let result = tokio::time::timeout(
        Duration::from_secs(1),
        registry.read_resource_with_context(
            "docs",
            "fixture://first",
            ToolExecutionContext::default().with_timeout(Duration::from_millis(20)),
        ),
    )
    .await;
    assert!(result
        .expect("resource timeout is enforced independently of transport")
        .is_err());
}
