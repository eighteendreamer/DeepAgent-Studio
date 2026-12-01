//! Host-level P3 contracts. Defaults never start a browser; live tests opt in.
use super::*;
use futures::FutureExt;

#[tokio::test]
#[ignore = "P3 frame scope: verified release, disposable browser, synthetic loopback pages only"]
async fn ungranted_frame_contents_never_enter_host_observation() {
    assert_eq!(
        std::env::var("DEEPAGENT_CUA_BROWSER_ACCEPTANCE").as_deref(),
        Ok("1")
    );
    let foreign = fixture::Server::start(None);
    let allowed = fixture::Server::start(Some(foreign.url("/foreign")));
    let f = Fixture::new(Some(PathBuf::from(
        std::env::var_os("DEEPAGENT_CUA_TEST_ARCHIVE").unwrap(),
    )));
    f.runtime
        .install(resource::ID, Arc::new(|_, _| {}))
        .await
        .unwrap();
    f.settings
        .set_active_permission_preset(PermissionPreset::AutoReview)
        .unwrap();
    f.service.refresh().await.unwrap();
    f.service
        .authorize_browser(
            edge(),
            vec![allowed.origin.clone()],
            true,
            &CountingGate::allow(),
        )
        .await
        .unwrap();
    let tool = f
        .service
        .browser_tool_for_run("frame-test", "run", ApprovalPolicy::AutoReview, true)
        .unwrap();
    let checked = std::panic::AssertUnwindSafe(async {
        assert!(
            tool.invoke(json!({"action":"navigate","url":allowed.url("/frames")}))
                .await
                .unwrap()
                .ok
        );
        tokio::time::timeout(Duration::from_secs(10), async {
            while foreign.page_reads() == 0 {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .unwrap();
        let observed = tool.invoke(json!({"action":"observe"})).await.unwrap();
        assert!(observed.ok, "main-frame observation remains available");
        let evidence = serde_json::to_string(&observed).unwrap();
        assert!(
            !evidence.contains("P3_FOREIGN_FRAME_CANARY"),
            "ungranted subframe content leaked into host observation"
        );
        assert!(
            !evidence.contains("P3_FOREIGN_ACTION"),
            "ungranted subframe action leaked into host refs"
        );
        assert!(observed.value["structuredContent"]["refs"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["frame"] == "main"));
        assert!(!named_ref(&observed.value["structuredContent"], "P3 increment").is_empty());
    })
    .catch_unwind()
    .await;
    f.service.stop_all().await.unwrap();
    if let Err(panic) = checked {
        std::panic::resume_unwind(panic);
    }
}

fn edge() -> String {
    PathBuf::from(std::env::var_os("ProgramFiles(x86)").unwrap())
        .join("Microsoft/Edge/Application/msedge.exe")
        .display()
        .to_string()
}

#[tokio::test]
async fn browser_authorization_is_separate_persisted_and_exact() {
    let f = Fixture::new(None);
    let gate = CountingGate::allow();
    assert!(f
        .service
        .authorize_browser(edge(), vec!["https://example.com".into()], true, &gate)
        .await
        .is_err());
    assert_eq!(gate.calls.load(Ordering::SeqCst), 0);
    f.settings
        .set_active_permission_preset(PermissionPreset::AutoReview)
        .unwrap();
    f.service.refresh().await.unwrap();
    for origins in [
        vec![],
        vec!["https://*.example.com"],
        vec!["https://example.com/private"],
        vec!["file:///C:/private"],
        vec!["https://name:secret@example.com"],
        vec!["https://example.com?token=private"],
        vec!["about:blank"],
    ] {
        assert!(f
            .service
            .authorize_browser(
                edge(),
                origins.into_iter().map(String::from).collect(),
                true,
                &gate
            )
            .await
            .is_err());
    }
    assert_eq!(
        gate.calls.load(Ordering::SeqCst),
        0,
        "invalid scopes never reach approval"
    );
    let grant = f
        .service
        .authorize_browser(
            edge(),
            vec!["https://example.com".into(), "http://127.0.0.1:8023".into()],
            true,
            &gate,
        )
        .await
        .unwrap();
    assert_eq!(grant.origins.len(), 2);
    assert_eq!(f.settings.browser_grant().unwrap(), Some(grant.clone()));
    assert_eq!(f.service.status().browser_grant.as_ref(), Some(&grant));
    assert!(f.settings.computer_grant().unwrap().is_none());
    assert!(
        f.service
            .browser_tool_for_run("s", "r", ApprovalPolicy::AutoReview, true)
            .is_none(),
        "unverified Driver must not publish tools"
    );
    assert_eq!(
        ApprovalScope::offered("computer_browser", None),
        vec![ApprovalScope::SingleCall]
    );
    f.permit(false).await.unwrap();
    assert_eq!(f.settings.browser_grant().unwrap(), Some(grant));
    assert!(f.settings.computer_grant().unwrap().is_some());
    f.service.revoke_browser().await.unwrap();
    assert!(f.settings.browser_grant().unwrap().is_none());
    assert!(f.settings.computer_grant().unwrap().is_some());
    f.service.revoke().await.unwrap();
    assert!(f.settings.browser_grant().unwrap().is_none());
    assert!(f.settings.computer_grant().unwrap().is_none());
}

#[tokio::test]
async fn stop_invalidates_pending_browser_authorization() {
    let f = Fixture::new(None);
    f.settings
        .set_active_permission_preset(PermissionPreset::FullAccess)
        .unwrap();
    f.service.refresh().await.unwrap();
    let pending = PendingApprovals::new();
    let (send, mut receive) = tokio::sync::mpsc::unbounded_channel();
    let gate = ChannelApprovalGate::new(
        pending.clone(),
        Arc::new(move |request| {
            send.send(request).unwrap();
        }),
    );
    let service = f.service.clone();
    let authorization = tokio::spawn(async move {
        service
            .authorize_browser(edge(), vec!["https://example.com".into()], true, &gate)
            .await
    });
    let request = receive.recv().await.unwrap();
    assert_eq!(request.scopes, vec!["single_call"]);
    let arguments: Value = serde_json::from_str(&request.arguments).unwrap();
    assert_eq!(arguments["profile"], "isolated_new");
    f.service.stop_all().await.unwrap();
    let _ = pending.resolve_approved(&request.call_id, true);
    assert!(authorization.await.unwrap().is_err());
    assert!(f.settings.browser_grant().unwrap().is_none());
}

#[tokio::test]
#[ignore = "P3 owned Edge host acceptance: verified release ZIP and browser opt-in"]
async fn host_browser_owns_target_maps_refusals_and_reclaims_on_stop() {
    assert_eq!(
        std::env::var("DEEPAGENT_CUA_BROWSER_ACCEPTANCE").as_deref(),
        Ok("1")
    );
    let allowed = fixture::Server::start(None);
    let other_page = fixture::Server::start(None);
    let blocked = fixture::Server::start(None);
    let f = Fixture::new(Some(PathBuf::from(
        std::env::var_os("DEEPAGENT_CUA_TEST_ARCHIVE").unwrap(),
    )));
    f.runtime
        .install(resource::ID, Arc::new(|_, _| {}))
        .await
        .unwrap();
    f.settings
        .set_active_permission_preset(PermissionPreset::AutoReview)
        .unwrap();
    f.service.refresh().await.unwrap();
    f.service
        .authorize_browser(
            edge(),
            vec![allowed.origin.clone(), other_page.origin.clone()],
            true,
            &CountingGate::allow(),
        )
        .await
        .unwrap();
    // Keep leases reachable by stop_all even when a contract assertion panics.
    let retained = std::sync::Mutex::new(Vec::<Arc<dyn Tool>>::new());
    let checked = std::panic::AssertUnwindSafe(async {
    assert!(f
        .service
        .tool_for_run("s", "native", ApprovalPolicy::AutoReview, true, false)
        .is_none());
    assert!(f
        .service
        .browser_tool_for_run("s", "ask", ApprovalPolicy::AlwaysAsk, true)
        .is_none());
    assert!(f
        .service
        .browser_tool_for_run("s", "remote", ApprovalPolicy::FullAccess, false)
        .is_none());
    let before = Instant::now();
    let tool = f
        .service
        .browser_tool_for_run("s", "owned-browser", ApprovalPolicy::AutoReview, true)
        .unwrap();
    retained.lock().unwrap().push(tool.clone());
    assert!(
        before.elapsed() < Duration::from_millis(100),
        "assembly does not probe or start processes"
    );
    assert!(f.service.status().active_runs.is_empty());
    assert!(tool
        .descriptor()
        .required_permissions
        .contains(Permission::Network));
    for args in [
        json!({"action":"observe","pid":std::process::id(),"window_id":1}),
        json!({"action":"observe","target_id":"foreign","tab_id":"foreign"}),
        json!({"action":"navigate","url":allowed.url("/page"),"profile":{"mode":"existing_profile"}}),
        json!({"action":"script","script":"document.cookie"}),
    ] {
        assert!(tool.validate_input(args).is_err());
    }
    assert!(tool
        .invoke(json!({"action":"navigate","url":blocked.url("/page")}))
        .await
        .is_err());
    assert_eq!(blocked.page_reads(), 0);
    assert!(f.service.status().active_runs.is_empty());
    let tool = f
        .service
        .browser_tool_for_run("s", "browser-success", ApprovalPolicy::AutoReview, true)
        .unwrap();
    retained.lock().unwrap().push(tool.clone());
    let navigated = tool
        .invoke(json!({"action":"navigate","url":allowed.url("/page")}))
        .await
        .unwrap();
    assert!(navigated.ok, "{}", navigated.value);
    println!("P3 phase: initial navigation, page_reads={}", allowed.page_reads());
    allowed.until(|state| state["ready"] == true).await;
    let first = tool.invoke(json!({"action":"observe"})).await.unwrap();
    assert!(first.ok, "{}", first.value);
    let old = named_ref(&first.value["structuredContent"], "P3 increment");
    let second = tool.invoke(json!({"action":"observe"})).await.unwrap();
    let refused = tool
        .invoke(json!({"action":"click","ref":old}))
        .await
        .unwrap();
    assert!(
        !refused.ok,
        "stale/refused receipts cannot become successful ToolOutput"
    );
    assert_eq!(allowed.state()["clicks"], 0);
    // The page reloads independently of the host. The ref remains in the
    // host's last observation, forcing the actual Driver refusal receipt path.
    let observed = tool.invoke(json!({"action":"observe"})).await.unwrap();
    let reference = named_ref(&observed.value["structuredContent"], "P3 increment");
    println!("P3 phase: independent page reload");
    allowed.reload();
    allowed.until(|state| state["generation"] == 1).await;
    let stale = tool
        .invoke(json!({"action":"click","ref":reference}))
        .await
        .unwrap();
    assert!(
        !stale.ok,
        "Driver effect=refused must override MCP isError=false"
    );
    assert_eq!(
        stale.value["structuredContent"]["error"]["code"],
        "browser_ref_stale"
    );
    assert_eq!(allowed.state()["clicks"], 0);
    let fresh = tool.invoke(json!({"action":"observe"})).await.unwrap();
    let clicked = tool.invoke(json!({"action":"click","ref":named_ref(&fresh.value["structuredContent"], "P3 increment")})).await.unwrap();
    assert!(clicked.ok, "{}", clicked.value);
    allowed.until(|state| state["clicks"] == 1).await;
    drop(second);
    let state = tool.invoke(json!({"action":"observe"})).await.unwrap();
    let typed = tool.invoke(json!({"action":"type","ref":named_ref(&state.value["structuredContent"], "P3 input"),"text":"宿主 P3🙂","replace":true})).await.unwrap();
    assert!(typed.ok, "{}", typed.value);
    allowed.until(|state| state["text"] == "宿主 P3🙂").await;
    println!("P3 phase: second isolated runtime");
    let other = f
        .service
        .browser_tool_for_run(
            "other-session",
            "other-run",
            ApprovalPolicy::AutoReview,
            true,
        )
        .unwrap();
    retained.lock().unwrap().push(other.clone());
    assert!(
        other
            .invoke(json!({"action":"navigate","url":other_page.url("/page")}))
            .await
            .unwrap()
            .ok
    );
    other_page.until(|state| state["ready"] == true).await;
    let observed_other = other.invoke(json!({"action":"observe"})).await.unwrap();
    assert!(observed_other.ok);
    let foreign = other
        .invoke(json!({"action":"click","ref":old}))
        .await
        .unwrap();
    assert!(
        !foreign.ok,
        "another run's first-page ref must never alias a local first-page ref"
    );
    assert_eq!(other_page.state()["clicks"], 0);
    let owned_drivers = processes::owned(f.root.path());
    let browser_processes = owned_drivers
        .iter()
        .filter(|process| process.name == "cua-driver.exe")
        .flat_map(|process| fixture::browser_children(process.pid))
        .collect::<Vec<_>>();
    assert_eq!(
        browser_processes.len(),
        2,
        "each private Driver owns one isolated browser process"
    );
    assert!(
        f.mcp.ready_registry().all_tools().is_empty(),
        "private browser must not leak into global MCP tools"
    );
    println!("P3 phase: dual-runtime cleanup");
    f.service.stop_all().await.unwrap();
    assert!(
        browser_processes.iter().all(fixture::OwnedProcess::exited),
        "both owned browser processes must exit on stop"
    );
    assert!(owned_drivers.iter().all(|process| !process.running()));
    assert!(tool.invoke(json!({"action":"observe"})).await.is_err());
    assert!(f.service.status().active_runs.is_empty());
    assert_eq!(
        std::fs::read_dir(f.root.path().join("control"))
            .unwrap()
            .count(),
        0
    );
    f.service.revoke().await.unwrap();
    assert!(f.settings.browser_grant().unwrap().is_none());
    }).catch_unwind().await;
    f.service.stop_all().await.unwrap();
    if let Err(panic) = checked {
        std::panic::resume_unwind(panic);
    }
}

#[tokio::test]
#[ignore = "verified Driver ZIP required; does not launch a browser or inspect native windows"]
async fn browser_read_only_cancel_and_old_grant_fail_before_startup() {
    let f = Fixture::new(Some(PathBuf::from(
        std::env::var_os("DEEPAGENT_CUA_TEST_ARCHIVE").unwrap(),
    )));
    f.runtime
        .install(resource::ID, Arc::new(|_, _| {}))
        .await
        .unwrap();
    f.settings
        .set_active_permission_preset(PermissionPreset::AutoReview)
        .unwrap();
    f.service.refresh().await.unwrap();
    let mut grant = f
        .service
        .authorize_browser(
            edge(),
            vec!["https://example.com".into()],
            false,
            &CountingGate::allow(),
        )
        .await
        .unwrap();
    let tools = f
        .service
        .tools_for_run("s", "assembly", ApprovalPolicy::AutoReview, true, false);
    assert_eq!(
        tools
            .iter()
            .map(|tool| tool.descriptor().name)
            .collect::<Vec<_>>(),
        vec!["computer_browser"]
    );
    assert!(f
        .service
        .tools_for_run("s", "remote", ApprovalPolicy::FullAccess, false, false)
        .is_empty());
    assert!(f
        .service
        .tools_for_run("s", "ask", ApprovalPolicy::AlwaysAsk, true, false)
        .is_empty());
    assert!(f.service.status().active_runs.is_empty());
    let tool = f
        .service
        .browser_tool_for_run("s", "observe-only", ApprovalPolicy::AutoReview, true)
        .unwrap();
    assert!(!tool
        .descriptor()
        .required_permissions
        .contains(Permission::ComputerControl));
    assert!(tool.validate_input(json!({"action":"tabs"})).is_ok());
    assert!(tool
        .validate_input(json!({"action":"select_tab","tab_ref":"host-ref"}))
        .is_ok());
    assert!(tool
        .validate_input(json!({"action":"click","ref":"untrusted","input_route":"trusted"}))
        .is_err());
    assert!(tool
        .validate_input(json!({"action":"observe","screenshot":true}))
        .is_err());
    assert!(tool
        .validate_input(json!({"action":"click","ref":"untrusted"}))
        .is_err());
    assert!(tool
        .validate_input(json!({"action":"navigate","url":"http://example.com"}))
        .is_err());
    let context = ToolExecutionContext::default();
    context.cancellation_token().cancel();
    assert!(tool
        .invoke_with_context(
            json!({"action":"navigate","url":"https://example.com"}),
            context
        )
        .await
        .is_err());
    assert!(
        !f.root.path().join("control").exists(),
        "pre-dispatch cancellation must not create a runtime"
    );
    let cached = f
        .service
        .browser_tool_for_run("s", "old-version", ApprovalPolicy::AutoReview, true)
        .unwrap();
    grant.application.provider_version = "0.69.0".into();
    DocumentStore::new(&f.db)
        .put(
            "settings",
            "computer_browser_v1",
            &serde_json::to_string(&Some(grant)).unwrap(),
            None,
            deepagent_core::clock::Clock::now(&deepagent_core::clock::SystemClock),
        )
        .unwrap();
    f.service.refresh().await.unwrap();
    assert!(f.service.status().driver_verified);
    assert!(f
        .service
        .browser_tool_for_run("s", "obsolete", ApprovalPolicy::AutoReview, true)
        .is_none());
    assert!(cached.invoke(json!({"action":"observe"})).await.is_err());
    assert!(!f.root.path().join("control").exists());
}
