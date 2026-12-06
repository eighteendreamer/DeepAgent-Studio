//! Test-only SDK HTTP executor for original kernel/ledger integration tests.
use async_openai::{
    error::OpenAIError,
    middleware::{HttpExecutor, HttpRequestFactory},
};
use deepagent_models::sdk::SdkRuntime;
use std::sync::Arc;
type Program = dyn Fn(&reqwest_sdk::Request) -> Vec<String> + Send + Sync;
pub fn runtime(
    program: impl Fn(&reqwest_sdk::Request) -> Vec<String> + Send + Sync + 'static,
    hold_open: bool,
) -> deepagent_core::Result<SdkRuntime> {
    struct Executor {
        program: Arc<Program>,
        hold_open: bool,
    }
    impl HttpExecutor for Executor {
        fn execute(
            &self,
            factory: HttpRequestFactory,
        ) -> futures::future::BoxFuture<'static, Result<reqwest_sdk::Response, OpenAIError>>
        {
            let program = self.program.clone();
            let hold_open = self.hold_open;
            Box::pin(async move {
                let request = factory.build().await?;
                let events = program(&request);
                let data = events
                    .into_iter()
                    .take_while(|v| v != "__CONNECTION_ERROR__" && (!hold_open || v != "[DONE]"))
                    .map(|v| format!("data: {v}\n\n"))
                    .collect::<String>();
                let body = if hold_open {
                    reqwest_sdk::Body::wrap_stream(
                        futures::stream::once(async move { Ok::<_, std::io::Error>(data) })
                            .chain(futures::stream::pending()),
                    )
                } else {
                    reqwest_sdk::Body::from(data)
                };
                Ok(http::Response::builder()
                    .header("content-type", "text/event-stream")
                    .body(body)
                    .unwrap()
                    .into())
            })
        }
    }
    use futures::StreamExt;
    Ok(SdkRuntime::new(
        reqwest_sdk::Client::builder().no_proxy(),
        Default::default(),
    )?
    .with_openai_executor(Arc::new(Executor {
        program: Arc::new(program),
        hold_open,
    })))
}
pub fn body(request: &reqwest_sdk::Request) -> serde_json::Value {
    assert!(request.url().path().ends_with("/chat/completions"));
    serde_json::from_slice(request.body().unwrap().as_bytes().unwrap()).unwrap()
}
