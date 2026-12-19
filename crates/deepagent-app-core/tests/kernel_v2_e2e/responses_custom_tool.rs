use super::*;

struct ObservedModel {
    replay: ReplayTransport,
    requests: Mutex<Vec<serde_json::Value>>,
}

#[async_trait]
impl ModelScript for ObservedModel {
    async fn respond(self: Arc<Self>, request: TransportRequest) -> Result<reqwest_sdk::Response> {
        self.requests
            .lock()
            .unwrap()
            .push(serde_json::from_str(&request.body)?);
        self.replay.next_response()
    }
}

#[tokio::test]
async fn default_harness_advertises_registered_patch_as_a_function() {
    let root = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let settings = Arc::new(SettingsService::new(
        db.clone(),
        Arc::new(MockTransport::with_get_json(
            r#"{"object":"list","data":[{"id":"deepseek-v4-flash","object":"model","owned_by":"deepseek"}]}"#,
        )),
        Arc::new(MemorySecretStore::new()),
    ));
    crate::registry_fixture::configure(&settings, "sk-audit-placeholder")
        .await
        .unwrap();
    let model = scripted(ObservedModel {
        replay: ReplayTransport::new([response_text("AUDIT_CUSTOM_TOOL_CAPTURED")]),
        requests: Mutex::new(Vec::new()),
    });
    let chat = ChatService::new(db, settings, model.clone(), root.path());
    chat.run_in_session(
        "Reply briefly without using tools.",
        None,
        None,
        None,
        Vec::new(),
        None,
        false,
        Some("audit-custom-tool-schema"),
        |_| {},
        |_| {},
    )
    .await
    .unwrap();

    let requests = model.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    let tools = requests[0]["tools"].as_array().unwrap();
    assert!(
        !tools.is_empty(),
        "the request must carry the normal tool set"
    );
    let patches: Vec<_> = tools
        .iter()
        .filter(|tool| tool["name"] == "apply_patch")
        .collect();
    assert_eq!(patches.len(), 1);
    assert_eq!(patches[0]["type"], "function");
    assert_eq!(
        patches[0]["parameters"]["required"],
        serde_json::json!(["path", "patch"])
    );
}
