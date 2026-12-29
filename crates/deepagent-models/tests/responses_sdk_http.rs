#![cfg(feature = "http")]
#[allow(dead_code)]
#[path = "../../../tests/sdk-protocol-p0/tests/support/http_fixture.rs"]
mod fixture;

use deepagent_core::{
    message::Message,
    response_item::{ResponseItem, ResponsesReasoningReplay},
};
use deepagent_models::{
    DeltaObserver, ModelClient, ModelConfig, ModelStreamEvent, ReqwestTransport, ResponseRequest,
    ToolSchema,
};
use fixture::{sse, Fixture, Reply};
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Default)]
struct Seen(Vec<ModelStreamEvent>);
impl DeltaObserver for Seen {
    fn on_event(&mut self, event: ModelStreamEvent) {
        self.0.push(event);
    }
}

fn client(fixture: &Fixture) -> ModelClient {
    let mut config = ModelConfig::deepseek("p2-synthetic");
    config.base_url = fixture.url.clone();
    ModelClient::new(Arc::new(ReqwestTransport::new()), config).with_sdk_runtime(
        deepagent_models::sdk::SdkRuntime::new(
            reqwest_sdk::Client::builder().no_proxy(),
            Default::default(),
        )
        .unwrap(),
    )
}
fn message(text: &str) -> Value {
    json!({"type":"message","id":"msg-p2","role":"assistant","status":"completed",
        "content":[{"type":"output_text","text":text,"annotations":[],"logprobs":[]}]})
}
fn terminal(status: &str, output: Value) -> Value {
    json!({"type":format!("response.{status}"),"sequence_number":20,"response":{
        "id":"resp-p2","object":"response","created_at":1,"model":"p2-fixture","status":status,"output":output,
        "usage":{"input_tokens":9,"output_tokens":3,"total_tokens":12,
            "input_tokens_details":{"cached_tokens":4},"output_tokens_details":{"reasoning_tokens":1}},
        "incomplete_details": if status=="incomplete" {json!({"reason":"max_output_tokens"})} else {Value::Null},
        "error": if status=="failed" {json!({"code":"server_error","message":"synthetic"})} else {Value::Null}
    }})
}
async fn fixture(events: Vec<Value>) -> Fixture {
    Fixture::start(Reply::sse(
        events
            .into_iter()
            .flat_map(|v| sse(v["type"].as_str().unwrap(), v.clone()))
            .collect::<Vec<_>>(),
    ))
    .await
}

#[tokio::test]
async fn optional_usage_details_preserve_presence_through_sdk_http() {
    #[derive(Default)]
    struct Observed(Vec<(deepagent_models::Usage, Value)>);
    impl DeltaObserver for Observed {
        fn on_usage(&mut self, usage: deepagent_models::Usage, raw: &Value) {
            self.0.push((usage, raw.clone()));
        }
    }
    for status in ["completed", "incomplete", "failed"] {
        for (cached, reasoning) in [
            (None, None),
            (Some(4), None),
            (None, Some(1)),
            (Some(4), Some(1)),
        ] {
            let mut event = terminal(status, json!([message("done")]));
            let mut usage = json!({"input_tokens":9,"output_tokens":3,"total_tokens":12});
            if let Some(cached) = cached {
                usage["input_tokens_details"] = json!({"cached_tokens":cached});
            }
            if let Some(reasoning) = reasoning {
                usage["output_tokens_details"] = json!({"reasoning_tokens":reasoning});
            }
            event["response"]["usage"] = usage.clone();
            let f = fixture(vec![event]).await;
            let mut observed = Observed::default();
            let response = client(&f)
                .stream_response_observed(
                    ResponseRequest::with_instructions_and_user_input("fixture", "rules", "hello"),
                    &mut observed,
                )
                .await;
            if status == "failed" {
                assert!(
                    matches!(response.unwrap_err(), deepagent_core::CoreError::Provider { code, .. }
                if code.as_deref() == Some("server_error"))
                );
            } else {
                let response = response.unwrap();
                assert_eq!(response.raw_usage, Some(usage.clone()));
                assert_eq!(response.usage, Some(observed.0[0].0));
            }
            assert_eq!(observed.0.len(), 1);
            let (projected, raw) = &observed.0[0];
            assert_eq!(projected.prompt_tokens, 9);
            assert_eq!(projected.completion_tokens, 3);
            assert_eq!(projected.prompt_cache_hit_tokens, cached.unwrap_or(0));
            assert_eq!(projected.prompt_cache_miss_tokens, 9 - cached.unwrap_or(0));
            assert_eq!(projected.reasoning_tokens, reasoning.unwrap_or(0));
            assert_eq!(*raw, usage);
            assert_eq!(f.requests().len(), 1);
        }
    }
}

#[tokio::test]
async fn production_responses_uses_sdk_custom_format_and_replays_opaque_reasoning() {
    let fixture = fixture(vec![terminal("completed", json!([message("done")]))]).await;
    let mut custom = ToolSchema::function("apply_patch", "Patch", json!({"type":"object"}));
    custom.kind = "custom".into();
    let request = ResponseRequest::from_response_items(
        "p2-fixture",
        None,
        vec![
            ResponseItem::Reasoning {
                id: Some("r-p2".into()),
                content: "thought".into(),
                signature: None,
                responses_replay: Some(ResponsesReasoningReplay {
                    summary: Some(vec![]),
                    content: None,
                    encrypted_content: Some("opaque-p2".into()),
                    status: None,
                }),
            },
            ResponseItem::CustomToolCall {
                call_id: "c-p2".into(),
                name: "apply_patch".into(),
                input: "patch".into(),
            },
            ResponseItem::CustomToolCallOutput {
                call_id: "c-p2".into(),
                output: "ok".into(),
            },
            ResponseItem::Message {
                role: "user".into(),
                content: "synthetic".into(),
            },
        ],
    )
    .with_tools(vec![custom]);
    client(&fixture).stream_response(request).await.unwrap();
    let request = fixture.requests();
    let body: Value = serde_json::from_slice(&request[0].body).unwrap();
    assert_eq!(body["tools"][0]["format"]["type"], "text");
    assert_eq!(body["input"][0]["encrypted_content"], "opaque-p2");
    assert_eq!(body["input"][0]["summary"], json!([]));
    assert_eq!(body["input"][1]["call_id"], "c-p2");
    assert!(
        body["input"][1].get("id").is_none(),
        "legacy custom replay must not invent item id"
    );
}

#[tokio::test]
async fn unknown_semantic_event_fails_instead_of_reaching_success() {
    let fixture = fixture(vec![
        json!({"type":"response.p2_unknown","sequence_number":0}),
        terminal("completed", json!([message("done")])),
    ])
    .await;
    assert!(client(&fixture)
        .stream_response(ResponseRequest::new(
            "p2-fixture",
            vec![Message::user("synthetic")]
        ))
        .await
        .is_err());
    assert_eq!(fixture.requests().len(), 1);
}

fn metadata_event(response_id: &str) -> Value {
    json!({"type":"response.metadata","sequence_number":2,"response_id":response_id,
        "metadata":{"openai_chatgpt_moderation_metadata":{"synthetic_private":"do-not-log"}}})
}

fn created() -> Value {
    let mut event = terminal("completed", json!([]));
    event["type"] = json!("response.created");
    event["sequence_number"] = json!(0);
    event["response"]["status"] = json!("in_progress");
    event["response"]["usage"] = Value::Null;
    event
}

#[tokio::test]
async fn sdk_progress_usage_survives_cancel_without_a_terminal() {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    struct UsageThenCancel {
        cancel: Arc<AtomicBool>,
        seen: Seen,
    }
    impl DeltaObserver for UsageThenCancel {
        fn on_event(&mut self, event: ModelStreamEvent) {
            if matches!(event, ModelStreamEvent::Usage { .. }) {
                self.cancel.store(true, Ordering::Release);
            }
            self.seen.on_event(event);
        }
    }

    let mut progress = terminal("completed", json!([]));
    progress["type"] = json!("response.in_progress");
    progress["sequence_number"] = json!(0);
    progress["response"]["status"] = json!("in_progress");
    let mut reply = Reply::sse(sse("response.in_progress", progress));
    reply.hold_open = true;
    let fixture = Fixture::start(reply).await;
    let cancel = Arc::new(AtomicBool::new(false));
    let mut observer = UsageThenCancel {
        cancel: cancel.clone(),
        seen: Seen::default(),
    };
    // Bound the red case too: absence of a usage callback must fail, never hang.
    let fallback = cancel.clone();
    let watchdog = tokio::spawn(async move {
        tokio::time::sleep(Duration::from_millis(250)).await;
        fallback.store(true, Ordering::Release);
    });
    let result = tokio::time::timeout(
        Duration::from_secs(3),
        client(&fixture).stream_response_observed_cancelled(
            ResponseRequest::new("p2-fixture", vec![Message::user("synthetic")]),
            &mut observer,
            cancel,
        ),
    )
    .await
    .unwrap();
    watchdog.abort();
    assert_eq!(
        deepagent_models::classify_model_error(&result.unwrap_err()),
        deepagent_models::ModelFailureKind::Cancelled
    );
    let usage = observer
        .seen
        .0
        .iter()
        .find_map(|event| match event {
            ModelStreamEvent::Usage { usage } => Some(usage),
            _ => None,
        })
        .expect("SDK-decoded progress usage must survive cancellation");
    assert_eq!(
        (
            usage.prompt_tokens,
            usage.completion_tokens,
            usage.prompt_cache_hit_tokens
        ),
        (9, 3, 4)
    );
    assert!(!observer
        .seen
        .0
        .iter()
        .any(|event| matches!(event, ModelStreamEvent::Finished { .. })));
    assert_eq!(fixture.requests().len(), 1);
    fixture.wait_closed().await;
}

#[tokio::test]
async fn lifecycle_usage_snapshots_are_not_added_and_survive_a_missing_final_usage() {
    for kind in ["created", "in_progress", "queued"] {
        let mut progress = terminal("completed", json!([]));
        progress["type"] = json!(format!("response.{kind}"));
        progress["sequence_number"] = json!(1);
        progress["response"]["status"] = json!(if kind == "queued" {
            "queued"
        } else {
            "in_progress"
        });
        let mut repeated = progress.clone();
        repeated["sequence_number"] = json!(2);
        let mut done = terminal("completed", json!([message("done")]));
        done["response"]["usage"] = Value::Null;
        let fixture = fixture(vec![progress, repeated, done]).await;
        let mut seen = Seen::default();
        let response = client(&fixture)
            .stream_response_observed(
                ResponseRequest::new("p2-fixture", vec![Message::user("synthetic")]),
                &mut seen,
            )
            .await
            .unwrap();
        let usage = response.usage.expect("latest explicit usage is retained");
        assert_eq!(
            (
                usage.prompt_tokens,
                usage.completion_tokens,
                usage.total_tokens
            ),
            (9, 3, 12)
        );
        assert_eq!(
            seen.0
                .iter()
                .filter(|event| matches!(event, ModelStreamEvent::Usage { .. }))
                .count(),
            2
        );
        assert_eq!(
            seen.0
                .iter()
                .filter(|event| matches!(event, ModelStreamEvent::Finished { .. }))
                .count(),
            1
        );
    }
}

#[tokio::test]
async fn progress_usage_reuses_existing_counter_validation() {
    let mut progress = terminal("completed", json!([]));
    progress["type"] = json!("response.in_progress");
    progress["response"]["status"] = json!("in_progress");
    progress["response"]["usage"]["input_tokens_details"]["cached_tokens"] = json!(10);
    let fixture = fixture(vec![progress]).await;
    let mut seen = Seen::default();
    assert!(client(&fixture)
        .stream_response_observed(
            ResponseRequest::new("p2-fixture", vec![Message::user("synthetic")]),
            &mut seen,
        )
        .await
        .is_err());
    assert!(!seen.0.iter().any(|event| matches!(
        event,
        ModelStreamEvent::Usage { .. } | ModelStreamEvent::Finished { .. }
    )));
}

#[tokio::test]
async fn sdk_metadata_is_observed_without_completing_or_exposing_payload() {
    let fixture = fixture(vec![
        created(),
        metadata_event("resp-p2"),
        terminal("completed", json!([message("done")])),
    ])
    .await;
    let mut seen = Seen::default();
    let response = client(&fixture)
        .stream_response_observed(
            ResponseRequest::new("p2-fixture", vec![Message::user("synthetic")]),
            &mut seen,
        )
        .await
        .unwrap();
    assert_eq!(response.output_text_projection(), "done");
    assert!(response.usage.is_some());
    assert_eq!(
        seen.0
            .iter()
            .filter(|e| matches!(e,
        ModelStreamEvent::ResponseStreamEvent {event_type,sequence_number:Some(2),..}
        if event_type=="response.metadata"))
            .count(),
        1
    );
    let observed = serde_json::to_string(&seen.0).unwrap();
    assert!(!observed.contains("do-not-log"));
    assert!(!observed.contains("openai_chatgpt_moderation_metadata"));
    assert_eq!(fixture.requests().len(), 1);
}

#[tokio::test]
async fn sdk_metadata_requires_identity_sequence_and_object_payload() {
    let base = metadata_event("resp-p2");
    let mut no_sequence = base.clone();
    no_sequence
        .as_object_mut()
        .unwrap()
        .remove("sequence_number");
    let mut bad_payload = base.clone();
    bad_payload["metadata"] = json!("invalid");
    let mut duplicate_sequence = base;
    duplicate_sequence["sequence_number"] = json!(0);
    for event in [
        metadata_event("other-response"),
        metadata_event(""),
        no_sequence,
        bad_payload,
        duplicate_sequence,
    ] {
        let fixture = fixture(vec![
            created(),
            event,
            terminal("completed", json!([message("done")])),
        ])
        .await;
        let mut seen = Seen::default();
        assert!(client(&fixture)
            .stream_response_observed(
                ResponseRequest::new("p2-fixture", vec![Message::user("synthetic")]),
                &mut seen,
            )
            .await
            .is_err());
        assert!(!seen
            .0
            .iter()
            .any(|e| matches!(e, ModelStreamEvent::Finished { .. })));
        assert_eq!(fixture.requests().len(), 1);
    }
}

#[tokio::test]
async fn sparse_text_events_use_the_announced_message_without_inventing_sequence() {
    let mut start = created();
    let mut end = terminal("completed", json!([message("answer")]));
    for event in [&mut start, &mut end] {
        event.as_object_mut().unwrap().remove("sequence_number");
        event["response"]
            .as_object_mut()
            .unwrap()
            .remove("created_at");
    }
    let part = json!({"type":"output_text","text":"answer"});
    end["response"]["output"][0]["content"] = json!([part]);
    let added = json!({"type":"response.output_item.added","output_index":0,
        "item":{"type":"message","id":"msg-p2","role":"assistant","status":"in_progress","content":[]}});
    let delta = json!({"type":"response.output_text.delta","output_index":0,"content_index":0,"delta":"answer"});
    let done =
        json!({"type":"response.content_part.done","output_index":0,"content_index":0,"part":part});
    let f = fixture(vec![
        start.clone(),
        added.clone(),
        delta.clone(),
        done,
        end.clone(),
    ])
    .await;
    let mut seen = Seen::default();
    let req = || ResponseRequest::new("p2-fixture", vec![Message::user("synthetic")]);
    let result = client(&f)
        .stream_response_observed(req(), &mut seen)
        .await
        .unwrap();
    assert_eq!(result.output_text_projection(), "answer");
    assert_eq!(result.usage.unwrap().total_tokens, 12);
    assert_eq!(
        seen.0
            .iter()
            .filter(|e| matches!(
                e,
                ModelStreamEvent::ResponseStreamEvent {
                    sequence_number: None,
                    sequence_gap: None,
                    ..
                }
            ))
            .count(),
        5
    );
    let mut conflict = delta.clone();
    conflict["item_id"] = json!("other");
    let mut null_id = delta.clone();
    null_id["item_id"] = Value::Null;
    let mut numbered = end.clone();
    numbered["sequence_number"] = json!(1);
    for events in [
        vec![start.clone(), delta, end.clone()],
        vec![start.clone(), added.clone(), null_id, end.clone()],
        vec![start.clone(), added, conflict, end.clone()],
        vec![start.clone(), numbered],
        vec![created(), end.clone()],
        vec![start.clone(), start, end],
    ] {
        let f = fixture(events).await;
        assert!(client(&f).stream_response(req()).await.is_err());
    }
}

#[test]
fn sparse_nonstream_message_preserves_missing_metadata_and_requires_text() {
    use async_openai::types::responses::Response;
    let mut body = terminal(
        "completed",
        json!([{"type":"message","role":"assistant",
        "content":[{"type":"output_text","text":"answer"}]}]),
    )["response"]
        .take();
    let decoded: Response = serde_json::from_value(body.clone()).unwrap();
    let output = &serde_json::to_value(decoded).unwrap()["output"][0];
    assert!(output.get("id").is_none() && output.get("status").is_none());
    assert_eq!(output["content"][0]["text"], "answer");
    body["output"][0]["content"][0]
        .as_object_mut()
        .unwrap()
        .remove("text");
    assert!(serde_json::from_value::<Response>(body).is_err());
}

#[tokio::test]
async fn sdk_text_deltas_terminal_and_usage_reach_existing_observer_once() {
    let fixture = fixture(vec![
        json!({"type":"response.output_text.delta","sequence_number":1,
        "item_id":"msg-p2","output_index":0,"content_index":0,"delta":"中文🙂"}),
        terminal("completed", json!([message("中文🙂")])),
    ])
    .await;
    let mut seen = Seen::default();
    let response = client(&fixture)
        .stream_response_observed(
            ResponseRequest::new("p2-fixture", vec![Message::user("synthetic")]),
            &mut seen,
        )
        .await
        .unwrap();
    assert_eq!(response.output_text_projection(), "中文🙂");
    assert_eq!(response.usage.unwrap().prompt_cache_hit_tokens, 4);
    assert_eq!(
        seen.0
            .iter()
            .filter(|e| matches!(e, ModelStreamEvent::Finished { .. }))
            .count(),
        1
    );
    assert_eq!(
        seen.0
            .iter()
            .filter(|e| matches!(e, ModelStreamEvent::Usage { .. }))
            .count(),
        1
    );
}

#[tokio::test]
async fn failed_terminal_accounts_usage_without_success_event() {
    let fixture = fixture(vec![terminal("failed", json!([]))]).await;
    let mut seen = Seen::default();
    assert!(client(&fixture)
        .stream_response_observed(
            ResponseRequest::new("p2-fixture", vec![Message::user("synthetic")]),
            &mut seen
        )
        .await
        .is_err());
    assert_eq!(
        seen.0
            .iter()
            .filter(|e| matches!(e, ModelStreamEvent::Usage { .. }))
            .count(),
        1
    );
    assert!(!seen
        .0
        .iter()
        .any(|e| matches!(e, ModelStreamEvent::Finished { .. })));
}

fn function(id: &str, call: &str, arguments: &str) -> Value {
    json!({"type":"function_call","id":id,"call_id":call,"name":"read_file",
        "arguments":arguments,"status":"completed"})
}

#[tokio::test]
async fn optional_usage_preserves_text_even_when_counters_conflict() {
    for usage in [
        json!({"input_tokens":2,"output_tokens":1,"total_tokens":3,
        "input_tokens_details":{"cached_tokens":4}}),
        json!({"input_tokens":"private-canary"}),
        json!({"total_tokens":3}),
        json!({"input_tokens":2,"output_tokens":1,"total_tokens":99}),
    ] {
        let mut end = terminal("completed", json!([message("answer")]));
        end["response"]["usage"] = usage;
        let f = fixture(vec![end]).await;
        let result = client(&f)
            .stream_response(ResponseRequest::new(
                "p2-fixture",
                vec![Message::user("synthetic")],
            ))
            .await
            .unwrap();
        assert_eq!(result.output_text_projection(), "answer");
        assert!(result.usage.is_none() && result.raw_usage.is_none());
    }
}

#[tokio::test]
async fn compact_stream_insertions_preserve_tool_identity_and_final_order() {
    let mut start = created();
    start.as_object_mut().unwrap().remove("sequence_number");
    let call = function("tool-a", "call-a", "{}");
    let added = json!({"type":"response.output_item.added","output_index":0,"item":function("tool-a","call-a","")});
    let args = json!({"type":"response.function_call_arguments.delta","output_index":0,"item_id":"tool-a","delta":"{}"});
    let text = message("answer");
    let insert = json!({"type":"response.output_item.added","output_index":0,"item":text});
    let text_done = json!({"type":"response.output_item.done","output_index":0,"item":text});
    let done = json!({"type":"response.output_item.done","output_index":1,"item":call});
    let reasoning = json!({"type":"reasoning","id":"reason","summary":[]});
    let mut changed = call.clone();
    changed["call_id"] = json!("changed");
    for (output, valid) in [
        (json!([reasoning, text, call]), true),
        (json!([reasoning, text, changed]), false),
        (json!([reasoning, text]), false),
        (json!([reasoning, call, text]), false),
    ] {
        let mut end = terminal("completed", output);
        end.as_object_mut().unwrap().remove("sequence_number");
        let f = fixture(vec![
            start.clone(),
            added.clone(),
            args.clone(),
            insert.clone(),
            text_done.clone(),
            done.clone(),
            end,
        ])
        .await;
        let mut seen = Seen::default();
        let result = client(&f)
            .stream_response_observed(
                ResponseRequest::new("p2-fixture", vec![Message::user("synthetic")]),
                &mut seen,
            )
            .await;
        assert_eq!(result.is_ok(), valid, "{result:?}");
        assert_eq!(
            seen.0
                .iter()
                .filter(|e| matches!(e, ModelStreamEvent::ToolCallCompleted { .. }))
                .count(),
            usize::from(valid)
        );
        if let Ok(response) = result {
            assert_eq!(response.output_text_projection(), "answer");
            assert_eq!(response.tool_invocations_from_items()[0].0, "call-a");
        }
    }
}

#[tokio::test]
async fn only_unnumbered_streams_can_insert_a_message_before_pending_functions() {
    let a = function("item-a", "call-a", r#"{"x":1}"#);
    let b = function("item-b", "call-b", r#"{"x":2}"#);
    let text = message("answer");
    let mut events = vec![
        created(),
        json!({"type":"response.output_item.added","output_index":0,"item":function("item-a","call-a","")}),
        json!({"type":"response.output_item.added","output_index":1,"item":function("item-b","call-b","")}),
        json!({"type":"response.function_call_arguments.done","output_index":1,"item_id":"item-b","arguments":b["arguments"]}),
        json!({"type":"response.output_item.added","output_index":0,"item":text}),
        json!({"type":"response.output_item.done","output_index":0,"item":text}),
        json!({"type":"response.function_call_arguments.done","output_index":1,"item_id":"item-a","arguments":a["arguments"]}),
        json!({"type":"response.output_item.done","output_index":1,"item":a}),
        json!({"type":"response.output_item.done","output_index":2,"item":b}),
        terminal("completed", json!([text, a, b])),
    ];
    for numbered in [false, true] {
        for (i, event) in events.iter_mut().enumerate() {
            if numbered {
                event["sequence_number"] = json!(i);
            } else {
                event.as_object_mut().unwrap().remove("sequence_number");
            }
        }
        let f = fixture(events.clone()).await;
        let result = client(&f)
            .stream_response(ResponseRequest::new(
                "p2-fixture",
                vec![Message::user("synthetic")],
            ))
            .await;
        if numbered {
            assert!(result.is_err());
        } else {
            let response = result.unwrap();
            let calls = response.tool_invocations_from_items();
            assert_eq!(calls.len(), 2);
            assert_eq!(calls[0].0, "call-a");
            assert_eq!(calls[0].2, json!({"x":1}));
            assert_eq!(calls[1].0, "call-b");
            assert_eq!(calls[1].2, json!({"x":2}));
        }
    }
}

#[tokio::test]
async fn sparse_tool_stream_still_requires_stable_item_and_call_identity() {
    let mut start = created();
    let item = function("tool-a", "call-a", "{}");
    let mut end = terminal("completed", json!([item]));
    for event in [&mut start, &mut end] {
        event.as_object_mut().unwrap().remove("sequence_number");
    }
    let added = json!({"type":"response.output_item.added","output_index":0,
        "item":function("tool-a", "call-a", "")});
    let args = json!({"type":"response.function_call_arguments.done","output_index":0,
        "item_id":"tool-a","arguments":"{}"});
    let mut missing = args.clone();
    missing.as_object_mut().unwrap().remove("item_id");
    let mut moved = args.clone();
    moved["output_index"] = json!(1);
    let unbound_text = json!({"type":"response.output_text.delta","output_index":0,
        "content_index":0,"delta":"wrong slot"});
    let mut changed = end.clone();
    changed["response"]["output"][0]["call_id"] = json!("other");
    for (event, terminal, valid) in [
        (args.clone(), end.clone(), true),
        (missing, end.clone(), false),
        (moved, end.clone(), false),
        (unbound_text, end, false),
        (args, changed, false),
    ] {
        let f = fixture(vec![start.clone(), added.clone(), event, terminal]).await;
        let mut seen = Seen::default();
        let result = client(&f)
            .stream_response_observed(
                ResponseRequest::new("p2-fixture", vec![Message::user("synthetic")]),
                &mut seen,
            )
            .await;
        assert_eq!(result.is_ok(), valid);
        assert_eq!(
            seen.0
                .iter()
                .filter(|e| matches!(e, ModelStreamEvent::ToolCallCompleted { .. }))
                .count(),
            usize::from(valid)
        );
        assert_eq!(f.requests().len(), 1);
    }
}

#[tokio::test]
async fn parallel_tools_commit_once_in_output_order_after_valid_terminal() {
    let a = function("item-a", "call-a", "{\"path\":\"a\"}");
    let b = function("item-b", "call-b", "{\"path\":\"b\"}");
    let mut start_a = a.clone();
    start_a["arguments"] = json!("");
    let mut start_b = b.clone();
    start_b["arguments"] = json!("");
    let fixture = fixture(vec![
        json!({"type":"response.output_item.added","sequence_number":0,"output_index":1,"item":start_b}),
        json!({"type":"response.output_item.added","sequence_number":1,"output_index":0,"item":start_a}),
        json!({"type":"response.function_call_arguments.delta","sequence_number":2,"output_index":0,"item_id":"item-a","delta":"{\"path\":"}),
        json!({"type":"response.function_call_arguments.delta","sequence_number":3,"output_index":0,"item_id":"item-a","delta":"\"a\"}"}),
        json!({"type":"response.function_call_arguments.done","sequence_number":4,"output_index":0,"item_id":"item-a","arguments":a["arguments"]}),
        json!({"type":"response.output_item.done","sequence_number":5,"output_index":0,"item":a}),
        json!({"type":"response.output_item.done","sequence_number":6,"output_index":1,"item":b}),
        terminal("completed",json!([a,b])),
    ]).await;
    let mut seen = Seen::default();
    let response = client(&fixture)
        .stream_response_observed(
            ResponseRequest::new("p2-fixture", vec![Message::user("synthetic")]),
            &mut seen,
        )
        .await
        .unwrap();
    let calls = response.tool_invocations_from_items();
    assert_eq!(
        calls.iter().map(|c| c.0.as_str()).collect::<Vec<_>>(),
        ["call-a", "call-b"]
    );
    assert_eq!(calls[0].2, json!({"path":"a"}));
    let completed: Vec<_> = seen
        .0
        .iter()
        .enumerate()
        .filter(|(_, e)| matches!(e, ModelStreamEvent::ToolCallCompleted { .. }))
        .collect();
    assert_eq!(completed.len(), 2);
    let terminal_metadata=seen.0.iter().position(|e|matches!(e,ModelStreamEvent::ResponseStreamEvent{event_type,..} if event_type=="response.completed")).unwrap();
    assert!(completed.iter().all(|(i, _)| *i > terminal_metadata));
}

#[tokio::test]
async fn conflicting_final_tool_does_not_publish_any_executable_call() {
    let a = function("item-a", "call-a", "{}");
    let mut changed = a.clone();
    changed["name"] = json!("delete_file");
    let fixture=fixture(vec![
        json!({"type":"response.output_item.added","sequence_number":0,"output_index":0,"item":a}),
        json!({"type":"response.function_call_arguments.done","sequence_number":1,"output_index":0,"item_id":"item-a","arguments":"{}"}),
        terminal("completed",json!([changed]))]).await;
    let mut seen = Seen::default();
    assert!(client(&fixture)
        .stream_response_observed(
            ResponseRequest::new("p2-fixture", vec![Message::user("synthetic")]),
            &mut seen
        )
        .await
        .is_err());
    assert!(!seen.0.iter().any(|e| matches!(
        e,
        ModelStreamEvent::ToolCallCompleted { .. } | ModelStreamEvent::Finished { .. }
    )));
}

#[tokio::test]
async fn incomplete_does_not_execute_cut_off_arguments() {
    let mut call = function("item-a", "call-a", "{\"path\":");
    call["status"] = json!("in_progress");
    let fixture=fixture(vec![
        json!({"type":"response.output_item.added","sequence_number":0,"output_index":0,"item":call}),
        terminal("incomplete",json!([call]))]).await;
    let mut seen = Seen::default();
    let response = client(&fixture)
        .stream_response_observed(
            ResponseRequest::new("p2-fixture", vec![Message::user("synthetic")]),
            &mut seen,
        )
        .await
        .unwrap();
    assert_eq!(
        response.finish_reason,
        Some(deepagent_models::FinishReason::Length)
    );
    assert!(response.tool_invocations_from_items().is_empty());
    assert!(!seen
        .0
        .iter()
        .any(|e| matches!(e, ModelStreamEvent::ToolCallCompleted { .. })));
}

#[tokio::test]
async fn eof_after_argument_done_keeps_draft_without_committing_a_tool() {
    let call = function("item-a", "call-a", "{}");
    let fixture=fixture(vec![json!({"type":"response.output_item.added","sequence_number":0,"output_index":0,"item":call}),
        json!({"type":"response.function_call_arguments.delta","sequence_number":1,"output_index":0,"item_id":"item-a","delta":"{}"}),
        json!({"type":"response.function_call_arguments.done","sequence_number":2,"output_index":0,"item_id":"item-a","arguments":"{}"})]).await;
    let mut seen = Seen::default();
    assert!(client(&fixture)
        .stream_response_observed(
            ResponseRequest::new("p2-fixture", vec![Message::user("synthetic")]),
            &mut seen
        )
        .await
        .is_err());
    assert!(seen
        .0
        .iter()
        .any(|e| matches!(e, ModelStreamEvent::ToolArgumentsDelta { .. })));
    assert!(!seen.0.iter().any(|e| matches!(
        e,
        ModelStreamEvent::ToolCallCompleted { .. } | ModelStreamEvent::Finished { .. }
    )));
    assert_eq!(
        fixture.requests().len(),
        1,
        "kernel remains the only retry owner"
    );
}

#[tokio::test]
async fn native_search_stays_provider_owned_and_reasoning_replays_after_reopen() {
    let reasoning = json!({"type":"reasoning","id":"r-p2","summary":[{"type":"summary_text","text":"summary"}],
        "content":[{"type":"reasoning_text","text":"private reasoning"}],"encrypted_content":"opaque-p2"});
    let search = json!({"type":"web_search_call","id":"web-p2","status":"completed",
        "action":{"type":"search","query":"synthetic"}});
    let output = json!([reasoning, search, message("done")]);
    let fixture = fixture(vec![terminal("completed", output)]).await;
    let client = client(&fixture);
    let first = client
        .stream_response(ResponseRequest::new(
            "p2-fixture",
            vec![Message::user("synthetic")],
        ))
        .await
        .unwrap();
    assert!(first.tool_invocations_from_items().is_empty());
    assert_eq!(
        first.reasoning_text_projection().as_deref(),
        Some("private reasoning")
    );
    // Same serde boundary used by persisted response history.
    let restored: Vec<ResponseItem> =
        serde_json::from_slice(&serde_json::to_vec(&first.output_items).unwrap()).unwrap();
    let request = ResponseRequest::from_response_items("p2-fixture", None, restored);
    client.stream_response(request).await.unwrap();
    let requests = fixture.requests();
    let body: Value = serde_json::from_slice(&requests[1].body).unwrap();
    assert_eq!(body["input"][0]["encrypted_content"], "opaque-p2");
    assert_eq!(body["input"][0]["summary"][0]["text"], "summary");
    assert_eq!(body["input"][0]["content"][0]["text"], "private reasoning");
    assert_eq!(body["input"][1]["action"]["query"], "synthetic");
}

#[tokio::test]
async fn client_discovery_round_trips_typed_output_and_failed_host_result() {
    use deepagent_core::response_item::ToolSearchExecution;
    let call = json!({"type":"tool_search_call","id":"search-p2","call_id":"discovery-p2",
        "execution":"client","status":"completed","arguments":{"query":"synthetic"}});
    let fixture = fixture(vec![terminal("completed", json!([call]))]).await;
    let client = client(&fixture);
    let first = client
        .stream_response(ResponseRequest::new(
            "p2-fixture",
            vec![Message::user("synthetic")],
        ))
        .await
        .unwrap();
    assert_eq!(first.tool_invocations_from_items()[0].1, "tool_search");
    let mut history = first.output_items;
    history.push(ResponseItem::ToolSearchOutput {
        id: None,
        call_id: Some("discovery-p2".into()),
        execution: ToolSearchExecution::Client,
        status: "failed".into(),
        tools: vec![],
    });
    client
        .stream_response(ResponseRequest::from_response_items(
            "p2-fixture",
            None,
            history,
        ))
        .await
        .unwrap();
    let requests = fixture.requests();
    let body: Value = serde_json::from_slice(&requests[1].body).unwrap();
    assert_eq!(body["input"][1]["status"], "failed");
}

#[tokio::test]
async fn fragmented_utf8_and_sse_are_decoded_by_sdk() {
    let data = sse(
        "response.output_text.delta",
        json!({"type":"response.output_text.delta","sequence_number":1,
        "item_id":"msg-p2","output_index":0,"content_index":0,"delta":"中文🙂"}),
    );
    let end = sse(
        "response.completed",
        terminal("completed", json!([message("中文🙂")])),
    );
    let mut reply = Reply::sse(Vec::<u8>::new());
    reply.chunks = data
        .into_iter()
        .chain(end)
        .map(|b| (std::time::Duration::ZERO, vec![b]))
        .collect();
    let fixture = Fixture::start(reply).await;
    let response = client(&fixture)
        .stream_response(ResponseRequest::new(
            "p2-fixture",
            vec![Message::user("synthetic")],
        ))
        .await
        .unwrap();
    assert_eq!(response.output_text_projection(), "中文🙂");
}

#[tokio::test]
async fn cancellation_drops_production_sdk_stream_without_success() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let mut reply = Reply::sse(Vec::<u8>::new());
    reply.hold_open = true;
    let fixture = Fixture::start(reply).await;
    let client = client(&fixture);
    let cancel = Arc::new(AtomicBool::new(false));
    let mut seen = Seen::default();
    let request = ResponseRequest::new("p2-fixture", vec![Message::user("synthetic")]);
    let future = client.stream_response_observed_cancelled(request, &mut seen, cancel.clone());
    tokio::pin!(future);
    tokio::select! {_=&mut future=>panic!("held stream ended before cancellation"),_ = tokio::time::sleep(std::time::Duration::from_millis(100))=>{}}
    cancel.store(true, Ordering::Release);
    assert!(
        tokio::time::timeout(std::time::Duration::from_secs(1), future)
            .await
            .unwrap()
            .is_err()
    );
    fixture.wait_closed().await;
}

#[tokio::test]
async fn inline_image_uses_sdk_content_without_automatic_files_upload() {
    use base64::Engine;
    use deepagent_core::message::MessageAttachment;
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgb8(1, 1)
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    let url = format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes.into_inner())
    );
    let attachment = MessageAttachment {
        id: "image-p2".into(),
        kind: "image".into(),
        media_type: Some("image/png".into()),
        path: None,
        sha256: None,
    };
    let request = ResponseRequest::new(
        "p2-fixture",
        vec![Message::user("synthetic image").with_attachments(vec![attachment])],
    )
    .with_attachment_data_urls(std::collections::BTreeMap::from([(
        "image-p2".into(),
        url.clone(),
    )]));
    let fixture = fixture(vec![terminal("completed", json!([message("done")]))]).await;
    client(&fixture).stream_response(request).await.unwrap();
    let requests = fixture.requests();
    assert_eq!(requests.len(), 1);
    assert!(requests[0].line.contains("/responses "));
    let body: Value = serde_json::from_slice(&requests[0].body).unwrap();
    assert_eq!(body["input"][0]["content"][1]["image_url"], url);
    assert!(body["input"][0]["content"][1].get("file_id").is_none());
}

#[tokio::test]
async fn explicit_user_cache_and_sampling_are_not_rewritten_by_model_or_tool_names() {
    let fixture = fixture(vec![terminal("completed", json!([message("done")]))]).await;
    let mut request =
        ResponseRequest::new("deepseek-v4-pro", vec![Message::user("synthetic")]).with_tools(vec![
            ToolSchema::function("apply_patch", "ordinary function", json!({"type":"object"})),
        ]);
    request.user = Some("fixture-user".into());
    request.top_p = Some(0.75);
    request = request.with_cache_session(deepagent_core::id::SessionId::new());
    client(&fixture).stream_response(request).await.unwrap();
    let requests = fixture.requests();
    let body: Value = serde_json::from_slice(&requests[0].body).unwrap();
    assert_eq!(body["user"], "fixture-user");
    assert_eq!(body["top_p"], 0.75);
    assert!(body["prompt_cache_key"].is_string());
    assert_eq!(
        requests[0].headers.get("session-id").map(String::as_str),
        body["prompt_cache_key"].as_str()
    );
    assert!(body.get("safety_identifier").is_none());
    assert_eq!(body["tools"][0]["type"], "function");
}

#[tokio::test]
async fn invalid_sequence_and_unknown_incomplete_cause_never_publish_success() {
    for events in [
        vec![
            json!({"type":"response.output_text.delta","sequence_number":20,"output_index":0,"content_index":0,"item_id":"msg-p2","delta":"done"}),
            terminal("completed", json!([message("done")])),
        ],
        {
            let mut end = terminal("incomplete", json!([]));
            end["response"]["incomplete_details"]["reason"] = json!("unknown-cause");
            vec![end]
        },
    ] {
        let fixture = fixture(events).await;
        let mut seen = Seen::default();
        assert!(client(&fixture)
            .stream_response_observed(
                ResponseRequest::new("p2-fixture", vec![Message::user("synthetic")]),
                &mut seen
            )
            .await
            .is_err());
        assert!(!seen
            .0
            .iter()
            .any(|e| matches!(e, ModelStreamEvent::Finished { .. })));
    }
}

#[tokio::test]
async fn provider_error_and_metadata_cannot_echo_the_configured_credential() {
    let mut failed = terminal("failed", json!([]));
    failed["response"]["id"] = json!("p2-synthetic");
    failed["response"]["error"]["code"] = json!("p2-synthetic");
    failed["response"]["error"]["message"] = json!("p2-synthetic private response");
    let fixture = fixture(vec![failed]).await;
    let mut seen = Seen::default();
    let error = client(&fixture)
        .stream_response_observed(
            ResponseRequest::new("p2-fixture", vec![Message::user("synthetic")]),
            &mut seen,
        )
        .await
        .unwrap_err();
    assert!(!format!("{error:?}").contains("p2-synthetic"));
    assert!(!serde_json::to_string(&seen.0)
        .unwrap()
        .contains("p2-synthetic"));
}

#[tokio::test]
async fn semantic_failure_keeps_safe_http_request_identity() {
    let mut reply = Reply::sse(sse("response.failed", terminal("failed", json!([]))));
    reply
        .headers
        .push(("x-request-id".into(), "request-p2".into()));
    let fixture = Fixture::start(reply).await;
    let error = client(&fixture)
        .stream_response(ResponseRequest::new(
            "p2-fixture",
            vec![Message::user("synthetic")],
        ))
        .await
        .unwrap_err();
    assert!(
        matches!(error,deepagent_core::CoreError::Provider{request_id:Some(id),code:Some(code),..} if id=="request-p2"&&code=="server_error")
    );
}

#[tokio::test]
async fn custom_legacy_http_policy_is_never_silently_ignored_by_sdk() {
    let fixture = fixture(vec![terminal("completed", json!([]))]).await;
    let mut config = ModelConfig::deepseek("p2-synthetic");
    config.base_url = fixture.url.clone();
    let legacy = ReqwestTransport::with_client(
        reqwest::Client::builder()
            .no_proxy()
            .timeout(std::time::Duration::from_millis(1))
            .build()
            .unwrap(),
    );
    let error = ModelClient::new(Arc::new(legacy), config)
        .stream_response(ResponseRequest::new(
            "p2-fixture",
            vec![Message::user("synthetic")],
        ))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("with_sdk_runtime"));
    assert!(fixture.requests().is_empty());
}
