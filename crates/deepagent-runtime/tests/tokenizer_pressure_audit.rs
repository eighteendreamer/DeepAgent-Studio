//! Check request-time pressure against version-pinned offline text counts.
//! The provider and compactor are deterministic seams; no real model is called.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use async_trait::async_trait;
use deepagent_context::ContextPolicy;
use deepagent_core::error::Result;
use deepagent_core::message::Message;
use deepagent_models::transport::{EventSink, HttpTransport, TransportRequest};
use deepagent_models::{
    CapabilitySource, ModelCapability, ModelClient, ModelConfig, ReasoningEffort,
};
use deepagent_runtime::agent::Agent;
use deepagent_runtime::model_agent::{
    CompactionTrigger, ModelAgent, ReactiveCompaction, ReactiveContextCompactor,
};
use serde_json::{json, Value};

#[path = "../../deepagent-models/tests/support/sdk_capture.rs"]
mod sdk_fixture;
#[path = "../../deepagent-models/tests/support/sequence.rs"]
mod sequence_fixture;

#[derive(Default)]
struct CountingCompactor(AtomicUsize);

#[async_trait]
impl ReactiveContextCompactor for CountingCompactor {
    async fn compact(
        &self,
        _messages: &[Message],
        trigger: CompactionTrigger,
    ) -> Result<Option<ReactiveCompaction>> {
        assert_eq!(trigger, CompactionTrigger::AutoCompactThreshold);
        self.0.fetch_add(1, Ordering::AcqRel);
        // Measure whether the gate was reached, without simulating an adopted
        // summary or its effectiveness. Returning None retains the real input.
        Ok(None)
    }
}

struct RecordingModel {
    calls: Arc<AtomicUsize>,
    expected_input: String,
    model: String,
}

#[async_trait]
impl HttpTransport for RecordingModel {
    fn sdk_runtime(&self) -> Result<deepagent_models::sdk::SdkRuntime> {
        let calls = self.calls.clone();
        let expected_input = self.expected_input.clone();
        let model = self.model.clone();
        sdk_fixture::routed(
            move |request| {
                assert_eq!(calls.fetch_add(1, Ordering::AcqRel), 0);
                let body = sdk_fixture::body(request);
                assert_eq!(body["model"], model);
                assert_eq!(body["max_output_tokens"], 8192);
                let user = body["input"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|item| item["role"] == "user")
                    .unwrap();
                assert_eq!(user["content"], expected_input);
                let item = json!({"type":"message","id":"audit-message","role":"assistant",
                    "status":"completed","content":[{"type":"output_text","text":"received","annotations":[]}]});
                sequence_fixture::numbered([
                    json!({"type":"response.created","response":{"id":"audit-response","object":"response","created_at":1,"model":model,"status":"in_progress","output":[]}}).to_string(),
                    json!({"type":"response.output_item.added","output_index":0,"item":{"type":"message","id":"audit-message","role":"assistant","status":"in_progress","content":[]}}).to_string(),
                    json!({"type":"response.output_item.done","output_index":0,"item":item}).to_string(),
                    json!({"type":"response.completed","response":{"id":"audit-response","object":"response","created_at":1,"model":model,"status":"completed","output":[item],"usage":{"input_tokens":1,"output_tokens":1,"total_tokens":2},"error":null,"incomplete_details":null}}).to_string(),
                ])
            },
            |_| {},
        )
    }

    async fn stream(&self, _: TransportRequest, _: &mut dyn EventSink) -> Result<()> {
        panic!("tokenizer pressure fixture must use SDK HTTP")
    }
}

async fn observe(sample: &Value, model: &str) -> (usize, usize) {
    let capability = ModelCapability {
        metering: Default::default(),
        input_modalities: None,
        effort: None,
        thinking: None,
        model_id: model.into(),
        context_window: 70_000,
        // A 56k Unicode sample fits the full window but exceeds this working budget.
        effective_context_window: Some(62_000),
        max_output_tokens: 8192,
        supports_tools: true,
        supports_thinking: true,
        supports_json_output: true,
        inline_thinking_tags: false,
        tool_protocol: None,
        capability_source: CapabilitySource::ProviderMetadata,
        fallback_reason: None,
    };
    let policy = ContextPolicy::for_capability(&capability, ReasoningEffort::None);
    let threshold = 62_000 - 8192;
    assert_eq!(policy.effective_context_window(), threshold);
    let mut config = ModelConfig::deepseek("offline-audit-placeholder");
    config.capabilities = vec![capability];
    config.defaults.max_output_tokens = Some(8192);
    let content = sample["text"]
        .as_str()
        .unwrap()
        .repeat(sample["repeat"].as_u64().unwrap() as usize);
    let compactor = Arc::new(CountingCompactor::default());
    let transport = Arc::new(RecordingModel {
        calls: Arc::new(AtomicUsize::new(0)),
        expected_input: content.clone(),
        model: model.into(),
    });
    let client = Arc::new(ModelClient::new(transport.clone(), config));
    let mut agent = ModelAgent::new(client, model, "system", &content, vec![])
        .with_reasoning_effort(ReasoningEffort::None)
        .with_context_policy(policy)
        .with_reactive_compactor(compactor.clone());
    let result = tokio::time::timeout(std::time::Duration::from_secs(5), agent.think(0, &[]))
        .await
        .expect("bounded offline model request");
    let calls = compactor.0.load(Ordering::Acquire);
    let dispatched = transport.calls.load(Ordering::Acquire);
    if calls == 0 {
        result.unwrap();
        assert_eq!(dispatched, 1);
    } else {
        assert!(result
            .unwrap_err()
            .to_string()
            .contains("context budget exceeded"));
        assert_eq!(dispatched, 0);
    }
    eprintln!("ModelAgent offline budget: sample={} offline_text={} budget={threshold} compactor_calls={calls} requests={dispatched}", sample["name"], sample["offline_tokens"]);
    (calls, threshold)
}

fn samples() -> Vec<Value> {
    let spec: Value = serde_json::from_str(include_str!(
        "../../deepagent-context/tests/fixtures/deepseek_tokenizer_samples.json"
    ))
    .unwrap();
    spec["samples"].as_array().unwrap().clone()
}

#[tokio::test]
async fn english_above_threshold_and_code_below_threshold_reach_the_expected_gate() {
    for sample in samples().into_iter().filter(|sample| {
        matches!(
            sample["name"].as_str(),
            Some("english_prose" | "rust_with_chinese_comments")
        )
    }) {
        for model in ["deepseek-v4-pro", "deepseek-flash"] {
            let (calls, threshold) = observe(&sample, model).await;
            assert_eq!(
                calls,
                usize::from(sample["offline_tokens"].as_u64().unwrap() > threshold as u64)
            );
        }
    }
}

#[tokio::test]
async fn audit_offline_over_threshold_unicode_reaches_pressure_before_dispatch() {
    let mut missed = Vec::new();
    for sample in samples().into_iter().filter(|sample| {
        matches!(
            sample["name"].as_str(),
            Some("chinese_prose" | "unicode_symbols")
        )
    }) {
        for model in ["deepseek-v4-pro", "deepseek-flash"] {
            let (calls, threshold) = observe(&sample, model).await;
            assert!(sample["offline_tokens"].as_u64().unwrap() > threshold as u64);
            if calls == 0 {
                missed.push(json!({"sample":sample["name"],"model":model}));
            }
        }
    }
    assert!(
        missed.is_empty(),
        "ModelAgent missed offline pressure: {missed:?}"
    );
}
