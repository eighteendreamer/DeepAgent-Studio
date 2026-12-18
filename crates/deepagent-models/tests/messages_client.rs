use deepagent_models::{
    MockTransport, ModelClient, ModelConfig, ResponseItem, ResponseRequest, WireMode,
};
use serde_json::{json, Value};
use std::sync::Arc;
#[allow(dead_code)]
#[path = "../../../tests/sdk-protocol-p0/tests/support/http_fixture.rs"]
mod fixture;
#[path = "support/sse_protocol_fixture.rs"]
mod wire;
async fn serve() -> fixture::Fixture {
    fixture::Fixture::start(fixture::Reply::sse(wire::encode(
        wire::start(WireMode::Messages)
            .into_iter()
            .chain([wire::delta(WireMode::Messages, "ok", 0)])
            .chain(wire::finish(WireMode::Messages, "ok", 1)),
    )))
    .await
}
fn client(f: &fixture::Fixture) -> ModelClient {
    let mut config = ModelConfig::deepseek("fixture-key").with_wire_mode(WireMode::Messages);
    config.base_url = format!("{}/v1/", f.url);
    ModelClient::new(Arc::new(MockTransport::default()), config).with_sdk_runtime(
        deepagent_models::sdk::SdkRuntime::new(
            reqwest_sdk::Client::builder().no_proxy(),
            Default::default(),
        )
        .unwrap(),
    )
}
#[tokio::test]
async fn tool_route_messages_references_only_current_search_results() {
    let f = serve().await;
    let mut config = ModelConfig::deepseek("fixture-key").with_wire_mode(WireMode::Messages);
    config.base_url = format!("{}/v1/", f.url);
    let mut cap = config.capability("fixture-model");
    cap.tool_protocol = Some(deepagent_models::ToolProtocol {
        messages_tool_reference: true,
        tool_update: Some(deepagent_models::ToolUpdate::InHistory),
        ..Default::default()
    });
    config.capabilities.push(cap);
    let client = ModelClient::new(Arc::new(MockTransport::default()), config).with_sdk_runtime(
        deepagent_models::sdk::SdkRuntime::new(
            reqwest_sdk::Client::builder().no_proxy(),
            Default::default(),
        )
        .unwrap(),
    );
    let request = ResponseRequest::from_response_items("fixture-model", None,
        serde_json::from_value(json!([
            {"type":"message","role":"user","content":"example"},
            {"type":"function_call","call_id":"s1","name":"tool_search","arguments":"{}"},
            {"type":"function_call_output","call_id":"s1","output":"{\"loaded\":[\"find\",\"revoked\"]}"}
        ])).unwrap()).with_max_output_tokens(128)
        .with_tools(["tool_search","find"].map(|name|deepagent_models::ToolSchema::function(
            name,"desc",json!({"type":"object","properties":{},"additionalProperties":false}))).to_vec());
    let expected = client.project_request_tools(&request).unwrap().1;
    client.stream_response(request).await.unwrap();
    let body: Value = serde_json::from_slice(&f.requests()[0].body).unwrap();
    assert_eq!(body["tools"], json!(expected.tools));
    assert_eq!(body["tools"][1]["defer_loading"], true);
    assert!(body["tools"][0].get("defer_loading").is_none());
    let parts = body["messages"][2]["content"][0]["content"]
        .as_array()
        .unwrap();
    assert_eq!(parts.len(), 2);
    assert_eq!(
        parts[1],
        json!({"type":"tool_reference","tool_name":"find"})
    );
}

#[tokio::test]
async fn p2_messages_replays_search_as_a_pair_and_checks_budget_before_http() {
    let f = serve().await;
    let mut config = ModelConfig::deepseek("fixture-key").with_wire_mode(WireMode::Messages);
    config.base_url = format!("{}/v1/", f.url);
    let mut cap = config.capability("fixture-model");
    cap.tool_protocol = Some(deepagent_models::ToolProtocol {
        native_search: true,
        namespaces: true,
        max_description_chars: Some(4),
        ..Default::default()
    });
    config.capabilities.push(cap);
    let make_client = |config| {
        ModelClient::new(Arc::new(MockTransport::default()), config).with_sdk_runtime(
            deepagent_models::sdk::SdkRuntime::new(
                reqwest_sdk::Client::builder().no_proxy(),
                Default::default(),
            )
            .unwrap(),
        )
    };
    let request = ResponseRequest::from_response_items("fixture-model",None,
        serde_json::from_value(json!([
            {"type":"message","role":"user","content":"example"},
            {"type":"tool_search_call","id":"ts","call_id":"call1","execution":"client",
                "status":"completed","arguments":{"query":"find"}},
            {"type":"tool_search_output","execution":"client","call_id":"call1","status":"completed",
                "tools":[{"type":"function","name":"mcp__docs__find","description":"stale"}]}
        ])).unwrap())
        .with_max_output_tokens(128)
        .with_tools(["tool_search","mcp__docs__find"].map(|name| deepagent_models::ToolSchema::function(
            name,"find documents",json!({"type":"object"}))).to_vec());
    let c = make_client(config.clone());
    let expected = c.project_request_tools(&request).unwrap().1;
    c.stream_response(request.clone()).await.unwrap();
    let body: Value = serde_json::from_slice(&f.requests()[0].body).unwrap();
    assert_eq!(body["tools"], json!(expected.tools));
    assert_eq!(body["tools"][1]["description"], "find");
    assert_eq!(body["messages"][1]["content"][0]["id"], "call1");
    assert_eq!(body["messages"][2]["content"][0]["tool_use_id"], "call1");
    assert!(!body.to_string().contains("stale"));
    config.capabilities[0]
        .tool_protocol
        .as_mut()
        .unwrap()
        .max_total_bytes = Some(1);
    let error = make_client(config)
        .stream_response(request)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("max_total_bytes"));
    assert_eq!(f.requests().len(), 1);
}

#[tokio::test]
async fn messages_sdk_preserves_signed_history_tools_and_system_without_cache_injection() {
    let f = serve().await;
    let client = client(&f);
    let request = ResponseRequest::from_response_items(
        "fixture-model",
        Some("rules".into()),
        vec![
            ResponseItem::Message {
                role: "user".into(),
                content: "hello".into(),
            },
            ResponseItem::Reasoning {
                id: None,
                content: "thought".into(),
                signature: Some("signature".into()),
                responses_replay: None,
            },
            ResponseItem::FunctionCall {
                call_id: "call-1".into(),
                name: "read_file".into(),
                arguments: "{}".into(),
            },
            ResponseItem::FunctionCallOutput {
                call_id: "call-1".into(),
                output: deepagent_core::tool_content::ToolResultBody::Text("result".into()),
            },
        ],
    )
    .with_max_output_tokens(128)
    .with_tools(vec![deepagent_models::ToolSchema::function(
        "read_file",
        "Read",
        json!({"type":"object"}),
    )]);
    let response = client.stream_response(request).await.unwrap();
    assert_eq!(response.output_text_projection(), "ok");
    let requests = f.requests();
    let sent = &requests[0];
    let body: Value = serde_json::from_slice(&sent.body).unwrap();
    assert_eq!(sent.line, "POST /v1/messages HTTP/1.1");
    assert_eq!(body["system"], json!([{"type":"text","text":"rules"}]));
    assert_eq!(body["messages"][1]["content"][0]["signature"], "signature");
    assert_eq!(body["messages"][1]["content"][1]["id"], "call-1");
    assert_eq!(body["messages"][2]["content"][0]["tool_use_id"], "call-1");
    assert!(!body.to_string().contains("cache_control"));
    assert!(body.get("thinking").is_none());
    assert_eq!(
        json!(
            client
                .project_tool_schemas(
                    "fixture-model",
                    &[deepagent_models::ToolSchema::function(
                        "read_file",
                        "Read",
                        json!({"type":"object"})
                    )]
                )
                .unwrap()
                .tools
        ),
        body["tools"]
    );
}

#[test]
fn messages_endpoint_appends_protocol_path_to_base_url_once() {
    for (base, expected) in [
        (
            "https://api.deepseek.com",
            "https://api.deepseek.com/v1/messages",
        ),
        (
            "https://api.anthropic.com",
            "https://api.anthropic.com/v1/messages",
        ),
        (
            "https://api.anthropic.com/v1/",
            "https://api.anthropic.com/v1/messages",
        ),
        (
            "https://api.deepseek.com/anthropic",
            "https://api.deepseek.com/anthropic/v1/messages",
        ),
        (
            "https://api.deepseek.com/anthropic/v1///",
            "https://api.deepseek.com/anthropic/v1/messages",
        ),
        (
            "https://provider.test/tenant/v10",
            "https://provider.test/tenant/v10/v1/messages",
        ),
    ] {
        let mut config = ModelConfig::deepseek("synthetic").with_wire_mode(WireMode::Messages);
        config.base_url = base.into();
        assert_eq!(config.messages_endpoint(), expected);
    }
}

#[tokio::test]
async fn messages_history_keeps_runtime_snapshots_at_the_original_turn() {
    use deepagent_core::runtime_snapshot::RuntimeSnapshot;

    let f = serve().await;
    let client = client(&f);
    let snapshot = |revision, context: &str| {
        RuntimeSnapshot {
            version: 1,
            series: 1,
            revision,
            stable_rules_sha256: "a".repeat(64),
            context: context.into(),
        }
        .to_item()
    };
    let text = |role: &str, content: &str| ResponseItem::Message {
        role: role.into(),
        content: content.into(),
    };
    let mut history = vec![
        text("user", "first question"),
        snapshot(1, "first environment"),
    ];
    let request = |items: &[ResponseItem]| {
        ResponseRequest::from_response_items(
            "fixture-model",
            Some("stable rules".into()),
            items.to_vec(),
        )
        .with_max_output_tokens(128)
    };
    client.stream_response(request(&history)).await.unwrap();
    let first: Value = serde_json::from_slice(&f.requests()[0].body).unwrap();
    history.extend([
        text("assistant", "first answer"),
        text("user", "next question"),
        snapshot(2, "changed environment"),
    ]);
    client.stream_response(request(&history)).await.unwrap();
    let next: Value = serde_json::from_slice(&f.requests()[1].body).unwrap();
    assert_eq!(
        first["system"], next["system"],
        "the changing context must not move to the system head"
    );
    assert_eq!(first["messages"][0], next["messages"][0]);
    assert!(next["messages"][0]
        .to_string()
        .contains("first environment"));
    assert!(next["messages"][2]
        .to_string()
        .contains("changed environment"));
}
