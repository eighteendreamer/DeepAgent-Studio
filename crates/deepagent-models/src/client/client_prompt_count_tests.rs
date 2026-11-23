//! Exact prompt counts may be reused only for the same validated provider wire.

use super::*;
use crate::{MockTransport, ToolSchema};
use serde_json::json;

fn client(config: ModelConfig) -> ModelClient {
    ModelClient::new(Arc::new(MockTransport::new([])), config)
}

fn request() -> ResponseRequest {
    ResponseRequest::with_instructions_and_user_input(
        "deepseek-v4-flash",
        "stable instructions for json",
        "first json request",
    )
    .with_reasoning_effort(ReasoningEffort::None)
}

fn calls(client: &ModelClient) -> usize {
    client.prompt_count_calls.load(Ordering::Relaxed)
}

fn fresh_count(config: &ModelConfig, request: &ResponseRequest) -> Option<usize> {
    client(config.clone())
        .count_response_prompt(request)
        .unwrap()
}

#[test]
fn prompt_count_cache_reuses_identical_requests_and_recounts_changes() {
    let client = client(ModelConfig::deepseek("offline"));
    let request = request();
    let expected = fresh_count(&client.config, &request);
    assert_eq!(client.count_response_prompt(&request).unwrap(), expected);
    assert_eq!(client.count_response_prompt(&request).unwrap(), expected);
    assert_eq!(calls(&client), 1);

    let mut changed = request.clone();
    changed.input.push(ResponseInputItem::Message {
        role: "user".into(),
        content: "changed request ".repeat(256),
    });
    let changed_expected = fresh_count(&client.config, &changed);
    assert_ne!(changed_expected, expected);
    assert_eq!(
        client.count_response_prompt(&changed).unwrap(),
        changed_expected
    );
    assert_eq!(calls(&client), 2);

    // Only the latest count is retained, even when an older request returns.
    assert_eq!(client.count_response_prompt(&request).unwrap(), expected);
    assert_eq!(calls(&client), 3);
}

#[tokio::test(flavor = "current_thread")]
async fn async_prompt_count_keeps_a_current_thread_runtime_responsive() {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::Duration;

    let client = Arc::new(client(ModelConfig::deepseek("offline")));
    let mut request = request();
    request.input = vec![ResponseInputItem::Message {
        role: "user".into(),
        content: "ordinary json input ".repeat(64 * 1024),
    }];
    let counting = Arc::new(AtomicBool::new(false));
    let finished = Arc::new(AtomicBool::new(false));
    let ticks = Arc::new(AtomicUsize::new(0));

    let ticker_finished = Arc::clone(&finished);
    let ticker_counting = Arc::clone(&counting);
    let ticker_ticks = Arc::clone(&ticks);
    let ticker = tokio::spawn(async move {
        while !ticker_finished.load(Ordering::Acquire) {
            if ticker_counting.load(Ordering::Acquire) {
                ticker_ticks.fetch_add(1, Ordering::Relaxed);
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    });

    let count_finished = Arc::clone(&finished);
    let count_counting = Arc::clone(&counting);
    let count = tokio::spawn(async move {
        count_counting.store(true, Ordering::Release);
        let result = client.count_response_prompt_async(&request).await.unwrap();
        count_finished.store(true, Ordering::Release);
        result
    });

    assert!(count.await.unwrap().is_some());
    ticker.await.unwrap();
    assert!(
        ticks.load(Ordering::Relaxed) > 0,
        "Tokio timers must progress during asynchronous prompt encoding"
    );
}

#[test]
fn prompt_count_cache_tracks_history_headers_tools_and_model_without_skipping_validation() {
    let client = client(ModelConfig::deepseek("offline"));
    let base = request();
    let mut variants = vec![base.clone(); 9];
    variants[0].input = vec![ResponseInputItem::Message {
        role: "user".into(),
        content: "other json request".into(), // same length is still a different request
    }];
    variants[1].instructions = Some("other instructions for json".into());
    variants[2].tools = vec![ToolSchema::function(
        "lookup",
        "Look up a value",
        json!({"type":"object","properties":{"query":{"type":"string"}}}),
    )];
    variants[3].model = "deepseek-v4-pro".into();
    variants[4].reasoning_effort = Some(ReasoningEffort::High);
    variants[5].max_output_tokens = Some(4096);
    variants[6].text = Some(json!({"format":{"type":"json_object"}}));
    variants[7].tool_choice = Some(json!("none"));
    variants[8].temperature = Some(0.2);

    client.count_response_prompt(&base).unwrap();
    for (index, changed) in variants.iter().enumerate() {
        let expected = fresh_count(&client.config, changed);
        assert_eq!(client.count_response_prompt(changed).unwrap(), expected);
        assert_eq!(client.count_response_prompt(changed).unwrap(), expected);
        assert_eq!(calls(&client), index + 2);
    }

    let mut invalid = variants.last().unwrap().clone();
    invalid.tools = vec![ToolSchema::function(
        "lookup",
        "invalid",
        json!({"type":42}),
    )];
    assert!(client.count_response_prompt(&invalid).is_err());
    assert_eq!(calls(&client), variants.len() + 1);
    let previous = variants.last().unwrap();
    client.count_response_prompt(previous).unwrap();
    assert_eq!(calls(&client), variants.len() + 1);

    let mut unknown = previous.clone();
    unknown.model = "future-unmatched-model".into();
    assert_eq!(client.count_response_prompt(&unknown).unwrap(), None);
    assert_eq!(calls(&client), variants.len() + 1);
}

#[test]
fn prompt_count_cache_binds_final_defaults_and_protocol() {
    let mut client = client(ModelConfig::deepseek("offline"));
    let request = request();
    client.count_response_prompt(&request).unwrap();
    client.config.defaults.text = Some(json!({"format":{"type":"json_object"}}));
    assert_eq!(
        client.count_response_prompt(&request).unwrap(),
        fresh_count(&client.config, &request)
    );
    assert_eq!(calls(&client), 2);

    client.config.wire_mode = WireMode::ChatCompletions;
    assert_eq!(
        client.count_response_prompt(&request).unwrap(),
        fresh_count(&client.config, &request)
    );
    assert_eq!(calls(&client), 3);
    client.count_response_prompt(&request).unwrap();
    assert_eq!(calls(&client), 3);
}

#[test]
fn prompt_count_cache_retries_conversion_errors_and_recovers_with_valid_input() {
    let client = client(ModelConfig::deepseek("offline"));
    let mut request = ResponseRequest::with_instructions_and_user_input(
        "deepseek-v4-flash",
        "rules",
        "plain request",
    )
    .with_reasoning_effort(ReasoningEffort::None);
    request.text = Some(json!({"format":{"type":"json_object"}}));
    for expected_calls in 1..=2 {
        assert!(client.count_response_prompt(&request).is_err());
        assert_eq!(calls(&client), expected_calls);
    }
    request.input = vec![ResponseInputItem::Message {
        role: "user".into(),
        content: "return json".into(),
    }];
    let expected = fresh_count(&client.config, &request);
    assert_eq!(client.count_response_prompt(&request).unwrap(), expected);
    assert_eq!(client.count_response_prompt(&request).unwrap(), expected);
    assert_eq!(calls(&client), 3);
}

#[test]
fn prompt_count_cache_shares_one_cold_count_with_concurrent_callers() {
    let client = client(ModelConfig::deepseek("offline"));
    let request = request();
    let barrier = std::sync::Barrier::new(8);
    let counts = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..8)
            .map(|_| {
                scope.spawn(|| {
                    barrier.wait();
                    client.count_response_prompt(&request).unwrap()
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect::<Vec<_>>()
    });
    assert!(counts.iter().all(|count| *count == counts[0]));
    assert!(counts[0].is_some());
    assert_eq!(calls(&client), 1);
}

#[test]
fn prompt_count_cache_does_not_serialize_different_cold_requests() {
    use std::sync::mpsc;
    use std::time::Duration;

    let client = Arc::new(client(ModelConfig::deepseek("offline")));
    let (started_tx, started_rx) = mpsc::channel();
    let (release_a_tx, release_a_rx) = mpsc::channel();
    let (release_b_tx, release_b_rx) = mpsc::channel();
    let (both_started, counts) = std::thread::scope(|scope| {
        let client_a = Arc::clone(&client);
        let started_a = started_tx.clone();
        let a = scope.spawn(move || {
            client_a.cached_prompt_count([1; 32], || {
                started_a.send(1).unwrap();
                release_a_rx.recv_timeout(Duration::from_secs(5)).unwrap();
                Ok(11)
            })
        });
        let client_b = Arc::clone(&client);
        let b = scope.spawn(move || {
            client_b.cached_prompt_count([2; 32], || {
                started_tx.send(2).unwrap();
                release_b_rx.recv_timeout(Duration::from_secs(5)).unwrap();
                Ok(22)
            })
        });

        let both_started = (0..2).all(|_| started_rx.recv_timeout(Duration::from_secs(2)).is_ok());
        release_a_tx.send(()).unwrap();
        release_b_tx.send(()).unwrap();
        (
            both_started,
            [a.join().unwrap().unwrap(), b.join().unwrap().unwrap()],
        )
    });

    assert!(
        both_started,
        "different cold prompt counts must run concurrently"
    );
    assert_eq!(counts, [11, 22]);
    assert_eq!(calls(&client), 2);
}
