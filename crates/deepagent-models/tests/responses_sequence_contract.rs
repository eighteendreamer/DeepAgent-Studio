//! H210 SDK sequence contract: monotonicity belongs to the host; shape belongs to SDK.
#[path = "support/responses_events.rs"]
mod wire;
use deepagent_models::{ModelStreamEvent, ResponseAccumulator};
use serde_json::{json, Value};
use wire::*;
#[path = "support/sequence.rs"]
mod sequence_fixture;
#[test]
fn h210_fixture_never_repairs_explicit_invalid_sequence() {
    for value in [Value::Null, json!(-1), json!("PRIVATE_SEQUENCE"), json!(0)] {
        let mut event = envelope("created", 0, vec![]);
        event["sequence_number"] = value.clone();
        let serialized = sequence_fixture::numbered([event.to_string()]);
        assert_eq!(
            serde_json::from_str::<Value>(&serialized[0]).unwrap()["sequence_number"],
            value
        );
    }
}
#[test]
fn h210_invalid_sequence_never_publishes_a_terminal_and_poisons_the_accumulator() {
    for value in [
        Value::Null,
        json!(-1),
        json!(1.5),
        json!("PRIVATE_SEQUENCE"),
        json!(true),
        json!({}),
        json!([]),
    ] {
        let mut acc = ResponseAccumulator::new();
        let mut seen = Seen::default();
        let mut end = envelope("completed", 1, vec![]);
        end["sequence_number"] = value;
        let error = acc
            .push_sse_data_observed(&end.to_string(), &mut seen)
            .unwrap_err();
        assert!(!error.to_string().contains("PRIVATE_SEQUENCE"));
        assert!(!deepagent_models::classify_model_error(&error).retryable());
        assert!(acc
            .push_sse_data_observed(&envelope("completed", 9, vec![]).to_string(), &mut seen)
            .is_err());
        assert_eq!(seen.successes(), 0);
        assert!(acc.finish().is_err());
    }
    let mut end = envelope("completed", 0, vec![]);
    end.as_object_mut().unwrap().remove("sequence_number");
    assert!(assemble(vec![end], &mut Seen::default()).is_err());
}
#[test]
fn h210_monotonic_gaps_are_diagnostics_without_replay_or_deduplication() {
    let mut seen = Seen::default();
    assemble(
        vec![
            delta(40, 0, "m", "done"),
            envelope("completed", 44, vec![message("m", "done")]),
        ],
        &mut seen,
    )
    .unwrap();
    assert!(seen.0.iter().any(|e| matches!(
        e,
        ModelStreamEvent::ResponseStreamEvent {
            sequence_number: Some(44),
            sequence_gap: Some(3),
            ..
        }
    )));
}
#[test]
fn h025_creation_cannot_reset_a_physical_request_sequence() {
    for events in [
        vec![
            envelope("created", 0, vec![]),
            envelope("created", 0, vec![]),
        ],
        vec![delta(3, 0, "m", "x"), envelope("created", 0, vec![])],
    ] {
        assert!(assemble(events, &mut Seen::default()).is_err());
    }
}
#[test]
fn h210_unknown_semantic_events_fail_closed() {
    let mut seen = Seen::default();
    assert!(assemble(
        vec![
            json!({"type":"response.future_event","sequence_number":0}),
            envelope("completed", 1, vec![])
        ],
        &mut seen
    )
    .is_err());
    assert_eq!(seen.successes(), 0);
}
#[test]
fn provider_error_uses_sdk_shape_and_does_not_publish_success() {
    let error=assemble(vec![json!({"type":"error","sequence_number":0,"code":"server_error","message":"PRIVATE_ERROR"})],&mut Seen::default()).unwrap_err();
    assert!(!error.to_string().contains("PRIVATE_ERROR"));
}
#[tokio::test]
async fn h210_each_physical_sdk_request_starts_with_fresh_sequence() {
    let client = client(vec![
        delta(0, 0, "m", "x"),
        envelope("completed", 1, vec![message("m", "x")]),
    ]);
    for _ in 0..2 {
        client.stream_response(request()).await.unwrap();
    }
    let client = wire::client(vec![
        delta(1, 0, "m", "x"),
        envelope("completed", 1, vec![message("m", "x")]),
    ]);
    for _ in 0..2 {
        assert!(client.stream_response(request()).await.is_err());
    }
}
