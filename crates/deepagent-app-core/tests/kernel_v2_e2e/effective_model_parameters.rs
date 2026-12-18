//! H-54 historical repair: resolved settings survive retry and a real tool turn.
use super::*;
use deepagent_app_core::{settings::ResponsesApiSettings, HarnessRunOverrides, RuntimeEvent};
use deepagent_models::ReasoningEffort;

pub(super) struct RetryToolAttempts {
    pub(super) requests: Arc<Mutex<Vec<serde_json::Value>>>,
    first_status: u16,
    call_id: &'static str,
}

impl RetryToolAttempts {
    pub(super) fn new(first_status: u16, call_id: &'static str) -> Self {
        Self {
            requests: Default::default(),
            first_status,
            call_id,
        }
    }
}

#[async_trait]
impl HttpTransport for RetryToolAttempts {
    fn sdk_runtime(&self) -> Result<deepagent_models::sdk::SdkRuntime> {
        let requests = self.requests.clone();
        let (status, call_id) = (self.first_status, self.call_id);
        sdk_fixture::routed_status(
            move |request| {
                let attempt = {
                    let mut requests = requests.lock().unwrap();
                    requests.push(sdk_fixture::body(request));
                    requests.len()
                };
                let events = match attempt {
                    1 => {
                        let code = match status {
                            429 => "rate_limit_exceeded",
                            503 => "service_unavailable",
                            _ => panic!("unexpected retry status"),
                        };
                        let error = serde_json::json!({"error":{
                            "code":code,"message":"synthetic transient failure"
                        }});
                        return (status, error.to_string());
                    }
                    2 => response_function_call(
                        call_id,
                        "read_file",
                        serde_json::json!({"path":"control.txt"}),
                    ),
                    3 => response_text("Read complete"),
                    _ => panic!("unexpected model attempt {attempt}"),
                };
                (
                    200,
                    sequence_fixture::numbered(events)
                        .iter()
                        .map(|event| format!("data: {event}\n\n"))
                        .collect(),
                )
            },
            |_| {},
        )
    }

    async fn stream(&self, _: TransportRequest, _: &mut dyn EventSink) -> Result<()> {
        panic!("retry audit must use SDK HTTP")
    }
}

async fn configured_settings(db: Arc<Database>) -> Arc<SettingsService> {
    let settings = Arc::new(SettingsService::new(
        db.clone(),
        Arc::new(MockTransport::with_get_json(
            r#"{"data":[{"id":"deepseek-v4-flash","context_window":1000000,"max_output_tokens":131072}]}"#,
        )),
        Arc::new(MemorySecretStore::new()),
    ));
    crate::registry_fixture::configure(&settings, "h54-synthetic")
        .await
        .unwrap();
    // Make the non-identity medium mapping explicit on this connection.
    reasoning_capability::declare_efforts(
        &settings,
        "deepseek-v4-flash",
        "low",
        serde_json::json!({"off":"none","low":"low","medium":"high","high":"high","max":"max"}),
    );
    settings.set_reasoning_effort(ReasoningEffort::Max).unwrap();
    db.seed_responses_settings(ResponsesApiSettings {
        reasoning_effort: Some("high".into()),
        max_output_tokens: Some(512),
        ..Default::default()
    })
    .unwrap();
    db.seed_responses_developer_json(r#"{"reasoning":{"effort":"none"},"max_output_tokens":768}"#)
        .unwrap();
    settings
}

#[tokio::test]
async fn h54_effective_parameters_survive_project_run_precedence_retry_and_tool_turn() {
    for (project_key, run_effort, expected) in [
        (None, None, "max"),
        (Some("reasoningEffort"), None, "low"),
        (Some("reasoning_effort"), Some("none"), "none"),
        (Some("reasoning_effort"), Some("medium"), "high"),
    ] {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("control.txt"), "H54 synthetic control").unwrap();
        if let Some(key) = project_key {
            std::fs::create_dir(root.path().join(".deepagent")).unwrap();
            std::fs::write(
                root.path().join(".deepagent/settings.json"),
                serde_json::json!({(key):"low"}).to_string(),
            )
            .unwrap();
        }
        let db = Arc::new(Database::open_in_memory().unwrap());
        let settings = configured_settings(db.clone()).await;
        let transport = Arc::new(RetryToolAttempts::new(429, "h54-read"));
        let snapshots = Arc::new(Mutex::new(Vec::new()));
        let captured = snapshots.clone();
        let chat = ChatService::new(db, settings, transport.clone(), root.path());
        chat.run_in_session_with_overrides(
            "Read control.txt and acknowledge it.",
            None,
            None,
            None,
            vec![],
            None,
            false,
            Some("h54-effective-parameters"),
            HarnessRunOverrides {
                reasoning_effort: run_effort.map(str::to_owned),
                ..Default::default()
            },
            move |event| {
                if let RuntimeEvent::ContextUsage { snapshot } = event {
                    captured
                        .lock()
                        .unwrap()
                        .push(snapshot.reserved_output_tokens);
                }
            },
            |_| panic!("a synthetic workspace read must not request approval"),
        )
        .await
        .unwrap();
        let requests = transport.requests.lock().unwrap();
        assert_eq!(requests.len(), 3, "one retry and one tool continuation");
        for body in requests.iter() {
            assert_eq!(body["reasoning"]["effort"], expected);
            assert_eq!(body["max_output_tokens"], 768);
        }
        assert!(requests[2]["input"].as_array().unwrap().iter().any(|item| {
            item["type"] == "function_call_output"
                && item["call_id"] == "h54-read"
                && item["output"].to_string().contains("H54 synthetic control")
        }));
        let snapshots = snapshots.lock().unwrap();
        assert!(!snapshots.is_empty());
        assert!(snapshots.iter().all(|value| *value == 768));
        let events = chat.run_events("h54-effective-parameters", None).unwrap();
        let terminals: Vec<_> = events
            .iter()
            .filter(|event| event.event_type == "run_terminal")
            .collect();
        assert_eq!(terminals.len(), 1);
        assert_eq!(terminals[0].data["kind"], "succeeded");
        assert_eq!(
            std::fs::read_to_string(root.path().join("control.txt")).unwrap(),
            "H54 synthetic control"
        );
    }
}

#[tokio::test]
async fn h54_invalid_run_effort_is_rejected_before_transport() {
    let root = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let settings = configured_settings(db.clone()).await;
    let transport = Arc::new(RetryToolAttempts::new(429, "h54-read"));
    let chat = ChatService::new(db, settings, transport.clone(), root.path());
    for value in ["simple", "deep", "ultra", "unknown"] {
        let error = chat
            .run_in_session_with_overrides(
                "This invalid run must not dispatch.",
                None,
                None,
                None,
                vec![],
                None,
                false,
                None,
                HarnessRunOverrides {
                    reasoning_effort: Some(value.into()),
                    ..Default::default()
                },
                |_| {},
                |_| panic!("invalid model configuration must fail before tools"),
            )
            .await
            .unwrap_err();
        assert!(error.to_string().contains("reasoning effort"), "{error}");
        assert!(transport.requests.lock().unwrap().is_empty());
    }
}
