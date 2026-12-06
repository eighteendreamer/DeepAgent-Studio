//! Explicit SDK-shape producer for historical synthetic Responses fixtures.
//! Never used by a production parser/transport or raw sequence-negative tests.
//! Existing sequence fields (including null/invalid values) are never repaired.
#![allow(dead_code)]
use deepagent_core::error::Result;
use deepagent_models::transport::EventSink;
use deepagent_models::{DeltaObserver, MockTransport, Response, ResponseAccumulator};
use serde_json::Value;

#[derive(Default)]
pub struct FixtureSequence {
    chat_id: Option<String>,
    chat_model: Option<String>,
    next: u64,
    indexes: std::collections::BTreeMap<String, u64>,
    calls: std::collections::BTreeMap<String, String>,
}

impl FixtureSequence {
    pub fn event(&mut self, text: &str) -> String {
        let Ok(mut event) = serde_json::from_str::<Value>(text) else {
            return text.to_owned();
        };
        if event.get("choices").is_some() {
            if event.get("id").is_none() {
                event["id"] = self
                    .chat_id
                    .clone()
                    .unwrap_or_else(|| "fixture-chat".into())
                    .into();
            }
            if event.get("model").is_none() {
                event["model"] = self
                    .chat_model
                    .clone()
                    .unwrap_or_else(|| "fixture-model".into())
                    .into();
            }
            fixture_chat(&mut event);
            return event.to_string();
        }
        if !event
            .get("type")
            .and_then(Value::as_str)
            .is_some_and(|kind| kind.starts_with("response."))
        {
            return text.to_owned();
        }
        if event.get("sequence_number").is_none() {
            event["sequence_number"] = self.next.into();
        }
        if let Some(sequence) = event["sequence_number"].as_u64() {
            self.next = sequence.saturating_add(1);
        }
        self.sdk_fixture(&mut event);
        event.to_string()
    }
    /// Upgrade historical *test producers* to the SDK contract. Explicit values and
    /// malformed call identities are never repaired. Production has no such adapter.
    fn sdk_fixture(&mut self, event: &mut Value) {
        let kind = event["type"].as_str().unwrap_or_default().to_owned();
        let complete = kind == "response.output_item.done";
        if let Some(item) = event.get_mut("item") {
            fixture_item(item, complete);
        }
        if kind.starts_with("response.output_item.") {
            let item = &event["item"];
            let key = item["id"]
                .as_str()
                .or(item["call_id"].as_str())
                .unwrap_or("fixture-unidentified")
                .to_owned();
            let next = self.indexes.len() as u64;
            let index = *self.indexes.entry(key.clone()).or_insert(next);
            if event.get("output_index").is_none() {
                event["output_index"] = index.into();
            }
            if let Some(call) = event["item"]["call_id"].as_str() {
                self.calls.insert(call.into(), key);
            }
        }
        if kind.ends_with(".delta") || kind.ends_with(".done") {
            let text = kind.starts_with("response.output_text.")
                || kind.starts_with("response.reasoning_text.");
            let tool = kind.starts_with("response.function_call_arguments.")
                || kind.starts_with("response.custom_tool_call_input.");
            if text || tool {
                if event.get("item_id").is_none() {
                    let key = event["call_id"]
                        .as_str()
                        .and_then(|id| self.calls.get(id))
                        .cloned()
                        .unwrap_or_else(|| {
                            if kind.contains("reasoning_text") {
                                "fixture-reasoning".into()
                            } else {
                                "fixture-message".into()
                            }
                        });
                    event["item_id"] = key.into();
                }
                let key = event["item_id"].as_str().unwrap_or_default().to_owned();
                let next = self.indexes.len() as u64;
                let index = *self.indexes.entry(key).or_insert(next);
                if event.get("output_index").is_none() {
                    event["output_index"] = index.into();
                }
                if text && event.get("content_index").is_none() {
                    event["content_index"] = 0.into();
                }
            }
        }
        if let Some(response) = event.get_mut("response").and_then(Value::as_object_mut) {
            response.entry("object").or_insert("response".into());
            response.entry("created_at").or_insert(1.into());
            response.entry("model").or_insert("deepseek-flash".into());
            response.entry("id").or_insert("fixture-response".into());
            response.entry("output").or_insert(Value::Array(vec![]));
            response
                .entry("status")
                .or_insert(kind.rsplit('.').next().unwrap_or("in_progress").into());
            if let Some(items) = response.get_mut("output").and_then(Value::as_array_mut) {
                for item in items {
                    fixture_item(item, true);
                }
            }
            if let Some(usage) = response.get_mut("usage").and_then(Value::as_object_mut) {
                usage
                    .entry("input_tokens_details")
                    .or_insert(serde_json::json!({"cached_tokens":0}));
                usage
                    .entry("output_tokens_details")
                    .or_insert(serde_json::json!({"reasoning_tokens":0}));
                usage.entry("input_tokens").or_insert(0.into());
                usage.entry("output_tokens").or_insert(0.into());
                usage.entry("total_tokens").or_insert(0.into());
            }
        }
    }
}

/// Historical positive fixture producer only; never used for schema-negative tests.
pub fn fixture_chat(event: &mut Value) {
    let Some(map) = event.as_object_mut() else {
        return;
    };
    map.entry("id").or_insert("fixture-chat".into());
    map.entry("model").or_insert("fixture-model".into());
    map.entry("created").or_insert(1.into());
    map.entry("object")
        .or_insert("chat.completion.chunk".into());
    if let Some(choices) = map.get_mut("choices").and_then(Value::as_array_mut) {
        for (index, choice) in choices.iter_mut().enumerate() {
            if let Some(choice) = choice.as_object_mut() {
                choice.entry("index").or_insert(index.into());
            }
        }
    }
    if let Some(usage) = map.get_mut("usage").and_then(Value::as_object_mut) {
        if let (Some(prompt), Some(completion)) = (
            usage.get("prompt_tokens").and_then(Value::as_u64),
            usage.get("completion_tokens").and_then(Value::as_u64),
        ) {
            usage
                .entry("total_tokens")
                .or_insert((prompt + completion).into());
        }
    }
}

fn fixture_item(item: &mut Value, complete: bool) {
    let kind = item["type"].as_str().unwrap_or_default().to_owned();
    let Some(map) = item.as_object_mut() else {
        return;
    };
    if kind == "message" {
        map.entry("id").or_insert("fixture-message".into());
        map.entry("status")
            .or_insert(if complete { "completed" } else { "in_progress" }.into());
        if let Some(parts) = map.get_mut("content").and_then(Value::as_array_mut) {
            for part in parts {
                if part["type"] == "output_text" {
                    if let Some(p) = part.as_object_mut() {
                        p.entry("annotations").or_insert(serde_json::json!([]));
                    }
                }
            }
        }
    }
    if kind == "reasoning" {
        map.entry("summary").or_insert(serde_json::json!([]));
    }
}

pub fn numbered(events: impl IntoIterator<Item = String>) -> Vec<String> {
    let events: Vec<_> = events.into_iter().collect();
    let mut sequence = FixtureSequence::default();
    for event in &events {
        if let Ok(event) = serde_json::from_str::<Value>(event) {
            if event.get("choices").is_some() {
                sequence.chat_id = sequence
                    .chat_id
                    .or_else(|| event["id"].as_str().map(str::to_owned));
                sequence.chat_model = sequence
                    .chat_model
                    .or_else(|| event["model"].as_str().map(str::to_owned));
            }
        }
    }
    events
        .into_iter()
        .map(|event| sequence.event(&event))
        .collect()
}

pub fn numbered_mock(mut transport: MockTransport) -> MockTransport {
    transport.events = numbered(transport.events);
    transport
}

pub fn mock(events: impl IntoIterator<Item = String>) -> MockTransport {
    numbered_mock(MockTransport::new(events))
}

pub fn sink(sink: &mut dyn EventSink) -> impl EventSink + '_ {
    let mut sequence = FixtureSequence::default();
    move |event: &str| sink.on_event(&sequence.event(event))
}

/// An explicitly selected fixture producer in front of the real accumulator.
/// This supplies missing SDK fixture metadata; all parsing and finish/error
/// behavior remains the production ResponseAccumulator's implementation.
#[derive(Default)]
pub struct NumberedAccumulator {
    inner: ResponseAccumulator,
    sequence: FixtureSequence,
}

impl NumberedAccumulator {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_sse_data_observed(
        &mut self,
        data: &str,
        observer: &mut dyn DeltaObserver,
    ) -> Result<bool> {
        self.inner
            .push_sse_data_observed(&self.sequence.event(data), observer)
    }

    pub fn finish(self) -> Result<Response> {
        self.inner.finish()
    }
}
