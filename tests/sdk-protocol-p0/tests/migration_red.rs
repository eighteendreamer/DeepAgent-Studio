//! Opt-in desired-behavior baselines. They must fail before P2/P3 migrate production.
//! No should_panic: a future green result must mean the actual gap was fixed.
#[allow(dead_code)]
mod support;

use std::sync::Arc;

use deepagent_core::message::Message;
use deepagent_models::{ModelClient, ModelConfig, ReqwestTransport, ResponseRequest, WireMode};
use serde_json::json;
use support::{Fixture, Reply};

#[tokio::test]
#[ignore = "P3: production still accepts malformed Chat via handwritten fallback"]
async fn production_must_reject_chat_envelope_rejected_by_sdk() {
    let data = b"data: {\"choices\":[{\"index\":0,\"delta\":{\"content\":\"invalid envelope\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]\n\n";
    let fixture = Fixture::start(Reply::sse(data.to_vec())).await;
    let mut config =
        ModelConfig::deepseek("p0-synthetic-key").with_wire_mode(WireMode::ChatCompletions);
    config.base_url = fixture.url.clone();
    let transport = ReqwestTransport::with_client_builder(reqwest12_client()).unwrap();
    let client = ModelClient::new(Arc::new(transport), config).with_sdk_runtime(
        deepagent_models::sdk::SdkRuntime::new(
            reqwest::Client::builder().no_proxy(),
            Default::default(),
        )
        .unwrap(),
    );
    let result = client
        .stream_response(ResponseRequest::new(
            "p0-synthetic-model",
            vec![Message::user("synthetic")],
        ))
        .await;
    assert_eq!(fixture.requests().len(), 1);
    assert!(
        result.is_err(),
        "P0 gap: malformed Chat accepted as a successful response"
    );
}

// Reuse the production fixture's configured 0.12 transport builder; this path keeps
// test-only SDK 0.13 separate from the production HTTP dependency.
fn reqwest12_client() -> reqwest12::ClientBuilder {
    reqwest12::Client::builder()
        .no_proxy()
        .redirect(reqwest12::redirect::Policy::none())
}

#[tokio::test]
async fn production_must_report_unknown_responses_instead_of_silent_success() {
    let mut data = support::sse(
        "response.p0_unknown",
        json!({"type":"response.p0_unknown","sequence_number":0}),
    );
    data.extend(support::sse("response.completed", json!({"type":"response.completed","sequence_number":1,"response":{
        "id":"p0","object":"response","created_at":1,"model":"p0-synthetic-model","status":"completed",
        "output":[{"type":"message","id":"p0-item","status":"completed","role":"assistant","content":[{"type":"output_text","text":"synthetic","annotations":[]}]}]
    }})));
    let fixture = Fixture::start(Reply::sse(data)).await;
    let mut config = ModelConfig::deepseek("p0-synthetic-key");
    config.base_url = fixture.url.clone();
    let client = ModelClient::new(
        Arc::new(ReqwestTransport::with_client_builder(reqwest12_client()).unwrap()),
        config,
    )
    .with_sdk_runtime(
        deepagent_models::sdk::SdkRuntime::new(
            reqwest::Client::builder().no_proxy(),
            Default::default(),
        )
        .unwrap(),
    );
    let result = client
        .stream_response(ResponseRequest::new(
            "p0-synthetic-model",
            vec![Message::user("synthetic")],
        ))
        .await;
    assert_eq!(fixture.requests().len(), 1);
    assert!(
        result.is_err(),
        "P0 gap: unknown event silently discarded before successful terminal"
    );
}
