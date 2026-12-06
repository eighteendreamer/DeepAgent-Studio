//! Audit that a Responses terminal event carries a valid provider response.

#[path = "support/sequence.rs"]
pub mod sequence_fixture;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use deepagent_core::error::Result;
use deepagent_core::message::Message;
use deepagent_models::transport::{EventSink, HttpTransport, TransportRequest};
use deepagent_models::{ModelClient, ModelConfig, ResponseRequest};

#[derive(Default)]
struct RecordingTransport {
    requests: Arc<Mutex<Vec<serde_json::Value>>>,
}

#[async_trait]
impl HttpTransport for RecordingTransport {
    fn sdk_runtime(&self) -> Result<deepagent_models::sdk::SdkRuntime> {
        let requests = self.requests.clone();
        sdk_capture::runtime(
            vec![
                serde_json::json!({"type":"response.completed","sequence_number":0,"response":{}})
                    .to_string(),
            ],
            move |r| requests.lock().unwrap().push(sdk_capture::body(r)),
        )
    }

    async fn stream(&self, request: TransportRequest, sink: &mut dyn EventSink) -> Result<()> {
        let sink: &mut dyn EventSink = &mut sequence_fixture::sink(sink);
        self.requests
            .lock()
            .unwrap()
            .push(serde_json::from_str(&request.body)?);
        for event in [
            r#"{"type":"response.output_text.delta","delta":"offline"}"#,
            r#"{"type":"response.completed","response":{}}"#,
        ] {
            if sink.on_event(event)? {
                break;
            }
        }
        Ok(())
    }
}

#[tokio::test]
async fn audit_completed_event_without_required_response_fields_is_rejected() {
    let transport = Arc::new(RecordingTransport::default());
    let client = ModelClient::new(
        transport.clone(),
        ModelConfig::deepseek("offline-audit-placeholder"),
    );

    let result = client
        .stream_response(ResponseRequest::new(
            "deepseek-flash",
            vec![Message::user("offline terminal contract audit")],
        ))
        .await;
    let requests = transport.requests.lock().unwrap();
    eprintln!(
        "Responses terminal contract audit: error={} transport_calls={} result={result:?}",
        result.is_err(),
        requests.len()
    );

    assert!(
        result.is_err(),
        "response.completed without required response.id/status must be rejected"
    );
}

#[path = "support/sdk_capture.rs"]
mod sdk_capture;
