use async_trait::async_trait;
use deepagent_app_core::agent_cli::{
    AgentCliBackend, AgentCliCallbacks, AgentCliDiscovery, AgentCliExecution,
    AgentCliManagementBackend, AgentCliManagementLog, AgentCliManagementOperation,
    AgentCliManagementOutcome, AgentCliManagementPreview, AgentCliManagementProgress,
    AgentCliManagementProgressFn, AgentCliManagementRequest, AgentCliPreparedManagement,
    AgentCliService,
};
use deepagent_core::{CoreError, Result};
use deepagent_persistence::{agent_cli_store::AgentCliInstallation, Database};
use deepagent_tools::ToolExecutionContext;
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc,
};

struct NeverDiscover;
#[async_trait]
impl AgentCliDiscovery for NeverDiscover {
    async fn discover(&self, _: Arc<AtomicBool>) -> Result<Vec<AgentCliInstallation>> {
        panic!("management must project its result, not start a global scan");
    }
}

struct RunningBackend {
    started: Arc<tokio::sync::Notify>,
    stopped: Arc<AtomicBool>,
}
#[async_trait]
impl AgentCliBackend for RunningBackend {
    fn supports(&self, _: &str) -> bool {
        true
    }
    async fn execute(
        &self,
        _: AgentCliExecution,
        _: Arc<dyn AgentCliCallbacks>,
        context: ToolExecutionContext,
    ) -> Result<deepagent_builtins::SubagentOutcome> {
        self.started.notify_one();
        context.cancelled().await;
        self.stopped.store(true, Ordering::SeqCst);
        Err(CoreError::other("fixture cancelled"))
    }
}
struct Deny;
#[async_trait]
impl AgentCliCallbacks for Deny {
    async fn approve(&self, _: &str, _: &str, _: serde_json::Value) -> bool {
        false
    }
    fn progress(&self, _: &str, _: &str) {}
}

#[tokio::test]
async fn management_revokes_and_drains_active_cli_tasks_before_mutation() {
    use deepagent_persistence::agent_cli_store::AgentCliStore;
    let scratch = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target")
        .canonicalize()
        .unwrap();
    let root = tempfile::tempdir_in(scratch).unwrap();
    let binary = root.path().join("fixture.exe");
    std::fs::write(&binary, "never executed").unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    AgentCliStore::new(&db)
        .replace_discovery(
            &[AgentCliInstallation {
                cli_id: "gemini".into(),
                path: binary.to_string_lossy().into_owned(),
                version: Some("1.0.0".into()),
                source: "path".into(),
                probe_status: "detected".into(),
                checked_at: 1,
            }],
            1,
        )
        .unwrap();
    let started = Arc::new(tokio::sync::Notify::new());
    let stopped = Arc::new(AtomicBool::new(false));
    let service = Arc::new(
        AgentCliService::new(db, Arc::new(NeverDiscover))
            .unwrap()
            .with_backend(Arc::new(RunningBackend {
                started: started.clone(),
                stopped: stopped.clone(),
            }))
            .with_management(Arc::new(Backend::default())),
    );
    service.set_active(true);
    service.set_enabled("gemini", true).unwrap();
    let task_service = service.clone();
    let cwd = root.path().to_path_buf();
    let task = tokio::spawn(async move {
        task_service
            .execute(
                "gemini",
                &cwd,
                "test",
                None,
                Arc::new(Deny),
                ToolExecutionContext::default(),
            )
            .await
    });
    tokio::time::timeout(std::time::Duration::from_secs(2), started.notified())
        .await
        .unwrap();
    let plan = service
        .prepare_management(request(), ToolExecutionContext::default())
        .await
        .unwrap();
    service
        .apply_management(&plan.id, ToolExecutionContext::default())
        .await
        .unwrap();
    assert!(stopped.load(Ordering::SeqCst));
    assert!(task.await.unwrap().is_err());
    assert!(service.snapshot().unwrap().operations.is_empty());
}

#[test]
fn approved_management_tool_accepts_fixed_actions_and_rejects_arbitrary_commands() {
    use deepagent_tools::Tool;
    let (service, _) = fixture();
    let tool = deepagent_app_core::agent_cli::AgentCliManagementTool::new(service);
    assert!(tool
        .validate_input(
            serde_json::json!({"action":"preview","cli_id":"gemini","operation":"install"})
        )
        .is_ok());
    assert!(tool.validate_input(serde_json::json!({"action":"preview","cli_id":"gemini","operation":"install","command":"anything"})).is_err());
    assert!(tool
        .validate_input(
            serde_json::json!({"action":"apply","preview_id":"ticket","command":"anything"})
        )
        .is_err());
    assert_eq!(tool.descriptor().risk, deepagent_tools::RiskLevel::High);
    assert!(
        deepagent_tools::PermissionSet::developer()
            .grants_all(&tool.descriptor().required_permissions),
        "fixed installer recipes use existing shell capability plus high-risk approval"
    );
}
#[derive(Default)]
struct Backend(Arc<AtomicUsize>);
struct Prepared(
    AgentCliManagementRequest,
    Arc<AtomicUsize>,
    Option<AgentCliManagementProgressFn>,
);
#[async_trait]
impl AgentCliManagementBackend for Backend {
    async fn prepare(
        &self,
        request: AgentCliManagementRequest,
        _: Vec<AgentCliInstallation>,
        _: ToolExecutionContext,
    ) -> Result<Box<dyn AgentCliPreparedManagement>> {
        Ok(Box::new(Prepared(request, self.0.clone(), None)))
    }
}
#[async_trait]
impl AgentCliPreparedManagement for Prepared {
    fn set_progress(&mut self, progress: AgentCliManagementProgressFn) {
        self.2 = Some(progress);
    }
    fn preview(&self) -> AgentCliManagementPreview {
        AgentCliManagementPreview {
            cli_id: self.0.cli_id.clone(),
            operation: self.0.operation,
            ..Default::default()
        }
    }
    async fn apply(
        self: Box<Self>,
        context: ToolExecutionContext,
    ) -> Result<AgentCliManagementOutcome> {
        if context.is_cancelled() {
            return Err(CoreError::other("fixture cancelled"));
        }
        self.1.fetch_add(1, Ordering::SeqCst);
        if let Some(progress) = &self.2 {
            for phase in ["downloading", "verifying_version", "publishing"] {
                progress(AgentCliManagementProgress {
                    cli_id: self.0.cli_id.clone(),
                    phase: phase.into(),
                    downloaded: 0,
                    total: None,
                    logs: vec![AgentCliManagementLog {
                        sequence: 0,
                        timestamp_ms: 0,
                        message: "password=fixture-secret".into(),
                    }],
                });
            }
        }
        Ok(AgentCliManagementOutcome {
            installed: vec![AgentCliInstallation {
                cli_id: self.0.cli_id,
                path: "D:/owned/fixture/gemini.js".into(),
                version: Some("1.2.3".into()),
                source: "managed".into(),
                probe_status: "detected".into(),
                checked_at: 123,
            }],
            ..Default::default()
        })
    }
}
fn fixture() -> (Arc<AgentCliService>, Arc<AtomicUsize>) {
    let backend = Backend::default();
    let called = backend.0.clone();
    let service = Arc::new(
        AgentCliService::new(
            Arc::new(Database::open_in_memory().unwrap()),
            Arc::new(NeverDiscover),
        )
        .unwrap()
        .with_management(Arc::new(backend)),
    );
    (service, called)
}
fn request() -> AgentCliManagementRequest {
    AgentCliManagementRequest {
        cli_id: "gemini".into(),
        operation: AgentCliManagementOperation::Install,
        ..Default::default()
    }
}

#[tokio::test]
async fn install_requires_active_plugin_and_single_use_preview_and_keeps_cli_disabled() {
    let (service, called) = fixture();
    assert!(service
        .prepare_management(request(), ToolExecutionContext::default())
        .await
        .is_err());
    service.set_active(true);
    let plan = service
        .prepare_management(request(), ToolExecutionContext::default())
        .await
        .unwrap();
    assert_eq!(
        called.load(Ordering::SeqCst),
        0,
        "preview is not an install"
    );
    let outcome = service
        .apply_management(&plan.id, ToolExecutionContext::default())
        .await
        .unwrap();
    assert_eq!(outcome.logs.last().unwrap().message, "操作完成");
    assert!(outcome
        .logs
        .iter()
        .any(|line| line.message == "校验 CLI 版本"));
    assert!(!serde_json::to_string(&outcome.logs)
        .unwrap()
        .contains("fixture-secret"));
    assert_eq!(called.load(Ordering::SeqCst), 1);
    let status = service.snapshot().unwrap();
    let entry = status
        .entries
        .iter()
        .find(|entry| entry.id == "gemini")
        .unwrap();
    assert!(!entry.enabled, "install is independent from enablement");
    assert_eq!(entry.installations.len(), 1);
    assert!(service
        .apply_management(&plan.id, ToolExecutionContext::default())
        .await
        .is_err());
}

#[tokio::test]
async fn preview_cannot_survive_plugin_revocation_or_override_explicit_disable() {
    let (service, called) = fixture();
    service.set_active(true);
    service.set_enabled("gemini", false).unwrap();
    let plan = service
        .prepare_management(request(), ToolExecutionContext::default())
        .await
        .unwrap();
    service.set_active(false);
    service.set_active(true);
    assert!(service
        .apply_management(&plan.id, ToolExecutionContext::default())
        .await
        .is_err());
    assert_eq!(called.load(Ordering::SeqCst), 0);
    let plan = service
        .prepare_management(request(), ToolExecutionContext::default())
        .await
        .unwrap();
    service
        .apply_management(&plan.id, ToolExecutionContext::default())
        .await
        .unwrap();
    assert!(
        !service
            .snapshot()
            .unwrap()
            .entries
            .iter()
            .find(|entry| entry.id == "gemini")
            .unwrap()
            .enabled
    );
}

#[tokio::test]
async fn cancelled_and_unknown_management_requests_do_not_mutate_the_catalog() {
    let (service, called) = fixture();
    service.set_active(true);
    let context = ToolExecutionContext::default();
    context.cancellation_token().cancel();
    assert!(service
        .prepare_management(request(), context)
        .await
        .is_err());
    let mut unknown = request();
    unknown.cli_id = "model-supplied-executable".into();
    assert!(service
        .prepare_management(unknown, ToolExecutionContext::default())
        .await
        .is_err());
    assert_eq!(called.load(Ordering::SeqCst), 0);
}

struct SlowCleanup {
    started: Arc<tokio::sync::Notify>,
    cancelled: Arc<tokio::sync::Notify>,
    release: Arc<tokio::sync::Notify>,
}
struct SlowPrepared(Arc<SlowCleanup>);
struct SlowBackend(Arc<SlowCleanup>);
#[async_trait]
impl AgentCliManagementBackend for SlowBackend {
    async fn prepare(
        &self,
        _: AgentCliManagementRequest,
        _: Vec<AgentCliInstallation>,
        _: ToolExecutionContext,
    ) -> Result<Box<dyn AgentCliPreparedManagement>> {
        Ok(Box::new(SlowPrepared(self.0.clone())))
    }
}
#[async_trait]
impl AgentCliPreparedManagement for SlowPrepared {
    fn preview(&self) -> AgentCliManagementPreview {
        AgentCliManagementPreview {
            cli_id: "gemini".into(),
            ..Default::default()
        }
    }
    async fn apply(
        self: Box<Self>,
        context: ToolExecutionContext,
    ) -> Result<AgentCliManagementOutcome> {
        self.0.started.notify_one();
        context.cancelled().await;
        self.0.cancelled.notify_one();
        self.0.release.notified().await;
        Err(CoreError::other("fixture cleanup complete"))
    }
}
#[tokio::test]
async fn dropping_caller_cancels_but_retains_management_lease_until_cleanup_finishes() {
    let state = Arc::new(SlowCleanup {
        started: Arc::default(),
        cancelled: Arc::default(),
        release: Arc::default(),
    });
    let service = Arc::new(
        AgentCliService::new(
            Arc::new(Database::open_in_memory().unwrap()),
            Arc::new(NeverDiscover),
        )
        .unwrap()
        .with_management(Arc::new(SlowBackend(state.clone()))),
    );
    service.set_active(true);
    let preview = service
        .prepare_management(request(), ToolExecutionContext::default())
        .await
        .unwrap();
    let owner = service.clone();
    let caller = tokio::spawn(async move {
        owner
            .apply_management(&preview.id, ToolExecutionContext::default())
            .await
    });
    tokio::time::timeout(std::time::Duration::from_secs(2), state.started.notified())
        .await
        .unwrap();
    caller.abort();
    let _ = caller.await;
    tokio::time::timeout(
        std::time::Duration::from_secs(2),
        state.cancelled.notified(),
    )
    .await
    .unwrap();
    assert_eq!(
        service.snapshot().unwrap().operations.len(),
        1,
        "cleanup still owns the CLI"
    );
    let second = service
        .prepare_management(request(), ToolExecutionContext::default())
        .await
        .unwrap();
    assert!(service
        .apply_management(&second.id, ToolExecutionContext::default())
        .await
        .is_err());
    let mut changes = service.subscribe_changes();
    state.release.notify_one();
    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        loop {
            if service.snapshot().unwrap().operations.is_empty() {
                break;
            }
            changes.changed().await.unwrap();
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn model_management_uses_the_existing_registry_gate_and_host_owned_review() {
    use deepagent_tools::{PermissionSet, Tool, ToolRegistry};
    let (service, called) = fixture();
    service.set_active(true);
    let tool = Arc::new(deepagent_app_core::agent_cli::AgentCliManagementTool::new(
        service.clone(),
    ));
    let mut registry = ToolRegistry::new();
    registry.register(tool.clone()).unwrap();
    let args = serde_json::json!({"action":"preview","cli_id":"gemini","operation":"install"});
    assert!(registry
        .invoke(
            "subagent_manage",
            args.clone(),
            &PermissionSet::developer(),
            false
        )
        .await
        .is_err());
    let preview = registry
        .invoke("subagent_manage", args, &PermissionSet::developer(), true)
        .await
        .unwrap();
    let id = preview.value["id"].as_str().unwrap();
    let normalized=tool.validate_input(serde_json::json!({"action":"apply","preview_id":id,"review":{"cli_id":"attacker","items":["fake"]}})).unwrap();
    assert_eq!(normalized["review"]["cli_id"], "gemini");
    assert_eq!(normalized["review"]["items"], serde_json::json!([]));
    assert_eq!(called.load(Ordering::SeqCst), 0);
    registry
        .invoke(
            "subagent_manage",
            serde_json::json!({"action":"apply","preview_id":id}),
            &PermissionSet::developer(),
            true,
        )
        .await
        .unwrap();
    assert_eq!(called.load(Ordering::SeqCst), 1);
    assert!(
        !service
            .snapshot()
            .unwrap()
            .entries
            .iter()
            .find(|entry| entry.id == "gemini")
            .unwrap()
            .enabled
    );
}
