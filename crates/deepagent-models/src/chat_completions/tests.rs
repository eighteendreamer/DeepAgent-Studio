use super::*;
use deepagent_core::message::MessageAttachment;

#[test]
fn chat_wire_materializes_user_image_attachment() {
    let mut request = ChatCompletionRequest::new(
        "deepseek-flash",
        vec![
            Message::user("look at this").with_attachments(vec![MessageAttachment {
                sha256: None,
                id: "att_1".into(),
                kind: "image".into(),
                media_type: Some("image/png".into()),
                path: None,
            }]),
        ],
    );
    request.attachment_data_urls.insert(
        "att_1".to_string(),
        "data:image/png;base64,AAAA".to_string(),
    );
    let json = serde_json::to_value(&request).unwrap();
    let content = &json["messages"][0]["content"];
    assert!(content.is_array(), "image → content parts array");
    assert_eq!(content[0]["type"], "text");
    assert_eq!(content[1]["type"], "image_url");
    assert_eq!(content[1]["image_url"]["url"], "data:image/png;base64,AAAA");
}

#[test]
fn chat_wire_keeps_string_content_without_images() {
    let request = ChatCompletionRequest::new("deepseek-flash", vec![Message::user("plain")]);
    let json = serde_json::to_value(&request).unwrap();
    assert_eq!(json["messages"][0]["content"], "plain");
}

#[test]
fn chat_wire_serializes_supported_response_format() {
    let request = ChatCompletionRequest::new("deepseek-flash", vec![Message::user("json")])
        .with_response_format(serde_json::json!({"type":"json_object"}));
    let json = serde_json::to_value(request).unwrap();
    assert_eq!(
        json["response_format"],
        serde_json::json!({"type":"json_object"})
    );
}

#[test]
fn sdk_user_identity_does_not_inherit_a_provider_specific_byte_limit() {
    for (value, valid) in [
        ("x".repeat(512), true),
        ("界".repeat(170) + "ab", true),
        ("x".repeat(513), true),
        ("界".repeat(171), true),
    ] {
        let mut request =
            ChatCompletionRequest::new("deepseek-flash", vec![Message::user("fixture")]);
        request.user = Some(value);
        assert_eq!(request.validate().is_ok(), valid);
        assert_eq!(serde_json::to_value(request).is_ok(), valid);
    }
}

#[test]
fn chat_request_validation_rejects_invalid_function_schema_before_wire() {
    let request =
        ChatCompletionRequest::new("deepseek-flash", vec![Message::user("hi")]).with_tools(vec![
            ToolSchema::function("invalid", "invalid", serde_json::Value::Null),
        ]);
    assert!(request.validate().is_err());
}
use crate::stream::{DeltaObserver, ModelStreamEvent};
use crate::{FinishReason, ToolSchema, Usage};
use deepagent_core::message::{Message, ToolCall};

#[test]
fn serializes_deepseek_thinking_request_and_reasoning_passback() {
    let request = ChatCompletionRequest::new(
        "deepseek-v4-pro",
        vec![
            Message::system("Follow the policy."),
            Message::assistant("")
                .with_reasoning("I should inspect the file first.")
                .with_tool_calls(vec![ToolCall {
                    id: "call-1".into(),
                    name: "read_file".into(),
                    arguments: serde_json::json!({"path": "README.md"}),
                }]),
            Message::tool_result("call-1", "file contents"),
            Message::user("Continue."),
        ],
    )
    .with_reasoning_effort(ReasoningEffort::High)
    .with_tools(vec![ToolSchema::function(
        "read_file",
        "Read a file",
        serde_json::json!({"type": "object"}),
    )])
    .streaming();

    let json = serde_json::to_value(&request).unwrap();
    assert_eq!(json["model"], "deepseek-v4-pro");
    assert_eq!(json["stream"], true);
    assert_eq!(json["stream_options"]["include_usage"], true);
    assert!(json.get("thinking").is_none());
    assert_eq!(json["reasoning_effort"], "high");
    assert_eq!(json["messages"][1]["role"], "assistant");
    assert_eq!(
        json["messages"][1]["reasoning_content"],
        "I should inspect the file first."
    );
    assert_eq!(
        json["messages"][1]["tool_calls"][0]["function"]["arguments"],
        "{\"path\":\"README.md\"}"
    );
    assert_eq!(json["messages"][2]["role"], "tool");
    assert_eq!(json["messages"][2]["tool_call_id"], "call-1");
}

#[test]
fn none_reasoning_disables_thinking_without_serializing_effort() {
    let request = ChatCompletionRequest::new("deepseek-v4-flash", vec![Message::user("hi")])
        .with_reasoning_effort(ReasoningEffort::None);

    let json = serde_json::to_value(&request).unwrap();
    assert!(json.get("thinking").is_none());
    assert_eq!(json["reasoning_effort"], "none");
}

#[test]
fn serializes_supported_reasoning_efforts() {
    for effort in [
        ReasoningEffort::Low,
        ReasoningEffort::High,
        ReasoningEffort::Max,
    ] {
        let request = ChatCompletionRequest::new("deepseek-v4-flash", vec![Message::user("hi")])
            .with_reasoning_effort(effort);

        let json = serde_json::to_value(&request).unwrap();
        assert!(json.get("thinking").is_none());
        assert_eq!(json["reasoning_effort"], effort.label());
        request.validate().unwrap();
    }
}

#[test]
fn accumulates_reasoning_content_and_parallel_tool_call_fragments() {
    let mut accumulator = FixtureAccumulator::new();
    let mut observer = RecordingObserver::default();
    for payload in [
            r#"{"choices":[{"delta":{"reasoning_content":""},"finish_reason":null}]}"#
                .to_string(),
            r#"{"choices":[{"delta":{"reasoning_content":"think ","content":null},"finish_reason":null}]}"#
                .to_string(),
            r#"{"choices":[{"delta":{"reasoning_content":"first","content":"answer now"},"finish_reason":null}]}"#
                .to_string(),
            serde_json::json!({
                "choices": [{
                    "delta": {
                        "tool_calls": [
                            {"index": 0, "id": "call-a", "type": "function", "function": {"name": "search", "arguments": "{\"q\":"}},
                            {"index": 1, "id": "call-b", "type": "function", "function": {"name": "read", "arguments": "{\"p\":"}}
                        ]
                    },
                    "finish_reason": null
                }]
            })
            .to_string(),
            serde_json::json!({
                "choices": [
                    {"delta": {"tool_calls": [{"index": 0, "function": {"arguments": "\"rust\"}"}}, {"index": 1, "function": {"arguments": "\"a\"}"}}]}, "finish_reason": "tool_calls"}
                ]
            })
            .to_string(),
            r#"{"usage":{"prompt_tokens":10,"completion_tokens":7,"prompt_tokens_details":{"cached_tokens":3},"completion_tokens_details":{"reasoning_tokens":4}},"choices":[]}"#
                .to_string(),
            "[DONE]".to_string(),
        ] {
            accumulator
                .push_sse_data_observed(&payload, &mut observer)
                .unwrap();
        }

    let response = accumulator.finish().unwrap();
    assert_eq!(response.output_text_projection(), "answer now");
    assert_eq!(
        response.reasoning_text_projection().as_deref(),
        Some("think first")
    );
    assert_eq!(response.finish_reason, Some(FinishReason::ToolCalls));
    assert_eq!(
        response.usage,
        Some(Usage {
            prompt_tokens: 10,
            completion_tokens: 7,
            reasoning_tokens: 4,
            total_tokens: 17,
            prompt_cache_hit_tokens: 3,
            prompt_cache_miss_tokens: 7,
        })
    );
    let calls = response.tool_invocations_from_items();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].0, "call-a");
    assert_eq!(calls[0].2, serde_json::json!({"q": "rust"}));
    assert_eq!(calls[1].0, "call-b");
    assert_eq!(calls[1].2, serde_json::json!({"p": "a"}));
    assert!(observer.events.iter().any(
        |event| matches!(event, ModelStreamEvent::ReasoningDelta { text } if text == "think ")
    ));
}

#[test]
fn declared_inline_thinking_tags_stream_to_reasoning_and_visible_content_separately() {
    let chunk = |content: &str, finish_reason: Option<&str>| {
        serde_json::json!({
            "id":"inline-thinking", "object":"chat.completion.chunk", "created":1, "model":"fixture",
            "choices":[{
                "index":0,
                "delta":{"content":content},
                "finish_reason":finish_reason
            }]
        })
        .to_string()
    };
    let mut accumulator = ChatCompletionAccumulator::new().with_inline_thinking_tags(true);
    let mut observer = RecordingObserver::default();
    for payload in [
        chunk("before <think", None),
        chunk("ing>private<", None),
        chunk("/thinking> after", Some("stop")),
        "[DONE]".into(),
    ] {
        accumulator
            .push_sse_data_observed(&payload, &mut observer)
            .unwrap();
    }

    let response = accumulator.finish().unwrap();
    assert_eq!(response.output_text_projection(), "before  after");
    assert_eq!(
        response.reasoning_text_projection().as_deref(),
        Some("private")
    );
    assert!(observer.events.iter().any(
        |event| matches!(event, ModelStreamEvent::ReasoningDelta { text } if text == "private")
    ));
    assert!(!observer.events.iter().any(
        |event| matches!(event, ModelStreamEvent::ContentDelta { text } if text.contains("thinking"))
    ));
}

#[test]
fn inline_thinking_tags_remain_literal_without_the_explicit_model_capability() {
    let payload = serde_json::json!({
        "id":"inline-thinking-off", "object":"chat.completion.chunk", "created":1, "model":"fixture",
        "choices":[{
            "index":0,
            "delta":{"content":"<thinking>literal</thinking>"},
            "finish_reason":"stop"
        }]
    })
    .to_string();
    let mut accumulator = ChatCompletionAccumulator::new();
    accumulator.push_sse_data(&payload).unwrap();
    accumulator.push_sse_data("[DONE]").unwrap();

    let response = accumulator.finish().unwrap();
    assert_eq!(
        response.output_text_projection(),
        "<thinking>literal</thinking>"
    );
    assert_eq!(response.reasoning_text_projection(), None);
}

#[test]
fn requires_done_sentinel_and_rejects_unknown_finish_reason() {
    let mut accumulator = FixtureAccumulator::new();
    accumulator
        .push_sse_data(
            r#"{"choices":[{"delta":{"content":"x"},"finish_reason":"future_unknown_reason"}]}"#,
        )
        .expect_err("unknown reason must still be surfaced as a provider failure");

    let mut closed = FixtureAccumulator::new();
    closed
        .push_sse_data(r#"{"choices":[{"delta":{"content":"x"},"finish_reason":"stop"}]}"#)
        .unwrap();
    let error = closed.finish().unwrap_err();
    assert!(error.to_string().contains("[DONE]"));
}

#[test]
fn terminal_role_only_trailer_keeps_usage_but_never_reopens_a_choice() {
    use serde_json::json;
    let stopped = || {
        let mut acc = FixtureAccumulator::new();
        acc.push_sse_data(r#"{"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]}"#)
            .unwrap();
        acc
    };
    for choice in [
        json!({"delta":{"content":"extra"}}),
        json!({"delta":{"reasoning_content":"extra"}}),
        json!({"delta":{"refusal":"extra"}}),
        json!({"delta":{"tool_calls":[{"index":0,"id":"late"}]}}),
        json!({"delta":{"role":"user"}}),
        json!({"delta":{},"finish_reason":"stop"}),
        json!({"index":1,"delta":{}}),
    ] {
        assert!(stopped()
            .push_sse_data(&json!({"choices":[choice]}).to_string())
            .is_err());
    }
    let mut acc = stopped();
    acc.push_sse_data(r#"{"choices":[{"delta":{"role":"assistant","content":""}}]}"#)
        .unwrap();
    acc.push_sse_data(
        r#"{"choices":[],"usage":{"prompt_tokens":9,"completion_tokens":2,"total_tokens":11}}"#,
    )
    .unwrap();
    acc.push_sse_data("[DONE]").unwrap();
    let response = acc.finish().unwrap();
    assert_eq!(response.output_text_projection(), "ok");
    assert_eq!(response.usage.unwrap().total_tokens, 11);
    assert_eq!(response.finish_reason, Some(FinishReason::Stop));
}

#[test]
fn maps_top_level_cache_hit_and_miss_usage() {
    let mut accumulator = FixtureAccumulator::new();
    accumulator
            .push_sse_data(
                r#"{"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}],"usage":{"prompt_tokens":9,"completion_tokens":5,"prompt_cache_hit_tokens":4,"prompt_cache_miss_tokens":5,"completion_tokens_details":{"reasoning_tokens":2}}}"#,
            )
            .unwrap();
    accumulator.push_sse_data("[DONE]").unwrap();

    let response = accumulator.finish().unwrap();
    assert_eq!(
        response.usage,
        Some(Usage {
            prompt_tokens: 9,
            completion_tokens: 5,
            reasoning_tokens: 2,
            total_tokens: 14,
            prompt_cache_hit_tokens: 4,
            prompt_cache_miss_tokens: 5,
        })
    );
    assert_eq!(
        response.raw_usage.as_ref().unwrap()["prompt_cache_hit_tokens"],
        4
    );
}

#[test]
fn length_terminal_drops_unfinished_tool_calls_but_keeps_text() {
    let mut accumulator = FixtureAccumulator::new();
    let mut observer = RecordingObserver::default();
    accumulator
            .push_sse_data_observed(
                r#"{"choices":[{"delta":{"content":"partial","tool_calls":[{"index":0,"id":"cut","type":"function","function":{"name":"write_file","arguments":""}}]},"finish_reason":null}]}"#,
                &mut observer,
            )
            .unwrap();
    accumulator
        .push_sse_data_observed(
            r#"{"choices":[{"delta":{},"finish_reason":"length"}]}"#,
            &mut observer,
        )
        .unwrap();
    accumulator.push_sse_data("[DONE]").unwrap();

    let response = accumulator.finish().unwrap();
    assert_eq!(response.finish_reason, Some(FinishReason::Length));
    assert_eq!(response.output_text_projection(), "partial");
    assert!(response.tool_invocations_from_items().is_empty());
    assert!(!observer
        .events
        .iter()
        .any(|event| matches!(event, ModelStreamEvent::ToolCallCompleted { .. })));
}

#[derive(Default)]
struct RecordingObserver {
    events: Vec<ModelStreamEvent>,
}

impl DeltaObserver for RecordingObserver {
    fn on_event(&mut self, event: ModelStreamEvent) {
        self.events.push(event);
    }
}

/// Explicit positive fixture producer around the strict SDK decoder.
struct FixtureAccumulator {
    inner: ChatCompletionAccumulator,
    sequence: crate::test_sequence::FixtureSequence,
}
impl FixtureAccumulator {
    fn new() -> Self {
        Self {
            inner: ChatCompletionAccumulator::new(),
            sequence: Default::default(),
        }
    }
    fn push_sse_data(&mut self, data: &str) -> Result<bool> {
        self.push_sse_data_observed(data, &mut crate::NoopObserver)
    }
    fn push_sse_data_observed(
        &mut self,
        data: &str,
        observer: &mut dyn DeltaObserver,
    ) -> Result<bool> {
        self.inner
            .push_sse_data_observed(&self.sequence.event(data), observer)
    }
    fn finish(self) -> Result<Response> {
        self.inner.finish()
    }
}

#[test]
fn independent_canvas_usage_helper_retains_pre_migration_contract() {
    let input = serde_json::json!({"prompt_tokens":11,"total_tokens":11});
    assert_eq!(
        super::parse_chat_usage(&input),
        Usage {
            prompt_tokens: 11,
            total_tokens: 11,
            prompt_cache_miss_tokens: 11,
            ..Default::default()
        }
    );
    let input = serde_json::json!({"prompt_tokens":100,"completion_tokens":20,
        "prompt_tokens_details":{"cached_tokens":80}, "prompt_cache_hit_tokens":70,
        "completion_tokens_details":{"reasoning_tokens":12}});
    assert_eq!(
        super::parse_chat_usage(&input),
        Usage {
            prompt_tokens: 100,
            completion_tokens: 20,
            total_tokens: 120,
            reasoning_tokens: 12,
            prompt_cache_hit_tokens: 80,
            prompt_cache_miss_tokens: 20
        }
    );
}

#[test]
fn p4_chat_miss_only_is_a_partial_cache_report() {
    let raw = serde_json::json!({"prompt_tokens":12,"completion_tokens":2,"total_tokens":14,"prompt_cache_miss_tokens":4});
    let typed = serde_json::from_value(raw.clone()).unwrap();
    let usage = super::accumulator::project_usage(&typed).unwrap();
    assert_eq!(
        (
            usage.prompt_cache_hit_tokens,
            usage.prompt_cache_miss_tokens
        ),
        (8, 4)
    );
    assert_eq!(super::parse_chat_usage(&raw), usage);
    let bad = serde_json::from_value(serde_json::json!({"prompt_tokens":12,"completion_tokens":2,"total_tokens":14,"prompt_cache_miss_tokens":13})).unwrap();
    assert!(super::accumulator::project_usage(&bad).is_err());
}
