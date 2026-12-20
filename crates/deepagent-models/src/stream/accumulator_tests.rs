use deepagent_core::response_item::ResponseOutputItem;

use super::*;
use crate::test_sequence::NumberedAccumulator as ResponseAccumulator;

fn event(acc: &mut ResponseAccumulator, json: &str) {
    acc.push_sse_data_observed(json, &mut NoopObserver).unwrap();
}

fn complete(acc: &mut ResponseAccumulator, output: serde_json::Value) {
    event(
        acc,
        &serde_json::json!({"type":"response.completed","response":{
            "id":"fixture-response","object":"response","created_at":1,
            "status":"completed","model":"deepseek-flash","output":output
        }})
        .to_string(),
    );
}

#[test]
fn observer_receives_semantic_deltas() {
    #[derive(Default)]
    struct Rec {
        content: String,
        reasoning: String,
        tools: Vec<String>,
        completed: Vec<(String, serde_json::Value)>,
    }
    impl DeltaObserver for Rec {
        fn on_event(&mut self, event: ModelStreamEvent) {
            if let ModelStreamEvent::ToolCallCompleted { id, arguments, .. } = &event {
                self.completed.push((id.clone(), arguments.clone()));
            }
            match event {
                ModelStreamEvent::ContentDelta { text } => self.on_content(&text),
                ModelStreamEvent::ReasoningDelta { text } => self.on_reasoning(&text),
                ModelStreamEvent::ToolCallStarted { name, .. } => self.on_tool_call(&name),
                _ => {}
            }
        }
        fn on_content(&mut self, d: &str) {
            self.content.push_str(d);
        }
        fn on_reasoning(&mut self, d: &str) {
            self.reasoning.push_str(d);
        }
        fn on_tool_call(&mut self, name: &str) {
            self.tools.push(name.to_string());
        }
    }

    let mut acc = ResponseAccumulator::new();
    let mut rec = Rec::default();
    acc.push_sse_data_observed(
        r#"{"type":"response.reasoning_text.delta","delta":"think "}"#,
        &mut rec,
    )
    .unwrap();
    acc.push_sse_data_observed(
        r#"{"type":"response.output_text.delta","delta":"Hi"}"#,
        &mut rec,
    )
    .unwrap();
    acc.push_sse_data_observed(
            r#"{"type":"response.output_item.added","item":{"type":"function_call","id":"fc_0","call_id":"c0","name":"search","arguments":""}}"#,
            &mut rec,
        )
        .unwrap();
    // Argument deltas for the same item must NOT re-fire on_tool_call.
    acc.push_sse_data_observed(
        r#"{"type":"response.function_call_arguments.delta","item_id":"fc_0","delta":"{}"}"#,
        &mut rec,
    )
    .unwrap();
    acc.push_sse_data_observed(
        r#"{"type":"response.function_call_arguments.done","item_id":"fc_0","arguments":"{}"}"#,
        &mut rec,
    )
    .unwrap();
    assert!(
        rec.completed.is_empty(),
        "completion identity is provisional until terminal"
    );
    acc.push_sse_data_observed(
            r#"{"type":"response.completed","response":{"id":"fixture-response","object":"response","created_at":1,"model":"deepseek-flash","output":[{"type":"reasoning","id":"fixture-reasoning","summary":[],"content":[{"type":"reasoning_text","text":"think "}]},{"type":"message","id":"fixture-message","status":"completed","role":"assistant","content":[{"type":"output_text","text":"Hi","annotations":[]}]},{"type":"function_call","id":"fc_0","call_id":"c0","name":"search","arguments":"{}"}],"status":"completed"}}"#,
            &mut rec,
        )
        .unwrap();

    assert_eq!(rec.content, "Hi");
    assert_eq!(rec.reasoning, "think ");
    assert_eq!(rec.tools, vec!["search"]); // fired exactly once
    assert_eq!(
        rec.completed,
        vec![("c0".to_string(), serde_json::json!({}))]
    );
}

#[test]
fn merges_content_fragments_in_order() {
    let mut acc = ResponseAccumulator::new();
    for frag in ["Hel", "lo, ", "world"] {
        event(
            &mut acc,
            &serde_json::json!({"type":"response.output_text.delta","delta":frag}).to_string(),
        );
    }
    complete(&mut acc, serde_json::json!([]));
    let resp = acc.finish().unwrap();
    assert_eq!(resp.output_text_projection(), "Hello, world");
    assert!(resp.reasoning_text_projection().is_none());
}

#[test]
fn preserves_markdown_latex_and_chart_characters() {
    let mut acc = ResponseAccumulator::new();
    let delta = r#"```echarts
{"title":{"text":"$E=mc^2$ \ce{H2O}"}}
```"#;
    event(
        &mut acc,
        &serde_json::json!({"type":"response.output_text.delta","delta":delta}).to_string(),
    );
    complete(&mut acc, serde_json::json!([]));

    let resp = acc.finish().unwrap();
    assert_eq!(resp.output_text_projection(), delta);
    assert!(resp.output_text_projection().contains("```echarts"));
    assert!(resp.output_text_projection().contains("$E=mc^2$"));
    assert!(resp.output_text_projection().contains("\\ce{H2O}"));
}

#[test]
fn preserves_reasoning_content() {
    let mut acc = ResponseAccumulator::new();
    event(
        &mut acc,
        r#"{"type":"response.reasoning_text.delta","delta":"Let me think... "}"#,
    );
    event(
        &mut acc,
        r#"{"type":"response.reasoning_text.delta","delta":"the answer is 4."}"#,
    );
    event(
        &mut acc,
        r#"{"type":"response.output_text.delta","delta":"4"}"#,
    );
    complete(&mut acc, serde_json::json!([]));
    let resp = acc.finish().unwrap();
    assert_eq!(
        resp.reasoning_text_projection().as_deref(),
        Some("Let me think... the answer is 4.")
    );
    assert_eq!(resp.output_text_projection(), "4");
}

#[test]
fn preserves_reasoning_item_id_and_content_parts_for_tool_continuation() {
    let mut acc = ResponseAccumulator::new();
    event(
        &mut acc,
        r#"{"type":"response.reasoning_text.delta","item_id":"rs_42","delta":"inspect first"}"#,
    );
    event(
        &mut acc,
        r#"{"type":"response.output_item.done","item":{"type":"reasoning","id":"rs_42","content":[{"type":"reasoning_text","text":"inspect first"}]}}"#,
    );
    event(
        &mut acc,
        r#"{"type":"response.output_item.done","item":{"type":"function_call","id":"fc_1","call_id":"call_1","name":"read_file","arguments":"{\"path\":\"fixture.txt\"}"}}"#,
    );
    complete(
        &mut acc,
        serde_json::json!([{"type":"reasoning","id":"rs_42","summary":[],"content":[{"type":"reasoning_text","text":"inspect first"}]},{"type":"function_call","id":"fc_1","call_id":"call_1","name":"read_file","arguments":"{\"path\":\"fixture.txt\"}"}]),
    );

    let response = acc.finish().unwrap();
    let reasoning: Vec<_> = response
        .output_items
        .iter()
        .filter_map(|item| match item {
            ResponseOutputItem::Reasoning { id, content, .. } => {
                Some((id.as_deref(), content.as_str()))
            }
            _ => None,
        })
        .collect();
    assert_eq!(reasoning, vec![(Some("rs_42"), "inspect first")]);
}

#[test]
fn completed_reasoning_items_do_not_receive_joined_global_fallback() {
    let mut acc = ResponseAccumulator::new();
    for (output_index, id, text) in [(0, "rs_1", "first "), (1, "rs_2", "second")] {
        event(
            &mut acc,
            &serde_json::json!({
                "type":"response.output_item.added",
                "output_index":output_index,
                "item":{"type":"reasoning","id":id,"status":"in_progress","content":[]}
            })
            .to_string(),
        );
        event(
            &mut acc,
            &serde_json::json!({
                "type":"response.reasoning_text.delta",
                "item_id":id,
                "output_index":output_index,
                "content_index":0,
                "delta":text
            })
            .to_string(),
        );
        event(
            &mut acc,
            &serde_json::json!({
                "type":"response.output_item.done",
                "output_index":output_index,
                "item":{"type":"reasoning","id":id,"status":"completed",
                    "content":[{"type":"reasoning_text","text":text}]}
            })
            .to_string(),
        );
    }
    complete(&mut acc, serde_json::json!([]));

    let response = acc.finish().unwrap();
    let reasoning: Vec<_> = response
        .output_items
        .iter()
        .filter_map(|item| match item {
            ResponseOutputItem::Reasoning { id, content, .. } => {
                Some((id.as_deref(), content.as_str()))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        reasoning,
        vec![(Some("rs_1"), "first "), (Some("rs_2"), "second")]
    );
}

#[test]
fn merges_fragmented_tool_call_arguments() {
    let mut acc = ResponseAccumulator::new();
    event(
        &mut acc,
        r#"{"type":"response.output_item.added","item":{"type":"function_call","id":"fc_abc","call_id":"call_abc","name":"add","arguments":""}}"#,
    );
    for frag in ["{\"a\"", ": 2, ", "\"b\": 3}"] {
        event(
            &mut acc,
            &serde_json::json!({
                "type":"response.function_call_arguments.delta",
                "item_id":"fc_abc",
                "delta": frag
            })
            .to_string(),
        );
    }
    event(
        &mut acc,
        r#"{"type":"response.function_call_arguments.done","item_id":"fc_abc","arguments":"{\"a\": 2, \"b\": 3}"}"#,
    );
    complete(
        &mut acc,
        serde_json::json!([{"type":"function_call","id":"fc_abc","call_id":"call_abc","name":"add","arguments":"{\"a\": 2, \"b\": 3}"}]),
    );

    let resp = acc.finish().unwrap();
    assert_eq!(resp.finish_reason, Some(FinishReason::Stop));
    let calls = resp.tool_invocations_from_items();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, "call_abc");
    assert_eq!(calls[0].1, "add");
    assert_eq!(calls[0].2, serde_json::json!({"a": 2, "b": 3}));
}

#[test]
fn merges_multiple_parallel_tool_calls() {
    let mut acc = ResponseAccumulator::new();
    event(
        &mut acc,
        r#"{"type":"response.output_item.added","item":{"type":"function_call","id":"fc_0","call_id":"c0","name":"f0","arguments":"{}"}}"#,
    );
    event(
        &mut acc,
        r#"{"type":"response.output_item.added","item":{"type":"function_call","id":"fc_1","call_id":"c1","name":"f1","arguments":"{"}}"#,
    );
    event(
        &mut acc,
        r#"{"type":"response.function_call_arguments.delta","item_id":"fc_1","delta":"\"x\": 1}"}"#,
    );
    event(
        &mut acc,
        r#"{"type":"response.function_call_arguments.done","item_id":"fc_1","arguments":"{\"x\": 1}"}"#,
    );
    complete(
        &mut acc,
        serde_json::json!([{"type":"function_call","id":"fc_0","call_id":"c0","name":"f0","arguments":"{}"},{"type":"function_call","id":"fc_1","call_id":"c1","name":"f1","arguments":"{\"x\": 1}"}]),
    );
    let resp = acc.finish().unwrap();
    let calls = resp.tool_invocations_from_items();
    assert_eq!(calls.len(), 2);
    assert_eq!(calls[0].1, "f0");
    assert_eq!(calls[1].2, serde_json::json!({"x": 1}));
}

#[test]
fn completed_terminal_event_finishes_stream() {
    let mut acc = ResponseAccumulator::new();
    assert!(!acc
        .push_sse_data_observed(
            r#"{"type":"response.output_text.delta","delta":"hi"}"#,
            &mut NoopObserver,
        )
        .unwrap());
    assert!(acc
            .push_sse_data_observed(
                r#"{"type":"response.completed","response":{"id":"fixture-response","object":"response","created_at":1,"model":"deepseek-flash","output":[],"status":"completed"}}"#,
                &mut NoopObserver,
            )
            .unwrap());
    let resp = acc.finish().unwrap();
    assert_eq!(resp.output_text_projection(), "hi");
}

#[test]
fn empty_sse_line_is_noop() {
    let mut acc = ResponseAccumulator::new();
    assert!(acc.push_sse_data_observed("", &mut NoopObserver).is_err());
    assert!(acc
        .push_sse_data_observed("   ", &mut NoopObserver)
        .is_err());
}

#[test]
fn blank_tool_arguments_become_empty_object() {
    let mut acc = ResponseAccumulator::new();
    event(
        &mut acc,
        r#"{"type":"response.output_item.done","item":{"type":"function_call","id":"fc","call_id":"c","name":"noargs","arguments":""}}"#,
    );
    complete(
        &mut acc,
        serde_json::json!([{"type":"function_call","id":"fc","call_id":"c","name":"noargs","arguments":""}]),
    );
    let resp = acc.finish().unwrap();
    assert_eq!(
        resp.tool_invocations_from_items()[0].2,
        serde_json::json!({})
    );
}

#[test]
fn invalid_tool_json_degrades_to_rejectable_sentinel() {
    // Phase G behavior fix: malformed argument bytes no longer abort the
    // whole turn (which would orphan sibling tool calls). They become a
    // sentinel object the pipeline's validation gate rejects with a
    // paired failure result.
    let mut acc = ResponseAccumulator::new();
    event(
        &mut acc,
        r#"{"type":"response.output_item.done","item":{"type":"function_call","id":"fc","call_id":"bad-call","name":"bad","arguments":"{not json"}}"#,
    );
    complete(
        &mut acc,
        serde_json::json!([{"type":"function_call","id":"fc","call_id":"bad-call","name":"bad","arguments":"{not json"}]),
    );
    let resp = acc.finish().unwrap();
    let calls = resp.tool_invocations_from_items();
    let arguments = &calls[0].2;
    assert_eq!(arguments["__invalid_tool_arguments__"], true);
    assert_eq!(arguments["raw"], "{not json");
    assert!(arguments["parse_error"].as_str().is_some());
}

#[test]
fn stream_without_terminal_event_is_rejected() {
    let mut acc = ResponseAccumulator::new();
    event(
        &mut acc,
        r#"{"type":"response.output_text.delta","delta":"partial"}"#,
    );
    assert!(acc
        .finish()
        .unwrap_err()
        .to_string()
        .contains("terminal response event"));
}

#[test]
fn captures_usage_from_final_chunk() {
    let mut acc = ResponseAccumulator::new();
    event(
        &mut acc,
        r#"{"type":"response.output_text.delta","delta":"hi"}"#,
    );
    event(
        &mut acc,
        r#"{"type":"response.completed","response":{"id":"fixture-response","object":"response","created_at":1,"status":"completed","model":"deepseek-flash","output":[],"usage":{"input_tokens":10,"output_tokens":5,"total_tokens":15}}}"#,
    );
    let resp = acc.finish().unwrap();
    assert_eq!(resp.usage.unwrap().total_tokens, 15);
}

#[test]
fn responses_web_search_uses_item_id_and_keeps_action_metadata() {
    #[derive(Default)]
    struct Rec(Vec<ModelStreamEvent>);
    impl DeltaObserver for Rec {
        fn on_event(&mut self, event: ModelStreamEvent) {
            self.0.push(event);
        }
    }
    let mut acc = ResponseAccumulator::new();
    let mut rec = Rec::default();
    acc.push_sse_data_observed(
        r#"{"type":"response.web_search_call.searching","output_index":0,"item_id":"ws_1"}"#,
        &mut rec,
    )
    .unwrap();
    acc.push_sse_data_observed(
            r#"{"type":"response.output_item.done","item":{"type":"web_search_call","id":"ws_1","status":"completed","action":{"type":"search","queries":["redacted"]}}}"#,
            &mut rec,
        ).unwrap();
    assert!(rec.0.iter().any(|event| matches!(event,
        ModelStreamEvent::WebSearchCall { id, status, .. }
            if id == "ws_1" && status == "searching"
    )));
    assert!(rec.0.iter().any(|event| matches!(event,
        ModelStreamEvent::WebSearchCall { id, status, action: Some(action) }
            if id == "ws_1" && status == "completed"
                && action["queries"].as_array().map_or(0, Vec::len) == 1
    )));
}

#[test]
fn output_item_events_do_not_drop_delta_text_projection() {
    let mut acc = ResponseAccumulator::new();
    event(
        &mut acc,
        r#"{"type":"response.output_item.done","item":{"type":"web_search_call","id":"ws_1","status":"completed","action":{"type":"search","query":"rust"}}}"#,
    );
    event(
        &mut acc,
        r#"{"type":"response.output_text.delta","delta":"found it"}"#,
    );
    complete(&mut acc, serde_json::json!([]));

    let response = acc.finish().unwrap();

    assert!(response.output_items.iter().any(|item| matches!(
        item,
        ResponseOutputItem::WebSearchCall { id, status, .. }
            if id == "ws_1" && status == "completed"
    )));
    assert!(response.output_items.iter().any(|item| matches!(
        item,
        ResponseOutputItem::Message { role, content }
            if role == "assistant" && content == "found it"
    )));
}

#[test]
fn responses_custom_tool_deltas_correlate_by_item_id() {
    let mut acc = ResponseAccumulator::new();
    acc.push_sse_data_observed(
            r#"{"type":"response.output_item.added","item":{"type":"custom_tool_call","id":"item_1","call_id":"call_1","name":"apply_patch","input":""}}"#,
            &mut NoopObserver,
        ).unwrap();
    acc.push_sse_data_observed(
            r#"{"type":"response.custom_tool_call_input.delta","item_id":"item_1","delta":"*** Begin Patch"}"#,
            &mut NoopObserver,
        ).unwrap();
    acc.push_sse_data_observed(
            r#"{"type":"response.custom_tool_call_input.done","item_id":"item_1","input":"*** Begin Patch\n*** End Patch"}"#,
            &mut NoopObserver,
        ).unwrap();
    acc.push_sse_data_observed(
            r#"{"type":"response.completed","response":{"id":"fixture-response","object":"response","created_at":1,"status":"completed","model":"deepseek-flash","output":[{"type":"custom_tool_call","id":"item_1","call_id":"call_1","name":"apply_patch","input":"*** Begin Patch\n*** End Patch"}],"usage":{"input_tokens":3,"output_tokens":2,"output_tokens_details":{"reasoning_tokens":1},"total_tokens":5}}}"#,
            &mut NoopObserver,
        ).unwrap();
    let response = acc.finish().unwrap();
    let calls = response.tool_invocations_from_items();
    assert_eq!(calls[0].0, "call_1");
    assert_eq!(calls[0].2["patch"], "*** Begin Patch\n*** End Patch");
    assert_eq!(response.usage.unwrap().reasoning_tokens, 1);
}

#[test]
fn responses_custom_tool_done_item_supplies_final_input() {
    let mut acc = ResponseAccumulator::new();
    acc.push_sse_data_observed(
            r#"{"type":"response.output_item.added","item":{"type":"custom_tool_call","id":"item_1","call_id":"call_1","name":"apply_patch","input":""}}"#,
            &mut NoopObserver,
        )
        .unwrap();
    acc.push_sse_data_observed(
            r#"{"type":"response.output_item.done","item":{"type":"custom_tool_call","id":"item_1","call_id":"call_1","name":"apply_patch","input":"*** Begin Patch\n*** End Patch"}}"#,
            &mut NoopObserver,
        )
        .unwrap();
    acc.push_sse_data_observed(
            r#"{"type":"response.completed","response":{"id":"fixture-response","object":"response","created_at":1,"model":"deepseek-flash","output":[{"type":"custom_tool_call","id":"item_1","call_id":"call_1","name":"apply_patch","input":"*** Begin Patch\n*** End Patch"}],"status":"completed"}}"#,
            &mut NoopObserver,
        )
        .unwrap();

    let response = acc.finish().unwrap();
    assert_eq!(
        response.tool_invocations_from_items()[0].2["patch"],
        "*** Begin Patch\n*** End Patch"
    );
    assert!(matches!(
        &response.output_items[0],
        ResponseOutputItem::CustomToolCall { call_id, input, .. }
            if call_id == "call_1" && input == "*** Begin Patch\n*** End Patch"
    ));
}

#[test]
fn responses_incomplete_emits_usage_and_length_terminal() {
    #[derive(Default)]
    struct Rec(Vec<ModelStreamEvent>);
    impl DeltaObserver for Rec {
        fn on_event(&mut self, event: ModelStreamEvent) {
            self.0.push(event);
        }
    }

    let mut acc = ResponseAccumulator::new();
    let mut rec = Rec::default();
    assert!(acc
            .push_sse_data_observed(
                r#"{"type":"response.incomplete","response":{"id":"fixture-response","object":"response","created_at":1,"model":"deepseek-flash","output":[],"status":"incomplete","incomplete_details":{"reason":"max_output_tokens"},"usage":{"input_tokens":4,"output_tokens":5,"input_tokens_details":{"cached_tokens":2},"output_tokens_details":{"reasoning_tokens":3},"total_tokens":9}}}"#,
                &mut rec,
            )
            .unwrap());

    assert!(rec.0.iter().any(|event| matches!(
        event,
        ModelStreamEvent::Usage { usage }
            if usage.prompt_tokens == 4
                && usage.prompt_cache_hit_tokens == 2
                && usage.prompt_cache_miss_tokens == 2
                && usage.reasoning_tokens == 3
    )));
    let response = acc.finish().unwrap();
    assert_eq!(response.finish_reason, Some(FinishReason::Length));
    assert_eq!(response.usage.unwrap().total_tokens, 9);
    assert_eq!(
        response
            .raw_usage
            .as_ref()
            .and_then(|usage| usage.get("input_tokens"))
            .and_then(serde_json::Value::as_u64),
        Some(4)
    );
}

#[derive(Default)]
struct TerminalUsageRecorder {
    events: Vec<ModelStreamEvent>,
    snapshots: Vec<(Usage, serde_json::Value)>,
}

impl DeltaObserver for TerminalUsageRecorder {
    fn on_usage(&mut self, usage: Usage, raw: &serde_json::Value) {
        self.snapshots.push((usage, raw.clone()));
        self.on_event(ModelStreamEvent::Usage { usage });
    }

    fn on_event(&mut self, event: ModelStreamEvent) {
        self.events.push(event);
    }
}

#[test]
fn responses_terminal_usage_preserves_numeric_snapshot_before_result() {
    use serde_json::json;
    for kind in [
        "response.completed",
        "response.incomplete",
        "response.failed",
    ] {
        let raw = json!({"input_tokens":9,"output_tokens":2,"total_tokens":11,
                "input_tokens_details":{"cached_tokens":4,"text":"provider-text-canary"},
                "output_tokens_details":{"reasoning_tokens":1},
                "unknown":"provider-text-canary"});
        let mut acc = ResponseAccumulator::new();
        let mut observer = TerminalUsageRecorder::default();
        let result = acc.push_sse_data_observed(
                &json!({"type":kind,"response":{"id":"fixture-response","object":"response","created_at":1,"status":kind.strip_prefix("response.").unwrap(),"model":"deepseek-flash","output":[],"usage":raw,
                    "error":if kind=="response.failed" {json!({"code":"audit_failed","message":"controlled failure"})}else{serde_json::Value::Null},
                    "incomplete_details":if kind=="response.incomplete" {json!({"reason":"max_output_tokens"})} else {serde_json::Value::Null}}})
                .to_string(),
                &mut observer,
            );
        assert_eq!(observer.snapshots.len(), 1, "{kind}");
        let (usage, raw_observed) = &observer.snapshots[0];
        assert_eq!(
            *usage,
            Usage {
                prompt_tokens: 9,
                completion_tokens: 2,
                total_tokens: 11,
                prompt_cache_hit_tokens: 4,
                prompt_cache_miss_tokens: 5,
                reasoning_tokens: 1
            }
        );
        assert_eq!(*raw_observed, crate::usage::sanitized_provider_usage(&raw));
        assert!(!raw_observed.to_string().contains("provider-text-canary"));
        assert_eq!(
            observer
                .events
                .iter()
                .filter(|event| matches!(event, ModelStreamEvent::Usage { .. }))
                .count(),
            1
        );
        if kind == "response.failed" {
            assert!(matches!(result, Err(CoreError::Provider { code, .. })
                    if code.as_deref() == Some("audit_failed")));
            assert!(!observer
                .events
                .iter()
                .any(|event| matches!(event, ModelStreamEvent::Finished { .. })));
        } else {
            assert!(result.unwrap());
            let response = acc.finish().unwrap();
            assert_eq!(response.usage, Some(*usage));
            assert_eq!(
                response.raw_usage,
                Some(crate::usage::sanitized_provider_usage(&raw))
            );
            assert!(matches!(
                observer.events.last(),
                Some(ModelStreamEvent::Finished { .. })
            ));
        }
    }
}

#[test]
fn responses_terminal_missing_or_null_usage_is_not_a_measured_zero() {
    use serde_json::{json, Value};
    for kind in [
        "response.completed",
        "response.incomplete",
        "response.failed",
    ] {
        for present in [false, true] {
            let mut response = json!({"id":"fixture-response","object":"response","created_at":1,"status":kind.strip_prefix("response.").unwrap(),"model":"deepseek-flash","output":[],"error":if kind=="response.failed" {json!({"code":"audit_failed","message":"synthetic"})}else{Value::Null}});
            if kind == "response.incomplete" {
                response["incomplete_details"] = json!({"reason":"max_output_tokens"});
            }
            if present {
                response["usage"] = Value::Null;
            }
            let mut acc = ResponseAccumulator::new();
            let mut observer = TerminalUsageRecorder::default();
            let result = acc.push_sse_data_observed(
                &json!({"type":kind,"response":response}).to_string(),
                &mut observer,
            );
            assert!(observer.snapshots.is_empty(), "{kind}, null={present}");
            assert!(!observer
                .events
                .iter()
                .any(|event| matches!(event, ModelStreamEvent::Usage { .. })));
            if kind == "response.failed" {
                assert!(result.is_err());
            } else {
                assert!(result.unwrap());
                let response = acc.finish().unwrap();
                assert!(response.usage.is_none());
                assert!(response.raw_usage.is_none());
            }
        }
    }
}

#[test]
fn incomplete_response_drops_added_but_unfinished_tool_call() {
    let mut acc = ResponseAccumulator::new();
    event(
        &mut acc,
        r#"{"type":"response.output_item.added","item":{"type":"function_call","id":"item_cut","call_id":"call_cut","name":"write_file","arguments":""}}"#,
    );
    event(
        &mut acc,
        r#"{"type":"response.function_call_arguments.delta","item_id":"item_cut","delta":"{\"path\":"}"#,
    );
    event(
        &mut acc,
        r#"{"type":"response.incomplete","response":{"id":"fixture-response","object":"response","created_at":1,"model":"deepseek-flash","output":[],"status":"incomplete","incomplete_details":{"reason":"max_output_tokens"}}}"#,
    );

    let response = acc.finish().unwrap();
    assert_eq!(response.finish_reason, Some(FinishReason::Length));
    assert!(response.tool_invocations_from_items().is_empty());
    assert!(!response.output_items.iter().any(|item| matches!(
        item,
        ResponseOutputItem::FunctionCall { call_id, .. } if call_id == "call_cut"
    )));
}

#[test]
fn responses_usage_preserves_optional_details_and_requires_primary_counters() {
    let missing = serde_json::json!({"input_tokens":37,"output_tokens":5,"total_tokens":42});
    let projected = parse_response_usage(Some(&missing)).unwrap().unwrap();
    assert_eq!(projected.prompt_tokens, 37);
    assert_eq!(projected.completion_tokens, 5);
    assert_eq!(projected.prompt_cache_miss_tokens, 37);
    assert_eq!(projected.prompt_cache_hit_tokens, 0);
    assert_eq!(projected.reasoning_tokens, 0);
    let decoded: sdk::ResponseUsage = serde_json::from_value(missing.clone()).unwrap();
    assert_eq!(serde_json::to_value(decoded).unwrap(), missing);
    for field in ["input_tokens", "output_tokens", "total_tokens"] {
        let mut invalid = missing.clone();
        invalid.as_object_mut().unwrap().remove(field);
        assert!(
            parse_response_usage(Some(&invalid)).is_err(),
            "{field} remains required"
        );
    }
    let value = sdk::ResponseUsage {
        input_tokens: 37,
        output_tokens: 5,
        total_tokens: 42,
        ..Default::default()
    };
    let usage = project_usage(&value).unwrap();
    assert_eq!(usage.prompt_cache_miss_tokens, 37);
    let invalid = sdk::ResponseUsage {
        input_tokens: 3,
        input_tokens_details: Some(sdk::InputTokenDetails {
            cached_tokens: 8,
            ..Default::default()
        }),
        ..Default::default()
    };
    assert!(project_usage(&invalid).is_err());
}

#[test]
fn responses_usage_accepts_zero_partial_and_full_cache() {
    for (cached, miss) in [(0, 3), (2, 1), (3, 0)] {
        let value = sdk::ResponseUsage {
            input_tokens: 3,
            total_tokens: 3,
            input_tokens_details: Some(sdk::InputTokenDetails {
                cached_tokens: cached,
                ..Default::default()
            }),
            ..Default::default()
        };
        let usage = project_usage(&value).unwrap();
        assert_eq!(usage.prompt_cache_hit_tokens, cached);
        assert_eq!(usage.prompt_cache_miss_tokens, miss);
    }
}

#[test]
fn responses_incomplete_preserves_length_without_inconsistent_cached_usage() {
    let mut accumulator = ResponseAccumulator::new();
    accumulator
            .push_sse_data_observed(
                r#"{"type":"response.incomplete","response":{"id":"fixture-response","object":"response","created_at":1,"status":"incomplete","incomplete_details":{"reason":"max_output_tokens"},"model":"fixture","output":[],"usage":{"input_tokens":3,"output_tokens":1,"total_tokens":4,"input_tokens_details":{"cached_tokens":4}}}}"#,
                &mut NoopObserver,
            )
            .unwrap();
    let response = accumulator.finish().unwrap();
    assert_eq!(response.finish_reason, Some(FinishReason::Length));
    assert!(response.usage.is_none() && response.raw_usage.is_none());
}

#[test]
fn responses_usage_sdk_rejects_counts_wider_than_host_type() {
    for field in ["input_tokens", "output_tokens", "total_tokens"] {
        let mut value = serde_json::to_value(sdk::ResponseUsage::default()).unwrap();
        value[field] = (u64::from(u32::MAX) + 1).into();
        assert!(parse_response_usage(Some(&value)).is_err());
    }
    for (details, field) in [
        ("input_tokens_details", "cached_tokens"),
        ("output_tokens_details", "reasoning_tokens"),
    ] {
        let mut value = serde_json::to_value(sdk::ResponseUsage::default()).unwrap();
        value[details][field] = (u64::from(u32::MAX) + 1).into();
        assert!(parse_response_usage(Some(&value)).is_err());
    }
}

#[test]
fn responses_usage_accepts_u32_maximum_counts() {
    for (input, output) in [(u32::MAX, 0), (0, u32::MAX)] {
        let usage = parse_response_usage(Some(&serde_json::json!({
            "input_tokens": input,
            "input_tokens_details": {"cached_tokens": input},
            "output_tokens": output,
            "output_tokens_details": {"reasoning_tokens": output},
            "total_tokens": u32::MAX,
        })))
        .unwrap()
        .unwrap();
        assert_eq!(usage.prompt_tokens, input);
        assert_eq!(usage.prompt_cache_hit_tokens, input);
        assert_eq!(usage.prompt_cache_miss_tokens, 0);
        assert_eq!(usage.completion_tokens, output);
        assert_eq!(usage.reasoning_tokens, output);
        assert_eq!(usage.total_tokens, u32::MAX);
    }
    assert!(project_usage(&sdk::ResponseUsage {
        input_tokens: u32::MAX,
        output_tokens: 1,
        total_tokens: u32::MAX,
        ..Default::default()
    })
    .is_err());
}

#[test]
fn responses_output_item_done_persists_message_item() {
    let mut acc = ResponseAccumulator::new();
    acc.push_sse_data_observed(
            r#"{"type":"response.output_item.done","item":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Hello"}]}}"#,
            &mut NoopObserver,
        )
        .unwrap();
    acc.push_sse_data_observed(
            r#"{"type":"response.completed","response":{"id":"fixture-response","object":"response","created_at":1,"status":"completed","model":"deepseek-flash","output":[],"usage":{"input_tokens":1,"output_tokens":1,"total_tokens":2}}}"#,
            &mut NoopObserver,
        )
        .unwrap();

    let response = acc.finish().unwrap();

    assert!(matches!(
        &response.output_items[0],
        ResponseOutputItem::Message { role, content }
            if role == "assistant" && content == "Hello"
    ));
    assert_eq!(response.raw_usage.as_ref().unwrap()["total_tokens"], 2);
}

#[test]
fn p4_responses_reasoning_is_a_subset_of_output() {
    let invalid = serde_json::json!({"input_tokens":10,"output_tokens":2,"total_tokens":12,
        "output_tokens_details":{"reasoning_tokens":3}});
    assert!(parse_response_usage(Some(&invalid)).is_err());
}
