#![allow(dead_code)]
//! Test-only SDK HTTP seam; never delegates to the legacy SSE transport.
use async_openai::{
    error::OpenAIError,
    middleware::{HttpExecutor, HttpRequestFactory},
};
use deepagent_models::sdk::SdkRuntime;
use std::sync::Arc;

pub fn runtime(
    events: Vec<String>,
    capture: impl Fn(&reqwest_sdk::Request) + Send + Sync + 'static,
) -> deepagent_core::Result<SdkRuntime> {
    struct Executor {
        events: Vec<String>,
        capture: Arc<dyn Fn(&reqwest_sdk::Request) + Send + Sync>,
    }
    impl HttpExecutor for Executor {
        fn execute(
            &self,
            factory: HttpRequestFactory,
        ) -> futures::future::BoxFuture<
            'static,
            std::result::Result<reqwest_sdk::Response, OpenAIError>,
        > {
            let capture = self.capture.clone();
            let body = self
                .events
                .iter()
                .map(|e| format!("data: {e}\n\n"))
                .collect::<String>();
            Box::pin(async move {
                let request = factory.build().await?;
                capture(&request);
                Ok(http::Response::builder()
                    .header("content-type", "text/event-stream")
                    .body(body)
                    .unwrap()
                    .into())
            })
        }
    }
    Ok(SdkRuntime::new(
        reqwest_sdk::Client::builder().no_proxy(),
        Default::default(),
    )?
    .with_openai_executor(Arc::new(Executor {
        events,
        capture: Arc::new(capture),
    })))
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
