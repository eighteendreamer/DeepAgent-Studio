//! H200 diagnostic snapshots from SDK lifecycle events; private provider fields stay private.
#[path = "support/responses_events.rs"]
mod wire;
use deepagent_models::{ModelStreamEvent, ResponseAccumulator};
use serde_json::json;
use wire::*;
#[test]
fn h200_lifecycle_retains_server_identity_and_current_model() {
    let mut seen = Seen::default();
    let mut progress = envelope("in_progress", 1, vec![]);
    progress["response"]["model"] = json!("provider-alias");
    assemble(
        vec![
            envelope("created", 0, vec![]),
            progress,
            envelope("completed", 2, vec![]),
        ],
        &mut seen,
    )
    .unwrap();
    assert!(seen.0.iter().any(|e|matches!(e,ModelStreamEvent::ResponseStreamEvent{response_id:Some(id),provider_model:Some(model),sequence_number:Some(1),..} if id=="fixture-response"&&model=="provider-alias")));
}
#[test]
fn h200_text_before_lifecycle_does_not_invent_provider_identity() {
    let mut seen = Seen::default();
    assemble(
        vec![
            delta(0, 0, "m", "x"),
            envelope("completed", 1, vec![message("m", "x")]),
        ],
        &mut seen,
    )
    .unwrap();
    assert!(matches!(
        seen.0.first(),
        Some(ModelStreamEvent::ResponseStreamEvent {
            response_id: None,
            provider_model: None,
            ..
        })
    ));
}
#[test]
fn h200_unsafe_diagnostic_identifiers_are_omitted_without_changing_answer() {
    for value in [
        "sk-private-token".to_owned(),
        "private text".into(),
        "中".into(),
        "x".repeat(257),
    ] {
        let mut event = envelope("completed", 0, vec![message("m", "answer")]);
        event["response"]["id"] = json!(value);
        event["response"]["model"] = json!(value);
        let mut seen = Seen::default();
        let response = assemble(vec![event], &mut seen).unwrap();
        assert_eq!(response.output_text_projection(), "answer");
        assert!(matches!(
            seen.0.first(),
            Some(ModelStreamEvent::ResponseStreamEvent {
                response_id: None,
                provider_model: None,
                ..
            })
        ));
    }
}
#[test]
fn h200_unknown_provider_fields_are_never_copied_into_diagnostics() {
    let mut event = envelope("completed", 0, vec![]);
    event["response"]["private"] = json!("PRIVATE_PAYLOAD");
    let mut seen = Seen::default();
    assemble(vec![event], &mut seen).unwrap();
    assert!(!serde_json::to_string(&seen.0)
        .unwrap()
        .contains("PRIVATE_PAYLOAD"));
}
#[test]
fn h200_physical_identity_changes_fail_instead_of_inheriting_another_response() {
    let mut end = envelope("completed", 1, vec![]);
    end["response"]["id"] = json!("different");
    let mut seen = Seen::default();
    assert!(assemble(vec![envelope("created", 0, vec![]), end], &mut seen).is_err());
    assert_eq!(seen.successes(), 0);
}
#[test]
fn h200_sdk_rejects_missing_required_lifecycle_fields_without_accepting_terminal() {
    for field in ["id", "object", "created_at", "model", "status", "output"] {
        let mut event = envelope("completed", 0, vec![]);
        event["response"].as_object_mut().unwrap().remove(field);
        let mut acc = ResponseAccumulator::new();
        let mut seen = Seen::default();
        assert!(acc
            .push_sse_data_observed(&event.to_string(), &mut seen)
            .is_err());
        assert!(acc.finish().is_err());
        assert_eq!(seen.successes(), 0);
    }
}
#[tokio::test]
async fn h200_reused_sdk_client_does_not_reuse_accumulator_identity() {
    let client = client(vec![
        delta(0, 0, "m", "x"),
        envelope("completed", 1, vec![message("m", "x")]),
    ]);
    for _ in 0..2 {
        let mut seen = Seen::default();
        client
            .stream_response_observed(request(), &mut seen)
            .await
            .unwrap();
        assert!(matches!(
            seen.0.first(),
            Some(ModelStreamEvent::ResponseStreamEvent {
                response_id: None,
                ..
            })
        ));
    }
}
