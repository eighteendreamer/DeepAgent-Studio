//! H208 terminal contract over SDK schemas and existing semantic acceptance.
#[path = "support/responses_events.rs"]
mod wire;
use deepagent_models::{FinishReason, ModelStreamEvent, ResponseAccumulator};
use serde_json::{json, Value};
use wire::*;
#[test]
fn h208_malformed_terminal_never_publishes_success_or_accepted_result() {
    for kind in ["completed", "incomplete", "failed"] {
        let original = envelope(kind, 0, vec![]);
        for (field, values) in [
            ("id", vec![Value::Null, json!(""), json!(1)]),
            ("model", vec![Value::Null, json!(""), json!({})]),
            ("object", vec![json!("invalid"), json!(false)]),
            ("created_at", vec![json!(-1), json!(1.5), Value::Null]),
            ("status", vec![json!("in_progress"), json!(true)]),
            (
                "output",
                vec![Value::Null, json!({}), json!([{"type":"unknown"}])],
            ),
            (
                "usage",
                vec![json!({"input_tokens":-1}), json!("PRIVATE_USAGE")],
            ),
        ] {
            for value in values {
                let mut event = original.clone();
                event["response"][field] = value;
                let mut acc = ResponseAccumulator::new();
                let mut seen = Seen::default();
                assert!(
                    acc.push_sse_data_observed(&event.to_string(), &mut seen)
                        .is_err(),
                    "{kind}/{field}"
                );
                assert!(acc.finish().is_err());
                assert_eq!(seen.successes(), 0);
            }
        }
    }
}
#[test]
fn h208_failed_terminal_observes_valid_usage_before_failure() {
    let mut seen = Seen::default();
    assert!(assemble(vec![envelope("failed", 0, vec![])], &mut seen).is_err());
    assert_eq!(seen.usages(), 1);
    assert_eq!(seen.successes(), 0);
}
#[test]
fn h208_missing_usage_is_not_a_measured_zero() {
    for kind in ["completed", "incomplete", "failed"] {
        for null in [false, true] {
            let mut event = envelope(kind, 0, vec![]);
            if null {
                event["response"]["usage"] = Value::Null;
            } else {
                event["response"].as_object_mut().unwrap().remove("usage");
            }
            let mut seen = Seen::default();
            let result = assemble(vec![event], &mut seen);
            assert_eq!(seen.usages(), 0);
            if kind != "failed" {
                assert!(result.unwrap().usage.is_none());
            } else {
                assert!(result.is_err());
            }
        }
    }
}
#[test]
fn h208_incomplete_requires_a_known_semantic_reason() {
    for (reason, expected) in [
        ("max_output_tokens", Some(FinishReason::Length)),
        ("content_filter", Some(FinishReason::ContentFilter)),
        ("unknown", None),
    ] {
        let mut event = envelope("incomplete", 0, vec![]);
        event["response"]["incomplete_details"]["reason"] = json!(reason);
        let mut seen = Seen::default();
        let result = assemble(vec![event], &mut seen);
        assert_eq!(seen.usages(), 1);
        if let Some(reason) = expected {
            assert_eq!(result.unwrap().finish_reason, Some(reason));
        } else {
            assert!(result.is_err());
            assert_eq!(seen.successes(), 0);
        }
    }
}
#[test]
fn h208_sdk_schema_failure_does_not_invent_partial_accounting() {
    let mut event = envelope("completed", 0, vec![]);
    event["response"]["usage"]["output_tokens"] = json!("PRIVATE_TOKEN");
    let mut seen = Seen::default();
    let error = assemble(vec![event], &mut seen).unwrap_err();
    assert_eq!(seen.usages(), 0);
    assert!(!error.to_string().contains("PRIVATE_TOKEN"));
    assert!(!seen
        .0
        .iter()
        .any(|e| matches!(e, ModelStreamEvent::Finished { .. })));
}
