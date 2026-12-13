#![cfg(feature = "http")]
#[allow(dead_code)]
#[path = "../../../tests/sdk-protocol-p0/tests/support/http_fixture.rs"]
mod fixture;

use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::Duration;

use deepagent_core::error::CoreError;
use deepagent_models::{
    classify_model_error,
    sdk::{SdkEvent, SdkRequest, SdkRuntime},
    MockTransport, ModelClient, ModelConfig, ModelFailureKind, TransportTimeouts, WireMode,
};
use fixture::{Fixture, Reply};
use serde_json::json;

const MODES: [WireMode; 3] = [
    WireMode::Responses,
    WireMode::ChatCompletions,
    WireMode::Messages,
];
const SECRET: &str = "p1-synthetic-secret";

fn request(mode: WireMode) -> SdkRequest {
    match mode {
        WireMode::Responses => {
            SdkRequest::Responses(async_openai::types::responses::CreateResponse {
                model: Some("p1-fixture".into()),
                input: async_openai::types::responses::InputParam::Text("synthetic".into()),
                ..Default::default()
            })
        }
        WireMode::ChatCompletions => {
            SdkRequest::Chat(async_openai::types::chat::CreateChatCompletionRequest {
                model: "p1-fixture".into(),
                messages: vec![
                    async_openai::types::chat::ChatCompletionRequestUserMessage::from("synthetic")
                        .into(),
                ],
                ..Default::default()
            })
        }
        WireMode::Messages => SdkRequest::Messages(anthropic_sdk::MessageCreateParams {
            model: "p1-fixture".into(),
            max_tokens: 32,
            messages: vec![anthropic_sdk::MessageParam {
                role: "user".into(),
                content: anthropic_sdk::MessageContent::Text("synthetic".into()),
            }],
            ..Default::default()
        }),
    }
}

fn delta(mode: WireMode) -> Vec<u8> {
    let value = match mode {
        WireMode::Responses => return fixture::text_delta(),
        WireMode::ChatCompletions => {
            json!({"id":"p1","created":1,"object":"chat.completion.chunk","model":"p1-fixture",
            "choices":[{"index":0,"delta":{"content":"synthetic"},"finish_reason":null}]})
        }
        WireMode::Messages => {
            json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"synthetic"}})
        }
    };
    fixture::sse(value["type"].as_str().unwrap_or("message"), value.clone())
}

fn timeouts() -> TransportTimeouts {
    TransportTimeouts {
        connect: Duration::from_secs(2),
        first_byte: Duration::from_secs(2),
        idle: Duration::from_millis(150),
        total: Duration::from_secs(2),
    }
}

fn client(fixture: &Fixture, mode: WireMode, budget: TransportTimeouts) -> ModelClient {
    let mut config = ModelConfig::deepseek(SECRET).with_wire_mode(mode);
    config.base_url = match mode {
        WireMode::Messages => format!("{}/gateway/", fixture.url),
        _ => format!("{}/gateway/v1/", fixture.url),
    };
    ModelClient::new(Arc::new(MockTransport::default()), config).with_sdk_runtime(
        SdkRuntime::new(reqwest_sdk::Client::builder().no_proxy(), budget).unwrap(),
    )
}

fn cancel() -> Arc<AtomicBool> {
    Arc::new(AtomicBool::new(false))
}

async fn wait_request(fixture: &Fixture) {
    tokio::time::timeout(Duration::from_secs(2), async {
        while fixture.requests().is_empty() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn all_protocols_use_sdk_http_and_configured_auth_and_prefix() {
    for mode in MODES {
        let mut data = delta(mode);
        if mode == WireMode::ChatCompletions {
            data.extend_from_slice(b"data: [DONE]\n\n");
        }
        let fixture = Fixture::start(Reply::sse(data)).await;
        let client = client(&fixture, mode, timeouts());
        let mut stream = client.stream_sdk(request(mode), cancel()).await.unwrap();
        match stream.next().await.unwrap().unwrap() {
            SdkEvent::Responses(_) => assert_eq!(mode, WireMode::Responses),
            SdkEvent::Chat(_) | SdkEvent::ChatUsageTail(_) => {
                assert_eq!(mode, WireMode::ChatCompletions)
            }
            SdkEvent::Messages(_) => assert_eq!(mode, WireMode::Messages),
        }
        assert!(stream.next().await.unwrap().is_none());
        let requests = fixture.requests();
        assert_eq!(requests.len(), 1);
        let expected = match mode {
            WireMode::Responses => "/gateway/v1/responses",
            WireMode::ChatCompletions => "/gateway/v1/chat/completions",
            WireMode::Messages => "/gateway/v1/messages",
        };
        assert_eq!(requests[0].line, format!("POST {expected} HTTP/1.1"));
        if mode == WireMode::Messages {
            assert_eq!(requests[0].headers["x-api-key"], SECRET);
            assert!(!requests[0].headers.contains_key("authorization"));
        } else {
            assert_eq!(
                requests[0].headers["authorization"],
                format!("Bearer {SECRET}")
            );
        }
    }
}

#[tokio::test]
async fn sdk_delivers_each_increment_before_the_upstream_stream_finishes() {
    for mode in MODES {
        let mut reply = Reply::sse(delta(mode));
        reply.chunks.push((Duration::from_millis(300), delta(mode)));
        reply.hold_open = true;
        let fixture = Fixture::start(reply).await;
        let mut budget = timeouts();
        budget.idle = Duration::from_secs(3);
        let mut stream = client(&fixture, mode, budget)
            .stream_sdk(request(mode), cancel())
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(2), stream.next())
            .await
            .expect("first increment must arrive while upstream is open")
            .unwrap()
            .unwrap();
        assert!(
            tokio::time::timeout(Duration::from_millis(60), stream.next())
                .await
                .is_err(),
            "the delayed increment must not already be buffered"
        );
        tokio::time::timeout(Duration::from_secs(2), stream.next())
            .await
            .expect("second increment must arrive before upstream EOF")
            .unwrap()
            .unwrap();
        drop(stream);
        fixture.wait_closed().await;
    }
}

#[tokio::test]
async fn sdk_retry_is_disabled_and_http_error_metadata_survives() {
    for mode in MODES {
        let mut reply = Reply::json(
            429,
            json!({"type":"error","error":{
            "type":"rate_limit_error","code":"p1_limit","message":SECRET}}),
        );
        reply.headers.extend([
            ("request-id".into(), "req-p1".into()),
            ("retry-after-ms".into(), "17".into()),
        ]);
        let fixture = Fixture::start(reply).await;
        let error = client(&fixture, mode, timeouts())
            .stream_sdk(request(mode), cancel())
            .await
            .err()
            .unwrap();
        assert!(
            matches!(&error, CoreError::Provider {status:Some(429),code:Some(code),retry_after_ms:Some(17),request_id:Some(id),..}
            if code == "p1_limit" && id == "req-p1")
        );
        assert_eq!(classify_model_error(&error), ModelFailureKind::RateLimited);
        assert!(!error.to_string().contains(SECRET));
        assert_eq!(
            fixture.requests().len(),
            1,
            "SDK must not multiply kernel retries"
        );
    }
}

#[tokio::test]
async fn active_and_heartbeat_streams_outlive_preparation_budget_in_all_protocols() {
    for mode in MODES {
        let mut reply = Reply::sse(Vec::new());
        reply.chunks = (0..6)
            .map(|_| (Duration::from_millis(40), b": heartbeat\n\n".to_vec()))
            .collect();
        reply.chunks.push((Duration::ZERO, delta(mode)));
        if mode == WireMode::ChatCompletions {
            reply
                .chunks
                .push((Duration::ZERO, b"data: [DONE]\n\n".to_vec()));
        }
        let fixture = Fixture::start(reply).await;
        let mut budget = timeouts();
        budget.first_byte = Duration::from_millis(120);
        budget.total = Duration::from_millis(120);
        let mut stream = client(&fixture, mode, budget)
            .stream_sdk(request(mode), cancel())
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(2), stream.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert!(stream.next().await.unwrap().is_none());
    }
}

#[tokio::test]
async fn idle_stream_times_out_and_closes_connection_in_all_protocols() {
    for mode in MODES {
        let mut reply = Reply::sse(delta(mode));
        reply.hold_open = true;
        let fixture = Fixture::start(reply).await;
        let mut stream = client(&fixture, mode, timeouts())
            .stream_sdk(request(mode), cancel())
            .await
            .unwrap();
        stream.next().await.unwrap().unwrap();
        let error = tokio::time::timeout(Duration::from_secs(2), stream.next())
            .await
            .unwrap()
            .err()
            .unwrap();
        assert_eq!(
            classify_model_error(&error),
            ModelFailureKind::StreamIdleTimeout
        );
        fixture.wait_closed().await;
    }
}

#[tokio::test]
async fn abrupt_body_disconnect_is_transport_failure_instead_of_schema_failure() {
    for mode in MODES {
        let mut reply = Reply::sse(delta(mode));
        reply.truncate_body = true;
        let fixture = Fixture::start(reply).await;
        let mut stream = client(&fixture, mode, timeouts())
            .stream_sdk(request(mode), cancel())
            .await
            .unwrap();
        stream.next().await.unwrap().unwrap();
        let error = stream.next().await.err().unwrap();
        assert_eq!(classify_model_error(&error), ModelFailureKind::Transport);
    }
}

#[tokio::test]
async fn cancellation_before_headers_and_during_stream_releases_connections() {
    for mode in MODES {
        let mut reply = Reply::sse(delta(mode));
        reply.header_delay = Duration::from_secs(5);
        let fixture = Fixture::start(reply).await;
        let token = cancel();
        let mut budget = timeouts();
        budget.first_byte = Duration::from_secs(5);
        budget.total = Duration::from_secs(5);
        budget.idle = Duration::from_secs(5);
        let client = client(&fixture, mode, budget);
        let send = client.stream_sdk(request(mode), token.clone());
        let stop = async {
            wait_request(&fixture).await;
            token.store(true, Ordering::Release);
        };
        let (result, ()) = tokio::join!(send, stop);
        assert_eq!(
            classify_model_error(&result.err().unwrap()),
            ModelFailureKind::Cancelled
        );
        fixture.wait_closed().await;

        let mut reply = Reply::sse(delta(mode));
        reply.hold_open = true;
        let fixture = Fixture::start(reply).await;
        let token = cancel();
        let mut stream = self::client(&fixture, mode, budget)
            .stream_sdk(request(mode), token.clone())
            .await
            .unwrap();
        stream.next().await.unwrap().unwrap();
        token.store(true, Ordering::Release);
        assert_eq!(
            classify_model_error(&stream.next().await.err().unwrap()),
            ModelFailureKind::Cancelled
        );
        fixture.wait_closed().await;
    }
}

#[tokio::test]
async fn header_budget_expires_without_hidden_retry() {
    for mode in MODES {
        let mut reply = Reply::sse(delta(mode));
        reply.header_delay = Duration::from_secs(5);
        let fixture = Fixture::start(reply).await;
        let mut budget = timeouts();
        budget.first_byte = Duration::from_millis(60);
        let error = client(&fixture, mode, budget)
            .stream_sdk(request(mode), cancel())
            .await
            .err()
            .unwrap();
        assert_eq!(
            classify_model_error(&error),
            ModelFailureKind::FirstByteTimeout
        );
        assert_eq!(fixture.requests().len(), 1);
        fixture.wait_closed().await;
    }
}

#[tokio::test]
async fn body_idle_budget_does_not_shorten_response_header_budget() {
    for mode in MODES {
        let mut reply = Reply::sse(delta(mode));
        reply.header_delay = Duration::from_millis(250);
        let fixture = Fixture::start(reply).await;
        let mut stream = client(&fixture, mode, timeouts())
            .stream_sdk(request(mode), cancel())
            .await
            .unwrap();
        stream.next().await.unwrap().unwrap();
    }
}

#[tokio::test]
async fn chunked_error_bodies_are_bounded_before_sdk_parsing() {
    for mode in MODES {
        let fixture = Fixture::start(Reply::json(
            503,
            json!({"error":{"message":"x".repeat(128*1024)}}),
        ))
        .await;
        let error = client(&fixture, mode, timeouts())
            .stream_sdk(request(mode), cancel())
            .await
            .err()
            .unwrap();
        assert!(error.to_string().contains("response too large"));
        assert!(!classify_model_error(&error).retryable());
        assert_eq!(fixture.requests().len(), 1);
    }
}

#[tokio::test]
async fn protocol_mismatch_and_pre_cancel_do_not_send_http() {
    let fixture = Fixture::start(Reply::sse(Vec::new())).await;
    let client = client(&fixture, WireMode::Responses, timeouts());
    assert!(client
        .stream_sdk(request(WireMode::Messages), cancel())
        .await
        .is_err());
    let token = cancel();
    token.store(true, Ordering::Release);
    assert!(client
        .stream_sdk(request(WireMode::Responses), token)
        .await
        .is_err());
    assert!(fixture.requests().is_empty());
    let mut config = ModelConfig::deepseek("invalid\ncredential");
    config.base_url = fixture.url.clone();
    let client = ModelClient::new(Arc::new(MockTransport::default()), config);
    assert!(client
        .stream_sdk(request(WireMode::Responses), cancel())
        .await
        .is_err());
    assert!(fixture.requests().is_empty());
}

#[tokio::test]
async fn secret_shaped_provider_metadata_is_not_exposed() {
    for mode in MODES {
        let mut reply = Reply::json(
            503,
            json!({"error":{"code":SECRET,"message":SECRET,"type":SECRET}}),
        );
        reply.headers.push(("request-id".into(), SECRET.into()));
        let fixture = Fixture::start(reply).await;
        let error = client(&fixture, mode, timeouts())
            .stream_sdk(request(mode), cancel())
            .await
            .err()
            .unwrap();
        assert!(!format!("{error:?}").contains(SECRET));
        assert!(matches!(
            error,
            CoreError::Provider {
                status: Some(503),
                code: None,
                request_id: None,
                ..
            }
        ));
    }
}

#[tokio::test]
async fn runtime_blocks_redirect_and_rejects_malformed_streams_without_fallback() {
    let target = Fixture::start(Reply::json(200, json!({}))).await;
    for mode in MODES {
        let mut reply = Reply::json(307, json!({}));
        reply
            .headers
            .push(("location".into(), format!("{}/capture", target.url)));
        let source = Fixture::start(reply).await;
        assert!(client(&source, mode, timeouts())
            .stream_sdk(request(mode), cancel())
            .await
            .is_err());
        assert_eq!(source.requests().len(), 1);
        assert!(target.requests().is_empty());

        let source = Fixture::start(Reply::sse(fixture::sse(
            if mode == WireMode::Messages {
                "content_block_delta"
            } else {
                "message"
            },
            json!({"invalid":SECRET}),
        )))
        .await;
        let mut stream = client(&source, mode, timeouts())
            .stream_sdk(request(mode), cancel())
            .await
            .unwrap();
        let error = stream.next().await.err().unwrap();
        assert!(!format!("{error:?}").contains(SECRET));
        assert_eq!(source.requests().len(), 1);
    }
}

#[tokio::test]
async fn dropping_an_unconsumed_sdk_stream_releases_backpressured_reader() {
    for mode in MODES {
        let data = delta(mode).repeat(128);
        let mut reply = Reply::sse(data);
        reply.hold_open = true;
        let fixture = Fixture::start(reply).await;
        let mut budget = timeouts();
        budget.idle = Duration::from_secs(5);
        let stream = client(&fixture, mode, budget)
            .stream_sdk(request(mode), cancel())
            .await
            .unwrap();
        tokio::time::sleep(Duration::from_millis(25)).await;
        drop(stream);
        fixture.wait_closed().await;
    }
}

#[tokio::test]
async fn sdk_error_logs_do_not_contain_provider_body_or_credential() {
    use std::io::Write;
    #[derive(Clone)]
    struct Writer(Arc<std::sync::Mutex<Vec<u8>>>);
    impl Write for Writer {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let logs = Arc::new(std::sync::Mutex::new(Vec::new()));
    let captured = logs.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .without_time()
        .with_writer(move || Writer(captured.clone()))
        .finish();
    tracing::subscriber::set_global_default(subscriber).unwrap();
    let source = Fixture::start(Reply::json(
        503,
        json!({"error":{"message":SECRET,"code":"p1_busy"}}),
    ))
    .await;
    assert!(client(&source, WireMode::Responses, timeouts())
        .stream_sdk(request(WireMode::Responses), cancel())
        .await
        .is_err());
    let source = Fixture::start(Reply::sse(fixture::sse(
        "message",
        json!({"invalid":SECRET}),
    )))
    .await;
    let mut stream = client(&source, WireMode::Responses, timeouts())
        .stream_sdk(request(WireMode::Responses), cancel())
        .await
        .unwrap();
    assert!(stream.next().await.is_err());
    assert!(
        !String::from_utf8_lossy(&logs.lock().unwrap()).contains(SECRET),
        "SDK leaked synthetic credential/body into logs"
    );
}

#[tokio::test]
async fn provider_text_classification_survives_without_recording_untrusted_text() {
    for mode in MODES {
        let source = Fixture::start(Reply::json(400, json!({"error":{
            "type":"invalid_request_error","message":format!("maximum context length exceeded; echoed credential {SECRET}")
        }}))).await;
        let error = client(&source, mode, timeouts())
            .stream_sdk(request(mode), cancel())
            .await
            .err()
            .unwrap();
        assert_eq!(
            classify_model_error(&error),
            ModelFailureKind::ContextOverflow
        );
        assert!(!format!("{error:?}").contains(SECRET));
    }
}
