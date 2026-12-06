//! H82 SDK incomplete causes, accounting, cancellation and truncated tools.
#[path = "support/responses_events.rs"]
mod wire;
use deepagent_models::{FinishReason, ResponseAccumulator};
use serde_json::{json, Value};
use std::sync::{atomic::AtomicBool, Arc};
use wire::*;
#[test]
fn h82_known_reasons_keep_distinct_finish_and_usage() {
    for (reason, expected) in [
        ("max_output_tokens", FinishReason::Length),
        ("content_filter", FinishReason::ContentFilter),
    ] {
        let mut event = envelope("incomplete", 0, vec![]);
        event["response"]["incomplete_details"]["reason"] = json!(reason);
        let mut seen = Seen::default();
        let response = assemble(vec![event], &mut seen).unwrap();
        assert_eq!(response.finish_reason, Some(expected));
        assert_eq!(response.usage.unwrap().prompt_cache_hit_tokens, 4);
        assert_eq!(seen.usages(), 1);
        assert_eq!(seen.successes(), 1);
    }
}
#[test]
fn h82_missing_and_unknown_causes_never_authorize_length_recovery() {
    for details in [
        Value::Null,
        json!({}),
        json!({"reason":"PRIVATE_FUTURE_REASON"}),
        json!({"reason":7}),
    ] {
        let mut event = envelope("incomplete", 0, vec![]);
        event["response"]["incomplete_details"] = details.clone();
        let mut acc = ResponseAccumulator::new();
        let mut seen = Seen::default();
        let error = acc
            .push_sse_data_observed(&event.to_string(), &mut seen)
            .unwrap_err();
        assert!(!error.to_string().contains("PRIVATE"));
        assert!(acc.finish().is_err());
        assert_eq!(seen.successes(), 0);
        let decodable = details.is_null() || details["reason"].is_string();
        assert_eq!(seen.usages(), usize::from(decodable));
    }
}
#[test]
fn h82_incomplete_tools_require_an_explicit_done_event() {
    for done in [false, true] {
        let call = json!({"type":"function_call","id":"f","call_id":"c","name":"read_file","arguments":"{}","status":"completed"});
        let mut events = vec![item("added", 0, 0, call.clone())];
        if done {
            events.push(item("done", 1, 0, call.clone()));
        }
        events.push(envelope("incomplete", 2, vec![call]));
        let mut seen = Seen::default();
        let response = assemble(events, &mut seen).unwrap();
        assert_eq!(
            response.tool_invocations_from_items().len(),
            usize::from(done)
        );
        assert_eq!(seen.calls(), usize::from(done));
    }
}
#[tokio::test]
async fn h82_all_public_entries_keep_reason_and_valid_usage() {
    for reason in ["max_output_tokens", "content_filter"] {
        for entry in 0..4 {
            let mut end = envelope("incomplete", 1, vec![message("m", "partial")]);
            end["response"]["incomplete_details"]["reason"] = json!(reason);
            let client = client(vec![delta(0, 0, "m", "partial"), end]);
            let mut seen = Seen::default();
            let response = match entry {
                0 => client.stream_response(request()).await,
                1 => client.stream_response_observed(request(), &mut seen).await,
                2 => {
                    client
                        .stream_response_cancelled(request(), Arc::new(AtomicBool::new(false)))
                        .await
                }
                _ => {
                    client
                        .stream_response_observed_cancelled(
                            request(),
                            &mut seen,
                            Arc::new(AtomicBool::new(false)),
                        )
                        .await
                }
            }
            .unwrap();
            assert_eq!(response.usage.unwrap().total_tokens, 11);
            assert_eq!(
                response.finish_reason,
                Some(if reason == "content_filter" {
                    FinishReason::ContentFilter
                } else {
                    FinishReason::Length
                })
            );
        }
    }
}
#[test]
fn h82_eof_without_terminal_retains_visible_draft_but_has_no_success() {
    let mut seen = Seen::default();
    assert!(assemble(vec![delta(0, 0, "m", "draft")], &mut seen).is_err());
    assert_eq!(seen.successes(), 0);
    assert_eq!(seen.usages(), 0);
}
#[tokio::test]
async fn h82_pre_cancelled_sdk_request_stays_cancelled() {
    let client = client(vec![envelope("incomplete", 0, vec![])]);
    let error = client
        .stream_response_cancelled(request(), Arc::new(AtomicBool::new(true)))
        .await
        .unwrap_err();
    assert_eq!(
        deepagent_models::classify_model_error(&error),
        deepagent_models::ModelFailureKind::Cancelled
    );
}
