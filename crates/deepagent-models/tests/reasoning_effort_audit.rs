//! Audit the model-specific reasoning metadata at the Responses request seam.

#[cfg(test)]
#[path = "support/metadata.rs"]
mod metadata_fixture;

#[path = "support/sequence.rs"]
pub mod sequence_fixture;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use deepagent_core::error::Result;
use deepagent_core::message::Message;
use deepagent_models::transport::{EventSink, HttpTransport, TransportRequest};
use deepagent_models::{
    ModelClient, ModelConfig, ModelDiscovery, ReasoningEffort, ResponseDefaults, ResponseRequest,
    ToolSchema,
};

const CATALOG: &str = r#"{"object":"list","data":[{
  "id":"deepseek-effort-limited","object":"model","owned_by":"deepseek",
  "context_window":1048576,"max_output_tokens":393216,
  "output_modalities":["text"],
  "effort":{"supported_levels":["low"],"default_level":"low"},
  "api_capabilities":{}
}]}"#;

#[derive(Default)]
struct AuditTransport {
    requests: Arc<Mutex<Vec<serde_json::Value>>>,
}

#[async_trait]
impl HttpTransport for AuditTransport {
    fn sdk_runtime(&self) -> deepagent_core::Result<deepagent_models::sdk::SdkRuntime> {
        let requests = self.requests.clone();
        sdk_capture::routed_response(
            move |request| {
                if request.method() == reqwest_sdk::Method::GET {
                    assert_eq!(request.url().as_str(), "https://api.deepseek.com/models");
                    http::Response::builder()
                        .status(200)
                        .header("content-type", "application/json")
                        .body(CATALOG)
                        .unwrap()
                        .into()
                } else {
                    requests.lock().unwrap().push(sdk_capture::body(request));
                    sdk_capture::sse(sdk_capture::complete())
                }
            },
            |_| {},
            Default::default(),
        )
    }

    async fn get_json(&self, url: &str, _key: &str) -> Result<String> {
        let _ = (url, _key);
        panic!("discovery must use SDK HTTP")
    }

    async fn stream(&self, _: TransportRequest, _: &mut dyn EventSink) -> Result<()> {
        panic!("reasoning fixture must use SDK HTTP")
    }
}

#[tokio::test]
async fn audit_model_effort_metadata_constrains_responses_request() {
    let transport = Arc::new(AuditTransport::default());
    let catalog = ModelDiscovery::deepseek(transport.clone())
        .list_models("offline-audit-placeholder")
        .await
        .unwrap();
    let serialized_catalog = serde_json::to_value(&catalog).unwrap();
    let effort_metadata_retained = serialized_catalog[0].get("effort").is_some();
    let restored: Vec<deepagent_models::ModelInfo> =
        serde_json::from_value(serialized_catalog).unwrap();
    let config = crate::metadata_fixture::config("offline-audit-placeholder", &restored)
        .with_defaults(ResponseDefaults {
            reasoning_effort: Some(ReasoningEffort::High),
            ..ResponseDefaults::default()
        });
    let client = ModelClient::new(transport.clone(), config);
    let request = ResponseRequest::new(
        "deepseek-effort-limited",
        vec![Message::user("Reply briefly.")],
    );
    let error = client.stream_response(request).await.unwrap_err();

    let requests = transport.requests.lock().unwrap();
    let actual_effort = requests
        .first()
        .and_then(|request| request["reasoning"]["effort"].as_str());
    eprintln!(
        "model-effort audit: metadata_retained={effort_metadata_retained} advertised=[low] default=low wire_effort={actual_effort:?}"
    );
    assert!(effort_metadata_retained);
    assert!(requests.is_empty());
    assert!(
        actual_effort.is_none(),
        "unsupported effort must not reach transport"
    );
    assert!(error
        .to_string()
        .contains("does not support reasoning effort"));
}

#[tokio::test]
async fn model_effort_metadata_supplies_default_without_overriding_explicit_none() {
    let transport = Arc::new(AuditTransport::default());
    let catalog = ModelDiscovery::deepseek(transport.clone())
        .list_models("offline-audit-placeholder")
        .await
        .unwrap();
    let config = crate::metadata_fixture::config("offline-audit-placeholder", &catalog);
    let client = ModelClient::new(transport.clone(), config);
    let preview = client.prepare_response_request(ResponseRequest::new(
        "deepseek-effort-limited",
        vec![Message::user("preview")],
    ));
    assert_eq!(preview.reasoning_effort, Some(ReasoningEffort::Low));
    client
        .stream_response(ResponseRequest::new(
            "deepseek-effort-limited",
            vec![Message::user("default")],
        ))
        .await
        .unwrap();
    let request = requests(&transport)[0].clone();
    assert_eq!(request["reasoning"]["effort"], "low");

    let mut none = ResponseRequest::new("deepseek-effort-limited", vec![Message::user("none")]);
    none.reasoning_effort = Some(ReasoningEffort::None);
    client.stream_response(none).await.unwrap();
    assert_eq!(requests(&transport)[1]["reasoning"]["effort"], "none");
}

#[tokio::test]
async fn h157_every_responses_entry_rejects_unsupported_effort_before_transport() {
    let transport = Arc::new(AuditTransport::default());
    let catalog = ModelDiscovery::deepseek(transport.clone())
        .list_models("offline-audit-placeholder")
        .await
        .unwrap();
    let client = ModelClient::new(
        transport.clone(),
        crate::metadata_fixture::config("offline-audit-placeholder", &catalog),
    );
    for entry in 0..4 {
        let request =
            ResponseRequest::new("deepseek-effort-limited", vec![Message::user("offline")])
                .with_reasoning_effort(ReasoningEffort::High);
        // Projection must neither hide an invalid explicit value nor turn it
        // into the model's low default. Dispatch owns authoritative validation.
        let prepared = client.prepare_response_request(request);
        assert_eq!(prepared.reasoning_effort, Some(ReasoningEffort::High));
        let mut observer = deepagent_models::stream::NoopObserver;
        let cancel = Arc::new(AtomicBool::new(false));
        let result = match entry {
            0 => client.stream_response(prepared).await,
            1 => {
                client
                    .stream_response_observed(prepared, &mut observer)
                    .await
            }
            2 => client.stream_response_cancelled(prepared, cancel).await,
            3 => {
                client
                    .stream_response_observed_cancelled(prepared, &mut observer, cancel)
                    .await
            }
            _ => unreachable!(),
        };
        let error = result.unwrap_err();
        assert_eq!(
            deepagent_models::classify_model_error(&error),
            deepagent_models::ModelFailureKind::InvalidRequest,
        );
        assert!(error
            .to_string()
            .contains("does not support reasoning effort"));
    }
    assert!(requests(&transport).is_empty());
}

fn requests(transport: &Arc<AuditTransport>) -> Vec<serde_json::Value> {
    transport.requests.lock().unwrap().clone()
}

#[tokio::test]
async fn h157_model_defaults_override_only_implicit_compatibility_not_explicit_requests() {
    let transport = Arc::new(AuditTransport::default());
    let catalog = ModelDiscovery::deepseek(transport.clone())
        .list_models("offline-audit-placeholder")
        .await
        .unwrap();
    let config = crate::metadata_fixture::config("offline-audit-placeholder", &catalog)
        .with_defaults(ResponseDefaults {
            reasoning_effort: Some(ReasoningEffort::High),
            ..Default::default()
        })
        .with_model_reasoning_defaults(true);
    let client = ModelClient::new(transport.clone(), config);
    assert_eq!(client.configured_reasoning_effort(), None);
    let request = ResponseRequest::new("deepseek-effort-limited", vec![Message::user("default")]);
    client.stream_response(request.clone()).await.unwrap();
    assert_eq!(requests(&transport)[0]["reasoning"]["effort"], "low");
    let error = client
        .stream_response(request.with_reasoning_effort(ReasoningEffort::High))
        .await
        .unwrap_err();
    assert!(error
        .to_string()
        .contains("does not support reasoning effort"));
    assert_eq!(requests(&transport).len(), 1);
    let body = &requests(&transport)[0];
    assert!(body.get("prefer_model_reasoning_default").is_none());
}

#[tokio::test]
async fn audit_flash_thinking_mode_top_p_below_floor_reaches_wire_unchanged() {
    let transport = Arc::new(AuditTransport::default());
    let config =
        ModelConfig::deepseek("offline-audit-placeholder").with_defaults(ResponseDefaults {
            reasoning_effort: Some(ReasoningEffort::High),
            top_p: Some(0.2),
            ..ResponseDefaults::default()
        });
    let client = ModelClient::new(transport.clone(), config);
    client
        .stream_response(ResponseRequest::new(
            "deepseek-flash",
            vec![Message::user("Reply briefly.")],
        ))
        .await
        .unwrap();

    let requests = transport.requests.lock().unwrap();
    let wire_effort = requests[0]["reasoning"]["effort"].as_str();
    let wire_top_p = requests[0]["top_p"].as_f64();
    eprintln!(
        "flash top_p audit: wire_effort={wire_effort:?}, configured_top_p=0.2, wire_top_p={wire_top_p:?}, explicit_sampling_is_preserved"
    );
    assert_eq!(wire_effort, Some("high"));
    assert_eq!(
        wire_top_p,
        Some(0.2),
        "Responses SDK forwards explicit top_p without model-name normalization"
    );
}

#[tokio::test]
async fn responses_explicit_sampling_is_stable_across_model_effort_and_tool_names() {
    for model in ["deepseek-flash", "deepseek-v4-pro", "custom-model"] {
        for effort in [
            None,
            Some(ReasoningEffort::None),
            Some(ReasoningEffort::High),
        ] {
            for top_p in [0.2, 0.75, 0.99] {
                let transport = Arc::new(AuditTransport::default());
                let client = ModelClient::new(transport.clone(), ModelConfig::deepseek("fixture"));
                let mut request = ResponseRequest::new(model, vec![Message::user("synthetic")])
                    .with_top_p(top_p)
                    .with_tools(vec![ToolSchema::function(
                        "apply_patch",
                        "ordinary function",
                        serde_json::json!({"type":"object"}),
                    )]);
                request.reasoning_effort = effort;
                let evidence = client.response_sampling(&request).unwrap();
                assert_eq!(evidence.wire_top_p, Some(top_p));
                assert_eq!(
                    evidence.top_p_source,
                    Some(deepagent_models::sampling::ParameterSource::Request)
                );
                assert_eq!(
                    evidence.reason,
                    deepagent_models::SamplingReason::ExplicitParameters
                );
                assert_eq!(
                    client.prepare_response_request(request.clone()).top_p,
                    Some(top_p)
                );
                client.stream_response(request).await.unwrap();
                assert_eq!(
                    transport.requests.lock().unwrap()[0]["top_p"]
                        .as_f64()
                        .unwrap() as f32,
                    top_p
                );
            }
        }
    }
}
#[tokio::test]
async fn responses_sampling_omission_and_unsupported_tool_kind_are_explicit() {
    let transport = Arc::new(AuditTransport::default());
    let client = ModelClient::new(transport.clone(), ModelConfig::deepseek("fixture"));
    client
        .stream_response(ResponseRequest::new(
            "deepseek-v4-pro",
            vec![Message::user("synthetic")],
        ))
        .await
        .unwrap();
    assert!(transport.requests.lock().unwrap()[0].get("top_p").is_none());
    let mut tool = ToolSchema::function(
        "apply_patch",
        "not configured",
        serde_json::json!({"type":"object"}),
    );
    tool.kind = "file_search".into();
    assert!(client
        .stream_response(
            ResponseRequest::new("deepseek-v4-pro", vec![Message::user("synthetic")])
                .with_tools(vec![tool])
        )
        .await
        .is_err());
    assert_eq!(transport.requests.lock().unwrap().len(), 1);
}
#[path = "support/sdk_capture.rs"]
mod sdk_capture;
