//! Public RuntimeEngine audit, not the hook-equipped AppCore default path.

#[path = "runtime_speculation_audit/boundary.rs"]
mod boundary;

#[path = "kernel_v2_e2e/responses_fixture.rs"]
mod responses_fixture;
#[path = "../../deepagent-models/tests/support/sdk_capture.rs"]
mod sdk_fixture;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use deepagent_builtins::{TodoItem, TodoStatus, TodoStore, TodoWriteTool};
use deepagent_core::clock::FixedClock;
use deepagent_core::error::{CoreError, Result};
use deepagent_core::event::EventPayload;
use deepagent_hooks::HookRegistry;
use deepagent_models::{HttpTransport, WireMode};
use deepagent_models::{ModelClient, ModelConfig, ToolSchema};
use deepagent_persistence::event_store::EventStore;
use deepagent_persistence::Database;
use deepagent_runtime::{events::RuntimeEventSink, RuntimeEvent};
use deepagent_runtime::{ModelAgent, RunOutcome, RuntimeConfig, RuntimeEngine};
use deepagent_session::Session;
use deepagent_tools::permission::PermissionSet;
use deepagent_tools::{Tool, ToolRegistry};
use deepagent_tracing::metrics::Metrics;
use serde_json::{json, Value};

const CALL: &str = "audit-speculative-todo";
const CANARY: &str = "AUDIT_UNCOMMITTED_TODO";

fn todo(content: &str) -> TodoItem {
    TodoItem {
        content: content.into(),
        status: TodoStatus::Pending,
        active_form: format!("Tracking {content}"),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ending {
    Complete,
    Failed,
    Disconnect,
    Incomplete,
}

#[derive(Clone)]
struct Model {
    store: TodoStore,
    ending: Ending,
    early_observations: Arc<AtomicUsize>,
    terminal_observations: Arc<Mutex<Vec<bool>>>,
    requests: Arc<Mutex<Vec<Value>>>,
}

impl RuntimeEventSink for Model {
    fn emit(&self, event: RuntimeEvent) {
        if let RuntimeEvent::ModelAttemptReset { .. } = event {
            self.terminal_observations.lock().unwrap().push(
                self.store.snapshot() == vec![todo(CANARY)] || self.store.is_snapshot_pending(),
            );
        }
    }
}

impl HttpTransport for Model {
    fn sdk_runtime(&self) -> Result<deepagent_models::sdk::SdkRuntime> {
        let model = self.clone();
        sdk_fixture::routed_response(
            move |request| model.reply(sdk_fixture::body(request)),
            |_| {},
            Default::default(),
        )
    }
}

impl Model {
    fn reply(&self, request: Value) -> reqwest_sdk::Response {
        use futures::StreamExt;
        let index = {
            let mut requests = self.requests.lock().unwrap();
            requests.push(request);
            requests.len() - 1
        };
        assert!(index < 2, "one initial stream and one continuation only");
        let item = if index == 0 {
            responses_fixture::call(CALL, "todo_write", json!({"todos":[todo(CANARY)]}))
        } else {
            responses_fixture::text("audit-final-message", "audit done")
        };
        let mut events = responses_fixture::completed(
            &format!("audit-response-{index}"),
            "audit-model",
            item,
            json!({"input_tokens":8,"output_tokens":6,"total_tokens":14}),
        );
        if index != 0 {
            return sdk_fixture::sse(events);
        }
        let mut terminal: Value = serde_json::from_str(&events.pop().unwrap()).unwrap();
        match self.ending {
            Ending::Failed => {
                terminal["type"] = json!("response.failed");
                terminal["response"]["status"] = json!("failed");
                terminal["response"]["error"] = json!({"code":"audit_controlled_failure",
                    "message":"controlled audit failure after tool item completion"});
            }
            Ending::Incomplete => {
                terminal["type"] = json!("response.incomplete");
                terminal["response"]["status"] = json!("incomplete");
                terminal["response"]["incomplete_details"] = json!({"reason":"max_output_tokens"});
            }
            Ending::Disconnect | Ending::Complete => {}
        }
        let prefix: String = events
            .into_iter()
            .map(|event| format!("data: {event}\n\n"))
            .collect();
        let model = self.clone();
        let stream = futures::stream::once(async move { Ok(prefix) }).chain(futures::stream::once(
            async move {
                // Let the SDK consume the completed tool item before allowing a terminal.
                for _ in 0..100 {
                    tokio::task::yield_now().await;
                    if model.store.snapshot() == vec![todo(CANARY)]
                        || model.store.is_snapshot_pending()
                    {
                        model.early_observations.fetch_add(1, Ordering::Release);
                    }
                }
                if model.ending == Ending::Disconnect {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::ConnectionReset,
                        "controlled audit disconnect",
                    ));
                }
                Ok(format!("data: {terminal}\n\n"))
            },
        ));
        http::Response::builder()
            .status(200)
            .header("content-type", "text/event-stream")
            .body(reqwest_sdk::Body::wrap_stream(stream))
            .unwrap()
            .into()
    }
}

async fn observe(ending: Ending, attach_hooks: bool) -> Vec<TodoItem> {
    let temporary = tempfile::tempdir().unwrap();
    let db = Database::open(temporary.path().join("state.sqlite")).unwrap();
    let clock = FixedClock::new(1);
    let mut session = Session::create(&db, &clock, Some("speculation audit")).unwrap();
    let task = session.create_task("update task list").unwrap();
    let store = TodoStore::new();
    store.replace(vec![todo("original task")]);
    let tool = Arc::new(TodoWriteTool::new(store.clone()));
    let descriptor = tool.descriptor();
    let mut registry = ToolRegistry::new();
    registry.register(tool).unwrap();
    let transport = Arc::new(Model {
        store: store.clone(),
        ending,
        early_observations: Default::default(),
        terminal_observations: Default::default(),
        requests: Default::default(),
    });
    let mut agent = ModelAgent::new(
        Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::new(
                "https://audit.invalid/v1",
                "offline-placeholder",
                WireMode::Responses,
            ),
        )),
        "audit-model",
        "system",
        "update task list",
        vec![ToolSchema::function(
            descriptor.name,
            descriptor.description,
            descriptor.parameters,
        )],
    )
    .with_events(transport.clone())
    .with_max_model_attempts(2);
    let hooks = HookRegistry::new();
    let mut engine = RuntimeEngine::new(
        &registry,
        Metrics::new(),
        RuntimeConfig {
            permissions: PermissionSet::read_only(),
            auto_approve: true,
            ..RuntimeConfig::default()
        },
    );
    if attach_hooks {
        engine = engine.with_hooks(&hooks);
    }
    let result = tokio::time::timeout(
        Duration::from_secs(5),
        engine.run(&mut session, task, &mut agent),
    )
    .await
    .unwrap();
    if ending == Ending::Failed {
        let error = result.unwrap_err().to_string();
        assert!(error.contains("audit_controlled_failure"));
        assert!(!error.contains("controlled audit failure"));
        assert_eq!(
            transport.requests.lock().unwrap().len(),
            1,
            "no provider retry"
        );
        let task = session.create_task("continue").unwrap();
        assert_eq!(
            tokio::time::timeout(
                Duration::from_secs(5),
                engine.run(&mut session, task, &mut agent)
            )
            .await
            .unwrap()
            .unwrap(),
            RunOutcome::Completed("audit done".into())
        );
    } else {
        assert_eq!(result.unwrap(), RunOutcome::Completed("audit done".into()));
    }
    let events = EventStore::new(&db).load_session(session.id()).unwrap();
    let requested = events
        .iter()
        .filter(|event| {
            matches!(&event.payload,
        EventPayload::ToolCallRequested { call } if call.id == CALL)
        })
        .count();
    let completed = events
        .iter()
        .filter(|event| {
            matches!(&event.payload,
        EventPayload::ToolCallCompleted { call_id, ok: true, .. } if call_id == CALL)
        })
        .count();
    let committed = ending == Ending::Complete;
    assert_eq!(
        (requested, completed),
        if committed { (1, 1) } else { (0, 0) }
    );
    let requests = transport.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    for kind in ["function_call", "function_call_output"] {
        let count = requests[1]["input"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|item| item["type"] == kind && item["call_id"] == CALL)
            .count();
        assert_eq!(count, usize::from(committed), "next request: {kind}");
    }
    if !committed {
        assert!(!requests[1]["input"].to_string().contains(CANARY));
        assert!(!serde_json::to_string(&events).unwrap().contains(CANARY));
    }
    let actual = store.snapshot();
    assert_eq!(store.is_snapshot_pending(), committed);
    assert_eq!(transport.early_observations.load(Ordering::Acquire), 0);
    let resets = transport.terminal_observations.lock().unwrap();
    assert_eq!(
        resets.as_slice(),
        if committed { &[][..] } else { &[false][..] }
    );
    actual
}

#[tokio::test]
async fn completed_stream_commits_real_todo_and_paired_history() {
    assert_eq!(observe(Ending::Complete, false).await, vec![todo(CANARY)]);
}

#[tokio::test]
async fn hooked_completed_stream_commits_real_todo_and_paired_history() {
    assert_eq!(observe(Ending::Complete, true).await, vec![todo(CANARY)]);
}

#[tokio::test]
async fn hooked_failed_stream_does_not_mutate_real_todo() {
    assert_eq!(
        observe(Ending::Failed, true).await,
        vec![todo("original task")]
    );
}

#[tokio::test]
async fn audit_failed_stream_does_not_mutate_real_todo() {
    assert_eq!(
        observe(Ending::Failed, false).await,
        vec![todo("original task")]
    );
}

#[tokio::test]
async fn hooked_stream_retry_does_not_mutate_real_todo() {
    assert_eq!(
        observe(Ending::Disconnect, true).await,
        vec![todo("original task")]
    );
}

#[tokio::test]
async fn audit_stream_retry_does_not_mutate_real_todo() {
    assert_eq!(
        observe(Ending::Disconnect, false).await,
        vec![todo("original task")]
    );
}

#[tokio::test]
async fn h233_incomplete_retry_does_not_publish_discarded_todo() {
    assert_eq!(
        observe(Ending::Incomplete, false).await,
        vec![todo("original task")]
    );
}

#[tokio::test]
async fn h233_hooked_incomplete_retry_preserves_original_todo() {
    assert_eq!(
        observe(Ending::Incomplete, true).await,
        vec![todo("original task")]
    );
}
