//! Real Responses replay regression: a completed reasoning item must retain its wire state.
use deepagent_models::{NoopObserver, ResponseAccumulator, ResponseInputItem, ResponseRequest};
use serde_json::{json, Value};

fn replay(mut first: Value, mut terminal_item: Value) -> Value {
    // Complete SDK fixtures: summary is required; sparse content/encryption remain optional.
    if !first.is_null() && first.get("summary").is_none() {
        first["summary"] = json!([]);
    }
    if terminal_item.get("summary").is_none() {
        terminal_item["summary"] = first.get("summary").cloned().unwrap_or(json!([]));
    }
    let mut accumulator = ResponseAccumulator::new();
    let mut observer = NoopObserver;
    let mut events = Vec::new();
    if !first.is_null() {
        events.push(json!({"type":"response.output_item.done","sequence_number":0,"output_index":0,"item":first}));
    }
    events.push(
        json!({"type":"response.completed","sequence_number":events.len(),"response":{
            "id":"resp_replay","object":"response","created_at":1,"model":"compatible-reasoner",
            "status":"completed","output":[terminal_item],
            "usage":{"input_tokens":3,"output_tokens":2,"total_tokens":5,"input_tokens_details":{"cached_tokens":0},"output_tokens_details":{"reasoning_tokens":0}}
        }}),
    );
    for event in events {
        accumulator
            .push_sse_data_observed(&event.to_string(), &mut observer)
            .unwrap();
    }
    let response = accumulator.finish().unwrap();
    // Exercise the same serde boundary used by persisted semantic response items.
    let stored = serde_json::to_string(&response.output_items).unwrap();
    let recovered: Vec<ResponseInputItem> = serde_json::from_str(&stored).unwrap();
    let request = ResponseRequest::from_response_items(
        "compatible-reasoner",
        Some("system".into()),
        recovered,
    );
    serde_json::to_value(request).unwrap()["input"].clone()
}

#[test]
fn terminal_only_reasoning_is_retained_for_the_next_request() {
    let item = json!({"type":"reasoning","id":"rs_terminal_only","summary":[],
        "encrypted_content":"terminal-only-opaque-state"});
    let input = replay(Value::Null, item);
    assert_eq!(input.as_array().unwrap().len(), 1);
    assert_eq!(input[0]["summary"], json!([]));
    assert_eq!(input[0]["encrypted_content"], "terminal-only-opaque-state");
}

#[test]
fn completed_reasoning_replays_required_empty_summary() {
    let item = json!({"type":"reasoning","id":"rs_replay","summary":[],"content":[]});
    let input = replay(item.clone(), item);
    assert_eq!(input.as_array().unwrap().len(), 1);
    assert_eq!(input[0]["id"], "rs_replay");
    assert_eq!(input[0]["summary"], json!([]));
    assert_eq!(input[0]["content"], json!([]));
}

#[test]
fn completed_reasoning_replays_summary_and_opaque_state_without_invented_text() {
    let item = json!({"type":"reasoning","id":"rs_opaque",
        "summary":[{"type":"summary_text","text":"A concise summary."}],
        "encrypted_content":"opaque-fixture-state","status":"completed"});
    let input = replay(item.clone(), item);
    assert_eq!(input[0]["summary"][0]["text"], "A concise summary.");
    assert_eq!(input[0]["encrypted_content"], "opaque-fixture-state");
    assert!(input[0].get("content").is_none());
}

#[test]
fn terminal_reasoning_state_updates_same_item_instead_of_duplicate() {
    let first = json!({"type":"reasoning","id":"rs_updated","summary":[]});
    let last = json!({"type":"reasoning","id":"rs_updated",
        "summary":[{"type":"summary_text","text":"Final summary."}],
        "encrypted_content":"final-opaque-state"});
    let input = replay(first, last);
    assert_eq!(input.as_array().unwrap().len(), 1);
    assert_eq!(input[0]["summary"][0]["text"], "Final summary.");
    assert_eq!(input[0]["encrypted_content"], "final-opaque-state");
}

#[test]
fn legacy_deepseek_content_does_not_acquire_a_fabricated_summary() {
    let item = json!({"type":"reasoning","id":"legacy",
        "content":[{"type":"reasoning_text","text":"Original reasoning."}]});
    let input = replay(item.clone(), item);
    assert_eq!(input[0]["content"][0]["text"], "Original reasoning.");
    assert_eq!(input[0]["summary"], json!([]));
}

#[test]
fn sparse_terminal_does_not_erase_completed_reasoning_state() {
    let first = json!({"type":"reasoning","id":"rs_sparse",
        "summary":[{"type":"summary_text","text":"Keep summary."}],
        "content":[{"type":"reasoning_text","text":"Keep content."}],
        "encrypted_content":"keep-opaque-state","status":"in_progress"});
    let last = json!({"type":"reasoning","id":"rs_sparse","status":"completed"});
    let input = replay(first, last);
    assert_eq!(input.as_array().unwrap().len(), 1);
    assert_eq!(input[0]["summary"][0]["text"], "Keep summary.");
    assert_eq!(input[0]["content"][0]["text"], "Keep content.");
    assert_eq!(input[0]["encrypted_content"], "keep-opaque-state");
    assert_eq!(input[0]["status"], "completed");
}

#[test]
fn explicit_empty_terminal_summary_replaces_previous_summary() {
    let first = json!({"type":"reasoning","id":"rs_empty_final",
        "summary":[{"type":"summary_text","text":"Old summary."}],
        "encrypted_content":"keep-opaque-state"});
    let last = json!({"type":"reasoning","id":"rs_empty_final","summary":[]});
    let input = replay(first, last);
    assert_eq!(input[0]["summary"], json!([]));
    assert_eq!(input[0]["encrypted_content"], "keep-opaque-state");
}

#[test]
fn sparse_terminal_does_not_erase_legacy_reasoning_text() {
    let first = json!({"type":"reasoning","id":"legacy_sparse",
        "content":[{"type":"reasoning_text","text":"Keep legacy content."}]});
    let last = json!({"type":"reasoning","id":"legacy_sparse"});
    let input = replay(first, last);
    assert_eq!(input[0]["content"][0]["text"], "Keep legacy content.");
    assert_eq!(input[0]["summary"], json!([]));
}
