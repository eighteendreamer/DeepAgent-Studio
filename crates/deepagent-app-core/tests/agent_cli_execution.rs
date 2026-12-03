use async_trait::async_trait;
use deepagent_app_core::agent_cli::{
    AgentCliBackend, AgentCliCallbacks, AgentCliDiscovery, AgentCliExecution, AgentCliService,
};
use deepagent_builtins::SubagentOutcome;
use deepagent_core::Result;
use deepagent_persistence::{
    agent_cli_store::{AgentCliInstallation, AgentCliStore},
    Database,
};
use deepagent_tools::ToolExecutionContext;
use std::sync::{atomic::AtomicBool, Arc};

struct NeverDiscovery;
#[async_trait]
impl AgentCliDiscovery for NeverDiscovery {
    async fn discover(&self, _: Arc<AtomicBool>) -> Result<Vec<AgentCliInstallation>> {
        panic!("execution must not scan")
    }
}
struct Backend;
#[async_trait]
impl AgentCliBackend for Backend {
    fn supports(&self, id: &str) -> bool {
        id == "codex"
    }
    async fn execute(
        &self,
        request: AgentCliExecution,
        _: Arc<dyn AgentCliCallbacks>,
        context: ToolExecutionContext,
    ) -> Result<SubagentOutcome> {
        if request.prompt == "wait" {
            context.cancelled().await;
            return Err(deepagent_core::CoreError::other("cancelled backend"));
        }
        assert!(request.program.is_absolute());
        Ok(SubagentOutcome::text("fixture completed"))
    }
}
struct Callbacks;
#[async_trait]
impl AgentCliCallbacks for Callbacks {
    async fn approve(&self, _: &str, _: &str, _: serde_json::Value) -> bool {
        false
    }
    fn progress(&self, _: &str, _: &str) {}
}

fn fixture() -> (Arc<AgentCliService>, tempfile::TempDir) {
    let root = tempfile::tempdir().unwrap();
    let program = root.path().join("codex.exe");
    std::fs::write(&program, "fixture only").unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    AgentCliStore::new(&db)
        .replace_discovery(
            &[AgentCliInstallation {
                cli_id: "codex".into(),
                path: program.to_string_lossy().into(),
                version: Some("1.2.3".into()),
                source: "path".into(),
                probe_status: "detected".into(),
                checked_at: 1,
            }],
            1,
        )
        .unwrap();
    let service = Arc::new(
        AgentCliService::new(db, Arc::new(NeverDiscovery))
            .unwrap()
            .with_backend(Arc::new(Backend)),
    );
    service.set_active(true);
    (service, root)
}

#[tokio::test]
async fn execution_requires_plugin_explicit_enable_and_an_integrated_backend() {
    let (service, root) = fixture();
    assert!(service
        .execute(
            "codex",
            root.path(),
            "task",
            None,
            Arc::new(Callbacks),
            ToolExecutionContext::default()
        )
        .await
        .is_err());
    service.set_enabled("codex", true).unwrap();
    assert_eq!(
        service
            .execute(
                "codex",
                root.path(),
                "task",
                None,
                Arc::new(Callbacks),
                ToolExecutionContext::default()
            )
            .await
            .unwrap()
            .result,
        "fixture completed"
    );
    service.set_enabled("gemini", true).unwrap();
    assert!(service
        .execute(
            "gemini",
            root.path(),
            "task",
            None,
            Arc::new(Callbacks),
            ToolExecutionContext::default()
        )
        .await
        .is_err());
    service.set_active(false);
    assert!(service
        .execute(
            "codex",
            root.path(),
            "task",
            None,
            Arc::new(Callbacks),
            ToolExecutionContext::default()
        )
        .await
        .is_err());
}

#[tokio::test]
async fn disabling_a_cli_or_plugin_cancels_running_backend_but_other_toggles_do_not() {
    for disable_plugin in [false, true] {
        let (service, root) = fixture();
        service.set_enabled("codex", true).unwrap();
        let task = {
            let service = service.clone();
            let cwd = root.path().to_path_buf();
            tokio::spawn(async move {
                service
                    .execute(
                        "codex",
                        &cwd,
                        "wait",
                        None,
                        Arc::new(Callbacks),
                        ToolExecutionContext::default(),
                    )
                    .await
            })
        };
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        service.set_enabled("gemini", true).unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        assert!(!task.is_finished());
        if disable_plugin {
            service.set_active(false)
        } else {
            service.set_enabled("codex", false).unwrap();
        }
        assert!(
            tokio::time::timeout(std::time::Duration::from_secs(2), task)
                .await
                .unwrap()
                .unwrap()
                .is_err()
        );
    }
}

#[tokio::test]
async fn a_missing_installation_is_not_replaced_by_a_path_command() {
    let (service, root) = fixture();
    service.set_enabled("codex", true).unwrap();
    std::fs::remove_file(root.path().join("codex.exe")).unwrap();
    assert!(service
        .execute(
            "codex",
            root.path(),
            "task",
            None,
            Arc::new(Callbacks),
            ToolExecutionContext::default()
        )
        .await
        .is_err());
}

#[tokio::test]
async fn discovery_exposes_integrated_backend_without_claiming_authentication_or_authorization() {
    use deepagent_tools::Tool;
    let (service, _root) = fixture();
    service.set_enabled("codex", true).unwrap();
    let result = deepagent_app_core::agent_cli::AgentCliQueryTool::new(service)
        .invoke(serde_json::json!({"action":"inspect","cli_id":"codex"}))
        .await
        .unwrap();
    let candidate = &result.value["candidates"][0];
    assert_eq!(candidate["backend_available"], true);
    assert_eq!(candidate["can_request_execution"], true);
    assert_eq!(candidate["can_execute"], false);
    assert!(!candidate["blockers"]
        .as_array()
        .unwrap()
        .iter()
        .any(|gap| gap["code"] == "backend_not_integrated"));
    assert!(candidate["blockers"]
        .as_array()
        .unwrap()
        .iter()
        .any(|gap| gap["code"] == "authentication_unverified"));
}

#[tokio::test]
async fn rapid_disable_then_enable_still_revokes_the_old_execution() {
    let (service, root) = fixture();
    service.set_enabled("codex", true).unwrap();
    let task = {
        let service = service.clone();
        let cwd = root.path().to_owned();
        tokio::spawn(async move {
            service
                .execute(
                    "codex",
                    &cwd,
                    "wait",
                    None,
                    Arc::new(Callbacks),
                    ToolExecutionContext::default(),
                )
                .await
        })
    };
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    service.set_enabled("codex", false).unwrap();
    service.set_enabled("codex", true).unwrap();
    assert!(
        tokio::time::timeout(std::time::Duration::from_secs(2), task)
            .await
            .unwrap()
            .unwrap()
            .is_err()
    );
    assert!(
        service
            .snapshot()
            .unwrap()
            .entries
            .iter()
            .find(|entry| entry.id == "codex")
            .unwrap()
            .enabled
    );
}
