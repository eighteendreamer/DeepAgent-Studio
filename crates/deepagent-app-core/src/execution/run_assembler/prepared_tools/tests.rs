use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;

fn request() -> SubagentRequest {
    serde_json::from_value(serde_json::json!({
        "description":"synthetic forwarding", "prompt":"payload", "subagent_type":"explore",
        "allowed_tools":["read_file"], "model":"offline-model", "effort":"high", "skills":["synthetic"],
        "isolation":"shared", "fork":false, "phase":"review", "label":"probe", "schema":{"type":"object"}
    })).unwrap()
}

#[derive(Default)]
struct Probe {
    calls: Mutex<Vec<&'static str>>,
    flag: Arc<AtomicBool>,
}

impl Probe {
    fn record(&self, method: &'static str) {
        self.calls.lock().unwrap().push(method);
    }

    fn context(&self, context: &ToolExecutionContext) {
        assert!(Arc::ptr_eq(&self.flag, &context.cancel_flag()));
        assert!(
            context.is_cancelled(),
            "do not replace the caller's cancellation context"
        );
        assert_eq!(context.timeout(), Duration::from_secs(7));
    }
}

#[async_trait]
impl SubagentRunner for Probe {
    async fn run(&self, input: SubagentRequest) -> Result<String> {
        assert_eq!(input, request());
        self.record("run");
        Ok("run-output".into())
    }
    async fn run_controlled(
        &self,
        input: SubagentRequest,
        context: ToolExecutionContext,
    ) -> Result<SubagentOutcome> {
        assert_eq!(input, request());
        self.context(&context);
        self.record("run_controlled");
        Ok(SubagentOutcome {
            result: "controlled-output".into(),
            tool_use_count: 3,
            duration_ms: 4,
            tokens: 5,
        })
    }
    async fn start_background(
        &self,
        input: SubagentRequest,
        context: ToolExecutionContext,
    ) -> Result<BackgroundSubagent> {
        assert_eq!(input, request());
        self.context(&context);
        self.record("start_background");
        Ok(BackgroundSubagent {
            id: "child".into(),
            state: "running".into(),
        })
    }
    async fn status(&self, id: &str) -> Result<SubagentStatus> {
        assert_eq!(id, "child");
        self.record("status");
        Ok(SubagentStatus {
            id: id.into(),
            state: "succeeded".into(),
            summary: Some("complete".into()),
            worktree_path: Some("synthetic-worktree".into()),
        })
    }
    async fn cancel(&self, id: &str) -> Result<bool> {
        assert_eq!(id, "child");
        self.record("cancel");
        Ok(true)
    }
    async fn resume(
        &self,
        id: &str,
        prompt: &str,
        context: ToolExecutionContext,
    ) -> Result<String> {
        assert_eq!((id, prompt), ("child", "continuation"));
        self.context(&context);
        self.record("resume");
        Ok("resume-output".into())
    }
    async fn cleanup(&self, id: &str) -> Result<bool> {
        assert_eq!(id, "child");
        self.record("cleanup");
        Ok(true)
    }
}

#[async_trait]
impl PlanExecutor for Probe {
    async fn execute_plan(&self, goal: String) -> Result<PlanExecutionResult> {
        assert_eq!(goal, "goal");
        self.record("execute_plan");
        Ok(PlanExecutionResult {
            report: "plan-output".into(),
            dag_execution: None,
        })
    }
    async fn execute_plan_controlled(
        &self,
        goal: String,
        context: ToolExecutionContext,
    ) -> Result<PlanExecutionResult> {
        assert_eq!(goal, "goal");
        self.context(&context);
        self.record("execute_plan_controlled");
        Ok(PlanExecutionResult {
            report: "controlled-plan-output".into(),
            dag_execution: None,
        })
    }
}

async fn call_every_method(services: &RunToolServices, context: ToolExecutionContext, bound: bool) {
    let run = services.run(request()).await;
    let controlled = services.run_controlled(request(), context.clone()).await;
    let background = services.start_background(request(), context.clone()).await;
    let status = services.status("child").await;
    let cancel = services.cancel("child").await;
    let resume = services
        .resume("child", "continuation", context.clone())
        .await;
    let cleanup = services.cleanup("child").await;
    let plan = services.execute_plan("goal".into()).await;
    let controlled_plan = services
        .execute_plan_controlled("goal".into(), context)
        .await;
    if bound {
        assert_eq!(run.unwrap(), "run-output");
        assert_eq!(
            controlled.unwrap(),
            SubagentOutcome {
                result: "controlled-output".into(),
                tool_use_count: 3,
                duration_ms: 4,
                tokens: 5
            }
        );
        assert_eq!(
            background.unwrap(),
            BackgroundSubagent {
                id: "child".into(),
                state: "running".into()
            }
        );
        assert_eq!(
            status.unwrap().worktree_path.as_deref(),
            Some("synthetic-worktree")
        );
        assert!(cancel.unwrap());
        assert_eq!(resume.unwrap(), "resume-output");
        assert!(cleanup.unwrap());
        assert_eq!(plan.unwrap().report, "plan-output");
        assert_eq!(controlled_plan.unwrap().report, "controlled-plan-output");
    } else {
        for error in [
            run.err(),
            controlled.err(),
            background.err(),
            status.err(),
            cancel.err(),
            resume.err(),
            cleanup.err(),
            plan.err(),
            controlled_plan.err(),
        ] {
            assert!(error.unwrap().to_string().contains("not bound"));
        }
    }
}

#[tokio::test]
async fn h219_prepared_services_reject_before_binding_and_forward_every_existing_method_once() {
    let services = RunToolServices::default();
    let probe = Arc::new(Probe::default());
    probe.flag.store(true, Ordering::Release);
    let context =
        ToolExecutionContext::new(probe.flag.clone()).with_timeout(Duration::from_secs(7));
    call_every_method(&services, context.clone(), false).await;
    assert!(probe.calls.lock().unwrap().is_empty());
    assert!(services
        .0
        .set(BoundRunServices {
            runner: probe.clone(),
            plan: probe.clone()
        })
        .is_ok());
    let replacement = Arc::new(Probe::default());
    assert!(services
        .0
        .set(BoundRunServices {
            runner: replacement.clone(),
            plan: replacement.clone()
        })
        .is_err());
    call_every_method(&services.clone(), context, true).await;
    assert!(replacement.calls.lock().unwrap().is_empty());
    assert_eq!(
        *probe.calls.lock().unwrap(),
        [
            "run",
            "run_controlled",
            "start_background",
            "status",
            "cancel",
            "resume",
            "cleanup",
            "execute_plan",
            "execute_plan_controlled"
        ]
    );
}

#[derive(Default)]
struct NeverTransport(AtomicUsize);

struct MainOnlyComputer(&'static str);
#[async_trait]
impl deepagent_tools::Tool for MainOnlyComputer {
    fn descriptor(&self) -> deepagent_tools::ToolDescriptor {
        deepagent_tools::ToolDescriptor {
            name: self.0.into(),
            description: "assembly-only computer fixture".into(),
            parameters: serde_json::json!({"type":"object"}),
            risk: deepagent_tools::RiskLevel::Medium,
            required_permissions: deepagent_tools::PermissionSet::from_iter_perms([
                deepagent_tools::Permission::ComputerObserve,
                deepagent_tools::Permission::ComputerControl,
            ]),
        }
    }
    async fn invoke(&self, _: serde_json::Value) -> Result<deepagent_tools::ToolOutput> {
        panic!("registry preparation cannot invoke computer tools")
    }
}

#[test]
fn isolated_browser_permissions_follow_main_registry_and_automatic_policy() {
    use deepagent_tools::{Permission, ToolRegistry};
    let mut registry = ToolRegistry::new();
    registry
        .register(Arc::new(MainOnlyComputer("computer_browser")))
        .unwrap();
    for policy in [
        crate::settings::ApprovalPolicy::AutoReview,
        crate::settings::ApprovalPolicy::FullAccess,
    ] {
        let granted = crate::tool_runtime::main_run_permissions(&registry, policy);
        assert!(granted.contains(Permission::ComputerObserve));
        assert!(granted.contains(Permission::ComputerControl));
    }
    let ask = crate::tool_runtime::main_run_permissions(
        &registry,
        crate::settings::ApprovalPolicy::AlwaysAsk,
    );
    assert!(!ask.contains(Permission::ComputerObserve));
    assert!(!ask.contains(Permission::ComputerControl));
    let absent = crate::tool_runtime::main_run_permissions(
        &ToolRegistry::new(),
        crate::settings::ApprovalPolicy::FullAccess,
    );
    assert!(!absent.contains(Permission::ComputerObserve));
}

#[async_trait]
impl HttpTransport for NeverTransport {
    async fn stream(
        &self,
        _: deepagent_models::transport::TransportRequest,
        _: &mut dyn deepagent_models::transport::EventSink,
    ) -> Result<()> {
        self.0.fetch_add(1, Ordering::AcqRel);
        panic!("preparation must not issue a model request")
    }
    async fn get_json(&self, _: &str, _: &str) -> Result<String> {
        self.0.fetch_add(1, Ordering::AcqRel);
        panic!("preparation must not perform model discovery")
    }
}

struct NeverCliDiscovery;
#[async_trait]
impl crate::agent_cli::AgentCliDiscovery for NeverCliDiscovery {
    async fn discover(
        &self,
        _: Arc<AtomicBool>,
    ) -> Result<Vec<deepagent_persistence::agent_cli_store::AgentCliInstallation>> {
        panic!("preparation and queries must not probe the computer")
    }
}

#[tokio::test]
async fn h219_real_main_registry_can_prepare_without_model_credentials_admission_or_execution() {
    let root = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let transport = Arc::new(NeverTransport::default());
    let settings = Arc::new(SettingsService::new(
        db.clone(),
        transport.clone(),
        Arc::new(crate::secret_store::MemorySecretStore::new()),
    ));
    let before_settings = settings.load().unwrap();
    assert!(before_settings.is_some());
    assert!(!settings.view().unwrap().unwrap().configured);
    assert!(db.harness_chat_model_selection().unwrap().is_none());
    let session = deepagent_session::Session::create(&db, &SystemClock, None)
        .unwrap()
        .id();
    let session_id = session.to_string();
    let before = EventStore::new(&db).load_session(session).unwrap();
    let catalog = Arc::new(
        crate::agent_cli::AgentCliService::new(db.clone(), Arc::new(NeverCliDiscovery))
            .unwrap()
            .with_management(Arc::new(
                crate::agent_cli::LocalAgentCliManagementBackend::new(
                    root.path().to_path_buf(),
                    root.path().join("files/runtimes"),
                    Arc::new(crate::RuntimeBroker::new(Arc::new(
                        crate::RuntimeService::new(&[], Arc::new(crate::UnavailableDownloader)),
                    ))),
                    Arc::new(crate::UnavailableDownloader),
                )
                .unwrap(),
            )),
    );
    let chat = ChatService::new(db.clone(), settings.clone(), transport.clone(), root.path())
        .with_agent_cli(catalog.clone());
    assert!(
        chat.agent_cli_tool(true).is_none(),
        "disabled plugin has no tool"
    );
    catalog.set_active(true);
    assert!(
        chat.agent_cli_management_tool(false).is_none(),
        "ineligible runs have no installer"
    );
    assert!(
        chat.agent_cli_tool(false).is_none(),
        "remote run must not see local CLIs"
    );
    let assembler = chat.run_assembler();
    let base = || {
        assembler.base_registry_request(BaseRegistryInputs {
            root: root.path(),
            access: deepagent_builtins::FsAccess::ReadOnly,
            env_mode: None,
            connection_id: None,
            local_exec_mode: Some(crate::settings::LocalExecutionMode::Direct),
            sandbox_backend: None,
            local_command_executor: None,
            bash_external_safety_gate: true,
            session_id: &session_id,
        })
    };
    let prepared = assembler
        .prepare_main_run_tools(MainRunPreparationRequest {
            project_mcp: None,
            lsp_tool: Some(Arc::new(deepagent_builtins::lsp_tools::LspTool::new(
                deepagent_builtins::WorkspaceRoot::new(root.path()),
                Arc::new(
                    crate::lsp_service::LspService::new(
                        root.path(),
                        [(
                            "fixture".into(),
                            serde_json::from_value(serde_json::json!({
                                "command":"intentionally-absent-no-preparation-spawn",
                                "extensionToLanguage":{".rs":"rust"}
                            }))
                            .unwrap(),
                        )]
                        .into_iter()
                        .collect(),
                        None,
                    )
                    .unwrap(),
                ),
            ))),
            terminal_tools: deepagent_builtins::terminal_tools(
                Arc::new(
                    crate::DirectTerminalSessionBackend::with_sqlite_lease_store(
                        Arc::new(crate::TerminalService::with_executor(
                            Arc::new(crate::ProjectService::new(db.clone())),
                            root.path().to_string_lossy(),
                            Arc::new(deepagent_builtins::SystemExecutor),
                        )),
                        crate::settings::TerminalShell::CommandPrompt,
                        db.clone(),
                    )
                    .unwrap(),
                ),
                deepagent_builtins::WorkspaceRoot::new(root.path()),
                "prepare-only-run",
            ),
            policy: crate::settings::ApprovalPolicy::FullAccess,
            main_only_tools: vec![
                Arc::new(MainOnlyComputer("computer")),
                Arc::new(MainOnlyComputer("computer_browser")),
            ],
            browser_tool: None,
            pet_tool: None,
            goal_tool: None,
            agent_cli_tool: chat.agent_cli_tool(true),
            agent_cli_management_tool: chat.agent_cli_management_tool(true),
            base: base(),
            sub_base: base(),
            #[cfg(all(
                feature = "desktop-screen",
                any(windows, target_os = "macos", target_os = "linux")
            ))]
            screen_capture: true,
            plugin_projection: None,
            plugin_registry: None,
            discovered: Arc::default(),
            search_mode: deepagent_builtins::ToolSearchMode::Disabled,
            search_threshold: 100,
        })
        .unwrap();
    #[cfg(all(
        feature = "desktop-screen",
        any(windows, target_os = "macos", target_os = "linux")
    ))]
    {
        assert!(prepared.toolset.registry.get("screen_capture").is_some());
        assert!(prepared.sub_registry.get("screen_capture").is_none());
        assert!(prepared
            .toolset
            .manifest
            .tools
            .iter()
            .any(|schema| schema.function.name == "screen_capture"));
    }
    for name in [
        "task",
        "plan_execute",
        "snip_history",
        "read_file",
        "subagent_discover",
        "subagent_manage",
    ] {
        assert!(
            prepared.toolset.registry.get(name).is_some(),
            "missing real tool {name}"
        );
        assert!(prepared
            .toolset
            .manifest
            .tools
            .iter()
            .any(|tool| tool.function.name == name));
    }
    assert!(prepared.sub_registry.get("task").is_none());
    assert!(prepared
        .toolset
        .registry
        .get("lsp")
        .unwrap()
        .tool
        .should_defer());
    assert!(prepared.sub_registry.get("lsp").is_none());
    assert!(prepared
        .sub_registry
        .get("codegraph_search")
        .unwrap()
        .tool
        .should_defer());
    let mut lazy_registry = prepared.toolset.registry.clone();
    let mut remote = base();
    assert!(child_registry(base(), Some("remote"))
        .unwrap()
        .get("host_capabilities")
        .is_none());
    remote.env_mode = Some("remote");
    remote.connection_id = Some("test");
    remote.executor_factory = Some(Arc::new(|_| Arc::new(deepagent_builtins::SystemExecutor)));
    assert!(build_base_tool_registry(remote)
        .unwrap()
        .0
        .get("host_capabilities")
        .is_none());
    let granted = crate::tool_runtime::main_run_permissions(
        &lazy_registry,
        crate::settings::ApprovalPolicy::FullAccess,
    );
    let before_schema_bytes = serde_json::to_string(&prepared.toolset.manifest.tools)
        .unwrap()
        .len();
    let lazy = crate::tool_manifest::prepare_tool_manifest(
        &mut lazy_registry,
        deepagent_builtins::ToolSearchMode::Enabled,
        Arc::default(),
        0,
        &granted,
    )
    .unwrap();
    assert!(lazy
        .tools
        .iter()
        .any(|t| t.function.name == "host_capabilities"));
    for (registry, main) in [
        (&prepared.toolset.registry, true),
        (prepared.sub_registry.as_ref(), false),
    ] {
        let output = registry
            .invoke(
                "host_capabilities",
                serde_json::json!({}),
                &PermissionSet::read_only(),
                false,
            )
            .await
            .unwrap();
        assert!(output.ok);
        assert_eq!(output.value["workspace"]["write_scope"], "none");
        assert_eq!(output.value["runtimes"], serde_json::json!({}));
        let lookup = registry
            .invoke(
                "host_capabilities",
                serde_json::json!({"programs":["das-unknown-command-42851"]}),
                &PermissionSet::read_only(),
                false,
            )
            .await
            .unwrap();
        assert_eq!(
            lookup.value["runtimes"]["das-unknown-command-42851"]["status"],
            "not_found"
        );
        let names = &output.value["execution"]["registered_tools"];
        if main {
            assert!(!names
                .as_array()
                .unwrap()
                .iter()
                .any(|name| name == "run_process"));
        } else {
            assert!(names.is_null());
        }
    }
    assert_eq!(
        lazy.tools
            .iter()
            .filter(|tool| tool.function.name == "subagent_discover")
            .count(),
        1
    );
    assert!(prepared.sub_registry.get("subagent_discover").is_none());
    assert!(prepared.sub_registry.get("subagent_manage").is_none());
    let query = prepared
        .toolset
        .registry
        .invoke(
            "subagent_discover",
            serde_json::json!({"action":"inspect","cli_id":"codex"}),
            &PermissionSet::read_only(),
            false,
        )
        .await
        .unwrap();
    assert!(query.ok);
    assert_eq!(query.value["scope"], "local_machine");
    catalog.set_active(false);
    assert!(chat.agent_cli_tool(true).is_none());
    assert!(prepared
        .toolset
        .registry
        .invoke(
            "subagent_discover",
            serde_json::json!({}),
            &PermissionSet::read_only(),
            false
        )
        .await
        .is_err());
    let after = serde_json::to_string(&lazy.tools).unwrap().len();
    eprintln!(
        "main registry schema before={before_schema_bytes} after={after}; tools {} -> {}",
        prepared.toolset.manifest.tools.len(),
        lazy.tools.len()
    );
    assert!(
        after < before_schema_bytes,
        "discovery must reduce the real main-run manifest"
    );
    for name in [
        "exec_command",
        "read_process",
        "write_stdin",
        "stop_process",
    ] {
        assert!(prepared.toolset.registry.get(name).is_some());
        assert!(prepared
            .toolset
            .manifest
            .tools
            .iter()
            .any(|tool| tool.function.name == name));
        assert!(
            prepared.sub_registry.get(name).is_none(),
            "PTY lease must not enter child runs"
        );
    }
    db.with_conn(|conn| {
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM execution_leases", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(count, 0, "preparing tools must not open a terminal");
        Ok(())
    })
    .unwrap();
    for name in ["computer", "computer_browser"] {
        assert!(prepared.toolset.registry.get(name).is_some());
        assert!(prepared
            .toolset
            .manifest
            .tools
            .iter()
            .any(|tool| tool.function.name == name));
        assert!(
            prepared.sub_registry.get(name).is_none(),
            "computer grants never enter subagent registry"
        );
    }
    for (name, arguments) in [
        (
            "task",
            serde_json::json!({"description":"probe", "prompt":"must not execute"}),
        ),
        (
            "plan_execute",
            serde_json::json!({"goal":"must not execute"}),
        ),
    ] {
        let output = prepared
            .toolset
            .registry
            .get(name)
            .unwrap()
            .tool
            .invoke(arguments)
            .await
            .unwrap();
        assert!(!output.ok);
        assert!(output.value["error"]
            .as_str()
            .unwrap()
            .contains("not bound"));
    }
    assert_eq!(transport.0.load(Ordering::Acquire), 0);
    assert_eq!(settings.load().unwrap(), before_settings);
    assert!(!settings.view().unwrap().unwrap().configured);
    assert!(db.harness_chat_model_selection().unwrap().is_none());
    assert!(deepagent_persistence::run_store::RunStore::new(&db)
        .list_for_session(&session_id)
        .unwrap()
        .is_empty());
    assert_eq!(EventStore::new(&db).load_session(session).unwrap(), before);
    assert!(!root.path().join(".deepagent").exists());
}

#[tokio::test]
async fn git_worktree_main_binding_rebuild_does_not_enter_child_toolsets() {
    let root = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let transport = Arc::new(NeverTransport::default());
    let settings = Arc::new(SettingsService::new(
        db.clone(),
        transport.clone(),
        Arc::new(crate::MemorySecretStore::new()),
    ));
    let session = deepagent_session::Session::create(&db, &SystemClock, None)
        .unwrap()
        .id();
    deepagent_workspace::git_sdk::ensure_repository(root.path()).unwrap();
    let mut config = std::fs::read_to_string(root.path().join(".git/config")).unwrap();
    config.push_str("\n[user]\nname = Fixture\nemail = fixture@example.invalid\n[commit]\ngpgsign = false\n[core]\nhooksPath = disabled-fixture-hooks\n");
    std::fs::write(root.path().join(".git/config"), config).unwrap();
    std::fs::write(root.path().join("base.txt"), "fixture").unwrap();
    for request in [
        deepagent_workspace::git_sdk::WriteRequest::Stage { paths: None },
        deepagent_workspace::git_sdk::WriteRequest::Commit {
            message: "fixture".into(),
            paths: None,
        },
    ] {
        request.execute(root.path()).unwrap();
    }
    let chat = ChatService::new(db, settings, transport, root.path());
    let assembler = chat.run_assembler();
    let session_id = session.to_string();
    let build = |persistent: bool| {
        let mut request = assembler.base_registry_request(BaseRegistryInputs {
            root: root.path(),
            access: deepagent_builtins::FsAccess::Full,
            env_mode: None,
            connection_id: None,
            local_exec_mode: Some(crate::settings::LocalExecutionMode::Direct),
            sandbox_backend: None,
            local_command_executor: None,
            bash_external_safety_gate: true,
            session_id: &session_id,
        });
        request.worktree_session_id = persistent.then_some(session);
        build_base_tool_registry(request).unwrap().0
    };
    let main = build(true);
    let result = main
        .get("enter_worktree")
        .unwrap()
        .tool
        .invoke(serde_json::json!({"name":"main-binding"}))
        .await
        .unwrap();
    assert!(result.ok, "{}", result.value);
    drop(main);
    let child = build(false);
    assert!(
        !child
            .get("exit_worktree")
            .unwrap()
            .tool
            .invoke(serde_json::json!({"action":"remove","discard_changes":true}))
            .await
            .unwrap()
            .ok
    );
    let main = build(true);
    assert!(
        main.get("exit_worktree")
            .unwrap()
            .tool
            .invoke(serde_json::json!({"action":"remove"}))
            .await
            .unwrap()
            .ok
    );
}
