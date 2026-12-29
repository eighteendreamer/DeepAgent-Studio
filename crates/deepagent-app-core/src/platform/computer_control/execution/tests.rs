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
        foreground: false,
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
        Some(root.path().join("never-launch.exe")),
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
        tool.0.binary.as_deref().unwrap(),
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
        tool.0.binary.clone().unwrap(),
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
    for observed in [
        None,
        Some(Observation {
            target: (1, 3),
            ..Default::default()
        }),
    ] {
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

#[tokio::test]
async fn discovery_ignores_model_filled_target_placeholders() {
    let (_root, _host, tool) = fixture();
    let call = tool
        .0
        .parse(json!({"action":"windows","pid":1,"window_id":1,
        "amount":1,"direction":"down","text":"","element_token":"","key":"",
        "capture_id":"","x":0,"y":0,"screenshot":false}))
        .unwrap();
    let ControlCall::Desktop(call) = call else {
        panic!()
    };
    assert_eq!(call.pid, None);
    assert_eq!(call.window_id, None);
}

#[tokio::test]
async fn foreground_requires_grant_schema_and_fresh_window_evidence() {
    let (root, _host, tool) = fixture();
    let input = json!({"action":"click","pid":11,"window_id":22,"x":12,"y":8,"capture_id":"frame","delivery_mode":"foreground","state_id":"latest"});
    assert!(tool.validate_input(input.clone()).is_err());
    assert!(tool.descriptor().parameters["properties"]
        .get("delivery_mode")
        .is_none());
    let mut grant = tool.0.grant.identity().clone();
    for foreground in [false, true] {
        grant.foreground = foreground;
        let (files, _) = configuration::prepare(
            root.path(),
            &ResourceGrant::Desktop(grant.clone()),
            tool.0.binary.as_deref().unwrap(),
            "s",
            "r",
        )
        .unwrap();
        let policy: serde_json::Value =
            serde_json::from_slice(&std::fs::read(files.path().join("policy.yaml")).unwrap())
                .unwrap();
        let manifest: serde_json::Value =
            serde_json::from_slice(&std::fs::read(files.path().join("manifest.json")).unwrap())
                .unwrap();
        for allowed in [&policy, &manifest] {
            for name in ["bring_to_front", "set_agent_cursor_motion"] {
                assert_eq!(
                    allowed["allow"]["tools"]
                        .as_array()
                        .unwrap()
                        .contains(&json!(name)),
                    foreground
                );
            }
        }
        for rule in policy["allow"]["rules"].as_array().unwrap() {
            assert_eq!(
                rule["constraints"]["delivery_mode"]["allowed"]
                    .as_array()
                    .unwrap()
                    .contains(&json!("foreground")),
                foreground
            );
        }
    }
    let mut call: ComputerCall = serde_json::from_value(input).unwrap();
    call.validate(true, &grant).unwrap();
    let mut schema = json!({"properties":{"pid":{},"window_id":{},"capture_id":{},"x":{},"y":{}}});
    assert!(call.arguments(&schema, "s").is_err());
    schema["properties"]["delivery_mode"] = json!({"enum":["background","foreground"]});
    let args = call.arguments(&schema, "s").unwrap();
    assert_eq!(args["delivery_mode"], "foreground");
    assert!(args.get("state_id").is_none());
    let mut state = Observation {
        tokens: vec![],
        target: (11, 22),
        id: "latest".into(),
        capture: Some(("frame".into(), 20, 20)),
        at: now_ms(),
    };
    state.admit(&call).unwrap();
    call.x = Some(20.);
    assert!(state.admit(&call).is_err());
    call.x = Some(12.);
    state.at -= 61_000;
    assert!(state.admit(&call).is_err());
    state.at = now_ms();
    call.capture_id = Some("other".into());
    assert!(state.admit(&call).is_err());
    call.capture_id = Some("frame".into());
    call.state_id = Some("old".into());
    assert!(state.admit(&call).is_err());
}

#[tokio::test]
async fn persistent_focus_requires_fresh_foreground_authority_and_an_exact_driver_target() {
    let (_root, _host, tool) = fixture();
    let mut grant = tool.0.grant.identity().clone();
    let input = json!({"action":"bring_to_front","delivery_mode":"foreground",
        "state_id":"fresh","pid":11,"window_id":22});
    let validate = |args, grant: &ComputerGrant| {
        let mut call: ComputerCall = serde_json::from_value(args).unwrap();
        call.validate(true, grant).map(|()| call)
    };
    let exposes = |grant: &ComputerGrant| {
        ComputerCall::schema(grant, true)["properties"]["action"]["enum"]
            .as_array()
            .unwrap()
            .contains(&json!("bring_to_front"))
    };
    assert!(!exposes(&grant));
    assert!(validate(input.clone(), &grant).is_err());
    grant.foreground = true;
    assert!(exposes(&grant));
    for field in ["pid", "window_id", "delivery_mode", "state_id"] {
        let mut bad = input.clone();
        bad.as_object_mut().unwrap().remove(field);
        assert!(validate(bad, &grant).is_err(), "{field}");
    }
    let call = validate(input.clone(), &grant).unwrap();
    let schema = json!({"properties":{"pid":{},"window_id":{},"session":{}}});
    assert_eq!(
        call.arguments(&schema, "s").unwrap(),
        json!({"pid":11,"window_id":22,"session":"s"})
    );
    let mut state = Observation {
        target: (11, 22),
        id: "fresh".into(),
        at: now_ms(),
        ..Default::default()
    };
    state.admit(&call).unwrap();
    state.at -= 61_000;
    assert!(state.admit(&call).is_err());
    for platform in [Platform::Mac, Platform::X11, Platform::Wayland] {
        grant.provider = platform.provider().into();
        assert!(!exposes(&grant));
        assert!(validate(input.clone(), &grant).is_err());
    }
}

#[tokio::test]
async fn launch_and_restore_are_control_actions_with_explicit_targets() {
    let (_root, _host, tool) = fixture();
    let schema = tool.descriptor().parameters;
    let actions = schema["properties"]["action"]["enum"].as_array().unwrap();
    assert!(actions.iter().any(|action| action == "launch"));
    assert!(actions.iter().any(|action| action == "restore"));
    assert!(tool
        .validate_input(json!({"action":"launch", "executable":"notepad.exe"}))
        .is_ok());
    assert!(tool
        .validate_input(json!({"action":"restore", "pid":123, "window_id":456}))
        .is_ok());
}

#[test]
fn uncertain_input_is_never_reported_as_confirmed_or_retried() {
    for effect in [
        "refused",
        "partial",
        "unverifiable",
        "unknown",
        "suspected_noop",
    ] {
        let mut output = ToolOutput::success(
            json!({"structuredContent":{"code":"background_unavailable","effect":effect}}),
        );
        backend::receipt(&mut output, Delivery::Background, true, None);
        let post = &output.value["post_action"];
        assert_eq!(post["verified"], false);
        assert_eq!(post["retry_safe"], false);
        assert_eq!(post["observed"], false);
        assert_eq!(post["escalation"].is_string(), effect == "refused");
    }
}

#[cfg(windows)]
#[tokio::test]
#[ignore = "Registers Ctrl+Alt+Shift+F10 briefly; posts only to the test's own message queue"]
async fn hotkey_cancels_live_leases_and_revokes_grants() {
    let (_root, host, tool) = fixture();
    host.state
        .lock()
        .unwrap()
        .runs
        .push(Arc::downgrade(&tool.0));
    let guard = native::EmergencyStop::arm(&host).unwrap();
    assert!(Arc::ptr_eq(
        &guard,
        &native::EmergencyStop::arm(&host).unwrap()
    ));
    guard.simulate_hotkey();
    tokio::time::timeout(Duration::from_secs(3), async {
        while !host.status().stopped || host.status().grant.is_some() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    assert!(tool.0.cancel.is_cancelled());
    assert!(tool.validate_input(json!({"action":"windows"})).is_err());
    drop(guard);
    // Shutdown must release the registration for a new explicit authorization.
    drop(native::EmergencyStop::arm(&host).unwrap());
}

#[test]
fn wayland_wins_over_xwayland_display_and_cannot_receive_input() {
    assert_eq!(Platform::linux("wayland", false, ":1"), Platform::Wayland);
    assert_eq!(Platform::linux("x11", true, ":1"), Platform::Wayland);
    assert_eq!(Platform::linux("x11", false, ":1"), Platform::X11);
    assert_eq!(
        Platform::linux("", false, "localhost:10"),
        Platform::Unsupported
    );
    assert_eq!(Platform::linux("", false, ""), Platform::Unsupported);
    let state = State {
        system: Some(true),
        ..Default::default()
    };
    let caps = Platform::Wayland.capabilities(&state);
    assert!(caps.observation_only && caps.supported);
    assert!(!caps.foreground_input && !caps.background_input && !caps.virtual_cursor);
    assert!(Platform::X11.capabilities(&state).foreground_input);
    assert_ne!(Platform::Wayland.provider(), Platform::X11.provider());
    assert!(
        !Platform::Mac
            .capabilities(&State::default())
            .foreground_input
    );
}

#[tokio::test]
async fn system_actions_require_recent_observed_elements_and_explicit_scope() {
    let (_root, _host, tool) = fixture();
    let mut grant = tool.0.grant.identity().clone();
    grant.provider = Platform::Wayland.provider().into();
    grant.control = false;
    let schema = system::schema(&grant);
    assert_eq!(
        schema["properties"]["action"]["enum"],
        json!(["windows", "observe", "end"])
    );
    assert!(schema["properties"].get("text").is_none());
    let mut call: ComputerCall = serde_json::from_value(
        json!({"action":"click","pid":1,"window_id":2,"element_token":"target"}),
    )
    .unwrap();
    assert!(system::validate(&call, &grant).is_err());
    grant.control = true;
    assert!(system::validate(&call, &grant).is_err());
    grant.provider = Platform::Mac.provider().into();
    grant.foreground = true;
    assert!(system::schema(&grant)["properties"].get("x").is_none());
    system::validate(&call, &grant).unwrap();
    let mut state = Observation {
        target: (1, 2),
        tokens: vec!["target".into()],
        id: "state".into(),
        at: now_ms(),
        capture: None,
    };
    state.admit_element(&call).unwrap();
    call.delivery_mode = Delivery::Foreground;
    assert!(state.admit_element(&call).is_err());
    call.state_id = Some("state".into());
    state.admit_element(&call).unwrap();
    call.element_token = Some("unknown".into());
    assert!(state.admit_element(&call).is_err());
    call.element_token = Some("target".into());
    state.at -= 61_000;
    assert!(state.admit_element(&call).is_err());
    call.x = Some(5.0);
    assert!(system::validate(&call, &grant).is_err());
}

#[tokio::test]
async fn closing_a_native_lease_waits_for_the_outstanding_operation() {
    let (_root, _host, tool) = fixture();
    let job = tool.0.system_job.clone().lock_owned().await;
    let lease = tool.0.clone();
    let close = tokio::spawn(async move { lease.close().await });
    tool.0.cancel.cancelled().await;
    assert!(!close.is_finished());
    drop(job);
    close.await.unwrap().unwrap();
}
