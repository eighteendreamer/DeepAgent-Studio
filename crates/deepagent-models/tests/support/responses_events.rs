//! Explicit, complete SDK fixtures. Negative tests mutate these, never repair provider input.
#![allow(dead_code)]
use deepagent_models::{
    DeltaObserver, MockTransport, ModelClient, ModelConfig, ModelStreamEvent, Response,
    ResponseAccumulator, ResponseRequest,
};
use serde_json::{json, Value};
use std::sync::Arc;

pub fn message(id: &str, text: &str) -> Value {
    json!({"type":"message","id":id,"role":"assistant","status":"completed","content":[{"type":"output_text","text":text,"annotations":[]}]})
}
pub fn envelope(kind: &str, seq: u64, output: Vec<Value>) -> Value {
    json!({"type":format!("response.{kind}"),"sequence_number":seq,"response":{
        "id":"fixture-response","model":"fixture-model","object":"response","created_at":1,"status":if kind=="created"{"in_progress"}else{kind},"output":output,
        "usage":{"input_tokens":9,"output_tokens":2,"total_tokens":11,"input_tokens_details":{"cached_tokens":4},"output_tokens_details":{"reasoning_tokens":1}},
        "incomplete_details":if kind=="incomplete"{json!({"reason":"max_output_tokens"})}else{Value::Null},
        "error":if kind=="failed"{json!({"code":"server_error","message":"synthetic failure"})}else{Value::Null}
    }})
}
pub fn delta(seq: u64, index: u32, id: &str, text: &str) -> Value {
    json!({"type":"response.output_text.delta","sequence_number":seq,"output_index":index,"content_index":0,"item_id":id,"delta":text})
}
pub fn item(kind: &str, seq: u64, index: u32, item: Value) -> Value {
    json!({"type":format!("response.output_item.{kind}"),"sequence_number":seq,"output_index":index,"item":item})
}
#[derive(Default)]
pub struct Seen(pub Vec<ModelStreamEvent>);
impl DeltaObserver for Seen {
    fn on_event(&mut self, event: ModelStreamEvent) {
        self.0.push(event);
    }
}
impl Seen {
    pub fn successes(&self) -> usize {
        self.0
            .iter()
            .filter(|e| matches!(e, ModelStreamEvent::Finished { .. }))
            .count()
    }
    pub fn usages(&self) -> usize {
        self.0
            .iter()
            .filter(|e| matches!(e, ModelStreamEvent::Usage { .. }))
            .count()
    }
    pub fn calls(&self) -> usize {
        self.0
            .iter()
            .filter(|e| matches!(e, ModelStreamEvent::ToolCallCompleted { .. }))
            .count()
    }
}
pub fn request() -> ResponseRequest {
    ResponseRequest::new(
        "fixture-model",
        vec![deepagent_core::message::Message::user("synthetic")],
    )
}
pub fn client(events: Vec<Value>) -> ModelClient {
    ModelClient::new(
        Arc::new(MockTransport::new(
            events.into_iter().map(|e| e.to_string()),
        )),
        ModelConfig::deepseek("fixture-secret"),
    )
}
pub fn assemble(events: Vec<Value>, seen: &mut Seen) -> deepagent_core::Result<Response> {
    let mut accumulator = ResponseAccumulator::new();
    for event in events {
        accumulator.push_sse_data_observed(&event.to_string(), seen)?;
    }
    accumulator.finish()
}
