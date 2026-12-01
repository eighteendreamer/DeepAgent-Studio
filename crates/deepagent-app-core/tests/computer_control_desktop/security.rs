//! Actual elevation acceptance requires explicit human consent to the UAC prompt.
use super::*;

#[tokio::test]
#[ignore = "P2 UAC: set DEEPAGENT_CUA_ADMIN_ACCEPTANCE=1 after human consent; private synthetic target only"]
async fn manual_admin_target_is_rejected_before_driver_startup() {
    assert_eq!(
        std::env::var("DEEPAGENT_CUA_ADMIN_ACCEPTANCE").as_deref(),
        Ok("1"),
        "explicit consent is required for the synthetic UAC fixture"
    );
    let mut native = NativeFixture::launch_elevated();
    let state = native.state().await;
    assert_eq!(
        state["elevated"], true,
        "must use a real admin process, not a mocked flag"
    );
    let pid = state["pid"].as_u64().unwrap() as u32;
    assert_ne!(
        pid,
        native.child.id(),
        "the owned standard launcher stays unelevated"
    );
    let window = state["windows"][0]["hwnd"].as_u64().unwrap();
    let host = native.host().await;
    let tool = host
        .service
        .tool_for_run("p2", "admin-reject", ApprovalPolicy::FullAccess, true, true)
        .unwrap();
    let reply = tool
        .invoke(json!({"action":"observe","pid":pid,"window_id":window}))
        .await;
    assert!(!host.root.path().join("control").exists(), "admin target must be rejected by the host before Driver startup, regardless of OS/UIA refusal");
    let error = reply
        .expect_err("admin target must be rejected before observing user content")
        .to_string();
    assert!(
        error.contains("computer_elevated_target_unsupported")
            || error.contains("computer_target_security_unavailable"),
        "stable diagnosis: {error}"
    );
    println!("P2 admin target host diagnosis: {error}");
    assert_eq!(native.state().await["windows"], state["windows"]);
    let discovery = host
        .service
        .tool_for_run(
            "p2",
            "admin-discovery",
            ApprovalPolicy::FullAccess,
            true,
            false,
        )
        .unwrap();
    let windows = call(&*discovery, json!({"action":"windows"})).await;
    assert!(
        windows.value["windows"].as_array().unwrap().is_empty(),
        "admin windows must also be excluded from discovery; the standard launcher has no windows"
    );
    let driver_processes = processes::owned(&host.root.path().join("runtimes"));
    host.service.stop_all().await.unwrap();
    retired(&host, &driver_processes);
    assert!(!host.root.path().join("files/attachments").exists());
    let root = native.root.path().to_path_buf();
    let processes = processes::owned(&root);
    // Process witnesses deliberately require terminate access and cannot see
    // the admin child; check its exit through its standard launcher instead.
    assert!(!processes.is_empty());
    std::fs::write(root.join("fixture-stop"), "stop").unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while native.child.try_wait().unwrap().is_none() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("standard launcher must witness its elevated child exit");
    assert!(
        root.join("fixture-closed").is_file(),
        "elevated target must confirm its own shutdown before cleanup"
    );
    drop(native);
    assert!(
        processes.iter().all(|process| !process.running()),
        "launcher must exit only after its elevated child closes"
    );
    println!("P2 elevated target refused before Driver startup; standard launcher and elevated child exited");
}
