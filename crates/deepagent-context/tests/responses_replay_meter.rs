use deepagent_context::measure_response_surface;
use deepagent_core::response_item::ResponseInputItem;
use serde_json::json;

fn replay_item(summary: &str, opaque: &str, display: &str) -> ResponseInputItem {
    serde_json::from_value(json!({
        "type":"reasoning", "id":"rs_meter", "content":display,
        "responses_replay":{
            "summary":[{"type":"summary_text","text":summary}],
            "encrypted_content":opaque
        }
    }))
    .unwrap()
}

#[test]
fn fallback_budget_grows_with_summary_and_opaque_replay_surface() {
    let small = replay_item("short", "opaque", "");
    for large in [
        replay_item(&"summary ".repeat(2000), "opaque", ""),
        replay_item("short", &"opaque-state".repeat(2000), ""),
    ] {
        let before = measure_response_surface(None, std::slice::from_ref(&small), &[]);
        let after = measure_response_surface(None, &[large], &[]);
        assert!(after.reasoning > before.reasoning + 1000);
    }
}

#[test]
fn derived_display_text_is_not_counted_twice_when_wire_replay_exists() {
    let small = measure_response_surface(None, &[replay_item("summary", "opaque", "")], &[]);
    let large = measure_response_surface(
        None,
        &[replay_item("summary", "opaque", &"display ".repeat(2000))],
        &[],
    );
    assert_eq!(small.reasoning, large.reasoning);
}

#[test]
fn legacy_reasoning_text_still_contributes_to_budget() {
    let small: ResponseInputItem =
        serde_json::from_value(json!({"type":"reasoning","content":"short"})).unwrap();
    let large: ResponseInputItem =
        serde_json::from_value(json!({"type":"reasoning","content":"reasoning ".repeat(2000)}))
            .unwrap();
    assert!(
        measure_response_surface(None, &[large], &[]).reasoning
            > measure_response_surface(None, &[small], &[]).reasoning + 1000
    );
}
