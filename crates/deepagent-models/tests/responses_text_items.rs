//! H81 text projection follows SDK output indexes and never borrows sibling content.
#[path = "support/responses_events.rs"]
mod wire;
use serde_json::json;
use wire::*;
#[test]
fn h81_sdk_output_order_wins_over_item_completion_arrival() {
    let first = message("a", "first");
    let second = message("b", "second");
    let response = assemble(
        vec![
            item("added", 0, 0, first.clone()),
            item("added", 1, 1, second.clone()),
            item("done", 2, 1, second.clone()),
            item("done", 3, 0, first.clone()),
            envelope("completed", 4, vec![first, second]),
        ],
        &mut Seen::default(),
    )
    .unwrap();
    assert_eq!(response.output_text_projection(), "firstsecond");
    assert_eq!(response.output_items.len(), 2);
}
#[test]
fn h81_empty_message_does_not_borrow_sibling_text() {
    let response = assemble(
        vec![
            item("done", 0, 0, message("a", "")),
            item("done", 1, 1, message("b", "second")),
            envelope(
                "completed",
                2,
                vec![message("a", ""), message("b", "second")],
            ),
        ],
        &mut Seen::default(),
    )
    .unwrap();
    assert_eq!(response.output_text_projection(), "second");
    assert!(
        matches!(&response.output_items[0],deepagent_models::ResponseItem::Message{content,..}if content.is_empty())
    );
}
#[test]
fn h81_typed_deltas_without_item_added_keep_the_final_message() {
    let mut seen = Seen::default();
    let response = assemble(
        vec![
            delta(0, 0, "a", "first"),
            delta(1, 1, "b", "second"),
            envelope(
                "completed",
                2,
                vec![message("a", "first"), message("b", "second")],
            ),
        ],
        &mut seen,
    )
    .unwrap();
    assert_eq!(response.output_text_projection(), "firstsecond");
    assert_eq!(response.output_items.len(), 2);
}
#[test]
fn h81_text_identity_cannot_move_or_change_kind() {
    for end in [
        item("done", 1, 1, message("a", "first")),
        item("done", 1, 0, message("b", "first")),
        item(
            "done",
            1,
            0,
            json!({"type":"reasoning","id":"a","summary":[]}),
        ),
    ] {
        let mut seen = Seen::default();
        assert!(assemble(vec![delta(0, 0, "a", "first"), end], &mut seen).is_err());
        assert_eq!(seen.successes(), 0);
    }
}
#[test]
fn h81_contradictory_final_text_is_an_error_instead_of_a_silent_replacement() {
    let mut seen = Seen::default();
    assert!(assemble(
        vec![
            delta(0, 0, "a", "first"),
            envelope("completed", 1, vec![message("a", "different")])
        ],
        &mut seen
    )
    .is_err());
    assert_eq!(seen.successes(), 0);
}
#[test]
fn h81_completed_text_and_native_search_are_not_duplicated() {
    let search = json!({"type":"web_search_call","id":"s","status":"completed","action":{"type":"search","query":"synthetic"}});
    let response = assemble(
        vec![
            item("done", 0, 0, search.clone()),
            delta(1, 1, "m", "answer"),
            item("done", 2, 1, message("m", "answer")),
            envelope("completed", 3, vec![search, message("m", "answer")]),
        ],
        &mut Seen::default(),
    )
    .unwrap();
    assert_eq!(response.output_items.len(), 2);
    assert_eq!(response.output_text_projection(), "answer");
    assert!(response.tool_invocations_from_items().is_empty());
}
#[test]
fn h81_reasoning_summary_is_not_fabricated_thinking_text() {
    let reasoning = json!({"type":"reasoning","id":"r","summary":[{"type":"summary_text","text":"summary"}],"content":[{"type":"reasoning_text","text":"thinking"}],"encrypted_content":"opaque"});
    let mut seen = Seen::default();
    let response=assemble(vec![json!({"type":"response.reasoning_summary_text.delta","sequence_number":0,"output_index":0,"item_id":"r","summary_index":0,"delta":"summary"}),envelope("completed",1,vec![reasoning,message("m","answer")])],&mut seen).unwrap();
    assert_eq!(
        response.reasoning_text_projection().as_deref(),
        Some("thinking")
    );
    assert!(!seen
        .0
        .iter()
        .any(|e| matches!(e, deepagent_models::ModelStreamEvent::ReasoningDelta { .. })));
}
#[test]
fn h81_eof_keeps_draft_visible_but_never_makes_a_success() {
    let mut seen = Seen::default();
    assert!(assemble(vec![delta(0, 0, "m", "draft")], &mut seen).is_err());
    assert_eq!(seen.successes(), 0);
    assert_eq!(seen.usages(), 0);
    assert!(seen.0.iter().any(
        |e| matches!(e,deepagent_models::ModelStreamEvent::ContentDelta{text}if text=="draft")
    ));
}
