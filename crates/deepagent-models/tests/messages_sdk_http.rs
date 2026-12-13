#![cfg(feature = "http")]
#[allow(dead_code)]
#[path = "../../../tests/sdk-protocol-p0/tests/support/http_fixture.rs"]
mod fixture;
use deepagent_models::{
    DeltaObserver, MockTransport, ModelClient, ModelConfig, ModelStreamEvent, ResponseItem,
    ResponseRequest, ToolSchema, WireMode,
};
use fixture::{Fixture, Reply};
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::Duration;

#[derive(Default)]
struct Seen(Vec<ModelStreamEvent>);
impl DeltaObserver for Seen {
    fn on_event(&mut self, event: ModelStreamEvent) {
        self.0.push(event);
    }
}
fn start() -> Value {
    json!({"type":"message_start","message":{"id":"msg-p4","type":"message",
        "role":"assistant","model":"fixture","content":[],"stop_reason":null,
        "stop_sequence":null,"usage":{"input_tokens":3,"output_tokens":0,
        "cache_read_input_tokens":4,"cache_creation_input_tokens":2}}})
}
fn text() -> Vec<Value> {
    vec![
        start(),
        json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"中文 🦀"}}),
        json!({"type":"content_block_stop","index":0}),
        json!({"type":"message_delta","delta":{"stop_reason":"end_turn"},"usage":{"output_tokens":5}}),
        json!({"type":"message_stop"}),
    ]
}
fn sse(events: Vec<Value>) -> Vec<u8> {
    events
        .into_iter()
        .flat_map(|v| format!("event: {}\ndata: {v}\n\n", v["type"].as_str().unwrap()).into_bytes())
        .collect()
}
fn client(f: &Fixture) -> ModelClient {
    let mut config = ModelConfig::deepseek("p4-synthetic").with_wire_mode(WireMode::Messages);
    config.base_url = f.url.clone();
    ModelClient::new(Arc::new(MockTransport::default()), config).with_sdk_runtime(
        deepagent_models::sdk::SdkRuntime::new(
            reqwest_sdk::Client::builder().no_proxy(),
            Default::default(),
        )
        .unwrap(),
    )
}
fn request() -> ResponseRequest {
    ResponseRequest::from_response_items(
        "fixture",
        Some("rules".into()),
        vec![ResponseItem::Message {
            role: "user".into(),
            content: "hello".into(),
        }],
    )
    .with_max_output_tokens(128)
}

#[tokio::test]
async fn messages_uses_sdk_http_and_types_without_implicit_cache() {
    let bytes = sse(text());
    let mut reply = Reply::sse(Vec::new());
    reply.chunks = bytes
        .chunks(1)
        .map(|b| (Duration::ZERO, b.to_vec()))
        .collect();
    let f = Fixture::start(reply).await;
    let response = client(&f)
        .stream_response(request().with_tools(vec![ToolSchema::function(
            "read_file",
            "Read",
            json!({"type":"object"}),
        )]))
        .await
        .unwrap();
    assert_eq!(response.output_text_projection(), "中文 🦀");
    let usage = response.usage.unwrap();
    assert_eq!(
        (
            usage.prompt_tokens,
            usage.completion_tokens,
            usage.prompt_cache_hit_tokens,
            usage.prompt_cache_miss_tokens
        ),
        (9, 5, 4, 5)
    );
    let requests = f.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].line, "POST /v1/messages HTTP/1.1");
    assert_eq!(requests[0].headers["x-api-key"], "p4-synthetic");
    assert!(!requests[0].headers.contains_key("authorization"));
    let body: Value = serde_json::from_slice(&requests[0].body).unwrap();
    assert_eq!(body["tools"][0]["name"], "read_file");
    assert!(!body.to_string().contains("cache_control"));
}

#[tokio::test]
async fn explicit_breakpoint_excludes_dynamic_instructions_and_changes_diagnostics() {
    use deepagent_core::runtime_snapshot::DYNAMIC_INSTRUCTIONS_BOUNDARY;
    let f = Fixture::start(Reply::sse(sse(text()))).await;
    let original = client(&f);
    let mut config = ModelConfig::deepseek("p4-synthetic").with_wire_mode(WireMode::Messages);
    config.base_url = f.url.clone();
    let mut capability = config.capability("fixture");
    capability.messages_cache_system = true;
    config.capabilities = vec![capability];
    let opted_in = ModelClient::new(Arc::new(deepagent_models::ReqwestTransport::new()), config);
    let mut request = request();
    let dynamic = format!("{DYNAMIC_INSTRUCTIONS_BOUNDARY}current state");
    request.instructions = Some(format!("常驻规则{dynamic}"));

    let before = original.cache_prefix_diagnostics(&request, None).unwrap();
    let after = opted_in
        .cache_prefix_diagnostics(&request, Some(&before))
        .unwrap();
    assert_eq!(
        after.cache_scope_fingerprint,
        before.cache_scope_fingerprint
    );
    assert_eq!(after.local_change_reason, "request_configuration_changed");
    assert_eq!(
        after.stable_prefix_fingerprint,
        before.stable_prefix_fingerprint
    );

    opted_in.stream_response(request).await.unwrap();
    let body: Value = serde_json::from_slice(&f.requests()[0].body).unwrap();
    assert_eq!(
        body["system"],
        json!([
            {"text":"常驻规则","type":"text","cache_control":{"type":"ephemeral"}},
            {"text":dynamic,"type":"text"}
        ])
    );
    assert!(body["messages"].to_string().contains("hello"));
}

#[tokio::test]
async fn eof_never_commits_a_closed_tool() {
    let f = Fixture::start(Reply::sse(sse(vec![start(),
        json!({"type":"content_block_start","index":0,"content_block":{"type":"tool_use","id":"call-a","name":"read_file","input":{}}}),
        json!({"type":"content_block_stop","index":0})]))).await;
    let mut seen = Seen::default();
    assert!(client(&f)
        .stream_response_observed(request(), &mut seen)
        .await
        .is_err());
    assert!(seen
        .0
        .iter()
        .any(|e| matches!(e, ModelStreamEvent::ToolCallStarted { .. })));
    assert_eq!(f.requests().len(), 1);
    assert!(!seen.0.iter().any(|e| matches!(
        e,
        ModelStreamEvent::ToolCallCompleted { .. } | ModelStreamEvent::Finished { .. }
    )));
}

#[tokio::test]
async fn sdk_schema_failure_has_no_fallback_or_private_body() {
    let f=Fixture::start(Reply::sse(sse(vec![start(),json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":{"secret":"private-canary"}}})]))).await;
    let error = client(&f).stream_response(request()).await.unwrap_err();
    assert!(!error.to_string().contains("private-canary"));
    assert!(error.to_string().contains("sdk_decode_error"), "{error}");
    assert_eq!(f.requests().len(), 1);
}

#[tokio::test]
async fn sdk_stream_error_preserves_provider_classification() {
    let f = Fixture::start(Reply::sse(sse(vec![
        start(),
        json!({"type":"error","error":{"type":"overloaded_error","message":"private-canary"}}),
    ])))
    .await;
    let error = client(&f).stream_response(request()).await.unwrap_err();
    assert_eq!(
        deepagent_models::classify_model_error(&error),
        deepagent_models::ModelFailureKind::Overloaded
    );
    assert!(!error.to_string().contains("private-canary"));
    assert_eq!(f.requests().len(), 1);
}

#[tokio::test]
async fn cancel_drops_idle_sdk_stream() {
    let mut reply = Reply::sse(sse(vec![start()]));
    reply.hold_open = true;
    let f = Fixture::start(reply).await;
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(150)).await;
        flag.store(true, Ordering::SeqCst);
    });
    let result = tokio::time::timeout(
        Duration::from_secs(2),
        client(&f).stream_response_observed_cancelled(request(), &mut Seen::default(), cancel),
    )
    .await
    .unwrap();
    assert!(result.is_err());
    f.wait_closed().await;
}

#[tokio::test]
async fn invalid_utf8_is_never_replaced_with_lossy_text() {
    let mut events = text();
    events[2]["delta"]["text"] = json!("CANARY");
    let mut bytes = sse(events);
    let position = bytes.windows(6).position(|part| part == b"CANARY").unwrap();
    bytes.splice(position..position + 6, [0xff]);
    let f = Fixture::start(Reply::sse(bytes)).await;
    let error = client(&f).stream_response(request()).await.unwrap_err();
    assert!(error.to_string().contains("sdk_decode_error"), "{error}");
}

#[tokio::test]
async fn invalid_utf8_closes_open_stream_before_eof() {
    let mut reply = Reply::sse(Vec::new());
    reply.hold_open = true;
    reply.chunks = vec![
        (Duration::ZERO, sse(text().into_iter().take(3).collect())),
        (Duration::from_millis(30), vec![0xff]),
    ];
    let f = Fixture::start(reply).await;
    let mut seen = Seen::default();
    let error = tokio::time::timeout(
        Duration::from_secs(2),
        client(&f).stream_response_observed(request(), &mut seen),
    )
    .await
    .unwrap()
    .unwrap_err();
    assert!(error.to_string().contains("invalid UTF-8"));
    assert!(seen
        .0
        .iter()
        .any(|event| matches!(event,ModelStreamEvent::ContentDelta{text} if text=="中文 🦀")));
    f.wait_closed().await;
}

#[tokio::test]
async fn unknown_events_and_ping_are_owned_by_sdk_and_preserve_text() {
    let mut data=b"event: ping\ndata: {\"type\":\"ping\"}\n\nevent: future_event\ndata: {\"private\":\"canary\"}\n\n".to_vec();
    data.extend(sse(text()));
    let f = Fixture::start(Reply::sse(data)).await;
    assert_eq!(
        client(&f)
            .stream_response(request())
            .await
            .unwrap()
            .output_text_projection(),
        "中文 🦀"
    );
}

#[tokio::test]
async fn http_failure_preserves_metadata_and_sdk_does_not_retry() {
    let mut reply = Reply::json(
        429,
        json!({"error":{"type":"rate_limit_error","message":"private-canary"}}),
    );
    reply.headers.extend([
        ("request-id".into(), "p4-request".into()),
        ("retry-after".into(), "2".into()),
    ]);
    let f = Fixture::start(reply).await;
    let error = client(&f).stream_response(request()).await.unwrap_err();
    assert!(
        matches!(&error,deepagent_core::CoreError::Provider{status:Some(429),request_id:Some(id),retry_after_ms:Some(2000),..} if id=="p4-request")
    );
    assert!(!error.to_string().contains("private-canary"));
    assert_eq!(f.requests().len(), 1);
}

#[tokio::test]
async fn stream_context_error_is_classified_without_exposing_provider_text() {
    let f=Fixture::start(Reply::sse(sse(vec![start(),json!({"type":"error","error":{"type":"invalid_request_error","message":"maximum context length exceeded private-canary"}})]))).await;
    let error = client(&f).stream_response(request()).await.unwrap_err();
    assert_eq!(
        deepagent_models::classify_model_error(&error),
        deepagent_models::ModelFailureKind::ContextOverflow
    );
    assert!(!error.to_string().contains("private-canary"));
}

#[tokio::test]
async fn sdk_inference_does_not_follow_even_same_origin_redirects() {
    let mut reply = Reply::json(307, json!({}));
    reply.headers.push(("location".into(), "/v1/other".into()));
    let f = Fixture::start(reply).await;
    assert!(client(&f).stream_response(request()).await.is_err());
    assert_eq!(f.requests().len(), 1);
}
