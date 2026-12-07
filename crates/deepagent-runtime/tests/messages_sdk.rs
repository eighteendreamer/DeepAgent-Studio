//! Messages SDK feeds the existing agent's usage, retry and tool-attempt lifecycle.
#[allow(dead_code)]
#[path = "../../../tests/sdk-protocol-p0/tests/support/http_fixture.rs"]
mod fixture;
use deepagent_models::{
    HttpTransport, MockTransport, ModelClient, ModelConfig, ReqwestTransport, ToolSchema, WireMode,
};
use deepagent_runtime::{
    Agent, AgentDecision, ModelAgent, RuntimeEvent, RuntimeEventSink, ToolAttemptController,
};
use deepagent_tools::ToolInvocation;
use serde_json::json;
use std::sync::{Arc, Mutex};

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
fn events(tool: bool, done: bool) -> Vec<u8> {
    let mut events = vec![
        json!({"type":"message_start","message":{"id":"msg-runtime","type":"message","model":"fixture","role":"assistant","content":[],"stop_reason":null,"stop_sequence":null,"usage":{"input_tokens":5,"output_tokens":0,"cache_read_input_tokens":4}}}),
        json!({"type":"content_block_start","index":0,"content_block":if tool {json!({"type":"tool_use","id":"call-runtime","name":"read_file","input":{}})} else {json!({"type":"text","text":"answer"})}}),
        json!({"type":"content_block_stop","index":0}),
        json!({"type":"message_delta","delta":{"stop_reason":if tool {"tool_use"} else {"end_turn"}},"usage":{"output_tokens":2}}),
    ];
    if done {
        events.push(json!({"type":"message_stop"}));
    }
    events
        .into_iter()
        .map(|value| {
            format!(
                "event: {}\ndata: {value}\n\n",
                value["type"].as_str().unwrap()
            )
        })
        .collect::<String>()
        .into_bytes()
}
async fn agent(tool: bool, done: bool) -> (ModelAgent, fixture::Fixture) {
    let f = fixture::Fixture::start(fixture::Reply::sse(events(tool, done))).await;
    let mut config = ModelConfig::deepseek("synthetic").with_wire_mode(WireMode::Messages);
    config.base_url = f.url.clone();
    config.defaults.max_output_tokens = Some(128);
    let client = ModelClient::new(Arc::new(MockTransport::default()), config)
        .with_sdk_runtime(ReqwestTransport::new().sdk_runtime().unwrap());
    (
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
        .with_max_model_attempts(1),
        f,
    )
}
#[tokio::test]
async fn sdk_messages_text_and_usage_reach_the_existing_agent() {
    let (mut agent, f) = agent(false, true).await;
    assert!(matches!(
        agent.think(0, &[]).await.unwrap(),
        AgentDecision::CompleteItems { .. }
    ));
    assert_eq!(agent.cumulative_usage().unwrap().billed_prompt_tokens, 9);
    assert_eq!(agent.take_pending_raw_usage().len(), 1);
    assert_eq!(f.requests().len(), 1);
}
#[tokio::test]
async fn sdk_messages_tools_commit_once_after_terminal() {
    let (mut agent, f) = agent(true, true).await;
    let mut attempts = Attempts::default();
    agent
        .think_streaming_cancelled(0, &[], None, Some(&mut attempts))
        .await
        .unwrap();
    assert_eq!(
        (attempts.commits, attempts.aborts, attempts.prepared.len()),
        (1, 0, 1)
    );
    assert_eq!(f.requests().len(), 1);
}
#[tokio::test]
async fn sdk_messages_truncation_retains_billing_and_aborts_tools() {
    let (mut agent, f) = agent(true, false).await;
    let mut attempts = Attempts::default();
    assert!(agent
        .think_streaming_cancelled(0, &[], None, Some(&mut attempts))
        .await
        .is_err());
    assert_eq!(
        (attempts.commits, attempts.aborts, attempts.prepared.len()),
        (0, 1, 0)
    );
    assert_eq!(agent.cumulative_usage().unwrap().billed_prompt_tokens, 9);
    assert_eq!(agent.take_pending_raw_usage().len(), 1);
    assert_eq!(f.requests().len(), 1);
}
#[tokio::test]
async fn sdk_messages_retry_uses_existing_reset_and_attempt_abort() {
    #[derive(Default)]
    struct Events(Mutex<Vec<RuntimeEvent>>);
    impl RuntimeEventSink for Events {
        fn emit(&self, event: RuntimeEvent) {
            self.0.lock().unwrap().push(event);
        }
    }
    let (agent, f) = agent(true, false).await;
    let events = Arc::new(Events::default());
    let mut agent = agent.with_max_model_attempts(2).with_events(events.clone());
    let mut attempts = Attempts::default();
    assert!(agent
        .think_streaming_cancelled(0, &[], None, Some(&mut attempts))
        .await
        .is_err());
    assert_eq!(
        (attempts.commits, attempts.aborts, attempts.prepared.len()),
        (0, 2, 0)
    );
    assert_eq!(f.requests().len(), 2);
    assert!(events
        .0
        .lock()
        .unwrap()
        .iter()
        .any(|event| matches!(event, RuntimeEvent::ModelAttemptReset { .. })));
}
