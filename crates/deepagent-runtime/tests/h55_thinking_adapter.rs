//! H-55: exercise public adapters; never contact a provider or use credentials.
use deepagent_core::message::Message;
use deepagent_models::{
    thinking::ThinkingCapabilities, ChatCompletionRequest, ModelClient, ReasoningEffort,
    ResponseDefaults, ResponseRequest, WireMode,
};
use deepagent_runtime::{Agent, AgentDecision, ModelAgent};
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::Duration;
use tokio::sync::Notify;

#[allow(dead_code)]
#[path = "../../deepagent-models/tests/support/sse_http_fixture.rs"]
mod http;
use http::protocol;

async fn fixture(
    mode: WireMode,
    first_error: Option<u16>,
    hold: bool,
) -> (Arc<ModelClient>, http::Fixture, Arc<Notify>) {
    let started = Arc::new(Notify::new());
    let notify = started.clone();
    let first = AtomicBool::new(true);
    let header_delay = if hold {
        Duration::from_secs(4)
    } else {
        Duration::ZERO
    };
    let server = http::Fixture::start_for_endpoint(
        Some(mode),
        move |_| {
            if first.swap(false, Ordering::Relaxed) {
                if let Some(status) = first_error {
                    let code = if status == 429 {
                        "rate_limit_exceeded"
                    } else {
                        "overloaded_error"
                    };
                    let body = json!({"type":"error","error":{
                        "code":code,"type":code,"message":"H55 synthetic retry"
                    }});
                    return (
                        status,
                        vec![(Duration::ZERO, body.to_string().into_bytes())],
                    );
                }
            }
            if hold {
                notify.notify_one();
            }
            let events = protocol::start(mode)
                .into_iter()
                .chain([protocol::delta(mode, "H55 complete", 0)])
                .chain(protocol::finish(mode, "H55 complete", 1));
            (200, vec![(Duration::ZERO, protocol::encode(events))])
        },
        header_delay,
        vec![],
    )
    .await;
    let mut config = server.config(mode).with_defaults(ResponseDefaults {
        reasoning_effort: Some(ReasoningEffort::High),
        max_output_tokens: Some(1024),
        ..Default::default()
    });
    let mut cap = config.capability("primary");
    let format = match mode {
        WireMode::Responses => "effort_only",
        WireMode::ChatCompletions => "enabled",
        WireMode::Messages => "adaptive",
    };
    let off = (mode == WireMode::Responses).then_some("none");
    cap.thinking = Some(
        ThinkingCapabilities::from_registry_json(&json!({
            "thinking_format":format,
            "reasoning_efforts":{"off":off,"low":"low","medium":"medium","high":"high","max":"max"}
        }))
        .unwrap(),
    );
    config.capabilities.push(cap);
    let sdk = deepagent_models::sdk::SdkRuntime::new(
        reqwest_sdk::Client::builder().no_proxy(),
        Default::default(),
    )
    .unwrap();
    let client =
        ModelClient::new(Arc::new(http::Fixture::transport()), config).with_sdk_runtime(sdk);
    (Arc::new(client), server, started)
}

fn assert_wire(body: &Value, mode: WireMode, effort: ReasoningEffort) {
    match mode {
        WireMode::Responses => {
            assert_eq!(body["reasoning"]["effort"], effort.label());
            assert!(body.get("thinking").is_none());
            assert!(body.get("reasoning_effort").is_none());
        }
        WireMode::ChatCompletions => {
            assert!(body.get("reasoning").is_none());
            if effort == ReasoningEffort::None {
                assert_eq!(body["thinking"], json!({"type":"disabled"}));
                assert!(body.get("reasoning_effort").is_none());
            } else {
                assert_eq!(body["thinking"], json!({"type":"enabled"}));
                assert_eq!(body["reasoning_effort"], effort.label());
            }
        }
        WireMode::Messages => {
            assert!(body.get("reasoning").is_none());
            assert!(body.get("reasoning_effort").is_none());
            assert_eq!(body["max_tokens"], 1024);
            if effort == ReasoningEffort::None {
                assert_eq!(body["thinking"], json!({"type":"disabled"}));
                assert!(body.get("output_config").is_none());
            } else {
                assert_eq!(body["thinking"], json!({"type":"adaptive"}));
                assert_eq!(body["output_config"]["effort"], effort.label());
            }
        }
    }
}

#[tokio::test]
async fn h55_agent_preserves_efforts_on_retries_and_surfaces_overload_without_retry() {
    for mode in [
        WireMode::Responses,
        WireMode::ChatCompletions,
        WireMode::Messages,
    ] {
        for effort in [
            ReasoningEffort::None,
            ReasoningEffort::Low,
            ReasoningEffort::parse("medium").expect("medium must remain a distinct canonical tier"),
            ReasoningEffort::High,
            ReasoningEffort::Max,
        ] {
            for first_error in [None, Some(429), Some(503), Some(529)] {
                for cancel_aware in [false, true] {
                    let (client, server, _) = fixture(mode, first_error, false).await;
                    let mut agent = ModelAgent::new(
                        client.clone(),
                        "primary",
                        "synthetic",
                        "synthetic",
                        vec![],
                    )
                    .with_reasoning_effort(effort)
                    .with_max_model_attempts(3);
                    let result = if cancel_aware {
                        agent
                            .think_cancelled(0, &[], Some(Arc::new(AtomicBool::new(false))))
                            .await
                    } else {
                        agent.think(0, &[]).await
                    };
                    if matches!(first_error, Some(503 | 529)) {
                        assert_eq!(
                            deepagent_models::classify_model_error(&result.unwrap_err()),
                            deepagent_models::ModelFailureKind::Overloaded
                        );
                    } else {
                        let AgentDecision::CompleteItems { message, .. } = result.unwrap() else {
                            panic!("a completed synthetic reply must finish the agent");
                        };
                        assert_eq!(message.content, "H55 complete");
                    }
                    let requests = server.finish().await;
                    assert_eq!(requests.len(), if first_error == Some(429) { 2 } else { 1 });
                    for body in requests.iter() {
                        assert_wire(body, mode, effort);
                    }
                    assert_eq!(requests[0]["model"], "primary");
                    if first_error == Some(429) {
                        assert_eq!(requests[1]["model"], "primary");
                    }
                }
            }
        }
    }
}

#[tokio::test]
async fn h55_omission_and_explicit_none_are_distinct_on_all_public_response_entries() {
    for mode in [
        WireMode::Responses,
        WireMode::ChatCompletions,
        WireMode::Messages,
    ] {
        for explicit in [None, Some(ReasoningEffort::None)] {
            for cancel_aware in [false, true] {
                let (client, server, _) = fixture(mode, None, false).await;
                let mut request = ResponseRequest::new("primary", vec![Message::user("synthetic")]);
                request.reasoning_effort = explicit;
                let response = if cancel_aware {
                    client
                        .stream_response_cancelled(request, Arc::new(AtomicBool::new(false)))
                        .await
                } else {
                    client.stream_response(request).await
                }
                .unwrap();
                assert_eq!(response.output_text_projection(), "H55 complete");
                let requests = server.finish().await;
                assert_eq!(requests.len(), 1);
                assert_wire(
                    &requests[0],
                    mode,
                    explicit.unwrap_or(ReasoningEffort::High),
                );
            }
        }
    }
}

#[tokio::test]
async fn h55_direct_chat_toggle_and_none_survive_high_defaults() {
    for form in 0..3 {
        for cancel_aware in [false, true] {
            let (client, server, _) = fixture(WireMode::ChatCompletions, None, false).await;
            let request = ChatCompletionRequest::new("primary", vec![Message::user("synthetic")]);
            let request = match form {
                0 => request,
                1 => request.with_reasoning_effort(ReasoningEffort::None),
                _ => request.with_thinking(false),
            };
            let response = if cancel_aware {
                client
                    .stream_chat_completion_cancelled(request, Arc::new(AtomicBool::new(false)))
                    .await
            } else {
                client.stream_chat_completion(request).await
            }
            .unwrap();
            assert_eq!(response.output_text_projection(), "H55 complete");
            let requests = server.finish().await;
            assert_eq!(requests.len(), 1);
            assert_wire(
                &requests[0],
                WireMode::ChatCompletions,
                if form == 0 {
                    ReasoningEffort::High
                } else {
                    ReasoningEffort::None
                },
            );
        }
    }
}

#[tokio::test]
async fn h55_none_effort_cancels_before_and_during_each_adapter_without_retry() {
    for mode in [
        WireMode::Responses,
        WireMode::ChatCompletions,
        WireMode::Messages,
    ] {
        let (client, server, _) = fixture(mode, None, true).await;
        let mut agent =
            ModelAgent::new(client.clone(), "primary", "synthetic", "synthetic", vec![])
                .with_reasoning_effort(ReasoningEffort::None);
        let error = agent
            .think_cancelled(0, &[], Some(Arc::new(AtomicBool::new(true))))
            .await
            .unwrap_err();
        assert!(error.to_string().contains("cancelled"), "{error}");
        assert!(server.finish().await.is_empty());
        let (client, server, started_signal) = fixture(mode, None, true).await;

        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        let mut agent =
            ModelAgent::new(client.clone(), "primary", "synthetic", "synthetic", vec![])
                .with_reasoning_effort(ReasoningEffort::None);
        let mut worker =
            tokio::spawn(async move { agent.think_cancelled(0, &[], Some(worker_cancel)).await });
        let started = tokio::time::timeout(Duration::from_secs(3), started_signal.notified()).await;
        cancel.store(true, Ordering::Release);
        let result = match tokio::time::timeout(Duration::from_secs(3), &mut worker).await {
            Ok(result) => result.unwrap(),
            Err(_) => {
                worker.abort();
                let _ = worker.await;
                panic!("the cancelled adapter did not return within the test deadline");
            }
        };
        started.expect("the actual model transport must start before cancellation");
        let error = result.unwrap_err();
        assert!(error.to_string().contains("cancelled"), "{error}");
        let requests = server.finish().await;
        assert_eq!(requests.len(), 1);
        assert_wire(&requests[0], mode, ReasoningEffort::None);
    }
}
