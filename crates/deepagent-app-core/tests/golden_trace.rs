//! Phase G acceptance tooling: golden-trace comparison and terminal-state
//! invariants over the durable `run_events` stream.
//!
//! The golden trace records the ORDER AND SHAPE of kernel events (event
//! types + phases), not volatile payloads (ids, timestamps, token counts), so
//! it is stable across machines and model wording changes while still
//! catching state-machine regressions — a lightweight version of Claude
//! Code's trace replay.
//!
//! The invariant checker enforces the plan's hard criteria on ANY finished
//! run: exactly one terminal event, no orphan tool call/result pairing, no
//! running subagent left behind, and gapless event sequences.

#[cfg(test)]
#[path = "support/model_registry.rs"]
mod registry_fixture;

#[path = "../../deepagent-models/tests/support/sdk_capture.rs"]
mod sdk_fixture;
#[path = "../../deepagent-models/tests/support/sequence.rs"]
pub mod sequence_fixture;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use deepagent_app_core::{AppService, ChatService, MemorySecretStore, SettingsService};
use deepagent_core::error::Result;
use deepagent_core::event::EventPayload;
use deepagent_models::transport::{EventSink, HttpTransport, MockTransport, TransportRequest};
use deepagent_persistence::event_store::EventStore;
use deepagent_persistence::run_store::{RunStore, StoredRunEvent};
use deepagent_persistence::Database;

// ---- golden trace ----------------------------------------------------------

/// Project one stored event into its stable golden form: `phase:event_type`.
/// Delta batches collapse into a single marker because chunk boundaries are
/// timing-dependent.
fn golden_line(event: &StoredRunEvent) -> String {
    let event_type = match event.event_type.as_str() {
        "content_delta_batch" | "reasoning_delta_batch" => "model_output",
        other => other,
    };
    format!("{}:{}", event.phase, event_type)
}

/// Render a run's golden trace, collapsing consecutive duplicate lines
/// (repeated model_output batches).
fn golden_trace(events: &[StoredRunEvent]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for event in events {
        let line = golden_line(event);
        if out.last() != Some(&line) {
            out.push(line);
        }
    }
    out
}

// ---- terminal invariants ----------------------------------------------------

/// Assert the plan's hard terminal invariants over a finished run's events.
fn assert_terminal_invariants(chat: &ChatService, run_id: &str) {
    let events = chat.run_events(run_id, None).unwrap();
    assert!(!events.is_empty(), "run {run_id} recorded no events");

    // 1. Gapless, monotonically increasing sequences.
    for (index, event) in events.iter().enumerate() {
        assert_eq!(
            event.sequence, index as u64,
            "run {run_id} event sequence has a gap at {index}"
        );
    }

    // 2. Exactly one outcome, followed by one durable file-projection ack.
    // The ack is ledger metadata, not another terminal outcome. Keep both
    // visible to replay clients, with their original gapless sequences.
    let terminals: Vec<&StoredRunEvent> = events
        .iter()
        .filter(|event| event.event_type == "run_terminal")
        .collect();
    assert_eq!(
        terminals.len(),
        1,
        "run {run_id} must have exactly one run_terminal event"
    );
    let acknowledgements: Vec<_> = events
        .iter()
        .filter(|event| event.event_type == "session_terminal_projected")
        .collect();
    assert_eq!(acknowledgements.len(), 1);
    let terminal = terminals[0];
    let ack = acknowledgements[0];
    assert_eq!(ack.sequence, terminal.sequence + 1);
    assert_eq!(events.last(), Some(ack));
    assert_eq!(ack.phase, "terminal");
    assert_eq!(ack.data["version"], 1);
    let db = chat.database();
    let store = RunStore::new(&db);
    let record = store.get(run_id).unwrap().unwrap();
    assert_eq!(ack.data["session_id"], record.session_id);
    assert_eq!(
        store.events_after(run_id, Some(terminal.sequence)).unwrap(),
        vec![ack.clone()],
        "replay from the terminal cursor must still deliver the ack"
    );
    let session_events = EventStore::new(&db)
        .load_session(record.session_id.parse().unwrap())
        .unwrap();
    let file_event = session_events
        .iter()
        .find(|event| ack.data["session_event_id"] == event.id.to_string())
        .expect("ack must identify a committed session event");
    assert_eq!(ack.data["session_sequence"], file_event.sequence);
    match &file_event.payload {
        EventPayload::RunTerminal {
            run_id: Some(found),
            task_id,
            kind,
            reason,
        } => {
            assert_eq!(found, run_id);
            assert_eq!(task_id.map(|task| task.to_string()), record.task_id);
            assert_eq!(terminal.data["kind"], *kind);
            assert_eq!(terminal.data["reason"], serde_json::json!(reason));
        }
        other => panic!("projection ack identified a non-terminal event: {other:?}"),
    }

    // 3. Tool pairing: every tool_started has a tool_completed or
    //    tool_blocked with the same call id — no orphans in either direction.
    let mut started: Vec<String> = Vec::new();
    let mut finished: Vec<String> = Vec::new();
    for event in &events {
        match event.event_type.as_str() {
            "tool_started" => {
                if let Some(id) = event.data.get("call_id").and_then(|value| value.as_str()) {
                    started.push(id.to_string());
                }
            }
            "tool_completed" => {
                if let Some(id) = event.data.get("call_id").and_then(|value| value.as_str()) {
                    finished.push(id.to_string());
                }
            }
            _ => {}
        }
    }
    for id in &started {
        assert!(
            finished.contains(id),
            "run {run_id}: tool call {id} started but never completed (orphan tool_use)"
        );
    }
    for id in &finished {
        assert!(
            started.contains(id),
            "run {run_id}: tool result {id} has no matching start (orphan tool_result)"
        );
    }

    // 4. No subagent left running after the parent reached terminal.
    for record in chat.subagent_runs(run_id).unwrap() {
        assert_ne!(
            record.state, "running",
            "run {run_id}: subagent {} still running after terminal",
            record.id
        );
    }
}

// ---- scripted transport ------------------------------------------------------

#[derive(Debug)]
struct ReplayTransport {
    turns: Arc<Mutex<VecDeque<Vec<String>>>>,
}

impl ReplayTransport {
    fn new(turns: impl IntoIterator<Item = Vec<String>>) -> Self {
        Self {
            turns: Arc::new(Mutex::new(turns.into_iter().collect())),
        }
    }
}

#[async_trait]
impl HttpTransport for ReplayTransport {
    fn sdk_runtime(&self) -> Result<deepagent_models::sdk::SdkRuntime> {
        let turns = self.turns.clone();
        sdk_fixture::routed(
            move |_| {
                let events = turns
                    .lock()
                    .unwrap_or_else(|poison| poison.into_inner())
                    .pop_front()
                    .expect("golden model has no remaining turn");
                sequence_fixture::numbered(events)
            },
            |_| {},
        )
    }

    async fn stream(&self, _request: TransportRequest, _sink: &mut dyn EventSink) -> Result<()> {
        panic!("golden fixture must use SDK HTTP")
    }
}

async fn chat_with(transport: Arc<dyn HttpTransport>, root: &PathBuf) -> (ChatService, AppService) {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let discovery: Arc<dyn HttpTransport> = Arc::new(MockTransport::with_get_json(
        r#"{"object":"list","data":[{"id":"deepseek-v4-flash","object":"model","owned_by":"deepseek"},{"id":"deepseek-v4-pro","object":"model","owned_by":"deepseek"}]}"#,
    ));
    let settings = Arc::new(SettingsService::new(
        db.clone(),
        discovery,
        Arc::new(MemorySecretStore::new()),
    ));
    crate::registry_fixture::configure(&settings, "sk-e2e-test")
        .await
        .unwrap();
    let service = AppService::from_shared(db.clone());
    (ChatService::new(db, settings, transport, root), service)
}

fn unique_run_id(label: &str) -> String {
    format!(
        "golden-{label}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis()
    )
}

// ---- tests -------------------------------------------------------------------

/// Golden trace for the simplest run shape: one model turn, no tools.
/// Guards the kernel state machine's canonical event order.
#[tokio::test]
async fn golden_trace_simple_answer_matches_fixture() {
    let run_id = unique_run_id("simple");
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join("workspace");
    std::fs::create_dir_all(&root).unwrap();
    let transport: Arc<dyn HttpTransport> = Arc::new(ReplayTransport::new([vec![
        r#"{"type":"response.output_text.delta","delta":"Paris."}"#.to_string(),
        r#"{"type":"response.completed","response":{"id":"fixture-response","object":"response","created_at":1,"model":"deepseek-flash","output":[],"status":"completed"}}"#.to_string(),
    ]]));
    let (chat, service) = chat_with(transport, &root).await;

    let session_id = chat
        .run_in_session(
            "What is the capital of France?",
            None,
            None,
            None,
            Vec::new(),
            None,
            false,
            Some(&run_id),
            |_| {},
            |_| {},
        )
        .await
        .unwrap();

    let events = chat.run_events(&run_id, None).unwrap();
    let trace = golden_trace(&events);

    // The golden fixture: shape-stable across machines. Update ONLY when the
    // kernel state machine intentionally changes.
    //
    // Model lifecycle events and coalesced delta metrics now share the
    // kernel's canonical durable sink. Raw per-token text remains excluded.
    // ResponsesCodec uses explicit SDK fields and WireCodec::sampling=None;
    // it no longer emits a host-specific sampling-resolution event.
    let expected = vec![
        "accepted:run_accepted",
        "preparing:capability.snapshot",
        "preparing:setup.started",
        "preparing:setup.completed",
        "preparing:run_started",
        "preparing:session_registered",
        "running_turn:turn_started",
        "running_turn:model_request_started",
        "running_turn:context_usage",
        "running_turn:capability_wire_snapshot",
        "running_turn:model_first_token",
        "running_turn:model_output",
        "running_turn:responses_stream_event",
        "running_turn:model_call_usage",
        // P1 persists the physical-attempt receipt before request completion.
        "running_turn:model_attempt_receipt",
        "running_turn:model_request_completed",
        "running_turn:context_usage",
        "verifying:completion_evidence",
        "finalizing:run_completed",
        "terminal:run_terminal",
        "terminal:session_terminal_projected",
    ];
    assert_eq!(
        trace, expected,
        "golden trace diverged.\nactual:\n{trace:#?}"
    );
    let capabilities: Vec<_> = events
        .iter()
        .filter(|e| e.event_type == "capability.snapshot")
        .collect();
    assert_eq!(
        capabilities.len(),
        1,
        "kernel must reuse the one bound run snapshot"
    );
    assert_eq!(capabilities[0].data["version"], 1);
    assert_eq!(capabilities[0].data["runId"], run_id);
    assert_eq!(capabilities[0].data["threadId"], session_id);
    let wire: Vec<_> = events
        .iter()
        .filter(|event| event.event_type == "capability_wire_snapshot")
        .collect();
    assert_eq!(
        wire.len(),
        1,
        "one adapter generation, not another run snapshot"
    );
    assert_eq!(
        wire[0].data["snapshotId"],
        capabilities[0].data["snapshotId"]
    );
    assert_eq!(wire[0].data["wireSchema"]["generation"], 0);
    assert_eq!(wire[0].data["wireSchema"]["wireMode"], "responses");
    assert_terminal_invariants(&chat, &run_id);
    let detail = service.session_detail(&session_id).unwrap();
    assert!(
        detail.context_usage.is_some(),
        "the real run's context projection must survive a desktop reload"
    );
    let snapshot = detail.context_usage.unwrap();
    assert_eq!(
        snapshot
            .blocks
            .iter()
            .map(|block| block.tokens)
            .sum::<usize>(),
        snapshot.projected_request_tokens.unwrap()
    );
    directory.close().unwrap();
}

/// Golden trace + invariants for a run with one tool round-trip.
#[tokio::test]
async fn golden_trace_tool_call_run_holds_invariants() {
    let run_id = unique_run_id("tool");
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join("workspace");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("hello.txt"), "hi").unwrap();
    let transport: Arc<dyn HttpTransport> = Arc::new(ReplayTransport::new([
        vec![
            r#"{"type":"response.output_item.added","item":{"type":"function_call","id":"item-read","call_id":"call-read","name":"read_file","arguments":"{\"path\":\"hello.txt\"}"}}"#.to_string(),
            r#"{"type":"response.output_item.done","item":{"type":"function_call","id":"item-read","call_id":"call-read","name":"read_file","arguments":"{\"path\":\"hello.txt\"}"}}"#.to_string(),
            r#"{"type":"response.completed","response":{"id":"fixture-response","object":"response","created_at":1,"model":"deepseek-flash","output":[{"type":"function_call","id":"item-read","call_id":"call-read","name":"read_file","arguments":"{\"path\":\"hello.txt\"}"}],"status":"completed"}}"#.to_string(),
        ],
        vec![
            r#"{"type":"response.output_text.delta","delta":"The file says hi."}"#.to_string(),
            r#"{"type":"response.completed","response":{"id":"fixture-response","object":"response","created_at":1,"model":"deepseek-flash","output":[],"status":"completed"}}"#.to_string(),
        ],
    ]));
    let (chat, _) = chat_with(transport, &root).await;

    chat.run_in_session(
        "Read hello.txt and tell me what it says.",
        None,
        None,
        None,
        Vec::new(),
        None,
        false,
        Some(&run_id),
        |_| {},
        |_| {},
    )
    .await
    .unwrap();

    let events = chat.run_events(&run_id, None).unwrap();
    let trace = golden_trace(&events);
    // Tool phase must appear between the two model turns, with pairing.
    let started_at = trace
        .iter()
        .position(|line| line == "executing_tools:tool_started")
        .expect("trace must contain tool_started");
    let completed_at = trace
        .iter()
        .position(|line| line == "executing_tools:tool_completed")
        .expect("trace must contain tool_completed");
    assert!(started_at < completed_at);
    assert_eq!(
        &trace[trace.len() - 2..],
        [
            "terminal:run_terminal",
            "terminal:session_terminal_projected"
        ]
    );
    assert_terminal_invariants(&chat, &run_id);
    directory.close().unwrap();
}

/// Hard metric: a cancel request is ACKNOWLEDGED (cancel_session returns and
/// the flag is observed) well under the 200ms budget even while the model
/// stream is mid-flight.
#[tokio::test]
async fn cancel_request_acknowledged_within_200ms() {
    #[derive(Debug)]
    struct NotifyHangTransport {
        started: Arc<tokio::sync::Notify>,
    }

    #[async_trait]
    impl HttpTransport for NotifyHangTransport {
        fn sdk_runtime(&self) -> Result<deepagent_models::sdk::SdkRuntime> {
            sdk_fixture::waiting_headers(self.started.clone())
        }

        async fn stream(
            &self,
            _request: TransportRequest,
            _sink: &mut dyn EventSink,
        ) -> Result<()> {
            panic!("golden cancellation fixture must use SDK HTTP")
        }
    }

    let run_id = unique_run_id("cancel-ack");
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().join("workspace");
    std::fs::create_dir_all(&root).unwrap();
    let started = Arc::new(tokio::sync::Notify::new());
    let transport: Arc<dyn HttpTransport> = Arc::new(NotifyHangTransport {
        started: started.clone(),
    });
    let (chat, _) = chat_with(transport, &root).await;
    let chat = Arc::new(chat);

    let runner = chat.clone();
    let task_run_id = run_id.clone();
    let task = tokio::spawn(async move {
        runner
            .run_in_session(
                "Wait until cancelled.",
                None,
                None,
                None,
                Vec::new(),
                None,
                false,
                Some(&task_run_id),
                |_| {},
                |_| {},
            )
            .await
    });
    tokio::time::timeout(std::time::Duration::from_secs(5), started.notified())
        .await
        .expect("SDK request must reach the HTTP executor");

    let ack_started = std::time::Instant::now();
    let accepted = chat.cancel_session(&run_id);
    let ack_elapsed = ack_started.elapsed();
    assert!(accepted, "cancel must find the in-flight run");
    assert!(
        ack_elapsed < std::time::Duration::from_millis(200),
        "cancel acknowledgement took {ack_elapsed:?} (budget 200ms)"
    );

    let result = tokio::time::timeout(std::time::Duration::from_secs(2), task)
        .await
        .expect("cancelled run exceeded the two-second terminal deadline")
        .unwrap();
    assert!(result.is_ok(), "cancel finalization failed: {result:?}");
    assert_terminal_invariants(&chat, &run_id);
    directory.close().unwrap();
}
