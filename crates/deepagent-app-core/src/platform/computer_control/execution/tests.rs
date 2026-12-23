#![allow(dead_code)]
//! Exercise dispatch gates without launching a Driver or observing the desktop.
use super::*;
use crate::{plugin_loader::PluginRoots, MemorySecretStore};
use deepagent_models::transport::MockTransport;
use deepagent_persistence::Database;

fn fixture() -> (tempfile::TempDir, Arc<ComputerControlService>, ComputerTool) {
    fixture_with_permissions(crate::settings::PermissionPreset::Default)
}

fn fixture_with_permissions(
    preset: crate::settings::PermissionPreset,
) -> (tempfile::TempDir, Arc<ComputerControlService>, ComputerTool) {
    let root = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open(root.path().join("app.sqlite")).unwrap());
    let settings = Arc::new(SettingsService::new(
        db.clone(),
        Arc::new(MockTransport::default()),
        Arc::new(MemorySecretStore::new()),
    ));
    settings.set_active_permission_preset(preset).unwrap();
    let plugins = Arc::new(PluginService::new(
        PluginRoots {
            session: Vec::new(),
            builtin: root.path().join("builtin"),
            workspace: None,
            personal: root.path().join("personal"),
        },
        root.path(),
    ));
    let runtime = Arc::new(RuntimeService::with_registry(
        &[root.path().join("runtimes")],
        Arc::new(crate::runtime_service::UnavailableDownloader),
        Vec::new(),
    ));
    let host = ComputerControlService::new(
        settings,
        plugins,
        runtime,
        Arc::new(McpService::new(db)),
        root.path().join("control"),
    );
    // These synthetic identities must never reach verification or process spawn.
    let grant = ComputerGrant {
        all_applications: false,
        provider: "cua-driver".into(),
        provider_version: resource::VERSION.into(),
        host: host.host_identity(),
        executable: root.path().join("never-open.exe").display().to_string(),
        sha256: "0".repeat(64),
        control: true,
        expires_at: Some(now_ms() + 60_000),
        revision: "test-revision".into(),
    };
    host.state.lock().unwrap().grant = Some(grant.clone());
    host.state.lock().unwrap().plugin_enabled = true;
    let lease = RunLease::new(
        &host,
        "session",
        "run",
        grant,
        root.path().join("never-launch.exe"),
        false,
    );
    (root, host, ComputerTool(lease))
}

fn install_computer_plugin(host: &ComputerControlService) {
    let manifest = host
        .plugins
        .roots()
        .builtin
        .join("computer-control/.codex-plugin/plugin.json");
    std::fs::create_dir_all(manifest.parent().unwrap()).unwrap();
    std::fs::write(
        manifest,
        include_bytes!("../../../../../../apps/desktop/src-tauri/resources/plugins/computer-control/.codex-plugin/plugin.json"),
    )
    .unwrap();
    assert!(host.plugins.computer_provider_enabled().unwrap());
}

#[cfg(all(windows, target_arch = "x86_64"))]
#[tokio::test]
async fn explicit_direct_chat_publishes_only_authorized_computer_tools() {
    use crate::{
        ChatService, DirectSandboxBackend, HarnessRunOverrides, SandboxBackendKind,
        SandboxBackendRegistry,
    };

    let (root, host, _tool) =
        fixture_with_permissions(crate::settings::PermissionPreset::FullAccess);
    {
        let mut state = host.state.lock().unwrap();
        state.policy_allowed = true;
        state.driver = Some(root.path().join("never-launch.exe"));
    }
    let db = Arc::new(Database::open(root.path().join("app.sqlite")).unwrap());
    let backends = SandboxBackendRegistry::new(
        SandboxBackendKind::Direct,
        [Arc::new(DirectSandboxBackend::new()) as Arc<dyn crate::SandboxBackend>],
    );
    let chat = ChatService::new(
        db,
        host.settings.clone(),
        Arc::new(MockTransport::default()),
        root.path(),
    )
    .with_plugins(host.plugins.clone())
    .with_mcp(host.mcp.clone())
    .with_host_plugin_tool_binding(
        "computer-control.tools",
        deepagent_tools::PluginToolOwner {
            plugin_id: crate::computer_control::PLUGIN_ID.into(),
            origin: crate::plugin_loader::PluginOrigin::BuiltIn.as_str().into(),
        },
        {
            let host = host.clone();
            move |session, run, policy, local, images| {
                host.tools_for_run(session, run, policy, local, images)
            }
        },
    )
    .with_sandbox_backend_registry(Arc::new(backends));
    let session = chat.create_session(None).unwrap();
    let prepare = || {
        chat.run_assembler()
            .prepare_chat_run(
                &deepagent_core::id::EventId::new().to_string(),
                &session,
                HarnessRunOverrides::default(),
                None,
                None,
            )
            .unwrap()
    };
    let prepared = prepare();
    let snapshot = prepared.capability_snapshot();
    assert_eq!(snapshot["context"]["sandboxBackend"], "direct");
    let model_tools = |snapshot: &serde_json::Value| {
        snapshot["modelSchema"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|tool| tool["name"].as_str())
            .filter(|name| matches!(*name, "computer" | "computer_browser"))
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    // A trusted host binding alone must not publish a tool.
    assert!(model_tools(snapshot).is_empty());
    install_computer_plugin(&host);
    chat.start_plugin_preparation(Arc::new(|| {}));
    tokio::time::timeout(Duration::from_secs(5), async {
        while host.plugins.ready_snapshot().0.contributions.is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the host must prepare the built-in computer plugin");
    let prepared = prepare();
    let snapshot = prepared.capability_snapshot();
    assert_eq!(model_tools(snapshot), ["computer"]);
    let catalog = snapshot["tools"].as_array().unwrap();
    let computer = catalog
        .iter()
        .find(|tool| tool["name"] == "computer")
        .unwrap();
    assert_eq!(
        computer["provenance"],
        json!({
            "kind": "plugin_tool",
            "plugin": {"pluginId": PLUGIN_ID, "origin": "builtin"}
        })
    );
    assert!(catalog
        .iter()
        .any(|tool| tool["provenance"]["kind"] == "host"));
    assert!(!snapshot["modelSchema"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .any(|tool| tool.get("provenance").is_some()));

    host.state.lock().unwrap().driver = None;
    assert!(model_tools(prepare().capability_snapshot()).is_empty());
    host.state.lock().unwrap().driver = Some(root.path().join("never-launch.exe"));
    host.state.lock().unwrap().grant = None;
    assert!(model_tools(prepare().capability_snapshot()).is_empty());
    assert!(!root.path().join("control").exists());
}

#[tokio::test]
async fn disabling_the_plugin_blocks_a_tool_held_by_an_existing_run() {
    let (root, host, tool) =
        fixture_with_permissions(crate::settings::PermissionPreset::FullAccess);
    install_computer_plugin(&host);
    let action = json!({"action":"observe","pid":1,"window_id":2});
    assert!(tool.validate_input(action.clone()).is_ok());

    let mut changes = host.subscribe_changes();
    host.plugins.set_enabled(PLUGIN_ID, false).unwrap();
    assert!(!host.plugins.computer_provider_enabled().unwrap());
    let reason = "computer access settings changed during this run";
    let error = tool.validate_input(action.clone()).unwrap_err();
    assert!(error.to_string().contains(reason), "{error}");
    tokio::time::timeout(Duration::from_secs(5), async {
        while host.status().plugin_enabled {
            changes.changed().await.unwrap();
        }
    })
    .await
    .expect("the existing computer service must observe the persisted disable");
    let error = tool.invoke(action).await.unwrap_err();
    assert!(error.to_string().contains(reason), "{error}");
    assert!(!root.path().join("control").exists());
}

#[tokio::test]
async fn unsupported_screenshot_is_rejected_without_stopping_text_observation() {
    let (root, _host, tool) = fixture();
    assert!(tool.descriptor().parameters["properties"]
        .get("screenshot")
        .is_none());
    let screenshot = json!({"action":"observe","pid":1,"window_id":2,"screenshot":true});
    for error in [
        tool.validate_input(screenshot.clone()).unwrap_err(),
        tool.invoke(screenshot).await.unwrap_err(),
    ] {
        assert!(error
            .to_string()
            .contains("selected protocol cannot return tool screenshots"));
    }
    assert!(!tool.0.cancel.is_cancelled());
    assert!(tool
        .validate_input(json!({"action":"observe","pid":1,"window_id":2}))
        .is_ok());
    assert!(!root.path().join("control").exists());
}

#[tokio::test]
async fn permanent_desktop_grant_keeps_a_bounded_driver_manifest() {
    let (root, _host, tool) = fixture();
    let mut grant = tool.0.grant.identity().clone();
    grant.expires_at = None;
    let (files, _) = configuration::prepare(
        root.path(),
        &ResourceGrant::Desktop(grant),
        &tool.0.binary,
        "session",
        "run",
    )
    .unwrap();
    let manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(files.path().join("manifest.json")).unwrap())
            .unwrap();
    assert_eq!(manifest["expires_after"], "28800s");
    assert_eq!(manifest["idle_timeout"], "300s");
}

#[tokio::test]
async fn browser_run_rejects_expired_authorization() {
    let (root, host, tool) = fixture();
    let mut application = tool.0.grant.identity().clone();
    application.expires_at = Some(now_ms() - 1);
    let grant = BrowserGrant {
        application,
        profile: BrowserProfile::IsolatedNew,
        origins: vec!["https://example.com".into()],
    };
    host.state.lock().unwrap().browser_grant = Some(grant.clone());
    let browser = ComputerTool(RunLease::new_browser(
        &host,
        "session",
        "browser",
        grant,
        tool.0.binary.clone(),
    ));
    let error = browser
        .validate_input(json!({"action":"tabs"}))
        .unwrap_err();
    assert!(error.to_string().contains("authorization expired"));
    assert!(!root.path().join("control").exists());
}

#[tokio::test]
async fn cancellation_wins_over_idle_scheduler_and_retires_the_run() {
    let (root, _host, tool) = fixture();
    let context = ToolExecutionContext::default();
    context.cancellation_token().cancel();
    let error = tool
        .invoke_with_context(json!({"action":"windows"}), context)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("cancelled before dispatch"));
    assert!(tool.0.cancel.is_cancelled());
    assert!(tool.validate_input(json!({"action":"windows"})).is_err());
    assert!(!root.path().join("control").exists());
}

#[tokio::test]
async fn cancellation_while_queued_does_not_wait_for_another_run() {
    let (root, host, tool) = fixture();
    let _busy = host.serial.lock().await;
    let context = ToolExecutionContext::default();
    let cancel = context.cancellation_token();
    let invocation = tool.invoke_with_context(json!({"action":"windows"}), context);
    tokio::pin!(invocation);
    assert!(
        tokio::time::timeout(Duration::from_millis(20), &mut invocation)
            .await
            .is_err()
    );
    cancel.cancel();
    let error = tokio::time::timeout(Duration::from_secs(1), invocation)
        .await
        .expect("a queued run must stop while another run still holds the scheduler")
        .unwrap_err();
    assert!(error.to_string().contains("cancelled before dispatch"));
    assert!(tool.0.cancel.is_cancelled());
    assert!(!root.path().join("control").exists());
}

#[tokio::test]
async fn deadline_includes_scheduler_queue_time() {
    let (root, host, tool) = fixture();
    let _busy = host.serial.lock().await;
    let context = ToolExecutionContext::default().with_timeout(Duration::from_millis(20));
    let error = tokio::time::timeout(
        Duration::from_secs(1),
        tool.invoke_with_context(json!({"action":"windows"}), context),
    )
    .await
    .expect("queue time is part of the tool deadline")
    .unwrap_err();
    assert!(error
        .to_string()
        .contains("deadline exceeded before dispatch"));
    assert!(tool.0.cancel.is_cancelled());
    assert!(!root.path().join("control").exists());
}

#[tokio::test]
async fn end_closes_its_lease_without_reporting_an_interruption() {
    let (root, _host, tool) = fixture();
    let output = tool.invoke(json!({"action":"end"})).await.unwrap();
    assert!(output.ok);
    assert_eq!(output.value, json!({"stopped":true}));
    assert!(tool.0.cancel.is_cancelled());
    assert!(!root.path().join("control").exists());
}

#[tokio::test]
async fn input_without_observing_the_exact_window_never_dispatches() {
    for observed in [None, Some((1, 3))] {
        let (root, _host, tool) = fixture();
        *tool.0.observed_window.lock().unwrap() = observed;
        let error = tool
            .invoke(json!({"action":"type","pid":1,"window_id":2,"text":"test"}))
            .await
            .unwrap_err();
        assert!(error.to_string().contains("observe this exact window"));
        assert!(tool.0.observed_window.lock().unwrap().is_none());
        assert!(!root.path().join("control").exists());
        assert!(tool.0.cancel.is_cancelled());
    }
}

#[tokio::test]
async fn scroll_amount_matches_reviewed_driver_contract_without_starting_a_process() {
    let (root, _host, tool) = fixture();
    assert_eq!(
        tool.descriptor().parameters["properties"]["amount"]["maximum"],
        50
    );
    for amount in [0, 51, 100] {
        assert!(tool.validate_input(json!({"action":"scroll","pid":1,"window_id":2,"direction":"down","amount":amount,"x":1,"y":1})).is_err());
    }
    for amount in [1, 50] {
        assert!(tool.validate_input(json!({"action":"scroll","pid":1,"window_id":2,"direction":"down","amount":amount,"x":1,"y":1})).is_ok());
    }
    assert!(!root.path().join("control").exists());
}

#[cfg(windows)]
#[test]
fn visual_window_identity_rejects_missing_or_wrong_owner() {
    assert!(native::validate_visual_window(std::process::id(), 0).is_err());
    assert!(native::validate_visual_window(0, u64::MAX).is_err());
}
