#![allow(dead_code)]
//! Test-only SDK HTTP seam; never delegates to the legacy SSE transport.
use async_openai::{
    error::OpenAIError,
    middleware::{HttpExecutor, HttpRequestFactory},
};
use deepagent_models::sdk::SdkRuntime;
use std::sync::Arc;
type ResponseFuture =
    futures::future::BoxFuture<'static, std::result::Result<reqwest_sdk::Response, OpenAIError>>;
type ResponseFactory = dyn Fn(reqwest_sdk::Request) -> ResponseFuture + Send + Sync;

pub fn runtime(
    events: Vec<String>,
    capture: impl Fn(&reqwest_sdk::Request) + Send + Sync + 'static,
) -> deepagent_core::Result<SdkRuntime> {
    routed(move |_| events.clone(), capture)
}

pub fn sse(events: impl IntoIterator<Item = String>) -> reqwest_sdk::Response {
    let body: String = events
        .into_iter()
        .map(|event| format!("data: {event}\n\n"))
        .collect();
    http::Response::builder()
        .status(200)
        .header("content-type", "text/event-stream")
        .body(body)
        .unwrap()
        .into()
}

pub fn success(
    capture: impl Fn(&reqwest_sdk::Request) + Send + Sync + 'static,
) -> deepagent_core::Result<SdkRuntime> {
    routed(
        |request| {
            if request.url().path().ends_with("/chat/completions") {
                chat_complete()
            } else {
                complete()
            }
        },
        capture,
    )
}

pub fn routed(
    events: impl Fn(&reqwest_sdk::Request) -> Vec<String> + Send + Sync + 'static,
    capture: impl Fn(&reqwest_sdk::Request) + Send + Sync + 'static,
) -> deepagent_core::Result<SdkRuntime> {
    routed_status(
        move |request| {
            let body = events(request)
                .iter()
                .map(|event| format!("data: {event}\n\n"))
                .collect();
            (200, body)
        },
        capture,
    )
}

/// HTTP failure/recovery fixtures still pass through the SDK's request and error decoder.
pub fn routed_status(
    events: impl Fn(&reqwest_sdk::Request) -> (u16, String) + Send + Sync + 'static,
    capture: impl Fn(&reqwest_sdk::Request) + Send + Sync + 'static,
) -> deepagent_core::Result<SdkRuntime> {
    routed_response(
        move |request| {
            let (status, body) = events(request);
            http::Response::builder()
                .status(status)
                .header(
                    "content-type",
                    if status == 200 {
                        "text/event-stream"
                    } else {
                        "application/json"
                    },
                )
                .body(body)
                .unwrap()
                .into()
        },
        capture,
        Default::default(),
    )
}

/// SDK HTTP bodies may remain open, fail, or time out after delivering partial events.
pub fn routed_response(
    response: impl Fn(&reqwest_sdk::Request) -> reqwest_sdk::Response + Send + Sync + 'static,
    capture: impl Fn(&reqwest_sdk::Request) + Send + Sync + 'static,
    timeouts: deepagent_models::TransportTimeouts,
) -> deepagent_core::Result<SdkRuntime> {
    asynchronous(
        move |request| {
            let response = response(&request);
            capture(&request);
            Box::pin(async move { Ok(response) })
        },
        timeouts,
    )
}

/// A request barrier lives in the actual SDK HTTP future, so dropping a request
/// also drops the fixture's guards and pending waits. No legacy transport is driven.
pub fn asynchronous(
    response: impl Fn(reqwest_sdk::Request) -> ResponseFuture + Send + Sync + 'static,
    timeouts: deepagent_models::TransportTimeouts,
) -> deepagent_core::Result<SdkRuntime> {
    struct Executor {
        response: Arc<ResponseFactory>,
    }
    impl HttpExecutor for Executor {
        fn execute(
            &self,
            factory: HttpRequestFactory,
        ) -> futures::future::BoxFuture<
            'static,
            std::result::Result<reqwest_sdk::Response, OpenAIError>,
        > {
            let response = self.response.clone();
            Box::pin(async move {
                let request = factory.build().await?;
                response(request).await
            })
        }
    }
    Ok(
        SdkRuntime::new(reqwest_sdk::Client::builder().no_proxy(), timeouts)?.with_openai_executor(
            Arc::new(Executor {
                response: Arc::new(response),
            }),
        ),
    )
}

pub fn chat_complete() -> Vec<String> {
    vec![serde_json::json!({"id":"fixture-chat","object":"chat.completion.chunk","model":"fixture-model","created":1,"choices":[{"index":0,"delta":{"content":"ok"},"finish_reason":"stop"}]}).to_string(),"[DONE]".into()]
}

pub fn waiting_headers(entered: Arc<tokio::sync::Notify>) -> deepagent_core::Result<SdkRuntime> {
    struct Waiting(Arc<tokio::sync::Notify>);
    impl HttpExecutor for Waiting {
        fn execute(
            &self,
            _: HttpRequestFactory,
        ) -> futures::future::BoxFuture<'static, Result<reqwest_sdk::Response, OpenAIError>>
        {
            let entered = self.0.clone();
            Box::pin(async move {
                entered.notify_one();
                std::future::pending().await
            })
        }
    }
    Ok(SdkRuntime::new(
        reqwest_sdk::Client::builder().no_proxy(),
        Default::default(),
    )?
    .with_openai_executor(Arc::new(Waiting(entered))))
}

pub fn complete() -> Vec<String> {
    vec![serde_json::json!({"type":"response.completed","sequence_number":0,"response":{
        "id":"fixture-response","object":"response","created_at":1,"model":"fixture-model","status":"completed",
        "usage":{"input_tokens":2,"output_tokens":0,"total_tokens":2,"input_tokens_details":{"cached_tokens":0},"output_tokens_details":{"reasoning_tokens":0}},
        "output":[{"type":"message","id":"fixture-message","status":"completed","role":"assistant","content":[{"type":"output_text","text":"ok","annotations":[]}]}]
    }}).to_string()]
}

pub fn body(request: &reqwest_sdk::Request) -> serde_json::Value {
    serde_json::from_slice(
        request
            .body()
            .and_then(|b| b.as_bytes())
            .expect("SDK fixture JSON body"),
    )
    .unwrap()
}

pub fn request(request: &reqwest_sdk::Request) -> deepagent_models::TransportRequest {
    deepagent_models::TransportRequest {
        url: request.url().to_string(),
        api_key: String::new(),
        auth: deepagent_models::TransportAuth::Bearer,
        body: String::from_utf8(request.body().unwrap().as_bytes().unwrap().to_vec()).unwrap(),
    }
}
