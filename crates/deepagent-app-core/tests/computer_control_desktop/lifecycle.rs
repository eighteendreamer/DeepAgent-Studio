//! Native acceptance scenarios.
use super::*;

#[tokio::test]
#[ignore = "P2: synthetic native windows and verified official Driver ZIP required"]
async fn in_flight_observation_stop_kills_private_driver_but_keeps_target_alive() {
    // Repeat the same real native stall for run cancellation, revocation and disable.
    for mode in ["cancel", "revoke", "disable"] {
        let mut native = NativeFixture::launch();
        let host = native.host().await;
        let pid = native.child.id();
        let before = native.state().await;
        let window = before["windows"][0]["hwnd"].as_u64().unwrap();
        let tool = host
            .service
            .tool_for_run("p2", mode, ApprovalPolicy::FullAccess, true, false)
            .unwrap();
        observe(&*tool, pid, window).await;
        native.command("block:0").await;
        let context = ToolExecutionContext::default();
        let cancel = context.cancellation_token();
        let pending = tokio::spawn({
            let tool = tool.clone();
            async move {
                tool.invoke_with_context(
                    json!({"action":"observe","pid":pid,"window_id":window}),
                    context,
                )
                .await
            }
        });
        tokio::time::timeout(Duration::from_secs(10), async {
            while !native.root.path().join("blocked").exists() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("must witness actual native UIA stall before stopping");
        let processes = processes::owned(&host.root.path().join("runtimes"));
        assert!(!processes.is_empty());
        let started = Instant::now();
        match mode {
            "cancel" => cancel.cancel(),
            "revoke" => {
                host.service.revoke().await.unwrap();
            }
            "disable" => {
                host.plugins.set_enabled(PLUGIN_ID, false).unwrap();
            }
            _ => unreachable!(),
        }
        let output = tokio::time::timeout(Duration::from_secs(5), pending)
            .await
            .expect("stop must not wait for the blocked native window")
            .unwrap();
        assert!(output.is_err() || !output.unwrap().ok);
        assert!(started.elapsed() < Duration::from_secs(5));
        host.service.stop_all().await.unwrap();
        retired(&host, &processes);
        assert!(
            native.child.try_wait().unwrap().is_none(),
            "never terminate the target application"
        );
        assert!(
            tool.invoke(json!({"action":"windows"})).await.is_err(),
            "old lease cannot resume"
        );
    }
}

#[tokio::test]
#[ignore = "P2: blocks a synthetic native text write; verified official Driver ZIP required"]
async fn dispatched_input_cancel_reports_unknown_and_never_replays_native_write() {
    let mut native = NativeFixture::launch();
    let host = native.host().await;
    let pid = native.child.id();
    let before = native.state().await;
    let window = before["windows"][0]["hwnd"].as_u64().unwrap();
    let tool = host
        .service
        .tool_for_run(
            "p2",
            "input-cancel",
            ApprovalPolicy::FullAccess,
            true,
            false,
        )
        .unwrap();
    let state = observe(&*tool, pid, window).await;
    let editor = token(&state, "Synthetic editor");
    native.command("block-input:0").await;
    let context = ToolExecutionContext::default();
    let cancel = context.cancellation_token();
    let pending = tokio::spawn({
        let tool = tool.clone();
        async move {
            tool.invoke_with_context(json!({"action":"type","pid":pid,"window_id":window,"element_token":editor,"text":"单次输入"}),context).await
        }
    });
    tokio::time::timeout(Duration::from_secs(10), async {
        while !native.root.path().join("blocked").exists() {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the native WM_SETTEXT handler must witness dispatch before cancellation");
    let processes = processes::owned(&host.root.path().join("runtimes"));
    assert!(!processes.is_empty());
    cancel.cancel();
    let result = tokio::time::timeout(Duration::from_secs(5), pending)
        .await
        .unwrap()
        .unwrap();
    let output =
        result.expect("interrupted input must carry a failure result with unknown outcome");
    assert!(!output.ok);
    assert!(output.value.to_string().contains("unknown"));
    retired(&host, &processes);
    assert!(tool.invoke(json!({"action":"windows"})).await.is_err());
    let writes_before = before["windows"][0]["writes"].as_u64().unwrap();
    let after = native
        .until(|state| state["windows"][0]["writes"].as_u64().unwrap() > writes_before)
        .await;
    assert_eq!(
        after["windows"][0]["writes"],
        writes_before + 1,
        "an already-dispatched OS write may complete, but cannot be replayed"
    );
    assert_eq!(after["windows"][0]["text"], "seed-0单次输入");
    assert_eq!(after["windows"][1], before["windows"][1]);
    unchanged(&before, &after);
    assert!(native.child.try_wait().unwrap().is_none());
}

#[tokio::test]
#[ignore = "P2: synthetic native windows and verified official Driver ZIP required"]
async fn driver_crash_retires_old_route_without_replaying_input() {
    let mut native = NativeFixture::launch();
    let host = native.host().await;
    let tool = host
        .service
        .tool_for_run("p2", "crash", ApprovalPolicy::FullAccess, true, false)
        .unwrap();
    let before = native.state().await;
    let pid = native.child.id();
    let window = before["windows"][0]["hwnd"].as_u64().unwrap();
    observe(&*tool, pid, window).await;
    let processes = processes::owned(&host.root.path().join("runtimes"));
    processes
        .iter()
        .find(|process| process.name == "cua-driver.exe")
        .unwrap()
        .crash();
    let result = tool
        .invoke(json!({"action":"type","pid":pid,"window_id":window,"text":"MUST_NOT_REPLAY"}))
        .await;
    assert!(result.is_err() || !result.unwrap().ok);
    assert!(tool.invoke(json!({"action":"windows"})).await.is_err());
    host.service.stop_all().await.unwrap();
    retired(&host, &processes);
    assert!(native.child.try_wait().unwrap().is_none());
    let after = native.state().await;
    assert_eq!(after["windows"], before["windows"]);
    unchanged(&before, &after);
}
