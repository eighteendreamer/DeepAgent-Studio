use super::tests::audit_child_runner;
use super::*;
use crate::agent_cli::{
    AgentCliBackend, AgentCliCallbacks, AgentCliDiscovery, AgentCliExecution, AgentCliService,
};
use deepagent_persistence::agent_cli_store::{AgentCliInstallation, AgentCliStore};
use deepagent_persistence::subagent_store::SubagentRunStore;
use deepagent_tools::ToolExecutionContext;
use std::sync::atomic::{AtomicUsize, Ordering};

struct NeverDiscovery;
#[async_trait::async_trait]
impl AgentCliDiscovery for NeverDiscovery {
    async fn discover(&self, _: Arc<AtomicBool>) -> Result<Vec<AgentCliInstallation>> {
        panic!("task must not scan")
    }
}
#[derive(Default)]
struct Backend(AtomicUsize, tokio::sync::Notify);
#[async_trait::async_trait]
impl AgentCliBackend for Backend {
    fn supports(&self, id: &str) -> bool {
        id == "codex"
    }
    async fn execute(
        &self,
        request: AgentCliExecution,
        callbacks: Arc<dyn AgentCliCallbacks>,
        context: ToolExecutionContext,
    ) -> Result<deepagent_builtins::SubagentOutcome> {
        self.0.fetch_add(1, Ordering::SeqCst);
        self.1.notify_one();
        callbacks.progress("tool", "fixture file read");
        if request.prompt == "large" {
            for _ in 0..160 {
                callbacks.progress("tool", "bounded progress");
            }
            return Ok(deepagent_builtins::SubagentOutcome::text(format!(
                "{}FINAL_MARKER",
                "x".repeat(20_000)
            )));
        }
        if request.prompt == "wait" {
            context.cancelled().await;
            return Err(CoreError::other("cancelled fixture"));
        }
        let approved = callbacks
            .approve("request", "Write", serde_json::json!({"file":"fixture"}))
            .await;
        assert_eq!(
            approved,
            request.prompt == "approve",
            "approval must come from the parent gate"
        );
        Ok(deepagent_builtins::SubagentOutcome::text(
            "external fixture result",
        ))
    }
}

fn fixture(root: &Path) -> (ChatSubagentRunner, Arc<AgentCliService>, Arc<Backend>) {
    let mut runner = audit_child_runner(
        root,
        Arc::new(crate::test_sequence::mock(Vec::<String>::new())),
    );
    let backend = Arc::new(Backend::default());
    let program = root.join("codex.exe");
    std::fs::write(&program, "fixture").unwrap();
    AgentCliStore::new(&runner.db)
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
        AgentCliService::new(runner.db.clone(), Arc::new(NeverDiscovery))
            .unwrap()
            .with_backend(backend.clone()),
    );
    service.set_active(true);
    service.set_enabled("codex", true).unwrap();
    runner.host = runner.host.with_agent_cli(service.clone());
    runner.external_cli_allowed = true;
    runner.bash_full_access = true;
    (runner, service, backend)
}
fn request(prompt: &str) -> deepagent_builtins::SubagentRequest {
    serde_json::from_value(serde_json::json!({"description":"external fixture","prompt":prompt,"cli_id":"codex","isolation":"shared"})).unwrap()
}

#[derive(Default)]
struct Gate(std::sync::Mutex<Vec<deepagent_runtime::ApprovalRequest>>);
#[async_trait::async_trait]
impl deepagent_runtime::ApprovalGate for Gate {
    async fn request(
        &self,
        request: deepagent_runtime::ApprovalRequest,
    ) -> deepagent_runtime::ApprovalDecision {
        self.0.lock().unwrap().push(request);
        deepagent_runtime::ApprovalDecision::Allow
    }
}

#[tokio::test]
async fn external_tool_approval_uses_the_parent_gate_with_child_scoped_identity() {
    let root = tempfile::tempdir().unwrap();
    let (runner, _, _) = fixture(root.path());
    let gate = Arc::new(Gate::default());
    assert!(runner.parent_approvals.set(gate.clone()).is_ok());
    runner.run_inner(request("approve"), None).await.unwrap();
    let requests = gate.0.lock().unwrap();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].tool, "external_cli:Write");
    assert!(requests[0].call_id.starts_with("sub_"));
    assert_eq!(requests[0].arguments["file"], "fixture");
}

#[tokio::test]
async fn cli_task_reuses_durable_lifecycle_and_retains_actual_child_transcript() {
    let root = tempfile::tempdir().unwrap();
    let (runner, _, backend) = fixture(root.path());
    assert_eq!(
        runner.run_inner(request("run"), None).await.unwrap().result,
        "external fixture result"
    );
    assert_eq!(backend.0.load(Ordering::SeqCst), 1);
    let rows = SubagentRunStore::new(&runner.db)
        .list_for_parent("audit-parent")
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].agent_type, "cli:codex");
    assert_eq!(rows[0].state, "succeeded");
    let transcript = std::fs::read_to_string(rows[0].transcript_path.as_ref().unwrap()).unwrap();
    assert!(transcript.contains("fixture file read"));
    assert!(transcript.contains("external fixture result"));
    let events = deepagent_persistence::run_store::RunStore::new(&runner.db)
        .events_after("audit-parent", None)
        .unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|event| event.event_type == "subagent_completed")
            .count(),
        1
    );
}

#[tokio::test]
async fn cli_task_never_ignores_parent_sandbox_or_disabled_cli() {
    let root = tempfile::tempdir().unwrap();
    let (mut runner, service, backend) = fixture(root.path());
    runner.external_cli_allowed = false;
    assert!(runner.run_inner(request("run"), None).await.is_err());
    runner.external_cli_allowed = true;
    service.set_enabled("codex", false).unwrap();
    assert!(runner.run_inner(request("run"), None).await.is_err());
    assert_eq!(backend.0.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn cli_final_context_is_retained_even_after_the_progress_budget_is_exhausted() {
    let root = tempfile::tempdir().unwrap();
    let (runner, _, _) = fixture(root.path());
    runner.run_inner(request("large"), None).await.unwrap();
    let record = SubagentRunStore::new(&runner.db)
        .list_for_parent("audit-parent")
        .unwrap()
        .remove(0);
    let transcript: serde_json::Value =
        serde_json::from_slice(&std::fs::read(record.transcript_path.unwrap()).unwrap()).unwrap();
    let items = transcript["context"]["items"].as_array().unwrap();
    assert!(items.len() <= 130);
    assert!(items.iter().any(|item| item["content"]
        .as_str()
        .is_some_and(|text| text.len() > 20_000 && text.ends_with("FINAL_MARKER"))));
}

// Test protocol transitions rather than wall time consumed by concurrent fixtures.
#[tokio::test(start_paused = true)]
async fn cli_background_cancel_and_plugin_revocation_use_existing_child_terminal() {
    use deepagent_builtins::SubagentRunner;
    let root = tempfile::tempdir().unwrap();
    let (runner, service, backend) = fixture(root.path());
    for revoke in [false, true] {
        let handle = runner
            .start_background(request("wait"), ToolExecutionContext::default())
            .await
            .unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(2), backend.1.notified())
            .await
            .unwrap();
        if revoke {
            service.set_active(false);
        } else {
            assert!(runner.cancel(&handle.id).await.unwrap());
        }
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            loop {
                let status = runner.status(&handle.id).await.unwrap();
                if status.state != "running" {
                    assert_eq!(status.state, "cancelled");
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
    }
}
