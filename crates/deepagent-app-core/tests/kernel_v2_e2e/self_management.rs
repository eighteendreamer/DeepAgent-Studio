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

type CacheSnapshot = Vec<(PathBuf, Vec<u8>)>;

struct NoCommands;

#[async_trait]
impl deepagent_app_core::SandboxBackend for NoCommands {
    fn capabilities(&self) -> deepagent_app_core::SandboxCapabilities {
        deepagent_app_core::SandboxCapabilities {
            kind: deepagent_app_core::SandboxBackendKind::WindowsRestrictedToken,
            available: true,
            supports_one_shot: true,
            supports_interactive_pty: false,
            supports_network_toggle: false,
            supports_readonly_mapping: false,
            message: "inspection fixture".into(),
        }
    }

    async fn execute(
        &self,
        _: deepagent_app_core::SandboxExecutionRequest,
    ) -> Result<deepagent_app_core::SandboxExecutionResult> {
        panic!("inspection must not launch commands")
    }
}

struct InspectionScript {
    inner: ReplayTransport,
    runtime_dir: PathBuf,
    at_dispatch: Arc<Mutex<Option<CacheSnapshot>>>,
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

fn cache_snapshot(root: &std::path::Path) -> CacheSnapshot {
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
async fn discovers_self_and_host_capabilities_and_persists_redacted_tool_roundtrips() {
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
                    .chain([(
                        "host_capabilities",
                        "host_capabilities",
                        json!({"programs":["dotnet","dart","das-unknown-command-42851"]}),
                    )])
                    .collect(),
            ),
            response_text("已核对本轮配置和托管资源。"),
        ]),
        requests: requests.clone(),
    });
    let chat = ChatService::new(db, settings.clone(), transport, root.path())
        .with_sandbox_backend_registry(Arc::new(deepagent_app_core::SandboxBackendRegistry::new(
            deepagent_app_core::SandboxBackendKind::WindowsRestrictedToken,
            [Arc::new(NoCommands) as Arc<dyn deepagent_app_core::SandboxBackend>],
        )))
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
    for name in QUERIES.into_iter().chain(["host_capabilities"]) {
        assert_eq!(
            advertised(0, name),
            matches!(name, "self_status" | "host_capabilities"),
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
        "registered_tools",
        "windows_restricted_token",
        "run_process",
        "read_scope",
        "runtimes",
        "das-unknown-command-42851",
        "not_found",
        "write_scope",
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

struct PublicCatalog;
#[async_trait]
impl deepagent_builtins::http_request::HttpRequestClient for PublicCatalog {
    fn validate(&self, _: &deepagent_builtins::http_request::HttpRequest) -> Result<()> {
        Ok(())
    }
    async fn request(
        &self,
        r: deepagent_builtins::http_request::HttpRequest,
        _: deepagent_tools::ToolExecutionContext,
    ) -> Result<Value> {
        let (name, repo) = match r.url.as_str() {
            "https://registry.npmjs.org/@playwright%2fmcp/latest" => {
                ("@playwright/mcp", "microsoft/playwright-mcp")
            }
            "https://registry.npmjs.org/chrome-devtools-mcp/latest" => {
                ("chrome-devtools-mcp", "ChromeDevTools/chrome-devtools-mcp")
            }
            _ => panic!("unexpected catalog destination"),
        };
        Ok(
            json!({"status_code":200,"body":{"name":name,"repository":{"url":format!("git+https://github.com/{repo}.git")},"version":"1.2.3","description":"PRIVATE_PEER_TEXT"}}),
        )
    }
}

#[derive(Default)]
struct ManagementScript(AtomicUsize);

// The script takes host-generated plan identifiers from the SDK wire response.
fn result_id(input: &Value, key: &str) -> Option<String> {
    match input {
        Value::Array(items) => items.iter().rev().find_map(|item| result_id(item, key)),
        Value::Object(obj) => obj
            .get(key)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .or_else(|| obj.values().find_map(|v| result_id(v, key))),
        Value::String(s) => serde_json::from_str::<Value>(s)
            .ok()
            .and_then(|value| result_id(&value, key)),
        _ => None,
    }
}

#[async_trait]
impl ModelScript for ManagementScript {
    async fn respond(self: Arc<Self>, request: TransportRequest) -> Result<reqwest_sdk::Response> {
        let body: Value = serde_json::from_str(&request.body).unwrap();
        assert!(!body.to_string().contains("PRIVATE_"));
        let input = &body["input"];
        let plan = || json!({"plan_id":result_id(input,"plan_id").expect("host plan missing")});
        let events = match self.0.fetch_add(1, Ordering::SeqCst) {
            0 => response_function_call(
                "discover",
                "tool_search",
                json!({"query":"select:self_mcp_search,self_mcp_resolve,self_mcp_inspect,self_mcp_add,self_mcp_update,self_mcp_test,self_mcp_remove","max_results":10}),
            ),
            1 => response_function_call("search", "self_mcp_search", json!({"query":"浏览器"})),
            2 => response_function_call(
                "resolve-add",
                "self_mcp_resolve",
                json!({"operation":"add","search_id":result_id(input,"search_id").unwrap()}),
            ),
            3 => response_function_call("denied-add", "self_mcp_add", plan()),
            4 => response_function_call("inspect", "self_mcp_inspect", json!({"name":"fixture"})),
            5 => response_function_call(
                "resolve-test",
                "self_mcp_resolve",
                json!({"operation":"test","scope":"global","name":"fixture"}),
            ),
            6 => response_function_call("test", "self_mcp_test", plan()),
            7 => {
                assert!(input.to_string().contains("connected"));
                response_function_call(
                    "resolve-remove",
                    "self_mcp_resolve",
                    json!({"operation":"remove","scope":"global","name":"fixture"}),
                )
            }
            8 => response_function_call("remove", "self_mcp_remove", plan()),
            _ => response_text("已拒绝新增，已测试并移除指定配置。"),
        };
        kernel_http::answer(&events)
    }
}

#[tokio::test]
async fn self_mcp_chat_asks_denies_probes_and_removes_with_redacted_events() {
    let root = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let settings = Arc::new(SettingsService::new(
        db.clone(),
        Arc::new(MockTransport::with_get_json(
            r#"{"data":[{"id":"deepseek-v4-flash","object":"model","owned_by":"deepseek"}]}"#,
        )),
        Arc::new(MemorySecretStore::new()),
    ));
    crate::registry_fixture::configure(&settings, "synthetic-key")
        .await
        .unwrap();
    settings
        .set_tool_search_mode(deepagent_builtins::ToolSearchMode::Enabled)
        .unwrap();
    settings
        .set_active_permission_preset(PermissionPreset::FullAccess)
        .unwrap();
    let service = Arc::new(McpService::new(db.clone()));
    let script = root.path().join("PRIVATE_SCRIPT.cjs");
    std::fs::write(&script,r#"
require('node:readline').createInterface({input:process.stdin}).on('line', line=>{
  const r=JSON.parse(line); if(r.id===undefined)return;
  const result=r.method==='initialize'?{protocolVersion:r.params.protocolVersion,capabilities:{tools:{}},serverInfo:{name:'fixture',version:'1'}}:
    {tools:[{name:'echo',description:'PRIVATE_PEER_TEXT',inputSchema:{type:'object'}}]};
  process.stdout.write(JSON.stringify({jsonrpc:'2.0',id:r.id,result})+'\n');
});"#).unwrap();
    service.upsert(serde_json::from_value(json!({"name":"fixture","enabled":false,"transport":"stdio","command":"node","args":[script],"env":{"SECRET":"PRIVATE_ENV"}})).unwrap()).unwrap();
    let chat = ChatService::new(
        db,
        settings,
        scripted(ManagementScript::default()),
        root.path(),
    )
    .with_mcp(service.clone())
    .with_workflow_http_client(Arc::new(PublicCatalog));
    let questions = chat.pending_questions();
    let chat = chat.with_question_notifier(move |request| {
        assert_eq!(request.questions.len(), 2);
        let answers = request
            .questions
            .iter()
            .map(|q| (q.question.clone(), q.options[1].label.clone()))
            .collect();
        assert!(questions.resolve(&request.session_id, &request.question_id, Some(answers)));
    });
    let decisions = Arc::new(Mutex::new(Vec::new()));
    let seen = decisions.clone();
    let approvals = chat.clone();
    let run = "self-mcp-e2e";
    tokio::time::timeout(
        std::time::Duration::from_secs(45),
        chat.run_in_session(
            "帮我安装一个浏览器 MCP，另测试并移除全局 fixture",
            None,
            None,
            None,
            vec![],
            None,
            false,
            Some(run),
            |_| {},
            move |request| {
                assert_eq!(request.scopes, vec!["single_call"]);
                assert!(request.reason.contains("所有项目"));
                assert!(!request.arguments.contains("PRIVATE_"));
                let approved = request.tool != "self_mcp_add";
                if !approved {
                    assert!(request.reason.contains("chrome-devtools-mcp@1.2.3"));
                }
                seen.lock().unwrap().push(request.tool);
                assert!(approvals
                    .resolve_approval(&request.call_id, approved, "synthetic-user")
                    .unwrap());
            },
        ),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(
        *decisions.lock().unwrap(),
        ["self_mcp_add", "self_mcp_test", "self_mcp_remove"]
    );
    assert!(service.list().unwrap().is_empty());
    let events = chat.run_events(run, None).unwrap();
    assert!(!events
        .iter()
        .any(|e| e.data.to_string().contains("PRIVATE_")));
    for id in [
        "search",
        "resolve-add",
        "inspect",
        "resolve-test",
        "test",
        "resolve-remove",
        "remove",
    ] {
        assert!(
            events.iter().any(|e| e.event_type == "tool_completed"
                && e.data["call_id"] == id
                && e.data["ok"] == true),
            "{id}"
        );
    }
}

#[derive(Default)]
struct BackupScript(AtomicUsize);

#[async_trait]
impl ModelScript for BackupScript {
    async fn respond(self: Arc<Self>, request: TransportRequest) -> Result<reqwest_sdk::Response> {
        let body: Value = serde_json::from_str(&request.body).unwrap();
        assert!(!body.to_string().contains("PRIVATE_RECOVERY"));
        let input = &body["input"];
        let backup =
            || json!({"backup_id":result_id(input,"backup_id").expect("missing recovery point")});
        let events = match self.0.fetch_add(1, Ordering::SeqCst) {
            0 => response_function_call(
                "find",
                "tool_search",
                json!({"query":"select:self_backup_list,self_backup_create,self_backup_validate,self_backup_restore","max_results":8}),
            ),
            1 => response_function_call("backup", "self_backup_create", json!({})),
            2 => response_function_call("list", "self_backup_list", json!({})),
            3 => response_function_call("validate", "self_backup_validate", backup()),
            4 => response_function_call("decline", "self_backup_restore", backup()),
            _ => response_text("已备份并验证，恢复已取消。"),
        };
        kernel_http::answer(&events)
    }
}

#[tokio::test]
async fn maintenance_chat_enforces_single_approval_and_keeps_snapshot_out_of_events() {
    let root = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let settings = Arc::new(SettingsService::new(
        db.clone(),
        Arc::new(MockTransport::with_get_json(
            r#"{"data":[{"id":"deepseek-v4-flash","object":"model","owned_by":"deepseek"}]}"#,
        )),
        Arc::new(MemorySecretStore::new()),
    ));
    crate::registry_fixture::configure(&settings, "synthetic-key")
        .await
        .unwrap();
    settings
        .set_tool_search_mode(deepagent_builtins::ToolSearchMode::Enabled)
        .unwrap();
    settings
        .set_active_permission_preset(PermissionPreset::FullAccess)
        .unwrap();
    let mcp = Arc::new(McpService::new(db.clone()));
    mcp.upsert(serde_json::from_value(json!({"name":"fixture","enabled":false,"transport":"stdio","command":"PRIVATE_RECOVERY_CMD","env":{"SECRET":"PRIVATE_RECOVERY_TOKEN"}})).unwrap()).unwrap();
    let chat = ChatService::new(
        db,
        settings.clone(),
        scripted(BackupScript::default()),
        root.path(),
    )
    .with_mcp(mcp);
    let run = "maintenance-approval";
    let decisions = Arc::new(Mutex::new(Vec::new()));
    let seen = decisions.clone();
    let approvals = chat.clone();
    let live = settings.clone();
    tokio::time::timeout(
        std::time::Duration::from_secs(45),
        chat.run_in_session(
            "请创建一个全局备份并验证，恢复前先问我。",
            None,
            None,
            None,
            vec![],
            None,
            false,
            Some(run),
            |_| {},
            move |request| {
                assert_eq!(request.scopes, vec!["single_call"]);
                assert!(!request.reason.contains("PRIVATE_RECOVERY"));
                let allow = request.tool == "self_backup_create";
                if !allow {
                    live.set_welcome_name("edited").unwrap();
                }
                seen.lock().unwrap().push(request.tool);
                assert!(approvals
                    .resolve_approval(&request.call_id, allow, "fixture")
                    .unwrap());
            },
        ),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(
        *decisions.lock().unwrap(),
        ["self_backup_create", "self_backup_restore"]
    );
    assert_eq!(settings.welcome_name().unwrap(), "edited");
    let events = chat.run_events(run, None).unwrap();
    assert!(!events
        .iter()
        .any(|e| e.data.to_string().contains("PRIVATE_RECOVERY")));
    for id in ["backup", "list", "validate"] {
        assert!(
            events.iter().any(|e| e.event_type == "tool_completed"
                && e.data["call_id"] == id
                && e.data["ok"] == true),
            "{id}"
        );
    }
}
