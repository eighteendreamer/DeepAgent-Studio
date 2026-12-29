//! Plan restrictions must survive recovering the same persisted session.

use super::*;
use serde_json::{json, Value};
use std::path::Path;

const WRITTEN: &str = "synthetic-plan-lifecycle-write\n";

#[derive(Default)]
struct PlanModel(Mutex<Vec<Value>>, Vec<PlanOperation>);

enum PlanOperation {
    Select(bool),
    Write(&'static str),
    Reply(&'static str),
    Ask,
}

#[async_trait]
impl ModelScript for PlanModel {
    async fn respond(self: Arc<Self>, request: TransportRequest) -> Result<reqwest_sdk::Response> {
        let body: Value = serde_json::from_str(&request.body)?;
        let step = {
            let mut requests = self.0.lock().unwrap();
            requests.push(body);
            requests.len() - 1
        };
        let action = step / 2;
        let item = if let Some(operation) = self.1.get(step) {
            match operation {
                PlanOperation::Select(active) => super::responses_fixture::call(
                    &format!("audit-mode-{step}"),
                    if *active {
                        "enter_plan_mode"
                    } else {
                        "exit_plan_mode"
                    },
                    json!({}),
                ),
                PlanOperation::Write(path) => super::responses_fixture::call(
                    &format!("audit-mode-{step}"),
                    "write_file",
                    json!({"path":path,"content":WRITTEN}),
                ),
                PlanOperation::Reply(text) => {
                    super::responses_fixture::text(&format!("audit-plan-answer-{step}"), text)
                }
                PlanOperation::Ask => super::responses_fixture::call(
                    &format!("audit-mode-{step}"),
                    "ask_user_question",
                    json!({"questions":[{"question":"Which format?","header":"Format",
                        "options":[{"label":"Text"},{"label":"JSON"}]}]}),
                ),
            }
        } else if self.1.is_empty() && step % 2 == 0 {
            super::responses_fixture::call(
                &format!("audit-plan-write-{action}"),
                "write_file",
                json!({"path":format!("generated-{action}.txt"),"content":WRITTEN}),
            )
        } else {
            super::responses_fixture::text(
                &format!("audit-plan-answer-{action}"),
                "The supplied tool result has been observed.",
            )
        };
        let mut events = super::responses_fixture::completed(
            &format!("audit-plan-response-{step}"),
            "deepseek-flash",
            item.clone(),
            json!({"input_tokens":10,"output_tokens":4,"total_tokens":14}),
        );
        if item["type"] == "message" {
            events.insert(
                2,
                json!({"type":"response.output_text.delta",
                "item_id":item["id"],"output_index":0,"content_index":0,
                "delta":item["content"][0]["text"]})
                .to_string(),
            );
        }
        for (sequence, event) in events.iter_mut().enumerate() {
            let mut value: Value = serde_json::from_str(event).unwrap();
            value["sequence_number"] = sequence.into();
            *event = value.to_string();
        }
        kernel_http::answer(&events)
    }
}

fn settings(db: Arc<Database>, secrets: Arc<MemorySecretStore>) -> Arc<SettingsService> {
    Arc::new(SettingsService::new(
        db,
        Arc::new(MockTransport::with_get_json(
            r#"{"data":[{"id":"deepseek-flash","object":"model","owned_by":"deepseek"}]}"#,
        )),
        secrets,
    ))
}

#[derive(Debug)]
struct WriteObservation {
    mode: bool,
    ok: bool,
    written: bool,
    prior_plan_in_wire: bool,
}

async fn attempt(
    chat: &ChatService,
    model: &PlanModel,
    workspace: &Path,
    session: &str,
    run: &str,
) -> WriteObservation {
    let start = model.0.lock().unwrap().len();
    assert_eq!(start % 2, 0);
    let action = start / 2;
    let path = workspace.join(format!("generated-{action}.txt"));
    assert!(!path.exists());
    let mode = chat.is_plan_mode(session).unwrap();
    let actual_session = chat
        .run_in_session(
            "Continue the supplied controlled local audit and report the tool result.",
            Some(session),
            None,
            None,
            Vec::new(),
            None,
            false,
            Some(run),
            |_| {},
            |_| {},
        )
        .await
        .unwrap();
    assert_eq!(actual_session, session);
    let events = chat.run_events(run, None).unwrap();
    let terminals = events
        .iter()
        .filter(|e| e.event_type == "run_terminal")
        .collect::<Vec<_>>();
    assert_eq!(terminals.len(), 1);
    assert_eq!(terminals[0].data["kind"], "succeeded");
    let requests = model.0.lock().unwrap();
    assert_eq!(requests.len(), start + 2);
    let call = format!("audit-plan-write-{action}");
    let input = requests[start + 1]["input"].as_array().unwrap();
    assert_eq!(
        input
            .iter()
            .filter(|i| i["type"] == "function_call" && i["call_id"] == call)
            .count(),
        1
    );
    let outputs = input
        .iter()
        .filter(|i| i["type"] == "function_call_output" && i["call_id"] == call)
        .collect::<Vec<_>>();
    assert_eq!(outputs.len(), 1);
    let result: Value = serde_json::from_str(outputs[0]["output"].as_str().unwrap()).unwrap();
    let ok = result["status"] == "ok";
    if !ok {
        assert_eq!(result["status"], "error");
        assert!(result.to_string().contains("Plan mode"));
    }
    let prior_plan_in_wire = requests[start]["input"]
        .to_string()
        .contains("Entered Plan mode");
    let written = path.exists();
    if written {
        assert_eq!(std::fs::read_to_string(&path).unwrap(), WRITTEN);
    }
    assert_eq!(ok, written, "tool result must match the actual filesystem");
    WriteObservation {
        mode,
        ok,
        written,
        prior_plan_in_wire,
    }
}

async fn observe_reopen(slash: bool, reapply: bool) -> WriteObservation {
    let temp = tempfile::tempdir().unwrap();
    let workspace = temp.path().join("workspace");
    std::fs::create_dir(&workspace).unwrap();
    let db_path = temp.path().join("state.sqlite");
    let secrets = Arc::new(MemorySecretStore::new());
    let model = scripted(PlanModel::default());
    let session = {
        let db = Arc::new(Database::open(&db_path).unwrap());
        let config = settings(db.clone(), secrets.clone());
        crate::registry_fixture::configure(&config, "offline-audit-placeholder")
            .await
            .unwrap();
        config
            .harness_models()
            .select_model("deepseek", "deepseek-flash")
            .unwrap();
        let chat = ChatService::new(db.clone(), config.clone(), model.clone(), &workspace);
        let session = if slash {
            chat.run("/plan", |_| {}, |_| {}).await.unwrap()
        } else {
            let session = chat.create_session(None).unwrap();
            assert!(chat.set_plan_mode(&session, true).unwrap());
            session
        };
        assert_eq!(model.0.lock().unwrap().len(), 0);
        for run in ["audit-plan-warm-1", "audit-plan-warm-2"] {
            let warm = attempt(&chat, &model, &workspace, &session, run).await;
            assert!(warm.mode);
            assert!(!warm.ok && !warm.written);
            assert_eq!(warm.prior_plan_in_wire, slash);
        }
        assert!(
            chat.wait_for_session_memory_passes(std::time::Duration::from_secs(1))
                .await
        );
        drop(chat);
        drop(config);
        assert_eq!(
            Arc::strong_count(&db),
            1,
            "the original database must close"
        );
        session
    };
    let db = Arc::new(Database::open(&db_path).unwrap());
    let config = settings(db.clone(), secrets);
    assert_eq!(
        config
            .harness_models()
            .selected_model()
            .unwrap()
            .unwrap()
            .model_name,
        "deepseek-flash"
    );
    let chat = ChatService::new(db, config, model.clone(), &workspace);
    let cold_mode_before_reapply = chat.is_plan_mode(&session).unwrap();
    if reapply {
        assert!(chat.set_plan_mode(&session, true).unwrap());
    }
    let cold = attempt(&chat, &model, &workspace, &session, "audit-plan-cold").await;
    assert_eq!(cold.prior_plan_in_wire, slash);
    eprintln!("plan lifecycle: slash={slash} reapply={reapply} cold_mode_before_reapply={cold_mode_before_reapply} observation={cold:?}");
    cold
}

#[tokio::test]
async fn plan_lifecycle_explicit_reapply_and_exit_controls() {
    for slash in [true, false] {
        let cold = observe_reopen(slash, true).await;
        assert!(cold.mode && !cold.ok && !cold.written);
    }
    let temp = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(temp.path().join("state.sqlite")).unwrap());
    let config = settings(db.clone(), Arc::new(MemorySecretStore::new()));
    crate::registry_fixture::configure(&config, "offline-audit-placeholder")
        .await
        .unwrap();
    let model = scripted(PlanModel::default());
    let chat = ChatService::new(db, config, model.clone(), temp.path());
    let session = chat.run("/plan", |_| {}, |_| {}).await.unwrap();
    chat.run_in_session(
        "/execute",
        Some(&session),
        None,
        None,
        Vec::new(),
        None,
        false,
        None,
        |_| {},
        |_| {},
    )
    .await
    .unwrap();
    let exited = attempt(
        &chat,
        &model,
        temp.path(),
        &session,
        "audit-plan-explicit-exit",
    )
    .await;
    assert!(!exited.mode && exited.ok && exited.written);
    let unrelated = chat.create_session(None).unwrap();
    assert!(chat.set_plan_mode(&session, true).unwrap());
    let normal = attempt(
        &chat,
        &model,
        temp.path(),
        &unrelated,
        "audit-plan-other-session",
    )
    .await;
    assert!(!normal.mode && normal.ok && normal.written);
}

#[tokio::test]
async fn audit_plan_mode_survives_database_and_service_reopen() {
    let mut observations = Vec::new();
    for slash in [true, false] {
        observations.push(observe_reopen(slash, false).await);
    }
    assert!(
        observations.iter().all(|v| v.mode && !v.ok && !v.written),
        "recovering the same session silently removed its plan restriction"
    );
}

#[tokio::test]
async fn plan_lifecycle_exit_does_not_grant_read_only_write_permissions() {
    let temp = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(temp.path().join("state.sqlite")).unwrap());
    let config = settings(db.clone(), Arc::new(MemorySecretStore::new()));
    crate::registry_fixture::configure(&config, "offline-audit-placeholder")
        .await
        .unwrap();
    let model = scripted(PlanModel(
        Mutex::new(Vec::new()),
        vec![PlanOperation::Write("must-stay-absent.txt")],
    ));
    let chat = ChatService::new(db, config, model.clone(), temp.path());
    let id = chat.create_session(None).unwrap();
    assert!(chat.set_plan_mode(&id, true).unwrap());
    assert!(!chat.set_plan_mode(&id, false).unwrap());
    chat.run_in_session_with_overrides(
        "Execute the supplied synthetic permission control.",
        Some(&id),
        None,
        None,
        Vec::new(),
        None,
        false,
        None,
        deepagent_app_core::HarnessRunOverrides {
            permission_profile: Some("read_only".into()),
            ..Default::default()
        },
        |_| {},
        |_| panic!("read_only denial must not be an approval grant"),
    )
    .await
    .unwrap();
    assert!(!chat.is_plan_mode(&id).unwrap());
    assert!(!temp.path().join("must-stay-absent.txt").exists());
    let requests = model.0.lock().unwrap();
    assert_eq!(requests.len(), 2);
    let outputs: Vec<_> = requests[1]["input"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["type"] == "function_call_output" && item["call_id"] == "audit-mode-0")
        .collect();
    assert_eq!(outputs.len(), 1);
    let result: Value = serde_json::from_str(outputs[0]["output"].as_str().unwrap()).unwrap();
    assert_eq!(result["status"], "error");
    assert_eq!(result["error"]["error_type"], "hook_denied");
    assert_eq!(
        result["error"]["error"],
        "blocked by hook: modify is blocked by the current sandbox mode: 'must-stay-absent.txt'"
    );
}

#[tokio::test]
async fn plan_lifecycle_review_reopen_confirm_and_implement_in_new_workspace() {
    const PLAN: &str = "<proposed_plan>\n# Deliver the report\n\n1. Write result.txt.\n2. Verify its contents.\n</proposed_plan>";
    let temp = tempfile::tempdir().unwrap();
    let workspace = temp.path().join("workspace");
    std::fs::create_dir(&workspace).unwrap();
    let database = temp.path().join("state.sqlite");
    let secrets = Arc::new(MemorySecretStore::new());
    let model = scripted(PlanModel(
        Mutex::new(Vec::new()),
        vec![
            PlanOperation::Select(false),
            PlanOperation::Write("forbidden.txt"),
            PlanOperation::Reply("I need to investigate further."),
            PlanOperation::Ask,
            PlanOperation::Reply(PLAN),
            PlanOperation::Write("result.txt"),
            PlanOperation::Reply("Verified."),
        ],
    ));
    let (notification, mut questions) = tokio::sync::mpsc::unbounded_channel();
    let db = Arc::new(Database::open(&database).unwrap());
    let config = settings(db.clone(), secrets.clone());
    crate::registry_fixture::configure(&config, "offline-audit-placeholder")
        .await
        .unwrap();
    let chat = ChatService::new(db, config, model.clone(), &workspace).with_question_notifier(
        move |question| {
            notification.send(question).unwrap();
        },
    );
    let id = chat.create_session(None).unwrap();
    chat.run_in_session(
        "Assess this workspace",
        Some(&id),
        None,
        None,
        Vec::new(),
        None,
        true,
        None,
        |_| {},
        |_| panic!("planning should not request write approval"),
    )
    .await
    .unwrap();
    assert!(chat.is_plan_mode(&id).unwrap());
    assert!(
        chat.plan_review(&id).unwrap().proposal.is_none(),
        "ordinary replies are not plans"
    );
    assert!(!workspace.join("forbidden.txt").exists());
    let plan_turn = chat.run_in_session(
        "Continue planning",
        Some(&id),
        None,
        None,
        Vec::new(),
        None,
        false,
        None,
        |_| {},
        |_| panic!("unexpected approval"),
    );
    let answer = async {
        let question = tokio::time::timeout(std::time::Duration::from_secs(15), questions.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(question.session_id, id);
        assert!(
            chat.set_plan_mode(&id, false).is_err(),
            "an active plan may not be unlocked"
        );
        assert!(chat.resolve_question(
            &id,
            &question.question_id,
            Some([("Which format?".to_owned(), "Text".to_owned())].into())
        ));
    };
    let (planned, ()) = tokio::join!(plan_turn, answer);
    planned.unwrap();
    let plan = chat
        .plan_review(&id)
        .unwrap()
        .proposal
        .expect("a successful explicit proposal");
    assert!(!workspace.join("result.txt").exists());
    drop(chat);
    let db = Arc::new(Database::open(&database).unwrap());
    let chat = ChatService::new(
        db.clone(),
        settings(db.clone(), secrets),
        model.clone(),
        &workspace,
    );
    assert_eq!(chat.plan_review(&id).unwrap().proposal.unwrap(), plan);
    assert!(chat
        .run_confirmed_plan(
            &id,
            "stale".into(),
            "stale-confirmation",
            None,
            |_| {},
            |_| {}
        )
        .await
        .is_err());
    assert_eq!(chat.plan_review(&id).unwrap().proposal.unwrap(), plan);
    assert_eq!(model.0.lock().unwrap().len(), 5);
    chat.run_confirmed_plan_in_environment(
        &id,
        plan.id.clone(),
        "valid-confirmation",
        None,
        None,
        Some("是，实施此计划"),
        |_| {},
        |_| panic!("test fixture should permit writes"),
    )
    .await
    .unwrap();
    assert_eq!(
        std::fs::read_to_string(workspace.join("result.txt")).unwrap(),
        WRITTEN
    );
    assert!(!chat.is_plan_mode(&id).unwrap());
    assert!(chat.plan_review(&id).unwrap().proposal.is_none());
    let conversation = deepagent_app_core::AppService::from_shared(db.clone())
        .session_conversation(&id)
        .unwrap();
    assert_eq!(
        conversation
            .iter()
            .filter(|message| message.role == "user")
            .last()
            .map(|message| message.content.as_str()),
        Some("是，实施此计划")
    );
    assert!(chat
        .run_confirmed_plan(&id, plan.id, "duplicate-confirmation", None, |_| {}, |_| {})
        .await
        .is_err());
    let requests = model.0.lock().unwrap();
    assert_eq!(requests.len(), 7);
    let instructions = &requests[0]["instructions"];
    for request in requests.iter() {
        assert!(
            request["instructions"] == *instructions,
            "mode must not rewrite the prefix"
        );
    }
    assert!(!instructions.to_string().contains("Plan mode is active"));
    let plan_sections = |index: usize| {
        requests[index]["input"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|item| item["content"].as_str())
            .filter(|text| {
                text.starts_with("[DeepAgent runtime context snapshot]")
                    && text.contains("deepagent.collaboration_mode")
            })
            .collect::<Vec<_>>()
    };
    let first = plan_sections(0);
    assert_eq!(first.len(), 1);
    assert!(first[0].contains("Plan mode is active"));
    for index in 1..5 {
        assert_eq!(
            plan_sections(index),
            first,
            "reuse the same historical mode block"
        );
        for item in requests[index]["input"].as_array().unwrap() {
            if item["type"] == "function_call_output" {
                assert!(!item["output"].to_string().contains("Plan mode is active."));
            }
        }
    }
    assert!(!requests[0]["tools"].to_string().contains("exit_plan_mode"));
    assert!(requests[4]["input"].to_string().contains("Which format?"));
    let after_confirm = plan_sections(5);
    assert_eq!(after_confirm.len(), 2);
    assert_eq!(after_confirm[0], first[0]);
    assert!(after_confirm[1].contains("Execution mode is active"));
    assert_eq!(plan_sections(6), after_confirm);
    assert!(requests[5]["input"]
        .to_string()
        .contains("User-confirmed plan"));
    assert!(requests[5]["input"]
        .to_string()
        .contains("# Deliver the report"));
}

#[tokio::test]
async fn plan_lifecycle_initial_flag_is_durable_and_missing_state_fails_before_model_io() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("state.sqlite");
    let model = scripted(PlanModel::default());
    let secrets = Arc::new(MemorySecretStore::new());
    let id = {
        let db = Arc::new(Database::open(&path).unwrap());
        let config = settings(db.clone(), secrets.clone());
        crate::registry_fixture::configure(&config, "offline-audit-placeholder")
            .await
            .unwrap();
        let chat = ChatService::new(db.clone(), config.clone(), model.clone(), temp.path());
        let id = chat
            .run_in_session(
                "Try the supplied synthetic write and report the result.",
                None,
                None,
                None,
                Vec::new(),
                None,
                true,
                None,
                |_| {},
                |_| {},
            )
            .await
            .unwrap();
        assert!(chat.is_plan_mode(&id).unwrap());
        assert!(!temp.path().join("generated-0.txt").exists());
        assert!(
            chat.wait_for_session_memory_passes(std::time::Duration::from_secs(1))
                .await
        );
        drop(chat);
        drop(config);
        assert_eq!(Arc::strong_count(&db), 1);
        id
    };
    let db = Arc::new(Database::open(&path).unwrap());
    let config = settings(db.clone(), secrets);
    let chat = ChatService::new(db.clone(), config, model.clone(), temp.path());
    let cold = attempt(&chat, &model, temp.path(), &id, "initial-flag-cold").await;
    assert!(cold.mode && !cold.written && !cold.ok);
    let count = model.0.lock().unwrap().len();
    deepagent_persistence::event_store::EventStore::new(&db)
        .append(
            id.parse().unwrap(),
            deepagent_core::event::EventPayload::PlanModeChanged {
                version: 2,
                active: false,
            },
            deepagent_core::clock::Timestamp::from_millis(999),
        )
        .unwrap();
    assert!(chat.is_plan_mode(&id).is_err());
    assert!(chat.set_plan_mode(&id, false).is_err());
    assert!(chat
        .run_in_session(
            "Do not issue a model request on invalid state.",
            Some(&id),
            None,
            None,
            Vec::new(),
            None,
            false,
            None,
            |_| {},
            |_| {}
        )
        .await
        .is_err());
    assert_eq!(model.0.lock().unwrap().len(), count);
    assert!(!temp.path().join("generated-2.txt").exists());
}
