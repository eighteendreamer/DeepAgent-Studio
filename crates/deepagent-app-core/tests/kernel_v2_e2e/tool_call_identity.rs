//! A prepared stream call must not replace a contradictory final call silently.

use super::*;
use deepagent_core::event::EventPayload;
use deepagent_core::response_item::ResponseItem;
use deepagent_persistence::event_store::EventStore;
use deepagent_persistence::run_control::{RunActionState, RunControlStore};
use sha2::{Digest, Sha256};

const CALL: &str = "audit-identity-call";
const RUN: &str = "audit-identity-run";

struct IdentityModel {
    early: String,
    final_args: String,
    malformed_call: Option<serde_json::Value>,
    workspace: PathBuf,
    requests: Mutex<Vec<serde_json::Value>>,
}

impl IdentityModel {
    fn call_events(&self) -> Vec<String> {
        if let Some(item) = &self.malformed_call {
            return vec![
                serde_json::json!({"type":"response.output_item.done","item":item}).to_string(),
                serde_json::json!({"type":"response.completed","response":{"id":"fixture-response","object":"response","created_at":1,"model":"deepseek-flash","output":[],"status":"completed"}})
                    .to_string(),
            ];
        }
        let item = serde_json::json!({
            "type":"function_call", "id":"audit-identity-item", "call_id":CALL,
            "name":"write_file", "arguments":self.final_args, "status":"completed"
        });
        let events = vec![
            serde_json::json!({"type":"response.created","response":{
                "id":"audit-identity-response","status":"in_progress","model":"deepseek-flash"
            }}),
            serde_json::json!({"type":"response.output_item.added","output_index":0,
                "item":{"type":"function_call","id":"audit-identity-item","call_id":CALL,
                    "name":"write_file","arguments":"","status":"in_progress"}}),
            serde_json::json!({"type":"response.function_call_arguments.delta",
                "item_id":"audit-identity-item","output_index":0,"delta":self.early}),
            serde_json::json!({"type":"response.function_call_arguments.done",
                "item_id":"audit-identity-item","output_index":0,"arguments":self.early}),
            serde_json::json!({"type":"response.output_item.done","output_index":0,"item":item}),
            serde_json::json!({"type":"response.completed","response":{"object":"response","created_at":1,
                "id":"audit-identity-response","status":"completed","model":"deepseek-flash",
                "output":[item],"usage":{"input_tokens":12,"output_tokens":6,"total_tokens":18}
            }}),
        ];
        events
            .into_iter()
            .enumerate()
            .map(|(sequence, mut event)| {
                event["sequence_number"] = sequence.into();
                event.to_string()
            })
            .collect()
    }
}

#[async_trait]
impl ModelScript for IdentityModel {
    async fn respond(self: Arc<Self>, request: TransportRequest) -> Result<reqwest_sdk::Response> {
        let body: serde_json::Value = serde_json::from_str(&request.body).unwrap();
        assert_eq!(body["model"], "deepseek-flash");
        assert_eq!(body["stream"], true);
        let first = {
            let mut requests = self.requests.lock().unwrap();
            requests.push(body);
            requests.len() == 1
        };
        if first {
            let mut events = sequence_fixture::numbered(self.call_events());
            // Neither event completion is allowed to perform this write early.
            let terminal = events.pop().unwrap();
            kernel_http::split_stream(events, async move {
                assert!(!self.workspace.join("early.txt").exists());
                assert!(!self.workspace.join("final.txt").exists());
                Ok(vec![terminal])
            })
        } else {
            kernel_http::answer(&response_text("Audit write finished."))
        }
    }
}

struct Observation {
    executed: serde_json::Value,
    final_args: serde_json::Value,
    early_exists: bool,
}

async fn observe(
    early: String,
    final_args: String,
    reject: Option<&str>,
    malformed_call: Option<serde_json::Value>,
) -> Option<Observation> {
    let temporary = tempfile::tempdir().unwrap();
    let workspace = temporary.path().join("workspace");
    std::fs::create_dir(&workspace).unwrap();
    let db = Arc::new(Database::open(temporary.path().join("state.sqlite")).unwrap());
    let settings = Arc::new(SettingsService::new(
        db.clone(),
        Arc::new(MockTransport::with_get_json(
            r#"{"data":[{"id":"deepseek-flash","object":"model","owned_by":"deepseek"}]}"#,
        )),
        Arc::new(MemorySecretStore::new()),
    ));
    crate::registry_fixture::configure(&settings, "offline-audit-placeholder")
        .await
        .unwrap();
    settings
        .harness_models()
        .select_model("deepseek", "deepseek-flash")
        .unwrap();
    let model = scripted(IdentityModel {
        early,
        final_args: final_args.clone(),
        malformed_call,
        workspace: workspace.clone(),
        requests: Mutex::new(Vec::new()),
    });
    let chat = ChatService::new(db.clone(), settings, model.clone(), &workspace);
    let result = tokio::time::timeout(
        std::time::Duration::from_secs(8),
        chat.run_in_session(
            "Create the requested audit text file.",
            None,
            None,
            None,
            Vec::new(),
            None,
            false,
            Some(RUN),
            |_| {},
            |_| panic!("low-risk write fixture must not request approval"),
        ),
    )
    .await
    .expect("bounded audit run");
    let events = chat.run_events(RUN, None).unwrap();
    let terminals: Vec<_> = events
        .iter()
        .filter(|e| e.event_type == "run_terminal")
        .collect();
    assert_eq!(terminals.len(), 1);
    if let Some(code) = reject {
        let error = result.expect_err("conflicting complete calls must fail before execution");
        assert!(error.to_string().contains(code), "{error}");
        assert!(!error.to_string().contains("EARLY"));
        assert!(!error.to_string().contains("FINAL"));
        assert!(!error.to_string().contains("PRIVATE_CONTENT"));
        assert_eq!(terminals[0].data["kind"], "failed");
        assert!(!events
            .iter()
            .any(|event| matches!(event.event_type.as_str(), "tool_started" | "tool_completed")));
        assert!(!workspace.join("early.txt").exists());
        assert!(!workspace.join("final.txt").exists());
        assert!(RunControlStore::new(&db)
            .list_actions(RUN)
            .unwrap()
            .is_empty());
        assert!(RunControlStore::new(&db)
            .list_approvals(RUN)
            .unwrap()
            .is_empty());
        let run = deepagent_persistence::run_store::RunStore::new(&db)
            .get(RUN)
            .unwrap()
            .unwrap();
        let history = EventStore::new(&db)
            .load_session(run.session_id.parse().unwrap())
            .unwrap();
        assert!(!history.iter().any(|event| matches!(
            &event.payload,
            EventPayload::ResponseItemAppended {
                item: ResponseItem::FunctionCall { .. }
                    | ResponseItem::FunctionCallOutput { .. }
                    | ResponseItem::CustomToolCall { .. }
                    | ResponseItem::CustomToolCallOutput { .. },
                ..
            } | EventPayload::ToolCallRequested { .. }
                | EventPayload::ToolCallCompleted { .. }
        )));
        assert_eq!(
            model.requests.lock().unwrap().len(),
            1,
            "identity conflicts must not retry"
        );
        eprintln!(
            "identity rejection: no files/actions/calls/results, one failed terminal, one request"
        );
        drop(chat);
        drop(db);
        let reopened = Database::open(temporary.path().join("state.sqlite")).unwrap();
        assert_eq!(
            EventStore::new(&reopened)
                .load_session(run.session_id.parse().unwrap())
                .unwrap(),
            history,
            "reopening must not introduce a malformed call into native history"
        );
        assert_eq!(
            deepagent_persistence::run_store::RunStore::new(&reopened)
                .get(RUN)
                .unwrap()
                .unwrap()
                .terminal_kind
                .as_deref(),
            Some("failed")
        );
        return None;
    }
    let session_id = result.unwrap();
    assert_eq!(terminals[0].data["kind"], "succeeded");
    let started: Vec<_> = events
        .iter()
        .filter(|e| e.event_type == "tool_started" && e.data["call_id"] == CALL)
        .collect();
    let completed: Vec<_> = events
        .iter()
        .filter(|e| e.event_type == "tool_completed" && e.data["call_id"] == CALL)
        .collect();
    assert_eq!(started.len(), 1);
    assert_eq!(completed.len(), 1);
    assert_eq!(completed[0].data["ok"], true);
    let executed = started[0].data["arguments"].clone();
    assert_eq!(
        std::fs::read_to_string(workspace.join(executed["path"].as_str().unwrap())).unwrap(),
        executed["content"].as_str().unwrap()
    );

    let history = EventStore::new(&db)
        .load_session(session_id.parse().unwrap())
        .unwrap();
    let calls: Vec<_> = history
        .iter()
        .filter_map(|event| match &event.payload {
            EventPayload::ResponseItemAppended {
                item:
                    ResponseItem::FunctionCall {
                        call_id,
                        name,
                        arguments,
                    },
                ..
            } if call_id == CALL => {
                assert_eq!(name, "write_file");
                Some(serde_json::from_str::<serde_json::Value>(arguments).unwrap())
            }
            _ => None,
        })
        .collect();
    let expected_final: serde_json::Value = serde_json::from_str(&final_args).unwrap();
    assert_eq!(calls, vec![expected_final.clone()]);
    let actions = RunControlStore::new(&db).list_actions(RUN).unwrap();
    assert_eq!(actions.len(), 1);
    assert_eq!(actions[0].call_id, CALL);
    assert_eq!(actions[0].state, RunActionState::Completed);
    assert_eq!(
        actions[0].arguments_hash,
        format!(
            "sha256:{:x}",
            Sha256::digest(serde_json::to_vec(&executed).unwrap())
        )
    );

    let requests = model.requests.lock().unwrap();
    assert_eq!(requests.len(), 2);
    let input = requests[1]["input"].as_array().unwrap();
    let sent_calls: Vec<_> = input
        .iter()
        .filter(|item| item["type"] == "function_call" && item["call_id"] == CALL)
        .collect();
    let outputs: Vec<_> = input
        .iter()
        .filter(|item| item["type"] == "function_call_output" && item["call_id"] == CALL)
        .collect();
    assert_eq!(sent_calls.len(), 1);
    assert_eq!(outputs.len(), 1);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(sent_calls[0]["arguments"].as_str().unwrap())
            .unwrap(),
        expected_final
    );
    let output: serde_json::Value =
        serde_json::from_str(outputs[0]["output"].as_str().unwrap()).unwrap();
    assert_eq!(output["status"], "ok");
    assert_eq!(output["result"], completed[0].data["output"]);
    let early_exists = workspace.join("early.txt").exists();
    eprintln!("identity audit: executed={executed} native={expected_final} early_exists={early_exists} final_exists={} action={:?} wire_calls=1 wire_outputs=1 terminal=succeeded", workspace.join("final.txt").exists(), actions[0].state);
    drop(requests);
    drop(chat);
    drop(db);
    let reopened = Database::open(temporary.path().join("state.sqlite")).unwrap();
    let cold = EventStore::new(&reopened)
        .load_session(session_id.parse().unwrap())
        .unwrap();
    assert_eq!(
        cold, history,
        "native history must survive a database reopen unchanged"
    );
    let cold_actions = RunControlStore::new(&reopened).list_actions(RUN).unwrap();
    assert_eq!(cold_actions, actions);
    Some(Observation {
        executed,
        final_args: expected_final,
        early_exists,
    })
}

fn final_arguments() -> String {
    serde_json::json!({"path":"final.txt","content":"FINAL"}).to_string()
}

#[tokio::test]
async fn matching_tool_completions_keep_execution_and_history_consistent() {
    let final_args = final_arguments();
    let observed = observe(final_args.clone(), final_args, None, None)
        .await
        .unwrap();
    assert_eq!(observed.executed, observed.final_args);
    assert!(!observed.early_exists);
}

#[tokio::test]
async fn equivalent_json_tool_completions_keep_execution_and_history_consistent() {
    let observed = observe(
        "{ \"path\" : \"final.txt\", \"content\" : \"FINAL\" }".into(),
        final_arguments(),
        None,
        None,
    )
    .await
    .unwrap();
    assert_eq!(observed.executed, observed.final_args);
    assert!(!observed.early_exists);
}

#[tokio::test]
async fn audit_conflicting_tool_completions_never_commit_a_different_call() {
    assert!(observe(
        serde_json::json!({"path":"early.txt","content":"EARLY"}).to_string(),
        final_arguments(),
        Some("response_item_identity_conflict"),
        None,
    )
    .await
    .is_none());
}

#[tokio::test]
async fn h151_malformed_provider_identity_never_executes_or_enters_native_history() {
    for custom in [false, true] {
        for field in ["call_id", "name"] {
            for replacement in [
                None,
                Some(serde_json::json!(" \t")),
                Some(serde_json::json!(0)),
            ] {
                let mut item = serde_json::json!({
                    "type":if custom {"custom_tool_call"} else {"function_call"},
                    "id":"audit-malformed-item", "call_id":CALL,
                    "name":if custom {"apply_patch"} else {"write_file"},
                    "arguments":final_arguments(), "input":"PRIVATE_CONTENT"
                });
                let code = if replacement.as_ref().is_some_and(|v| v.is_string()) {
                    "response_item_identity_conflict"
                } else {
                    "sdk_decode_error"
                };
                if let Some(value) = replacement {
                    item[field] = value;
                } else {
                    item.as_object_mut().unwrap().remove(field);
                }
                assert!(
                    observe(final_arguments(), final_arguments(), Some(code), Some(item))
                        .await
                        .is_none()
                );
            }
        }
    }
}
