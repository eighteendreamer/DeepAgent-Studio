mod support;

use std::time::Duration;

use async_openai::types::responses::ResponseStreamEvent;
use futures::StreamExt;
use serde_json::json;
use support::*;

#[tokio::test]
async fn responses_sdk_sends_typed_request_and_decodes_split_utf8() {
    let data = text_delta();
    let mut reply = Reply::sse(Vec::new());
    // Intentionally split every byte, including UTF-8 and SSE field boundaries.
    reply.chunks = data
        .into_iter()
        .map(|b| (Duration::ZERO, vec![b]))
        .collect();
    let fixture = Fixture::start(reply).await;
    let client = openai(&format!("{}/gateway/v1", fixture.url));
    let mut stream = client
        .responses()
        .create_stream(response_request())
        .await
        .unwrap();
    let event = stream.next().await.unwrap().unwrap();
    assert!(
        matches!(event, ResponseStreamEvent::ResponseOutputTextDelta(e) if e.delta == "中文🙂")
    );
    assert!(stream.next().await.is_none());
    let requests = fixture.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].line, "POST /gateway/v1/responses HTTP/1.1");
    assert_eq!(
        requests[0].headers["authorization"],
        "Bearer p0-synthetic-key"
    );
    let body: serde_json::Value = serde_json::from_slice(&requests[0].body).unwrap();
    assert_eq!(body["stream"], true);
    assert_eq!(body["input"], "synthetic");
}

#[tokio::test]
async fn chat_sdk_decodes_text_tool_arguments_reasoning_and_usage() {
    let mut data = Vec::new();
    for (choices, usage) in [
        (
            json!([{"index":0,"delta":{"content":"中文🙂","reasoning_content":"thought",
            "tool_calls":[{"index":0,"id":"call-p0","type":"function",
            "function":{"name":"read_file","arguments":"{\"path\":"}}]},"finish_reason":null}]),
            serde_json::Value::Null,
        ),
        (
            json!([{"index":0,"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\"a\"}"}}]},"finish_reason":"tool_calls"}]),
            serde_json::Value::Null,
        ),
        (
            json!([]),
            json!({"prompt_tokens":9,"completion_tokens":2,"total_tokens":11,
            "prompt_tokens_details":{"cached_tokens":3},"completion_tokens_details":{"reasoning_tokens":1}}),
        ),
    ] {
        data.extend(sse(
            "message",
            json!({"id":"p0","object":"chat.completion.chunk",
            "created":1,"model":"p0-synthetic-model","choices":choices,"usage":usage}),
        ));
    }
    data.extend_from_slice(b"data: [DONE]\n\n");
    let fixture = Fixture::start(Reply::sse(data)).await;
    let mut stream = openai(&format!("{}/v1", fixture.url))
        .chat()
        .create_stream(chat_request())
        .await
        .unwrap();
    let first = stream.next().await.unwrap().unwrap();
    assert_eq!(first.choices[0].delta.content.as_deref(), Some("中文🙂"));
    // This field currently comes from the audited local fork, not upstream.
    assert_eq!(
        first.choices[0].delta.reasoning_content.as_deref(),
        Some("thought")
    );
    assert_eq!(
        first.choices[0].delta.tool_calls.as_ref().unwrap()[0]
            .id
            .as_deref(),
        Some("call-p0")
    );
    let second = stream.next().await.unwrap().unwrap();
    assert_eq!(
        second.choices[0].delta.tool_calls.as_ref().unwrap()[0]
            .function
            .as_ref()
            .unwrap()
            .arguments
            .as_deref(),
        Some("\"a\"}")
    );
    let usage = stream.next().await.unwrap().unwrap().usage.unwrap();
    assert_eq!(usage.prompt_tokens_details.unwrap().cached_tokens, Some(3));
    assert!(stream.next().await.is_none());
    assert_eq!(
        fixture.requests()[0].line,
        "POST /v1/chat/completions HTTP/1.1"
    );
}

#[tokio::test]
async fn messages_sdk_decodes_split_thinking_signature_and_tools() {
    let events = [
        json!({"type":"content_block_delta","index":0,"delta":{"type":"thinking_delta","thinking":"thought"}}),
        json!({"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"p0-signature"}}),
        json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"path\":\"a\"}"}}),
        json!({"type":"message_delta","delta":{"stop_reason":"tool_use","stop_sequence":null},
            "usage":{"output_tokens":2,"cache_read_input_tokens":3,"cache_creation_input_tokens":4}}),
        json!({"type":"message_stop"}),
    ];
    let data: Vec<u8> = events
        .iter()
        .flat_map(|v| sse(v["type"].as_str().unwrap(), v.clone()))
        .collect();
    let mut reply = Reply::sse(Vec::new());
    reply.headers.push(("request-id".into(), "req-p0".into()));
    reply.chunks = data
        .chunks(3)
        .map(|b| (Duration::ZERO, b.to_vec()))
        .collect();
    let fixture = Fixture::start(reply).await;
    let client = anthropic(&format!("{}/gateway/", fixture.url), Some(0));
    let response = client
        .messages()
        .create_stream_with_response(&message_request())
        .await
        .unwrap();
    assert_eq!(response.request_id.as_deref(), Some("req-p0"));
    let events: Vec<_> = response.data.collect().await;
    assert_eq!(events.len(), 5);
    assert!(events.iter().all(Result::is_ok));
    assert!(
        matches!(&events[1], Ok(anthropic_sdk::MessageStreamEvent::ContentBlockDelta {
        delta: anthropic_sdk::ContentBlockDelta::SignatureDelta { signature }, ..
    }) if signature == "p0-signature")
    );
    let requests = fixture.requests();
    assert_eq!(requests[0].line, "POST /gateway/v1/messages HTTP/1.1");
    assert_eq!(requests[0].headers["x-api-key"], "p0-synthetic-key");
    assert!(!requests[0].headers.contains_key("authorization"));
}

fn rate_limit() -> Reply {
    let mut reply = Reply::json(
        429,
        json!({"type":"error","error":{
        "type":"rate_limit_error","message":"synthetic rate limit","code":"p0_limit"}}),
    );
    reply.headers.extend([
        ("retry-after".into(), "0.001".into()),
        ("retry-after-ms".into(), "1".into()),
        ("request-id".into(), "req-p0".into()),
    ]);
    reply
}

#[tokio::test]
async fn sdk_default_retries_and_explicit_single_attempt_are_measured() {
    let fixture = Fixture::start(rate_limit()).await;
    let config = async_openai::config::OpenAIConfig::new()
        .with_api_key("p0-synthetic-key")
        .with_org_id("")
        .with_project_id("")
        .with_api_base(&fixture.url);
    let client = async_openai::Client::with_config(config).with_http_client(http_client());
    assert!(client
        .responses()
        .create_stream(response_request())
        .await
        .is_err());
    assert_eq!(
        fixture.requests().len(),
        4,
        "async-openai default: initial + 3 retries"
    );
    let fixture = Fixture::start(rate_limit()).await;
    assert!(openai(&fixture.url)
        .responses()
        .create_stream(response_request())
        .await
        .is_err());
    assert_eq!(
        fixture.requests().len(),
        1,
        "plain SDK ReqwestService disables retry layer"
    );

    let fixture = Fixture::start(rate_limit()).await;
    assert!(anthropic(&fixture.url, None)
        .messages()
        .create_stream(&message_request())
        .await
        .is_err());
    assert_eq!(
        fixture.requests().len(),
        3,
        "anthropic default: initial + 2 retries"
    );
    let fixture = Fixture::start(rate_limit()).await;
    let error = anthropic(&fixture.url, Some(0))
        .messages()
        .create_stream(&message_request())
        .await
        .err()
        .unwrap();
    match error {
        anthropic_sdk::ApiError::RateLimitError {
            status,
            request_id,
            headers,
            ..
        } => {
            assert_eq!(status, 429);
            assert_eq!(request_id.as_deref(), Some("req-p0"));
            assert_eq!(headers["retry-after-ms"], "1");
        }
        other => panic!("wrong typed error: {other}"),
    }
    assert_eq!(fixture.requests().len(), 1);
}

#[tokio::test]
async fn dropping_responses_sdk_stream_closes_idle_connection() {
    let mut reply = Reply::sse(text_delta());
    reply.hold_open = true;
    let fixture = Fixture::start(reply).await;
    let mut stream = openai(&fixture.url)
        .responses()
        .create_stream(response_request())
        .await
        .unwrap();
    stream.next().await.unwrap().unwrap();
    drop(stream);
    fixture.wait_closed().await;
}

#[tokio::test]
async fn dropping_messages_sdk_stream_closes_idle_connection() {
    let mut reply = Reply::sse(sse(
        "content_block_delta",
        json!({"type":"content_block_delta",
        "index":0,"delta":{"type":"text_delta","text":"synthetic"}}),
    ));
    reply.hold_open = true;
    let fixture = Fixture::start(reply).await;
    let mut stream = anthropic(&fixture.url, Some(0))
        .messages()
        .create_stream(&message_request())
        .await
        .unwrap();
    stream.next().await.unwrap().unwrap();
    drop(stream);
    fixture.wait_closed().await;
}

#[tokio::test]
async fn anthropic_abort_signal_after_headers_requires_caller_stream_cancellation() {
    let mut reply = Reply::sse(sse(
        "content_block_delta",
        json!({"type":"content_block_delta",
        "index":0,"delta":{"type":"text_delta","text":"synthetic"}}),
    ));
    reply.hold_open = true;
    let fixture = Fixture::start(reply).await;
    let (handle, signal) = anthropic_sdk::AbortSignal::pair();
    let options = anthropic_sdk::RequestOptions {
        signal: Some(signal),
        ..Default::default()
    };
    let mut stream = anthropic(&fixture.url, Some(0))
        .messages()
        .create_stream_with_options(&message_request(), Some(&options))
        .await
        .unwrap();
    // Drain the initial delta before aborting. SDK SseStream does not own the signal.
    stream.next().await.unwrap().unwrap();
    handle.abort();
    assert!(
        tokio::time::timeout(Duration::from_millis(100), stream.next())
            .await
            .is_err()
    );
    drop(stream);
    fixture.wait_closed().await;
}

#[tokio::test]
async fn active_stream_can_outlive_preparation_budget_but_idle_needs_outer_deadline() {
    let mut reply = Reply::sse(Vec::new());
    reply.hold_open = true;
    reply.chunks = (0..4)
        .map(|_| (Duration::from_millis(70), text_delta()))
        .collect();
    let fixture = Fixture::start(reply).await;
    let start = tokio::time::Instant::now();
    let mut stream = tokio::time::timeout(
        Duration::from_millis(200),
        openai(&fixture.url)
            .responses()
            .create_stream(response_request()),
    )
    .await
    .unwrap()
    .unwrap();
    for _ in 0..4 {
        tokio::time::timeout(Duration::from_millis(200), stream.next())
            .await
            .unwrap()
            .unwrap()
            .unwrap();
    }
    assert!(start.elapsed() > Duration::from_millis(200));
    assert!(
        tokio::time::timeout(Duration::from_millis(100), stream.next())
            .await
            .is_err()
    );
    drop(stream);
    fixture.wait_closed().await;
}

#[tokio::test]
async fn sdk_rejects_malformed_chat_and_unknown_responses_without_fallback() {
    let fixture = Fixture::start(Reply::sse(sse(
        "message",
        json!({"choices":[{
        "index":0,"delta":{"content":"invalid envelope"},"finish_reason":"stop"}]}),
    )))
    .await;
    let mut stream = openai(&fixture.url)
        .chat()
        .create_stream(chat_request())
        .await
        .unwrap();
    assert!(
        stream.next().await.unwrap().is_err(),
        "missing id/model/created/object must not enter handwritten fallback"
    );
    let fixture = Fixture::start(Reply::sse(sse(
        "response.p0_unknown",
        json!({"type":"response.p0_unknown"}),
    )))
    .await;
    let mut stream = openai(&fixture.url)
        .responses()
        .create_stream(response_request())
        .await
        .unwrap();
    assert!(stream.next().await.unwrap().is_err());
}

#[tokio::test]
async fn sdk_files_and_model_discovery_keep_explicit_version_prefix() {
    let fixture = Fixture::start(Reply::json(200, json!({"object":"list","data":[]}))).await;
    openai(&format!("{}/v1", fixture.url))
        .models()
        .list()
        .await
        .unwrap();
    assert_eq!(fixture.requests()[0].line, "GET /v1/models HTTP/1.1");
    let fixture = Fixture::start(Reply::json(
        200,
        json!({"object":"file","id":"file-p0","deleted":true}),
    ))
    .await;
    openai(&format!("{}/v1", fixture.url))
        .files()
        .delete("file-p0")
        .await
        .unwrap();
    assert_eq!(
        fixture.requests()[0].line,
        "DELETE /v1/files/file-p0 HTTP/1.1"
    );
}

#[tokio::test]
async fn disabled_redirect_does_not_send_credentials_to_second_origin() {
    let target = Fixture::start(Reply::json(200, json!({}))).await;
    let mut redirect = Reply::json(307, json!({}));
    redirect
        .headers
        .push(("location".into(), format!("{}/capture", target.url)));
    let source = Fixture::start(redirect).await;
    assert!(openai(&source.url)
        .responses()
        .create_stream(response_request())
        .await
        .is_err());
    assert!(anthropic(&source.url, Some(0))
        .messages()
        .create_stream(&message_request())
        .await
        .is_err());
    assert_eq!(source.requests().len(), 2);
    assert!(target.requests().is_empty());
}

#[tokio::test]
async fn sdk_http_service_can_preserve_error_headers_without_replacing_sender_or_parser() {
    let fixture = Fixture::start(rate_limit()).await;
    let metadata = std::sync::Arc::new(std::sync::Mutex::new(None));
    let captured = metadata.clone();
    let http = http_client();
    let service = tower::service_fn(
        move |factory: async_openai::middleware::HttpRequestFactory| {
            let http = http.clone();
            let captured = captured.clone();
            async move {
                let response = http
                    .execute(factory.build().await?)
                    .await
                    .map_err(async_openai::error::OpenAIError::from)?;
                *captured.lock().unwrap() = Some((response.status(), response.headers().clone()));
                Ok::<_, async_openai::error::OpenAIError>(response)
            }
        },
    );
    let client = openai(&fixture.url).with_http_service(service);
    let error = client
        .responses()
        .create_stream(response_request())
        .await
        .err()
        .unwrap();
    assert!(
        matches!(error, async_openai::error::OpenAIError::ApiError(e)
        if e.status_code.as_u16() == 429 && e.api_error.code.as_deref() == Some("p0_limit"))
    );
    let metadata = metadata.lock().unwrap();
    let (status, headers) = metadata.as_ref().unwrap();
    assert_eq!(status.as_u16(), 429);
    assert_eq!(headers["request-id"], "req-p0");
    assert_eq!(headers["retry-after-ms"], "1");
    assert_eq!(fixture.requests().len(), 1);
}

#[tokio::test]
async fn anthropic_request_timeout_is_total_body_deadline_even_with_active_output() {
    let data = sse(
        "content_block_delta",
        json!({"type":"content_block_delta","index":0,
        "delta":{"type":"text_delta","text":"synthetic"}}),
    );
    let mut reply = Reply::sse(Vec::new());
    reply.chunks = (0..8)
        .map(|_| (Duration::from_millis(40), data.clone()))
        .collect();
    let fixture = Fixture::start(reply).await;
    let options = anthropic_sdk::RequestOptions {
        timeout: Some(Duration::from_millis(180)),
        ..Default::default()
    };
    let mut stream = anthropic(&fixture.url, Some(0))
        .messages()
        .create_stream_with_options(&message_request(), Some(&options))
        .await
        .unwrap();
    let mut count = 0;
    loop {
        match tokio::time::timeout(Duration::from_secs(2), stream.next())
            .await
            .unwrap()
        {
            Some(Ok(_)) => count += 1,
            Some(Err(_)) => break,
            None => panic!("total request timeout did not interrupt active SSE"),
        }
    }
    assert!(count > 0 && count < 8);
}

#[tokio::test]
async fn explicit_proxy_is_honored_by_both_sdk_http_clients() {
    let proxy = Fixture::start(Reply::json(
        401,
        json!({"type":"error","error":{
        "type":"authentication_error","message":"synthetic"}}),
    ))
    .await;
    let proxy_http = || {
        reqwest::Client::builder()
            .proxy(reqwest::Proxy::all(&proxy.url).unwrap())
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap()
    };
    let config = async_openai::config::OpenAIConfig::new()
        .with_api_key("p0-synthetic-key")
        .with_org_id("")
        .with_project_id("")
        .with_api_base("http://p0.invalid/v1");
    let client = async_openai::Client::with_config(config)
        .with_http_service(async_openai::middleware::ReqwestService::new(proxy_http()));
    assert!(client
        .responses()
        .create_stream(response_request())
        .await
        .is_err());
    let client = anthropic_sdk::Anthropic::new(anthropic_sdk::ClientOptions {
        api_key: anthropic_sdk::Nullable::Set("p0-synthetic-key".into()),
        auth_token: anthropic_sdk::Nullable::Null,
        base_url: Some("http://p0.invalid".into()),
        max_retries: Some(0),
        http_client: Some(proxy_http()),
        log_level: Some(anthropic_sdk::LogLevel::Off),
        ..Default::default()
    })
    .unwrap();
    assert!(client
        .messages()
        .create_stream(&message_request())
        .await
        .is_err());
    let requests = proxy.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(
        requests[0].line,
        "POST http://p0.invalid/v1/responses HTTP/1.1"
    );
    assert_eq!(
        requests[1].line,
        "POST http://p0.invalid/v1/messages HTTP/1.1"
    );
}

#[tokio::test]
async fn typed_chat_sdk_retains_registered_cache_counters() {
    let fixture = Fixture::start(Reply::sse(sse(
        "message",
        json!({
            "id":"p0","object":"chat.completion.chunk","created":1,"model":"p0-synthetic-model",
            "choices":[],"usage":{"prompt_tokens":9,"completion_tokens":2,"total_tokens":11,
                "prompt_cache_hit_tokens":3,"prompt_cache_miss_tokens":6}
        }),
    )))
    .await;
    let mut stream = openai(&fixture.url)
        .chat()
        .create_stream(chat_request())
        .await
        .unwrap();
    let event = stream.next().await.unwrap().unwrap();
    let value = serde_json::to_value(event.usage.unwrap()).unwrap();
    assert_eq!(value["prompt_cache_hit_tokens"], 3);
    assert_eq!(value["prompt_cache_miss_tokens"], 6);
    assert!(value
        .get("prompt_tokens_details")
        .is_none_or(serde_json::Value::is_null));
}

#[tokio::test]
async fn responses_sdk_distinguishes_all_terminal_states_and_preserves_usage() {
    for status in ["completed", "incomplete", "failed"] {
        let kind = format!("response.{status}");
        let data = sse(
            &kind,
            json!({"type":kind,"sequence_number":2,"response":{
                "id":"p0","object":"response","created_at":1,"model":"p0-synthetic-model",
                "status":status,"output":[],"usage":{"input_tokens":9,"output_tokens":2,"total_tokens":11,
                    "input_tokens_details":{"cached_tokens":3},"output_tokens_details":{"reasoning_tokens":1}}
            }}),
        );
        let fixture = Fixture::start(Reply::sse(data)).await;
        let mut stream = openai(&fixture.url)
            .responses()
            .create_stream(response_request())
            .await
            .unwrap();
        let response = match stream.next().await.unwrap().unwrap() {
            ResponseStreamEvent::ResponseCompleted(e) if status == "completed" => e.response,
            ResponseStreamEvent::ResponseIncomplete(e) if status == "incomplete" => e.response,
            ResponseStreamEvent::ResponseFailed(e) if status == "failed" => e.response,
            other => panic!("unexpected terminal event: {other:?}"),
        };
        assert_eq!(
            response
                .usage
                .unwrap()
                .input_tokens_details
                .map(|d| d.cached_tokens),
            Some(3)
        );
    }
}

#[tokio::test]
async fn sdk_owns_files_multipart_upload_and_accepts_standard_file_ids() {
    use async_openai::types::{files, InputSource};
    let fixture = Fixture::start(Reply::json(
        200,
        json!({"id":"file-p0","object":"file",
        "bytes":9,"created_at":1,"filename":"p0.txt","purpose":"user_data"}),
    ))
    .await;
    let file = files::FileInput {
        source: InputSource::VecU8 {
            filename: "p0.txt".into(),
            vec: b"synthetic".to_vec(),
        },
    };
    let result = openai(&format!("{}/v1", fixture.url))
        .files()
        .create(files::CreateFileRequest {
            file,
            purpose: files::FilePurpose::UserData,
            expires_after: None,
        })
        .await
        .unwrap();
    assert_eq!(result.id, "file-p0");
    let requests = fixture.requests();
    assert_eq!(requests[0].line, "POST /v1/files HTTP/1.1");
    assert!(requests[0].headers["content-type"].starts_with("multipart/form-data; boundary="));
    let body = std::str::from_utf8(&requests[0].body).unwrap();
    assert!(body.contains("filename=\"p0.txt\""));
    assert!(body.contains("synthetic"));
    assert!(body.contains("user_data"));
}

#[tokio::test]
async fn openai_server_error_preserves_structured_provider_code_after_p1() {
    let fixture = Fixture::start(Reply::json(
        503,
        json!({"error":{
        "message":"synthetic outage","type":"server_error","code":"p0_busy"}}),
    ))
    .await;
    let error = openai(&fixture.url)
        .responses()
        .create_stream(response_request())
        .await
        .err()
        .unwrap();
    match error {
        async_openai::error::OpenAIError::ApiError(error) => {
            assert_eq!(error.status_code.as_u16(), 503);
            assert_eq!(error.api_error.code.as_deref(), Some("p0_busy"));
            assert_eq!(error.api_error.message, "synthetic outage");
        }
        other => panic!("unexpected error: {other}"),
    }
}
