//! Real ModelAgent retry/length/cancel producers -> the TUI consumer.
use super::*;
use deepagent_core::error::Result;
use deepagent_models::{HttpTransport, ModelClient, ModelConfig, WireMode};
use deepagent_runtime::{events::RuntimeEventSink, Agent, AgentDecision, ModelAgent};
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::time::Duration;

#[derive(Clone, Copy, Debug)]
enum End {
    Stop,
    Disconnect,
    Overload,
    Length,
    Cancel,
}

#[derive(Clone)]
struct Script {
    mode: WireMode,
    ends: Vec<End>,
    requests: Arc<Mutex<Vec<Value>>>,
}

impl HttpTransport for Script {
    fn sdk_runtime(&self) -> Result<deepagent_models::sdk::SdkRuntime> {
        let script = self.clone();
        crate::test_sdk::routed_response(
            move |request| script.response(crate::test_sdk::body(request)),
            |_| {},
            Default::default(),
        )
    }
}

impl Script {
    fn response(&self, body: Value) -> reqwest_sdk::Response {
        let index = {
            let mut requests = self.requests.lock().unwrap();
            requests.push(body);
            requests.len() - 1
        };
        let end = *self.ends.get(index).expect("unexpected provider retry");
        let text = if matches!(end, End::Stop) {
            "valid"
        } else {
            "discarded"
        };
        let thought = if matches!(end, End::Stop) {
            "valid thought"
        } else {
            "discarded thought"
        };
        let mut events = match self.mode {
            WireMode::Responses => vec![
                json!({"type":"response.reasoning_text.delta","sequence_number":0,"item_id":"thought","output_index":0,"content_index":0,"delta":thought}),
                json!({"type":"response.output_text.delta","sequence_number":1,"item_id":"reply",
                    "output_index":1,"content_index":0,"delta":text}),
            ],
            WireMode::ChatCompletions => vec![json!({"choices":[{"index":0,
                "delta":{"content":text,"reasoning_content":thought},"finish_reason":null}]})],
            WireMode::Messages => unreachable!("two-protocol fixture"),
        };
        if matches!(end, End::Stop | End::Length) {
            let length = matches!(end, End::Length);
            events.push(match self.mode {
                WireMode::Responses => {
                    let mut event = json!({"type":if length { "response.incomplete" } else { "response.completed" },
                        "sequence_number":2,"response":{"id":format!("h258-{index}"),"object":"response",
                            "created_at":1,"model":"primary","status":if length {"incomplete"} else {"completed"},
                            "output":[{"type":"reasoning","id":"thought","summary":[],
                                "content":[{"type":"reasoning_text","text":thought}]},{"id":"reply","type":"message","role":"assistant",
                                "content":[{"type":"output_text","text":text,"annotations":[]}]}]}});
                    if length { event["response"]["incomplete_details"] = json!({"reason":"max_output_tokens"}); }
                    event
                }
                WireMode::ChatCompletions => json!({"choices":[{"index":0,"delta":{},
                    "finish_reason":if length { "length" } else { "stop" }}]}),
                WireMode::Messages => unreachable!("two-protocol fixture"),
            });
        }
        let mut frames =
            crate::test_sequence::numbered(events.into_iter().map(|event| event.to_string()));
        match end {
            End::Stop | End::Length => {
                if self.mode == WireMode::ChatCompletions {
                    frames.push("[DONE]".into());
                }
                crate::test_sdk::sse(frames)
            }
            End::Disconnect => super::retry_audit::disconnected(frames),
            End::Overload => http::Response::builder()
                .status(529)
                .header("content-type", "application/json")
                .body(
                    json!({"error":{"type":"overloaded_error","message":"synthetic overload"}})
                        .to_string(),
                )
                .unwrap()
                .into(),
            End::Cancel => {
                // Keep the SDK body pending until the view has observed the partial output.
                use futures::StreamExt;
                let payload: String = frames
                    .into_iter()
                    .map(|event| format!("data: {event}\n\n"))
                    .collect();
                let stream = futures::stream::once(async move { Ok::<_, std::io::Error>(payload) })
                    .chain(futures::stream::pending());
                http::Response::builder()
                    .header("content-type", "text/event-stream")
                    .body(reqwest_sdk::Body::wrap_stream(stream))
                    .unwrap()
                    .into()
            }
        }
    }
}

struct ViewSink {
    cancel_on_attempt: Option<(usize, Arc<Script>, Arc<AtomicBool>)>,
    state: Mutex<ChatState>,
    events: Mutex<Vec<RuntimeEvent>>,
}

impl RuntimeEventSink for ViewSink {
    fn emit(&self, event: RuntimeEvent) {
        self.state.lock().unwrap().on_runtime(event.clone());
        if let (RuntimeEvent::ContentDelta { .. }, Some((attempt, script, cancel))) =
            (&event, &self.cancel_on_attempt)
        {
            if script.requests.lock().unwrap().len() == *attempt {
                cancel.store(true, Ordering::Release);
            }
        }
        self.events.lock().unwrap().push(event);
    }
}

async fn exercise(mode: WireMode, ends: Vec<End>, success: bool, resets: usize) {
    let calls = ends.len();
    let overload = ends.iter().any(|end| matches!(end, End::Overload));
    let length = ends.iter().any(|end| matches!(end, End::Length));
    let cancel = Arc::new(AtomicBool::new(false));
    let transport = Arc::new(Script {
        mode,
        ends,
        requests: Default::default(),
    });
    let view = Arc::new(ViewSink {
        cancel_on_attempt: matches!(transport.ends.last(), Some(End::Cancel))
            .then(|| (calls, transport.clone(), cancel.clone())),
        state: Mutex::new(ChatState::new(None)),
        events: Mutex::new(vec![]),
    });
    let client = Arc::new(ModelClient::new(
        transport.clone(),
        ModelConfig::new("https://retry.invalid/v1", "synthetic", mode),
    ));
    let mut agent = ModelAgent::new(client, "primary", "synthetic", "synthetic", vec![])
        .with_events(view.clone())
        .with_max_model_attempts(3);
    let result = tokio::time::timeout(
        Duration::from_secs(6),
        agent.think_cancelled(0, &[], Some(cancel.clone())),
    )
    .await
    .expect("bounded synthetic agent did not return");
    assert_eq!(result.is_ok(), success, "{mode:?}: {result:?}");
    let events = view.events.lock().unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|event| matches!(event, RuntimeEvent::ModelAttemptReset { .. }))
            .count(),
        resets + usize::from(!success && !cancel.load(Ordering::Acquire)),
        "{mode:?} {:?}",
        transport.ends
    );
    assert_eq!(
        events
            .iter()
            .filter(|event| matches!(
                event,
                RuntimeEvent::ModelAttemptReset { retrying: true, .. }
            ))
            .count(),
        resets,
        "only attempts followed by a new request may announce a retry"
    );
    let completed = events
        .iter()
        .position(|event| matches!(event, RuntimeEvent::ModelRequestCompleted { .. }));
    assert_eq!(completed.is_some(), success);
    if let Some(completed) = completed {
        assert!(!events[completed + 1..]
            .iter()
            .any(|event| matches!(event, RuntimeEvent::ModelAttemptReset { .. })));
    }
    let requests = transport.requests.lock().unwrap();
    assert_eq!(requests.len(), calls);
    if overload {
        for request in requests.iter() {
            assert_eq!(request["model"], "primary");
        }
    }
    if length {
        let key = if mode == WireMode::Responses {
            "max_output_tokens"
        } else {
            "max_completion_tokens"
        };
        assert!(requests[1][key].as_u64().unwrap() > requests[0][key].as_u64().unwrap_or(0));
    }
    let mut state = view.state.lock().unwrap();
    let terminal = match result {
        Ok(AgentDecision::CompleteItems { message, .. }) => RuntimeEvent::RunCompleted {
            message: message.content,
            edited_files: vec![],
        },
        Ok(other) => panic!("unexpected decision: {other:?}"),
        Err(_) if cancel.load(Ordering::Acquire) => RuntimeEvent::RunCancelled {
            edited_files: vec![],
        },
        Err(error) => RuntimeEvent::RunFailed {
            reason: error.to_string(),
        },
    };
    // The ModelAgent is real; terminal projection here is a consumer unit check.
    // Full Kernel/RunStore/cold-reopen coverage belongs to retry_audit.rs.
    state.on_runtime(terminal);
    let cells = state.drain_flushable();
    assert!(
        !format!("{cells:?}").contains("discarded"),
        "{mode:?}: {cells:?}"
    );
    if success {
        assert!(cells.contains(&HistoryCell::Assistant {
            text: "valid".into()
        }));
    }
}

#[tokio::test]
async fn h258_actual_producer_retries_and_escalates_before_committing_either_protocol() {
    for mode in [WireMode::Responses, WireMode::ChatCompletions] {
        for (ends, resets) in [
            (vec![End::Stop], 0),
            (vec![End::Disconnect, End::Disconnect, End::Stop], 2),
            (vec![End::Length, End::Stop], 1),
        ] {
            exercise(mode, ends, true, resets).await;
        }
    }
}

#[tokio::test]
async fn h258_actual_producer_exhaustion_and_true_cancellation_never_commit_speculative_text() {
    for mode in [WireMode::Responses, WireMode::ChatCompletions] {
        for (ends, resets) in [
            (vec![End::Overload], 0),
            (vec![End::Disconnect, End::Disconnect, End::Disconnect], 2),
            (vec![End::Cancel], 0),
            (vec![End::Disconnect, End::Cancel], 1),
        ] {
            exercise(mode, ends, false, resets).await;
        }
    }
}
