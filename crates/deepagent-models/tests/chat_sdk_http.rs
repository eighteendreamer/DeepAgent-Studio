#![cfg(feature = "http")]
#[allow(dead_code)]
#[path = "../../../tests/sdk-protocol-p0/tests/support/http_fixture.rs"]
mod fixture;
use deepagent_core::message::{Message, ToolCall};
use deepagent_models::{
    DeltaObserver, FinishReason, ModelClient, ModelConfig, ModelStreamEvent, ReqwestTransport,
    ResponseRequest, ToolSchema, WireMode,
};
use fixture::{Fixture, Reply};
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Default)]
struct Seen(Vec<ModelStreamEvent>);
impl DeltaObserver for Seen {
    fn on_event(&mut self, e: ModelStreamEvent) {
        self.0.push(e);
    }
}
fn chunk(delta: Value, reason: Value) -> Value {
    json!({"id":"chat-p3","object":"chat.completion.chunk","created":1,"model":"fixture",
        "choices":[{"index":0,"delta":delta,"finish_reason":reason}]})
}
fn usage() -> Value {
    json!({"id":"chat-p3","object":"chat.completion.chunk","created":1,"model":"fixture","choices":[],
        "usage":{"prompt_tokens":9,"completion_tokens":3,"total_tokens":12,
        "prompt_cache_hit_tokens":4,"prompt_cache_miss_tokens":5,
        "completion_tokens_details":{"reasoning_tokens":2}}})
}
async fn serve(events: Vec<Value>, done: bool) -> Fixture {
    let mut data: Vec<u8> = events
        .into_iter()
        .flat_map(|v| format!("data: {v}\n\n").into_bytes())
        .collect();
    if done {
        data.extend_from_slice(b"data: [DONE]\n\n");
    }
    Fixture::start(Reply::sse(data)).await
}
fn client(f: &Fixture) -> ModelClient {
    let mut config =
        ModelConfig::deepseek("p3-synthetic").with_wire_mode(WireMode::ChatCompletions);
    config.base_url = f.url.clone();
    ModelClient::new(Arc::new(ReqwestTransport::new()), config).with_sdk_runtime(
        deepagent_models::sdk::SdkRuntime::new(
            reqwest_sdk::Client::builder().no_proxy(),
            Default::default(),
        )
        .unwrap(),
    )
}
fn request() -> ResponseRequest {
    ResponseRequest::new("fixture", vec![Message::user("synthetic")])
}

#[tokio::test]
async fn sdk_must_distinguish_chat_eof_from_done() {
    let f = serve(
        vec![chunk(json!({"content":"partial"}), json!("stop"))],
        false,
    )
    .await;
    let mut stream = client(&f)
        .stream_sdk(
            deepagent_models::sdk::SdkRequest::Chat(
                async_openai::types::chat::CreateChatCompletionRequest {
                    model: "fixture".into(),
                    messages: vec![
                        async_openai::types::chat::ChatCompletionRequestUserMessage::from(
                            "synthetic",
                        )
                        .into(),
                    ],
                    ..Default::default()
                },
            ),
            Arc::new(std::sync::atomic::AtomicBool::new(false)),
        )
        .await
        .unwrap();
    assert!(stream.next().await.unwrap().is_some());
    assert!(
        stream.next().await.is_err(),
        "SDK must not hide a missing [DONE]"
    );
}

#[tokio::test]
async fn sparse_usage_tail_requires_a_finished_identified_choice() {
    let tail = json!({"object":"chat.completion.chunk","choices":[],"usage":usage()["usage"]});
    let stop = chunk(json!({"content":"answer"}), json!("stop"));
    let f = serve(vec![stop.clone(), tail.clone()], true).await;
    let response = client(&f).stream_response(request()).await.unwrap();
    assert_eq!(response.output_text_projection(), "answer");
    assert_eq!(response.usage.unwrap().total_tokens, 12);
    assert_eq!(f.requests().len(), 1);

    let mut conflict = tail.clone();
    conflict["id"] = json!("another");
    let mut missing = stop.clone();
    missing.as_object_mut().unwrap().remove("id");
    for events in [
        vec![tail.clone(), stop.clone()],
        vec![chunk(json!({}), Value::Null), tail.clone(), stop.clone()],
        vec![stop.clone(), conflict],
        vec![stop, json!({"object":"unknown","choices":[]})],
        vec![missing, tail],
    ] {
        let f = serve(events, true).await;
        assert!(client(&f).stream_response(request()).await.is_err());
        assert_eq!(f.requests().len(), 1);
    }
}

#[tokio::test]
async fn model_mismatch_only_discards_a_trailer_for_the_same_finished_request() {
    let mut tail = usage();
    tail["model"] = json!("different");
    let stop = chunk(json!({"content":"answer"}), json!("stop"));
    let f = serve(vec![stop.clone(), tail.clone()], true).await;
    let mut seen = Seen::default();
    let response = client(&f)
        .stream_response_observed(request(), &mut seen)
        .await
        .unwrap();
    assert_eq!(response.output_text_projection(), "answer");
    assert!(response.usage.is_none() && response.raw_usage.is_none());
    assert!(!seen
        .0
        .iter()
        .any(|e| matches!(e, ModelStreamEvent::Usage { .. })));

    let mut changed = stop.clone();
    changed["model"] = json!("different");
    tail["id"] = json!("different-id");
    for events in [
        vec![chunk(json!({"content":"start"}), Value::Null), changed],
        vec![stop, tail],
    ] {
        let f = serve(events, true).await;
        assert!(client(&f).stream_response(request()).await.is_err());
    }
}

#[tokio::test]
async fn optional_usage_never_replaces_a_valid_answer_or_invents_charges() {
    for usage in [
        Value::Null,
        json!({}),
        json!({"prompt_tokens":"private-canary","completion_tokens":7,"total_tokens":7}),
        json!({"prompt_tokens":9,"completion_tokens":3,"total_tokens":99}),
        json!({"prompt_tokens":9,"completion_tokens":3,"total_tokens":12,
            "prompt_tokens_details":{"cached_tokens":10}}),
    ] {
        let f = serve(
            vec![
                chunk(json!({"content":"done"}), json!("stop")),
                json!({"object":"chat.completion.chunk","choices":[],"usage":usage}),
            ],
            true,
        )
        .await;
        let mut seen = Seen::default();
        let response = client(&f)
            .stream_response_observed(request(), &mut seen)
            .await
            .unwrap();
        assert_eq!(response.output_text_projection(), "done");
        assert!(response.usage.is_none() && response.raw_usage.is_none());
        assert!(!seen
            .0
            .iter()
            .any(|e| matches!(e, ModelStreamEvent::Usage { .. })));
        assert_eq!(f.requests().len(), 1);
    }
}

#[tokio::test]
async fn empty_legacy_call_on_finish_is_only_a_placeholder() {
    for (legacy, valid) in [
        (json!({"name":"","arguments":""}), true),
        (json!({"name":"first","arguments":""}), false),
        (json!({"name":"","arguments":"{}"}), false),
    ] {
        let f = serve(
            vec![
                chunk(json!({"content":"ok"}), Value::Null),
                chunk(json!({"function_call":legacy}), json!("stop")),
            ],
            true,
        )
        .await;
        let result = client(&f).stream_response(request()).await;
        assert_eq!(result.is_ok(), valid);
        if let Ok(response) = result {
            assert_eq!(response.output_text_projection(), "ok");
            assert!(response.tool_invocations_from_items().is_empty());
        }
    }
}

#[tokio::test]
async fn empty_continuation_identity_keeps_parallel_calls_separate() {
    let f = serve(
        vec![
            chunk(
                json!({"tool_calls":[
                    {"index":0,"id":"a","function":{"name":"first","arguments":"{"}},
                    {"index":1,"id":"b","function":{"name":"second","arguments":"{"}}
                ]}),
                Value::Null,
            ),
            chunk(
                json!({"tool_calls":[
                    {"index":1,"id":"","function":{"name":"","arguments":"\"x\":2}"}},
                    {"index":0,"id":"","function":{"name":"","arguments":"\"x\":1}"}}
                ]}),
                json!("tool_calls"),
            ),
        ],
        true,
    )
    .await;
    let result = client(&f).stream_response(request()).await.unwrap();
    let calls = result.tool_invocations_from_items();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, "a");
    assert_eq!(calls[0].2, json!({"x":1}));
    assert_eq!(calls[1].0, "b");
    assert_eq!(calls[1].2, json!({"x":2}));
}

#[tokio::test]
async fn malformed_envelope_is_rejected_without_permissive_fallback() {
    let f = serve(
        vec![json!({"choices":[{"delta":{"content":"bad"},"finish_reason":"stop"}]})],
        true,
    )
    .await;
    assert!(client(&f).stream_response(request()).await.is_err());
    assert_eq!(f.requests().len(), 1);
}

#[tokio::test]
async fn typed_request_replays_reasoning_and_uses_standard_identity_and_token_fields() {
    let f = serve(
        vec![chunk(json!({"content":"ok"}), json!("stop")), usage()],
        true,
    )
    .await;
    let assistant = Message::assistant("")
        .with_reasoning("replay reasoning")
        .with_tool_calls(vec![ToolCall {
            id: "call-old".into(),
            name: "read_file".into(),
            arguments: json!({"path":"a"}),
        }]);
    let mut req = ResponseRequest::new(
        "fixture",
        vec![
            Message::user("first"),
            assistant,
            Message::tool_result("call-old", "result"),
            Message::user("continue"),
        ],
    )
    .with_max_output_tokens(128);
    req.user = Some("explicit-user".into());
    req.top_logprobs = Some(2);
    client(&f).stream_response(req).await.unwrap();
    let wire: Value = serde_json::from_slice(&f.requests()[0].body).unwrap();
    assert_eq!(wire["max_completion_tokens"], 128);
    assert_eq!(wire["user"], "explicit-user");
    assert!(wire.get("user_id").is_none());
    assert!(wire.get("max_tokens").is_none());
    assert!(wire.get("thinking").is_none());
    assert_eq!(wire["top_logprobs"], 2);
    assert_eq!(wire["messages"][1]["reasoning_content"], "replay reasoning");
    assert_eq!(wire["messages"][2]["tool_call_id"], "call-old");
}

#[tokio::test]
async fn usage_and_reasoning_are_observed_once_and_unknown_fields_are_not_retained() {
    let mut measured = usage();
    measured["usage"]["private"] = json!("never-log");
    let f = serve(
        vec![
            chunk(json!({"reasoning_content":"thought"}), Value::Null),
            chunk(json!({"content":"answer"}), json!("stop")),
            measured,
        ],
        true,
    )
    .await;
    let mut seen = Seen::default();
    let result = client(&f)
        .stream_response_observed(request(), &mut seen)
        .await
        .unwrap();
    assert_eq!(result.output_text_projection(), "answer");
    assert_eq!(
        result.reasoning_text_projection().as_deref(),
        Some("thought")
    );
    let u = result.usage.unwrap();
    assert_eq!(
        (
            u.prompt_cache_hit_tokens,
            u.prompt_cache_miss_tokens,
            u.reasoning_tokens
        ),
        (4, 5, 2)
    );
    assert!(!result.raw_usage.unwrap().to_string().contains("never-log"));
    assert_eq!(
        seen.0
            .iter()
            .filter(|e| matches!(e, ModelStreamEvent::Usage { .. }))
            .count(),
        1
    );
}

#[tokio::test]
async fn missing_done_or_finish_reason_never_commits_tools_or_success() {
    for (finish, done) in [(json!("tool_calls"), false), (Value::Null, true)] {
        let f = serve(
            vec![chunk(
                json!({"tool_calls":[{"index":0,"id":"call-a","type":"function",
            "function":{"name":"read_file","arguments":"{}"}}]}),
                finish,
            )],
            done,
        )
        .await;
        let mut seen = Seen::default();
        assert!(client(&f)
            .stream_response_observed(request(), &mut seen)
            .await
            .is_err());
        assert!(!seen.0.iter().any(|e| matches!(
            e,
            ModelStreamEvent::ToolCallCompleted { .. } | ModelStreamEvent::Finished { .. }
        )));
    }
}

#[tokio::test]
async fn parallel_tool_drafts_commit_in_index_order_only_after_valid_completion() {
    let f=serve(vec![chunk(json!({"tool_calls":[
        {"index":1,"id":"call-b","type":"function","function":{"name":"read_file","arguments":"{\"path\":"}},
        {"index":0,"id":"call-a","type":"function","function":{"name":"read_file","arguments":"{}"}}]}),Value::Null),
        chunk(json!({"tool_calls":[{"index":1,"function":{"arguments":"\"b\"}"}}]}),json!("tool_calls")),usage()],true).await;
    let mut seen = Seen::default();
    let result = client(&f)
        .stream_response_observed(
            request().with_tools(vec![ToolSchema::function(
                "read_file",
                "Read",
                json!({"type":"object"}),
            )]),
            &mut seen,
        )
        .await
        .unwrap();
    assert_eq!(result.finish_reason, Some(FinishReason::ToolCalls));
    let calls = result.tool_invocations_from_items();
    assert_eq!(
        (&calls[0].0, &calls[1].0),
        (&"call-a".to_string(), &"call-b".to_string())
    );
    assert_eq!(
        seen.0
            .iter()
            .filter(|e| matches!(e, ModelStreamEvent::ToolCallCompleted { .. }))
            .count(),
        2
    );
}

#[tokio::test]
async fn conflicting_or_invalid_tool_drafts_do_not_publish_any_executable_call() {
    for tail in [
        json!({"index":0,"id":"changed"}),
        json!({"index":1,"id":"call-a","type":"function","function":{"name":"read_file","arguments":"{}"}}),
        json!({"index":0,"function":{"arguments":"bad"}}),
    ] {
        let f=serve(vec![chunk(json!({"tool_calls":[{"index":0,"id":"call-a","type":"function","function":{"name":"read_file","arguments":"{}"}}]}),Value::Null),
            chunk(json!({"tool_calls":[tail]}),json!("tool_calls"))],true).await;
        let mut seen = Seen::default();
        assert!(client(&f)
            .stream_response_observed(request(), &mut seen)
            .await
            .is_err());
        assert!(!seen
            .0
            .iter()
            .any(|e| matches!(e, ModelStreamEvent::ToolCallCompleted { .. })));
    }
}

#[tokio::test]
async fn interrupted_finishes_keep_usage_but_never_promote_tool_drafts() {
    for reason in [
        "length",
        "content_filter",
        "aborted",
        "insufficient_system_resource",
    ] {
        let f=serve(vec![chunk(json!({"content":"partial","tool_calls":[{"index":0,"id":"draft","type":"function","function":{"name":"read_file","arguments":"{"}}]}),json!(reason)),usage()],true).await;
        let mut seen = Seen::default();
        let result = client(&f)
            .stream_response_observed(request(), &mut seen)
            .await
            .unwrap();
        assert_eq!(serde_json::to_value(result.finish_reason).unwrap(), reason);
        assert!(result.usage.is_some());
        assert!(result.tool_invocations_from_items().is_empty());
        assert!(!seen
            .0
            .iter()
            .any(|e| matches!(e, ModelStreamEvent::ToolCallCompleted { .. })));
    }
}

#[tokio::test]
async fn invalid_choice_identity_and_unknown_finish_fail_closed() {
    let mut wrong_index = chunk(json!({"content":"other"}), json!("stop"));
    wrong_index["choices"][0]["index"] = json!(1);
    let mut multi = chunk(json!({"content":"first"}), json!("stop"));
    let choice = multi["choices"][0].clone();
    multi["choices"].as_array_mut().unwrap().push(choice);
    let mut changed = chunk(json!({"content":"other"}), json!("stop"));
    changed["id"] = json!("other-id");
    for event in [
        wrong_index,
        multi,
        changed,
        chunk(json!({"content":"other"}), json!("future-reason")),
    ] {
        let f = serve(
            vec![chunk(json!({"content":"first"}), Value::Null), event],
            true,
        )
        .await;
        let mut seen = Seen::default();
        assert!(client(&f)
            .stream_response_observed(request(), &mut seen)
            .await
            .is_err());
        assert!(!seen
            .0
            .iter()
            .any(|e| matches!(e, ModelStreamEvent::Finished { .. })));
    }
}

#[tokio::test]
async fn images_use_inline_or_explicit_sdk_file_parts_without_automatic_upload() {
    const PNG:&str="data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+ip1sAAAAASUVORK5CYII=";
    for file in [false, true] {
        let f = serve(vec![chunk(json!({"content":"ok"}), json!("stop"))], true).await;
        let image = deepagent_core::message::MessageAttachment {
            id: "image".into(),
            kind: "image".into(),
            media_type: Some("image/png".into()),
            path: None,
            sha256: None,
        };
        let mut req = ResponseRequest::new(
            "fixture",
            vec![Message::user("image").with_attachments(vec![image])],
        );
        if file {
            req.image_file_ids
                .insert("image".into(), "file-explicit".into());
        } else {
            req.attachment_data_urls.insert("image".into(), PNG.into());
        }
        client(&f).stream_response(req).await.unwrap();
        assert_eq!(f.requests().len(), 1);
        assert!(f.requests()[0].line.contains("/chat/completions"));
        let wire: Value = serde_json::from_slice(&f.requests()[0].body).unwrap();
        let part = &wire["messages"][0]["content"][1];
        if file {
            assert_eq!(part["file"]["file_id"], "file-explicit");
        } else {
            assert_eq!(part["image_url"]["url"], PNG);
        }
    }
}

#[tokio::test]
async fn cancellation_after_filtered_usage_before_done_does_not_complete() {
    let mut event = chunk(json!({}), json!("content_filter"));
    event["usage"] = usage()["usage"].clone();
    let mut reply = Reply::sse(format!("data: {event}\n\n"));
    reply.hold_open = true;
    let f = Fixture::start(reply).await;
    let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let received = Arc::new(tokio::sync::Notify::new());
    struct NotifySeen(Seen, Arc<tokio::sync::Notify>);
    impl DeltaObserver for NotifySeen {
        fn on_event(&mut self, event: ModelStreamEvent) {
            if matches!(event, ModelStreamEvent::Usage { .. }) {
                self.1.notify_one();
            }
            self.0.on_event(event);
        }
    }
    let mut seen = NotifySeen(Seen::default(), received.clone());
    let model = client(&f);
    let run = model.stream_response_observed_cancelled(request(), &mut seen, cancel.clone());
    let signal = async {
        received.notified().await;
        cancel.store(true, std::sync::atomic::Ordering::Release);
    };
    let (result, ()) = tokio::time::timeout(std::time::Duration::from_secs(3), async {
        tokio::join!(run, signal)
    })
    .await
    .unwrap();
    assert!(result.is_err());
    assert!(!seen
        .0
         .0
        .iter()
        .any(|e| matches!(e, ModelStreamEvent::Finished { .. })));
    assert_eq!(
        seen.0
             .0
            .iter()
            .filter(|e| matches!(e, ModelStreamEvent::Usage { .. }))
            .count(),
        1
    );
}

#[tokio::test]
async fn structured_output_and_forced_tools_use_sdk_types_without_thinking_restrictions() {
    let f = serve(vec![chunk(json!({"content":"{}"}), json!("stop"))], true).await;
    let mut req = request().with_tools(vec![ToolSchema::function(
        "read_file",
        "Read",
        json!({"type":"object"}),
    )]);
    req.reasoning_effort = Some(deepagent_models::ReasoningEffort::High);
    req.tool_choice = Some(json!({"type":"function","name":"read_file"}));
    req.text = Some(
        json!({"format":{"type":"json_schema","name":"answer","schema":{"type":"object","properties":{}},"strict":true}}),
    );
    client(&f).stream_response(req).await.unwrap();
    let body: Value = serde_json::from_slice(&f.requests()[0].body).unwrap();
    assert_eq!(body["response_format"]["json_schema"]["name"], "answer");
    assert_eq!(body["tool_choice"]["function"]["name"], "read_file");
    assert!(body.get("parallel_tool_calls").is_none());
    assert!(body.get("thinking").is_none());
}

#[tokio::test]
async fn sdk_chat_in_band_error_keeps_code_request_id_and_paid_usage_without_retry() {
    let events = [
        chunk(json!({"content":"partial"}), Value::Null),
        usage(),
        json!({"error":{"code":"server_error","type":"server_error","message":"p3-synthetic"}}),
    ];
    let mut reply = Reply::sse(
        events
            .into_iter()
            .map(|v| format!("data: {v}\n\n"))
            .collect::<String>(),
    );
    reply.headers.push(("x-request-id".into(), "req-p3".into()));
    let f = Fixture::start(reply).await;
    let mut seen = Seen::default();
    let error = client(&f)
        .stream_response_observed(request(), &mut seen)
        .await
        .unwrap_err();
    assert!(
        matches!(&error,deepagent_core::error::CoreError::Provider{status:Some(200),code:Some(code),request_id:Some(id),..}
        if code=="server_error" && id=="req-p3")
    );
    assert!(!error.to_string().contains("p3-synthetic"));
    assert!(!seen
        .0
        .iter()
        .any(|e| matches!(e, ModelStreamEvent::Finished { .. })));
    assert_eq!(
        seen.0
            .iter()
            .filter(|e| matches!(e, ModelStreamEvent::Usage { .. }))
            .count(),
        1
    );
    assert_eq!(f.requests().len(), 1);
}
