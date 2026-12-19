use super::*;
use deepagent_app_core::goal_mode::{GoalControl, GoalRunInput};
use deepagent_core::event::GoalStatus;
use serde_json::{json, Value};

const GOAL: &str = "Verify the marker in the isolated test workspace.";
const UPDATE: &str = "update_session_goal";

struct GoalModel {
    requests: Mutex<Vec<Value>>,
    replies: Mutex<VecDeque<Reply>>,
    entered: tokio::sync::Notify,
}

enum Reply {
    Text(&'static str),
    Report(&'static str),
    Read,
    Hang,
    Fail,
}

#[async_trait]
impl ModelScript for GoalModel {
    async fn respond(self: Arc<Self>, request: TransportRequest) -> Result<reqwest_sdk::Response> {
        let step = {
            let mut requests = self.requests.lock().unwrap();
            requests.push(serde_json::from_str(&request.body)?);
            requests.len()
        };
        let reply = self
            .replies
            .lock()
            .unwrap()
            .pop_front()
            .expect("unexpected model request");
        let item = match reply {
            Reply::Text(text) => responses_fixture::text(&format!("goal-text-{step}"), text),
            Reply::Report(status) => responses_fixture::call(
                &format!("goal-report-{step}"),
                UPDATE,
                json!({"status": status, "evidence": "Checked marker.txt as requested."}),
            ),
            Reply::Read => responses_fixture::call(
                &format!("goal-read-{step}"),
                "read_file",
                json!({"path": "marker.txt"}),
            ),
            Reply::Fail => {
                return kernel_http::failure(
                    400,
                    "invalid_request_error",
                    "synthetic goal provider failure",
                )
            }
            Reply::Hang => {
                self.entered.notify_one();
                return std::future::pending().await;
            }
        };
        let events = responses_fixture::completed(
            &format!("goal-response-{step}"),
            "deepseek-flash",
            item,
            json!({"input_tokens":10,"output_tokens":4,"total_tokens":14}),
        );
        kernel_http::answer(&events)
    }
}

struct Fixture {
    _dir: tempfile::TempDir,
    path: PathBuf,
    db: Arc<Database>,
    chat: Arc<ChatService>,
    model: Arc<Scripted<GoalModel>>,
    session: String,
}

impl Fixture {
    async fn new(replies: impl IntoIterator<Item = Reply>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let workspace = dir.path().join("workspace");
        std::fs::create_dir(&workspace).unwrap();
        std::fs::write(workspace.join("marker.txt"), "isolated fixture").unwrap();
        let path = dir.path().join("state.sqlite");
        let db = Arc::new(Database::open(&path).unwrap());
        let settings = Arc::new(SettingsService::new(
            db.clone(),
            Arc::new(MockTransport::with_get_json(
                r#"{"data":[{"id":"deepseek-flash","object":"model","owned_by":"deepseek"}]}"#,
            )),
            Arc::new(MemorySecretStore::new()),
        ));
        registry_fixture::configure(&settings, "offline-audit-placeholder")
            .await
            .unwrap();
        settings
            .harness_models()
            .select_model("deepseek", "deepseek-flash")
            .unwrap();
        let model = scripted(GoalModel {
            requests: Mutex::default(),
            replies: Mutex::new(replies.into_iter().collect()),
            entered: tokio::sync::Notify::new(),
        });
        let chat = Arc::new(ChatService::new(
            db.clone(),
            settings,
            model.clone(),
            &workspace,
        ));
        let session = chat.create_session(None).unwrap();
        Self {
            _dir: dir,
            path,
            db,
            chat,
            model,
            session,
        }
    }

    async fn run(
        chat: &ChatService,
        session: &str,
        id: &str,
        input: GoalRunInput,
    ) -> Result<String> {
        chat.run_desktop_turn(
            GOAL,
            Some(session),
            None,
            None,
            Vec::new(),
            None,
            false,
            Some(id),
            Vec::new(),
            Some(input),
            |_| {},
            |_| {},
        )
        .await
    }

    fn start() -> GoalRunInput {
        GoalRunInput::Start {
            objective: GOAL.into(),
        }
    }
}

#[tokio::test]
async fn continues_after_plain_reply_and_completes_only_with_the_goal_tool() {
    let f = Fixture::new([
        Reply::Text("I will check the marker."),
        Reply::Read,
        Reply::Report("complete"),
        Reply::Text("Marker verified."),
    ])
    .await;
    Fixture::run(&f.chat, &f.session, "goal-complete", Fixture::start())
        .await
        .unwrap();
    let goal = f.chat.session_goal(&f.session).unwrap().unwrap();
    assert_eq!(goal.status, GoalStatus::Complete);
    assert_eq!(goal.resumed_at, None);
    assert_eq!(
        goal.detail.as_deref(),
        Some("Checked marker.txt as requested.")
    );
    let requests = f.model.requests.lock().unwrap();
    assert_eq!(requests.len(), 4);
    for request in requests.iter() {
        assert_eq!(request["instructions"], requests[0]["instructions"]);
        assert!(!request["instructions"].to_string().contains(GOAL));
        for item in request["input"].as_array().unwrap() {
            let text = item["content"].as_str().unwrap_or_default();
            if text.starts_with("[DeepAgent runtime context snapshot]") {
                assert!(!text.contains(GOAL));
                assert!(!text.contains("Continue with the next concrete step"));
            }
        }
    }
    assert!(requests[0]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .any(|tool| tool["name"] == UPDATE));
    assert!(requests[0]["input"]
        .to_string()
        .contains("Active session goal"));
    assert!(requests[1]["input"]
        .to_string()
        .contains("Continue with the next concrete step"));
    assert!(requests[2]["input"]
        .to_string()
        .contains("isolated fixture"));
    let runs = deepagent_persistence::run_store::RunStore::new(&f.db)
        .list_for_session(&f.session)
        .unwrap();
    assert_eq!(
        runs.len(),
        1,
        "continuation stays in the existing admitted run"
    );
    assert_eq!(runs[0].terminal_kind.as_deref(), Some("succeeded"));
    let reopened = Database::open(&f.path).unwrap();
    assert_eq!(
        deepagent_persistence::event_store::EventStore::new(&reopened)
            .session_goal(f.session.parse().unwrap())
            .unwrap(),
        Some(goal)
    );
}

#[tokio::test]
async fn pause_cancels_only_the_current_run_and_resume_uses_the_edited_revision() {
    let f = Fixture::new([
        Reply::Hang,
        Reply::Report("blocked"),
        Reply::Text("Waiting for input."),
    ])
    .await;
    let chat = f.chat.clone();
    let session = f.session.clone();
    let running = tokio::spawn(async move {
        Fixture::run(&chat, &session, "goal-paused", Fixture::start()).await
    });
    tokio::time::timeout(
        std::time::Duration::from_secs(15),
        f.model.entered.notified(),
    )
    .await
    .unwrap();
    let goal = f.chat.session_goal(&f.session).unwrap().unwrap();
    assert!(f.chat.set_plan_mode(&f.session, true).is_err());
    let paused = f
        .chat
        .control_session_goal(
            &f.session,
            GoalControl::Pause {
                revision: goal.revision,
            },
        )
        .unwrap()
        .unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(15), running)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    assert_eq!(paused.status, GoalStatus::Paused);
    assert_eq!(
        f.chat.session_goal(&f.session).unwrap(),
        Some(paused.clone())
    );
    assert_eq!(
        deepagent_persistence::run_store::RunStore::new(&f.db)
            .get("goal-paused")
            .unwrap()
            .unwrap()
            .terminal_kind
            .as_deref(),
        Some("cancelled")
    );
    let edited = f
        .chat
        .control_session_goal(
            &f.session,
            GoalControl::Edit {
                revision: paused.revision,
                objective: "A revised marker objective".into(),
            },
        )
        .unwrap()
        .unwrap();
    assert!(Fixture::run(
        &f.chat,
        &f.session,
        "goal-stale",
        GoalRunInput::Resume {
            revision: paused.revision
        }
    )
    .await
    .is_err());
    Fixture::run(
        &f.chat,
        &f.session,
        "goal-resumed",
        GoalRunInput::Resume {
            revision: edited.revision,
        },
    )
    .await
    .unwrap();
    let blocked = f.chat.session_goal(&f.session).unwrap().unwrap();
    assert_eq!(blocked.status, GoalStatus::Blocked);
    assert!(f.model.requests.lock().unwrap()[1]["input"]
        .to_string()
        .contains("A revised marker objective"));
    assert!(f
        .chat
        .control_session_goal(
            &f.session,
            GoalControl::Clear {
                revision: blocked.revision
            }
        )
        .unwrap()
        .is_none());
    assert!(f.chat.set_plan_mode(&f.session, true).unwrap());
}

#[tokio::test]
async fn pauses_auto_continuation_after_repeated_output_or_provider_failure() {
    let f = Fixture::new([
        Reply::Text("No progress."),
        Reply::Text("No progress."),
        Reply::Fail,
    ])
    .await;
    Fixture::run(&f.chat, &f.session, "goal-repeat", Fixture::start())
        .await
        .unwrap();
    let blocked = f.chat.session_goal(&f.session).unwrap().unwrap();
    assert_eq!(blocked.status, GoalStatus::Blocked);
    assert_eq!(f.model.requests.lock().unwrap().len(), 2);
    assert!(Fixture::run(
        &f.chat,
        &f.session,
        "goal-fail",
        GoalRunInput::Resume {
            revision: blocked.revision
        }
    )
    .await
    .is_err());
    let failed = f.chat.session_goal(&f.session).unwrap().unwrap();
    assert_eq!(failed.status, GoalStatus::Blocked);
    assert!(failed.detail.unwrap().contains("run failed"));
    assert_eq!(f.model.requests.lock().unwrap().len(), 3);
}
