//! Chat SDK projection keeps the existing agent retry, accounting and tool-attempt owners.
use deepagent_models::{MockTransport, ModelClient, ModelConfig, ToolSchema, WireMode};
use deepagent_runtime::{Agent, AgentDecision, ModelAgent, ToolAttemptController};
use deepagent_tools::ToolInvocation;
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Default)]
struct Attempts {
    prepared: Vec<ToolInvocation>,
    commits: usize,
    aborts: usize,
}
impl ToolAttemptController for Attempts {
    fn begin(&mut self, _: usize) {
        self.prepared.clear();
    }
    fn prepare(&mut self, call: ToolInvocation) {
        self.prepared.push(call);
    }
    fn commit(&mut self, _: usize) {
        self.commits += 1;
    }
    fn abort(&mut self, _: usize, _: &str) {
        self.prepared.clear();
        self.aborts += 1;
    }
}
fn chunk(delta: Value, reason: Value) -> String {
    json!({"id":"chat-runtime","created":1,"object":"chat.completion.chunk","model":"fixture",
        "choices":[{"index":0,"delta":delta,"finish_reason":reason}]})
    .to_string()
}
fn usage() -> String {
    json!({"id":"chat-runtime","created":1,"object":"chat.completion.chunk","model":"fixture","choices":[],
    "usage":{"prompt_tokens":9,"completion_tokens":2,"total_tokens":11,"prompt_cache_hit_tokens":4,"prompt_cache_miss_tokens":5}}).to_string()
}
fn agent(events: Vec<String>) -> ModelAgent {
    let client = ModelClient::new(
        Arc::new(MockTransport::new(events)),
        ModelConfig::deepseek("synthetic").with_wire_mode(WireMode::ChatCompletions),
    );
    ModelAgent::new(
        Arc::new(client),
        "fixture",
        "system",
        "synthetic",
        vec![ToolSchema::function(
            "read_file",
            "Read",
            json!({"type":"object"}),
        )],
    )
    .with_max_model_attempts(1)
}
#[tokio::test]
async fn sdk_chat_text_and_paid_usage_reach_the_existing_agent() {
    let mut agent = agent(vec![
        chunk(
            json!({"content":"answer","reasoning_content":"thought"}),
            json!("stop"),
        ),
        usage(),
        "[DONE]".into(),
    ]);
    assert!(matches!(
        agent.think(0, &[]).await.unwrap(),
        AgentDecision::CompleteItems { .. }
    ));
    assert_eq!(agent.cumulative_usage().unwrap().billed_prompt_tokens, 9);
    assert_eq!(agent.take_pending_raw_usage().len(), 1);
}
#[tokio::test]
async fn sdk_chat_tools_commit_once_after_done_through_existing_attempts() {
    let mut agent = agent(vec![
        chunk(
            json!({"tool_calls":[{"index":0,"id":"call-runtime","type":"function","function":{"name":"read_file","arguments":"{}"}}]}),
            json!("tool_calls"),
        ),
        usage(),
        "[DONE]".into(),
    ]);
    let mut attempts = Attempts::default();
    agent
        .think_streaming_cancelled(0, &[], None, Some(&mut attempts))
        .await
        .unwrap();
    assert_eq!(attempts.commits, 1);
    assert_eq!(attempts.aborts, 0);
    assert_eq!(attempts.prepared.len(), 1);
}
#[tokio::test]
async fn sdk_chat_eof_keeps_paid_usage_and_aborts_uncommitted_tools() {
    let mut agent = agent(vec![
        chunk(
            json!({"tool_calls":[{"index":0,"id":"call-runtime","type":"function","function":{"name":"read_file","arguments":"{}"}}]}),
            json!("tool_calls"),
        ),
        usage(),
    ]);
    let mut attempts = Attempts::default();
    assert!(agent
        .think_streaming_cancelled(0, &[], None, Some(&mut attempts))
        .await
        .is_err());
    assert_eq!(attempts.commits, 0);
    assert_eq!(attempts.aborts, 1);
    assert!(attempts.prepared.is_empty());
    assert_eq!(agent.cumulative_usage().unwrap().billed_prompt_tokens, 9);
    assert_eq!(agent.take_pending_raw_usage().len(), 1);
}

#[tokio::test]
async fn sdk_chat_eof_retry_uses_existing_draft_reset_and_attempt_abort() {
    use deepagent_runtime::{RuntimeEvent, RuntimeEventSink};
    use std::sync::Mutex;
    #[derive(Default)]
    struct Events(Mutex<Vec<RuntimeEvent>>);
    impl RuntimeEventSink for Events {
        fn emit(&self, event: RuntimeEvent) {
            self.0.lock().unwrap().push(event);
        }
    }
    let events = Arc::new(Events::default());
    let mut agent=agent(vec![chunk(json!({"tool_calls":[{"index":0,"id":"draft","type":"function","function":{"name":"read_file","arguments":"{"}}]}),Value::Null)])
        .with_max_model_attempts(2).with_events(events.clone());
    let mut attempts = Attempts::default();
    assert!(tokio::time::timeout(
        std::time::Duration::from_secs(4),
        agent.think_streaming_cancelled(0, &[], None, Some(&mut attempts))
    )
    .await
    .unwrap()
    .is_err());
    assert_eq!(attempts.commits, 0);
    assert_eq!(attempts.aborts, 2);
    assert!(attempts.prepared.is_empty());
    assert!(events
        .0
        .lock()
        .unwrap()
        .iter()
        .any(|event| matches!(event, RuntimeEvent::ModelAttemptReset { .. })));
}

#[tokio::test]
async fn sdk_chat_malformed_envelope_is_not_retried_as_a_transport_failure() {
    let mut agent = agent(vec![
        json!({"choices":[{"delta":{"content":"untrusted"},"finish_reason":"stop"}]}).to_string(),
        "[DONE]".into(),
    ])
    .with_max_model_attempts(2);
    let mut attempts = Attempts::default();
    let error = agent
        .think_streaming_cancelled(0, &[], None, Some(&mut attempts))
        .await
        .unwrap_err();
    assert!(!deepagent_models::classify_model_error(&error).retryable());
    assert_eq!(attempts.aborts, 1);
    assert_eq!(attempts.commits, 0);
    assert!(agent.cumulative_usage().is_none());
}
