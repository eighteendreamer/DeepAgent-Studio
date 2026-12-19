//! Run kernel request scripts at the SDK HTTP boundary. The SDK owns cancellation,
//! decoding and retry classification, including partial streams and HTTP failures.
use super::{sdk_fixture, sequence_fixture};
use async_trait::async_trait;
use deepagent_core::Result;
use deepagent_models::{sdk::SdkRuntime, HttpTransport, TransportRequest};
use futures::StreamExt;
use reqwest_sdk::Response;
use std::{future::Future, io, ops::Deref, sync::Arc};

#[async_trait]
pub trait ModelScript: Send + Sync + 'static {
    async fn respond(self: Arc<Self>, request: TransportRequest) -> Result<Response>;
}

pub struct Scripted<T> {
    model: Arc<T>,
}

pub fn scripted<T: ModelScript>(model: T) -> Arc<Scripted<T>> {
    Arc::new(Scripted {
        model: Arc::new(model),
    })
}

impl<T> Deref for Scripted<T> {
    type Target = T;
    fn deref(&self) -> &T {
        &self.model
    }
}

impl<T: ModelScript> HttpTransport for Scripted<T> {
    fn sdk_runtime(&self) -> Result<SdkRuntime> {
        let model = self.model.clone();
        sdk_fixture::asynchronous(
            move |request| {
                let model = model.clone();
                Box::pin(async move {
                    assert_eq!(request.method(), "POST");
                    Ok(model
                        .respond(sdk_fixture::request(&request))
                        .await
                        .expect("kernel HTTP script"))
                })
            },
            Default::default(),
        )
    }
}

pub fn answer(events: &[String]) -> Result<Response> {
    Ok(sdk_fixture::sse(sequence_fixture::numbered(
        events.iter().cloned(),
    )))
}

pub fn failure(status: u16, code: &str, message: &str) -> Result<Response> {
    Ok(http::Response::builder()
        .status(status)
        .header("content-type", "application/json")
        .body(serde_json::json!({"error":{"message":message,"type":code,"code":code}}).to_string())
        .unwrap()
        .into())
}

fn chunk(events: Vec<String>) -> String {
    events
        .into_iter()
        .map(|event| format!("data: {event}\n\n"))
        .collect()
}

/// Keep the wire payload unmodified for sequence/terminal rejection tests.
pub fn split_stream(
    prefix: Vec<String>,
    tail: impl Future<Output = io::Result<Vec<String>>> + Send + 'static,
) -> Result<Response> {
    let body = futures::stream::once(async move { Ok(chunk(prefix)) })
        .chain(futures::stream::once(async move { tail.await.map(chunk) }));
    Ok(http::Response::builder()
        .status(200)
        .header("content-type", "text/event-stream")
        .body(reqwest_sdk::Body::wrap_stream(body))
        .unwrap()
        .into())
}
