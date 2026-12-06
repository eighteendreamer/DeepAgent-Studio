//! H209 SDK assistant-role acceptance, all item admission paths.
#[path = "support/responses_events.rs"]
mod wire;
use deepagent_models::ResponseAccumulator;
use serde_json::{json, Value};
use wire::*;
#[tokio::test]
async fn h209_non_assistant_output_roles_never_become_an_accepted_response() {
    for role in [
        Value::Null,
        json!("user"),
        json!("developer"),
        json!("system"),
        json!("tool"),
        json!(""),
        json!(1),
    ] {
        let mut bad = message("m", "PRIVATE_PAYLOAD");
        bad["role"] = role;
        for event in [
            item("added", 0, 0, bad.clone()),
            item("done", 0, 0, bad.clone()),
            envelope("completed", 0, vec![bad.clone()]),
        ] {
            let mut acc = ResponseAccumulator::new();
            let mut seen = Seen::default();
            let error = acc
                .push_sse_data_observed(&event.to_string(), &mut seen)
                .unwrap_err();
            assert!(!error.to_string().contains("PRIVATE_PAYLOAD"));
            assert!(acc.finish().is_err());
            assert!(client(vec![event])
                .stream_response(request())
                .await
                .is_err());
        }
    }
}
#[test]
fn h209_valid_assistant_messages_keep_text_and_refusal() {
    let mut refusal = message("b", "");
    refusal["content"] = json!([{"type":"refusal","refusal":"refused"}]);
    let response = assemble(
        vec![
            item("done", 0, 0, message("a", "answer")),
            envelope("completed", 1, vec![message("a", "answer"), refusal]),
        ],
        &mut Seen::default(),
    )
    .unwrap();
    assert_eq!(response.output_text_projection(), "answerrefused");
}
#[test]
fn h209_invalid_final_role_cannot_commit_an_earlier_valid_item() {
    let mut bad = message("m", "x");
    bad["role"] = json!("user");
    let mut seen = Seen::default();
    assert!(assemble(
        vec![
            item("done", 0, 0, message("m", "x")),
            envelope("completed", 1, vec![bad])
        ],
        &mut seen
    )
    .is_err());
    assert_eq!(seen.successes(), 0);
}
