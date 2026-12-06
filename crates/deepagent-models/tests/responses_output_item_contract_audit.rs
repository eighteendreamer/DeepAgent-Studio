//! Audit that Responses output message items retain their required role.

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
        sdk_capture::runtime(vec![serde_json::json!({"type":"response.output_item.done","sequence_number":0,"output_index":0,"item":{"type":"message","id":"m","status":"completed","content":[]}}).to_string()],move|r|requests.lock().unwrap().push(sdk_capture::body(r)))
    }

    async fn stream(&self, request: TransportRequest, sink: &mut dyn EventSink) -> Result<()> {
        self.requests
            .lock()
            .unwrap()
            .push(serde_json::from_str(&request.body)?);
        for event in [
            r#"{"type":"response.output_text.delta","sequence_number":0,"delta":"offline"}"#,
            r#"{"type":"response.output_item.done","sequence_number":1,"item":{"type":"message","content":[{"type":"output_text","text":"offline"}]}}"#,
            r#"{"type":"response.completed","sequence_number":2,"response":{"id":"resp-audit","object":"response","created_at":0,"status":"completed","model":"deepseek-flash","output":[]}}"#,
        ] {
            if sink.on_event(event)? {
                break;
            }
        }
        Ok(())
    }
}

#[tokio::test]
async fn audit_output_message_without_role_is_rejected() {
    let transport = Arc::new(RecordingTransport::default());
    let client = ModelClient::new(
        transport.clone(),
        ModelConfig::deepseek("offline-audit-placeholder"),
    );

    let result = client
        .stream_response(ResponseRequest::new(
            "deepseek-flash",
            vec![Message::user("offline output item contract audit")],
        ))
        .await;
    let requests = transport.requests.lock().unwrap();
    eprintln!(
        "Responses output item contract audit: error={} transport_calls={} result={result:?}",
        result.is_err(),
        requests.len()
    );

    assert!(
        result.is_err(),
        "message output items without the required assistant role must be rejected"
    );
}

#[path = "support/sdk_capture.rs"]
mod sdk_capture;
