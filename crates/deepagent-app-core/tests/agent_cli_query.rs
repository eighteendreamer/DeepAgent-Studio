use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

use async_trait::async_trait;
use deepagent_app_core::agent_cli::{AgentCliDiscovery, AgentCliQueryTool, AgentCliService};
use deepagent_core::error::Result;
use deepagent_persistence::agent_cli_store::{AgentCliInstallation, AgentCliStore};
use deepagent_persistence::Database;
use deepagent_tools::{PermissionSet, Tool, ToolExecutionContext, ToolRegistry};
use serde_json::{json, Value};

struct NeverProbe(AtomicUsize);
#[async_trait]
impl AgentCliDiscovery for NeverProbe {
    async fn discover(&self, _: Arc<AtomicBool>) -> Result<Vec<AgentCliInstallation>> {
        self.0.fetch_add(1, Ordering::SeqCst);
        panic!("queries must never launch discovery")
    }
}

fn fixture(scanned: bool) -> (Arc<AgentCliService>, Arc<Database>, Arc<NeverProbe>) {
    let db = Arc::new(Database::open_in_memory().unwrap());
    if scanned {
        AgentCliStore::new(&db)
            .replace_discovery(
                &[
                    installation("codex", "detected"),
                    installation("claude-code", "probe_failed"),
                ],
                123,
            )
            .unwrap();
    }
    let probe = Arc::new(NeverProbe(AtomicUsize::new(0)));
    let service = Arc::new(AgentCliService::new(db.clone(), probe.clone()).unwrap());
    service.set_active(true);
    (service, db, probe)
}

fn installation(id: &str, status: &str) -> AgentCliInstallation {
    AgentCliInstallation {
        cli_id: id.into(),
        path: "D:/private/user/secret-cli.exe".into(),
        version: Some("1.2.3".into()),
        source: "path".into(),
        probe_status: status.into(),
        checked_at: 123,
    }
}

async fn query(service: Arc<AgentCliService>, args: Value) -> Value {
    let output = AgentCliQueryTool::new(service).invoke(args).await.unwrap();
    assert!(output.ok, "{output:?}");
    output.value
}

#[tokio::test]
async fn default_choices_are_alternatives_and_queries_do_not_mutate_or_probe() {
    let (service, db, probe) = fixture(true);
    let value = query(service, json!({"action":"search","query":"代码"})).await;
    assert_eq!(value["schema_version"], 1);
    assert_eq!(value["candidates"], json!([]));
    assert!(value["recommended_cli"].is_null());
    assert!(!value["alternatives"].as_array().unwrap().is_empty());
    assert_eq!(value["selection_is_authorization"], false);
    assert!(!value.to_string().contains("secret-cli"));
    assert!(AgentCliStore::new(&db)
        .snapshot()
        .unwrap()
        .enabled
        .is_empty());
    assert_eq!(probe.0.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn modeling_and_mail_queries_expose_literal_command_contract_and_install_boundary() {
    let (service, _, probe) = fixture(true);
    for (id, capability, mode) in [
        ("blender", "modeling", "official_site"),
        ("himalaya", "send_email", "managed"),
    ] {
        let result = query(
            service.clone(),
            json!({"action":"inspect","cli_id":id,"required_capabilities":[capability]}),
        )
        .await;
        let candidate = &result["alternatives"][0];
        assert_eq!(candidate["protocol"], "command");
        assert_eq!(candidate["install_mode"], mode);
        assert!(candidate["task_prompt_format"]
            .as_str()
            .unwrap()
            .contains("args"));
        assert_eq!(candidate["can_request_execution"], false);
        assert!(candidate["undeclared_capabilities"]
            .as_array()
            .unwrap()
            .is_empty());
        assert!(
            candidate["management_tool"].is_null(),
            "fixture has no management backend"
        );
        if id == "blender" {
            assert!(!candidate["blockers"]
                .as_array()
                .unwrap()
                .iter()
                .any(|b| b["code"] == "authentication_unverified"));
        }
    }
    let result = query(
        service,
        json!({"query":"邮件","required_capabilities":["send_email"]}),
    )
    .await;
    assert!(result["alternatives"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["id"] == "himalaya"));
    assert_eq!(probe.0.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn enabled_matching_cli_is_recommended_but_never_claimed_executable() {
    let (service, _, _) = fixture(true);
    service.set_enabled("codex", true).unwrap();
    let value = query(
        service,
        json!({"action":"search","required_capabilities":["edit_files","run_commands"]}),
    )
    .await;
    assert_eq!(value["recommended_cli"], "codex");
    let candidate = &value["candidates"][0];
    assert_eq!(candidate["id"], "codex");
    assert_eq!(candidate["can_execute"], false);
    for code in [
        "backend_not_integrated",
        "authentication_unverified",
        "execution_permissions_unverified",
    ] {
        assert!(candidate["blockers"]
            .as_array()
            .unwrap()
            .iter()
            .any(|b| b["code"] == code));
    }
}

#[tokio::test]
async fn exact_names_override_enabled_but_irrelevant_choices() {
    let (service, _, _) = fixture(true);
    service.set_enabled("codex", true).unwrap();
    let value = query(service.clone(), json!({"query":"GrokBuild"})).await;
    assert!(value["recommended_cli"].is_null());
    assert_eq!(value["total_matches"], 1);
    assert_eq!(value["alternatives"][0]["id"], "grok-build");
    let value = query(service, json!({"query":"Claude Code"})).await;
    assert_eq!(value["alternatives"][0]["id"], "claude-code");
    assert_eq!(value["total_matches"], 1);
}

#[tokio::test]
async fn explicit_disable_is_preserved_and_requires_user_choice() {
    let (service, db, _) = fixture(true);
    service.set_enabled("codex", false).unwrap();
    let value = query(service.clone(), json!({"action":"plan","cli_id":"codex"})).await;
    let entry = &value["alternatives"][0];
    assert!(entry["blockers"]
        .as_array()
        .unwrap()
        .iter()
        .any(|b| b["code"] == "explicitly_disabled"));
    assert!(entry["plan"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["action"] == "request_user_enable" && s["requires_user_choice"] == true));
    assert_eq!(
        AgentCliStore::new(&db)
            .snapshot()
            .unwrap()
            .enabled
            .get("codex"),
        Some(&false)
    );
    let value = query(service, json!({"action":"plan","cli_id":"gemini"})).await;
    assert!(value["alternatives"][0]["blockers"]
        .as_array()
        .unwrap()
        .iter()
        .any(|b| b["code"] == "not_enabled"));
}

#[tokio::test]
async fn unscanned_and_missing_and_failed_probes_have_different_plans() {
    let (service, _, _) = fixture(false);
    let value = query(service, json!({"action":"plan","cli_id":"codex"})).await;
    let steps = value["alternatives"][0]["plan"].as_array().unwrap();
    assert_eq!(steps[0]["action"], "refresh_discovery");
    assert!(!steps.iter().any(|s| s["action"] == "locate_or_install"));
    let (service, _, _) = fixture(true);
    let value = query(service.clone(), json!({"action":"plan","cli_id":"gemini"})).await;
    assert_eq!(
        value["alternatives"][0]["plan"][0]["action"],
        "locate_or_install"
    );
    let value = query(service, json!({"action":"plan","cli_id":"claude-code"})).await;
    let steps = value["alternatives"][0]["plan"].as_array().unwrap();
    assert_eq!(steps[0]["action"], "repair_environment_and_refresh");
    assert!(!steps.iter().any(|s| s["action"] == "locate_or_install"));
}

#[tokio::test]
async fn undeclared_capability_is_not_treated_as_supported() {
    let (service, _, _) = fixture(true);
    service.set_enabled("codex", true).unwrap();
    let value = query(
        service,
        json!({"query":"codex","required_capabilities":["control_desktop"]}),
    )
    .await;
    assert!(value["recommended_cli"].is_null());
    assert_eq!(value["candidates"], json!([]));
    assert_eq!(
        value["alternatives"][0]["undeclared_capabilities"],
        json!(["control_desktop"])
    );
    assert!(value["alternatives"][0]["blockers"]
        .as_array()
        .unwrap()
        .iter()
        .any(|b| b["code"] == "capability_unverified"));
}

#[tokio::test]
async fn limit_has_explicit_truncation_and_disabled_entries_can_be_included() {
    let (service, _, _) = fixture(true);
    service.set_enabled("codex", true).unwrap();
    let value = query(service, json!({"include_disabled":true,"limit":2})).await;
    assert_eq!(
        value["total_matches"],
        deepagent_app_core::agent_cli::catalog().unwrap().len()
    );
    assert_eq!(value["returned_count"], 2);
    assert_eq!(value["truncated"], true);
    assert_eq!(value["candidates"][0]["id"], "codex");
    assert_eq!(value["alternatives"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn invalid_arguments_are_rejected_without_discovery() {
    let (service, _, probe) = fixture(true);
    let tool = AgentCliQueryTool::new(service);
    for args in [
        json!({"action":"run"}),
        json!({"action":"inspect"}),
        json!({"action":"plan","cli_id":"unknown"}),
        json!({"command":"whoami"}),
        json!({"limit":0}),
        json!({"limit":21}),
        json!({"query":"x".repeat(513)}),
        json!({"required_capabilities":["x".repeat(65)]}),
    ] {
        assert!(tool.invoke(args.clone()).await.is_err(), "accepted {args}");
    }
    assert_eq!(probe.0.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn stale_tool_rechecks_plugin_state_and_context_cancellation() {
    let (service, _, _) = fixture(true);
    let tool = Arc::new(AgentCliQueryTool::new(service.clone()));
    assert!(tool.clone().read_only_projection().is_some());
    let context = ToolExecutionContext::new(Arc::new(AtomicBool::new(true)));
    assert!(tool.invoke_with_context(json!({}), context).await.is_err());
    service.set_active(false);
    assert!(tool.invoke(json!({})).await.is_err());
}

#[tokio::test]
async fn query_uses_the_existing_registry_schema_and_readonly_permissions() {
    let (service, _, _) = fixture(true);
    let mut registry = ToolRegistry::new();
    registry
        .register(Arc::new(AgentCliQueryTool::new(service)))
        .unwrap();
    assert!(registry
        .invoke(
            "subagent_discover",
            json!({}),
            &PermissionSet::empty(),
            false
        )
        .await
        .is_err());
    let output = registry
        .invoke(
            "subagent_discover",
            json!({"action":"inspect","cli_id":"codex"}),
            &PermissionSet::read_only(),
            false,
        )
        .await
        .unwrap();
    assert!(output.ok);
    assert!(registry
        .invoke(
            "subagent_discover",
            json!({"action":"execute"}),
            &PermissionSet::read_only(),
            false
        )
        .await
        .is_err());
}

struct FailedDiscovery;
#[async_trait]
impl AgentCliDiscovery for FailedDiscovery {
    async fn discover(&self, _: Arc<AtomicBool>) -> Result<Vec<AgentCliInstallation>> {
        Err(deepagent_core::error::CoreError::other(
            "D:/private/secret-profile: probe failed",
        ))
    }
}

#[tokio::test]
async fn failed_refresh_returns_stale_snapshot_without_leaking_error_details_or_recommending() {
    let (_, db, _) = fixture(true);
    let service = Arc::new(AgentCliService::new(db, Arc::new(FailedDiscovery)).unwrap());
    service.set_active(true);
    service.set_enabled("codex", true).unwrap();
    assert!(service.refresh().await.is_err());
    let value = query(service, json!({"cli_id":"codex"})).await;
    assert_eq!(value["snapshot_may_be_stale"], true);
    assert!(value["recommended_cli"].is_null());
    assert_eq!(value["candidates"][0]["version_probe_passed"], true);
    assert!(value["candidates"][0]["blockers"]
        .as_array()
        .unwrap()
        .iter()
        .any(|b| b["code"] == "discovery_failed"));
    assert!(!value.to_string().contains("secret-profile"));

    let fresh = Arc::new(
        AgentCliService::new(
            Arc::new(Database::open_in_memory().unwrap()),
            Arc::new(FailedDiscovery),
        )
        .unwrap(),
    );
    fresh.set_active(true);
    assert!(fresh.refresh().await.is_err());
    let value = query(fresh, json!({"action":"plan","cli_id":"codex"})).await;
    assert_eq!(
        value["alternatives"][0]["plan"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|step| step["action"] == "refresh_discovery")
            .count(),
        1
    );
}

#[tokio::test]
async fn a_blocked_database_does_not_block_the_async_thread_or_ignore_the_query_deadline() {
    let (service, db, _) = fixture(true);
    let (locked_tx, locked_rx) = std::sync::mpsc::channel();
    let (release_tx, release_rx) = std::sync::mpsc::channel();
    let holder = std::thread::spawn(move || {
        db.with_conn(|_| {
            locked_tx.send(()).unwrap();
            release_rx.recv().unwrap();
            Ok(())
        })
        .unwrap();
    });
    locked_rx.recv().unwrap();
    let tool = AgentCliQueryTool::new(service);
    let result = tokio::time::timeout(
        std::time::Duration::from_secs(1),
        tool.invoke_with_context(
            json!({}),
            ToolExecutionContext::default().with_timeout(std::time::Duration::from_millis(5)),
        ),
    )
    .await;
    release_tx.send(()).unwrap();
    holder.join().unwrap();
    assert!(result
        .expect("async runtime was blocked")
        .unwrap_err()
        .to_string()
        .contains("timed out"));
}
