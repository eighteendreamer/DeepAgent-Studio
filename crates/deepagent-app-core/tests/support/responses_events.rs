//! Shared offline Responses frames and event delivery; no billing implementation.
use crate::sequence_fixture;
use deepagent_core::error::Result;
use deepagent_models::transport::EventSink;

pub(super) fn response_text(text: &str) -> Vec<String> {
    sequence_fixture::numbered(vec![
        serde_json::json!({"type":"response.output_text.delta","delta":text}).to_string(),
        serde_json::json!({"type":"response.completed","response":{"id":"fixture-response","object":"response","created_at":1,"model":"deepseek-flash","output":[],"status":"completed"}})
            .to_string(),
    ])
}

pub(super) fn emit_responses_events(sink: &mut dyn EventSink, events: &[String]) -> Result<()> {
    emit_raw_responses_events(sink, &sequence_fixture::numbered(events.iter().cloned()))
}

// Sequence-negative tests deliberately bypass producer-side numbering.
pub(super) fn emit_raw_responses_events(sink: &mut dyn EventSink, events: &[String]) -> Result<()> {
    for event in events {
        if sink.on_event(event)? {
            break;
        }
    }
    Ok(())
}

pub(super) fn request_contains_user_input(body: &serde_json::Value, expected: &str) -> bool {
    body.get("input")
        .and_then(serde_json::Value::as_array)
        .is_some_and(|items| {
            items.iter().any(|item| {
                item.get("role").and_then(serde_json::Value::as_str) == Some("user")
                    && item.get("content").and_then(serde_json::Value::as_str) == Some(expected)
            })
        })
}

/// A text answer that also reports provider usage, so usage-gated behaviour
/// (auto-compaction, the session-note pass) can be driven offline.
pub(super) fn answer_with_usage(text: &str, prompt: u32, completion: u32) -> Vec<String> {
    vec![
        serde_json::json!({"type":"response.output_text.delta","delta":text}).to_string(),
        serde_json::json!({
            "type": "response.completed",
            "response": {"id":"fixture-response","object":"response","created_at":1,"model":"deepseek-flash","output":[],
                "status": "completed",
                "usage": {
                    "input_tokens": prompt,
                    "output_tokens": completion,
                    "total_tokens": prompt + completion,
                },
            },
        })
        .to_string(),
    ]
}

pub(super) fn response_function_call(
    call_id: &str,
    name: &str,
    arguments: serde_json::Value,
) -> Vec<String> {
    response_function_calls(vec![(call_id, name, arguments)])
}

pub(super) fn response_function_calls(calls: Vec<(&str, &str, serde_json::Value)>) -> Vec<String> {
    let mut events = Vec::new();
    let mut output = Vec::new();
    for (call_id, name, arguments) in calls {
        let item = serde_json::json!({"type":"function_call","id":format!("item_{call_id}"),
            "call_id":call_id,"name":name,"arguments":arguments.to_string()});
        events.extend([
            serde_json::json!({"type":"response.output_item.added","item":item}).to_string(),
            serde_json::json!({"type":"response.output_item.done","item":item}).to_string(),
        ]);
        output.push(item);
    }
    events.push(
        serde_json::json!({"type":"response.completed","response":{
            "id":"fixture-response","object":"response","created_at":1,
            "model":"deepseek-flash","status":"completed","output":output
        }})
        .to_string(),
    );
    sequence_fixture::numbered(events)
}
