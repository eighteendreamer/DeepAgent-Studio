//! Scripted provider only. Admission, discovery, dispatch, observations and
//! durable run events all use the production chat path.
use super::*;
use deepagent_app_core::{
    McpServerDto, McpService, RuntimeBroker, RuntimeService, UnavailableDownloader,
};
use serde_json::{json, Value};

const QUERIES: [&str; 7] = [
    "self_status",
    "self_capabilities",
    "self_config_get",
    "self_mcp_list",
    "self_resource_list",
    "self_diagnosis_run",
    "self_storage_inspect",
];
struct InspectionScript {
    inner: ReplayTransport,
    runtime_dir: PathBuf,
    at_dispatch: Arc<Mutex<Option<Vec<(PathBuf, Vec<u8>)>>>>,
    requests: Arc<Mutex<Vec<Value>>>,
}

#[async_trait]
impl ModelScript for InspectionScript {
    async fn respond(self: Arc<Self>, request: TransportRequest) -> Result<reqwest_sdk::Response> {
        // Hook assembly resolves the process environment before the first
        // model request. Compare the cache across the tool calls themselves.
        self.at_dispatch
            .lock()
            .unwrap()
            .get_or_insert_with(|| cache_snapshot(&self.runtime_dir));
        self.requests
            .lock()
            .unwrap()
            .push(serde_json::from_str(&request.body).unwrap());
        self.inner.next_response()
    }
}

fn cache_snapshot(root: &std::path::Path) -> Vec<(PathBuf, Vec<u8>)> {
    let dir = root.join(".probe-cache");
    if !dir.exists() {
        return vec![];
    }
    let mut files = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| {
            let path = entry.unwrap().path();
            let bytes = std::fs::read(&path).unwrap();
            (path, bytes)
        })
        .collect::<Vec<_>>();
    files.sort();
    files
}

#[tokio::test]
async fn discovers_all_seven_and_persists_redacted_tool_roundtrips() {
    let root = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let settings = Arc::new(SettingsService::new(
        db.clone(),
        Arc::new(MockTransport::with_get_json(
            r#"{"data":[{"id":"deepseek-v4-flash","object":"model","owned_by":"deepseek"}]}"#,
        )),
        Arc::new(MemorySecretStore::new()),
    ));
    crate::registry_fixture::configure(&settings, "inspection-placeholder-key")
        .await
        .unwrap();
    settings
        .set_tool_search_mode(deepagent_builtins::ToolSearchMode::Enabled)
        .unwrap();
    settings.set_workspace_tools_enabled(false).unwrap();
    let mcp = Arc::new(McpService::new(db.clone()));
    let server: McpServerDto = serde_json::from_value(json!({"name":"fixture-mcp","transport":"http","enabled":false,
        "url":"https://example.invalid/MCP_PRIVATE_URL","headers":{"Authorization":"MCP_PRIVATE_HEADER"}})).unwrap();
    mcp.upsert(server).unwrap();
    let runtime_dir = root.path().join("managed");
    let runtime = Arc::new(RuntimeService::new(
        std::slice::from_ref(&runtime_dir),
        Arc::new(UnavailableDownloader),
    ));
    runtime.apply_workspace_tools_enabled(false);
    let before_settings = settings.load().unwrap();
    let before_mcp = serde_json::to_value(mcp.list().unwrap()).unwrap();
    let requests = Arc::new(Mutex::new(Vec::new()));
    let at_dispatch = Arc::new(Mutex::new(None));
    let transport = scripted(InspectionScript {
        runtime_dir: runtime_dir.clone(),
        at_dispatch: at_dispatch.clone(),
        inner: ReplayTransport::new([
            response_function_call(
                "lookup",
                "tool_search",
                json!({"query":format!("select:{}",QUERIES[1..].join(",")),"max_results":10}),
            ),
            response_function_calls(
                QUERIES
                    .iter()
                    .map(|&name| (name, name, json!({})))
                    .collect(),
            ),
            response_text("已核对本轮配置和托管资源。"),
        ]),
        requests: requests.clone(),
    });
    let chat = ChatService::new(db, settings.clone(), transport, root.path())
        .with_mcp(mcp.clone())
        .with_runtime_broker(Arc::new(RuntimeBroker::new(runtime)));
    let run_id = "self-management-read-only";
    chat.run_in_session(
        "检查 DeepAgent Studio 自身的配置、MCP、资源、存储和诊断，只读。",
        None,
        None,
        None,
        Vec::new(),
        None,
        false,
        Some(run_id),
        |_| {},
        |_| {},
    )
    .await
    .unwrap();
    let events = chat.run_events(run_id, None).unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|e| e.event_type == "run_terminal" && e.data["kind"] == "succeeded")
            .count(),
        1
    );
    let requests = requests.lock().unwrap();
    assert_eq!(requests.len(), 3);
    let advertised = |index: usize, name: &str| {
        requests[index]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["name"] == name || t["function"]["name"] == name)
    };
    assert!(advertised(0, "tool_search"));
    for name in QUERIES {
        assert_eq!(
            advertised(0, name),
            name == "self_status",
            "initial visibility of {name}"
        );
        assert!(advertised(1, name), "missing schema {name}");
        let matching = |kind: &str| {
            events
                .iter()
                .filter(|e| e.event_type == kind && e.data["call_id"] == name)
                .count()
        };
        assert_eq!(matching("tool_started"), 1, "{name}");
        assert_eq!(matching("tool_completed"), 1, "{name}");
        assert!(
            events.iter().any(|e| e.event_type == "tool_completed"
                && e.data["call_id"] == name
                && e.data["ok"] == true),
            "{name}"
        );
    }
    let observed = requests[2]["input"].to_string();
    for expected in [
        "fixture-mcp",
        "user_global",
        "workspaceToolsEnabled",
        "selfManagement",
        "node-24",
        "dataVolumeAvailableBytes",
        "metadata_only_no_execution_or_PATH",
        "effectiveRun",
    ] {
        assert!(
            observed.contains(expected),
            "missing tool result {expected}"
        );
    }
    for marker in ["MCP_PRIVATE_", "inspection-placeholder-key"] {
        assert!(!requests.iter().any(|r| r.to_string().contains(marker)));
        assert!(!events.iter().any(|e| e.data.to_string().contains(marker)));
    }
    assert_eq!(settings.load().unwrap(), before_settings);
    assert_eq!(
        serde_json::to_value(mcp.list().unwrap()).unwrap(),
        before_mcp
    );
    assert!(at_dispatch.lock().unwrap().as_ref() == Some(&cache_snapshot(&runtime_dir)));
}
