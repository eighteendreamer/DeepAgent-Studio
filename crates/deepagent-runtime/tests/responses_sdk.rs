//! The existing runtime consumes the SDK Responses path without another run/event store.
#[path = "../../deepagent-models/tests/support/responses_events.rs"]
mod wire;
use deepagent_models::{ResponseItem, ToolSchema};
use deepagent_runtime::{Agent, AgentDecision, ModelAgent, ToolAttemptController};
use deepagent_tools::ToolInvocation;
use serde_json::json;
use std::sync::Arc;
use wire::*;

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
        self.aborts += 1;
        self.prepared.clear();
    }
}
#[tokio::test]
async fn sdk_text_reasoning_and_usage_reach_the_existing_agent_decision() {
    let reasoning = json!({"type":"reasoning","id":"r","summary":[],"content":[{"type":"reasoning_text","text":"thinking"}],"encrypted_content":"opaque"});
    let client = Arc::new(client(vec![
        delta(0, 1, "m", "answer"),
        envelope("completed", 1, vec![reasoning, message("m", "answer")]),
    ]));
    let mut agent = ModelAgent::new(client, "fixture-model", "system", "synthetic", vec![])
        .with_max_model_attempts(1);
    let decision = agent.think(0, &[]).await.unwrap();
    let AgentDecision::CompleteItems { items, .. } = decision else {
        panic!("expected native completion")
    };
    assert!(
        matches!(&items[0],ResponseItem::Reasoning{responses_replay:Some(replay),..}if replay.encrypted_content.as_deref()==Some("opaque"))
    );
    let usage = agent.cumulative_usage().unwrap();
    assert_eq!(usage.billed_prompt_tokens, 9);
    assert_eq!(usage.completion_tokens, 2);
    assert_eq!(agent.take_pending_raw_usage().len(), 1);
}
#[tokio::test]
async fn sdk_tool_call_commits_through_the_existing_attempt_controller() {
    let call = json!({"type":"function_call","id":"f","call_id":"c","name":"read_file","arguments":"{\"path\":\"a\"}"});
    let client = Arc::new(client(vec![
        item("added", 0, 0, call.clone()),
        item("done", 1, 0, call.clone()),
        envelope("completed", 2, vec![call]),
    ]));
    let mut agent = ModelAgent::new(
        client,
        "fixture-model",
        "system",
        "synthetic",
        vec![ToolSchema::function(
            "read_file",
            "read",
            json!({"type":"object"}),
        )],
    )
    .with_max_model_attempts(1);
    let mut attempts = Attempts::default();
    let decision = agent
        .think_streaming_cancelled(0, &[], None, Some(&mut attempts))
        .await
        .unwrap();
    assert!(matches!(
        decision,
        AgentDecision::CallTool(_) | AgentDecision::CallTools(_)
    ));
    assert_eq!(attempts.commits, 1);
    assert_eq!(attempts.aborts, 0);
    assert_eq!(attempts.prepared.len(), 1);
    assert_eq!(attempts.prepared[0].name, "read_file");
}
#[tokio::test]
async fn sdk_failed_turn_keeps_paid_usage_and_aborts_tool_preparation() {
    let call =
        json!({"type":"function_call","id":"f","call_id":"c","name":"read_file","arguments":"{}"});
    let client = Arc::new(client(vec![
        item("added", 0, 0, call.clone()),
        item("done", 1, 0, call),
        envelope("failed", 2, vec![]),
    ]));
    let mut agent = ModelAgent::new(
        client,
        "fixture-model",
        "system",
        "synthetic",
        vec![ToolSchema::function(
            "read_file",
            "read",
            json!({"type":"object"}),
        )],
    )
    .with_max_model_attempts(1);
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
async fn sdk_unknown_event_is_not_retried_or_turned_into_a_complete_decision() {
    let client = Arc::new(client(vec![
        json!({"type":"response.unknown","sequence_number":0}),
        envelope("completed", 1, vec![message("m", "answer")]),
    ]));
    let mut agent = ModelAgent::new(client, "fixture-model", "system", "synthetic", vec![]);
    let error = tokio::time::timeout(std::time::Duration::from_secs(2), agent.think(0, &[]))
        .await
        .unwrap()
        .unwrap_err();
    assert!(!deepagent_models::classify_model_error(&error).retryable());
    assert!(agent.cumulative_usage().is_none());
}

#[tokio::test]
async fn sdk_eof_retry_uses_existing_draft_reset_and_attempt_abort() {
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
    let call =
        json!({"type":"function_call","id":"f","call_id":"c","name":"read_file","arguments":""});
    let client = Arc::new(client(vec![
        item("added", 0, 0, call),
        json!({"type":"response.function_call_arguments.delta","sequence_number":1,"output_index":0,"item_id":"f","delta":"{}"}),
        json!({"type":"response.function_call_arguments.done","sequence_number":2,"output_index":0,"item_id":"f","arguments":"{}"}),
    ]));
    let mut agent = ModelAgent::new(
        client,
        "fixture-model",
        "system",
        "synthetic",
        vec![ToolSchema::function(
            "read_file",
            "read",
            json!({"type":"object"}),
        )],
    )
    .with_max_model_attempts(2)
    .with_events(events.clone());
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
    assert!(agent.cumulative_usage().is_none());
}
