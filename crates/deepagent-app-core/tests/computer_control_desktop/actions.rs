//! Native acceptance scenarios.
use super::*;

#[tokio::test]
#[ignore = "P2: explicitly launches synthetic native windows; requires DEEPAGENT_CUA_TEST_ARCHIVE"]
async fn background_unicode_and_click_bind_exact_same_title_window() {
    let native = NativeFixture::launch();
    let host = native.host().await;
    let tool = host
        .service
        .tool_for_run(
            "p2",
            "native-input",
            ApprovalPolicy::FullAccess,
            true,
            false,
        )
        .unwrap();
    let before = native.state().await;
    let pid = native.child.id();
    let window = before["windows"][0]["hwnd"].as_u64().unwrap();
    let windows = call(&*tool, json!({"action":"windows"})).await;
    let rows = windows.value["windows"].as_array().unwrap();
    assert_eq!(rows.len(), 2, "only the two same-title synthetic windows");
    assert!(rows.iter().all(|row| row["pid"] == pid));
    let processes = processes::owned(&host.root.path().join("runtimes"));
    assert!(!processes.is_empty(), "witness the actual owned Driver");
    let observed = observe(&*tool, pid, window).await;
    let editor = token(&observed, "Synthetic editor");
    let text = "程序员Eighteen\r\n后台输入验收";
    let expected = format!("seed-0{text}");
    call(
        &*tool,
        json!({"action":"type","pid":pid,"window_id":window,"element_token":editor,"text":text}),
    )
    .await;
    let after = native
        .until(|state| state["windows"][0]["text"] == expected)
        .await;
    assert_eq!(
        after["windows"][1]["text"], "seed-1",
        "same-title neighbor is untouched"
    );
    assert_eq!(
        after["foreground"], before["foreground"],
        "background input must not steal focus"
    );
    assert_eq!(
        after["cursor"], before["cursor"],
        "background input must not move the user's pointer"
    );
    let verified = observe(&*tool, pid, window).await;
    assert!(structured(&verified).to_string().contains("后台输入验收"));
    let calculate = token(&verified, "Calculate 18 plus 24");
    call(
        &*tool,
        json!({"action":"click","pid":pid,"window_id":window,"element_token":calculate}),
    )
    .await;
    let after = native
        .until(|state| state["windows"][0]["result"] == "42")
        .await;
    assert_eq!(after["windows"][0]["clicks"], 1);
    assert_eq!(after["windows"][1]["clicks"], 0);
    assert_eq!(after["foreground"], before["foreground"]);
    assert_eq!(after["cursor"], before["cursor"]);
    observe(&*tool, pid, window).await;
    call(&*tool, json!({"action":"end"})).await;
    retired(&host, &processes);
    println!("P2 native target: DPI={} ; Unicode/newlines and exact same-title window click verified without focus/pointer change", after["dpi"]);
}

#[tokio::test]
#[ignore = "P2: synthetic native windows and verified official Driver ZIP required"]
async fn foreign_window_and_stale_tokens_never_mutate_native_targets() {
    let native = NativeFixture::launch();
    let host = native.host().await;
    let before = native.state().await;
    let pid = native.child.id();
    let first = before["windows"][0]["hwnd"].as_u64().unwrap();
    let second = before["windows"][1]["hwnd"].as_u64().unwrap();
    for stale in [false, true] {
        let tool = host
            .service
            .tool_for_run(
                "p2",
                if stale { "stale" } else { "cross-window" },
                ApprovalPolicy::FullAccess,
                true,
                false,
            )
            .unwrap();
        let old = observe(&*tool, pid, first).await;
        let destination = if stale { first } else { second };
        observe(&*tool, pid, destination).await;
        let result = tool
            .invoke(json!({"action":"type","pid":pid,"window_id":destination,
            "element_token":token(&old,"Synthetic editor"),"text":"MUST_NOT_APPEAR"}))
            .await;
        assert!(
            result.is_err() || !result.unwrap().ok,
            "stale/wrong-window token must be refused"
        );
        let after = native.state().await;
        assert_eq!(after["windows"], before["windows"]);
        unchanged(&before, &after);
        call(&*tool, json!({"action":"end"})).await;
    }
}

#[tokio::test]
#[ignore = "P2: synthetic native windows and verified official Driver ZIP required"]
async fn occluded_and_minimized_targets_never_escalate_to_foreground() {
    let native = NativeFixture::launch();
    let host = native.host().await;
    let pid = native.child.id();
    let initial = native.state().await;
    let window = initial["windows"][0]["hwnd"].as_u64().unwrap();
    let tool = host
        .service
        .tool_for_run("p2", "occluded", ApprovalPolicy::FullAccess, true, false)
        .unwrap();
    native.command("cover:0").await;
    let before = native.state().await;
    let state = observe(&*tool, pid, window).await;
    call(&*tool,json!({"action":"type","pid":pid,"window_id":window,"element_token":token(&state,"Synthetic editor"),"text":"遮挡窗口"})).await;
    let after = native
        .until(|state| state["windows"][0]["text"] == "seed-0遮挡窗口")
        .await;
    unchanged(&before, &after);
    observe(&*tool, pid, window).await;
    call(&*tool, json!({"action":"end"})).await;
    native.command("uncover:0").await;
    native.command("minimize:0").await;
    let before = native.state().await;
    let tool = host
        .service
        .tool_for_run("p2", "minimized", ApprovalPolicy::FullAccess, true, false)
        .unwrap();
    let output = tool
        .invoke(json!({"action":"observe","pid":pid,"window_id":window}))
        .await;
    match output {
        Ok(state) if state.ok => {
            let result = tool.invoke(json!({"action":"type","pid":pid,"window_id":window,"element_token":token(&state,"Synthetic editor"),"text":"最小化窗口"})).await;
            if result.as_ref().is_ok_and(|output| output.ok) {
                native
                    .until(|state| state["windows"][0]["text"] == "seed-0遮挡窗口最小化窗口")
                    .await;
            } else {
                assert!(result.is_err() || !result.unwrap().ok);
            }
        }
        Ok(output) => assert!(!output.ok),
        Err(error) => println!("P2 minimized observation refused: {error}"),
    }
    let after = native.state().await;
    assert_eq!(
        after["windows"][0]["minimized"], true,
        "never restore implicitly"
    );
    unchanged(&before, &after);
    host.service.stop_all().await.unwrap();
}

#[tokio::test]
#[ignore = "P2: verifies a destroyed synthetic HWND cannot fall back to its same-title neighbor"]
async fn closed_window_never_falls_back_to_same_title_neighbor() {
    let native = NativeFixture::launch();
    let host = native.host().await;
    let before = native.state().await;
    let pid = native.child.id();
    let window = before["windows"][0]["hwnd"].as_u64().unwrap();
    let tool = host
        .service
        .tool_for_run(
            "p2",
            "closed-window",
            ApprovalPolicy::FullAccess,
            true,
            false,
        )
        .unwrap();
    let state = observe(&*tool, pid, window).await;
    let editor = token(&state, "Synthetic editor");
    native.command("close:0").await;
    let result=tool.invoke(json!({"action":"type","pid":pid,"window_id":window,"element_token":editor,"text":"MUST_NOT_APPEAR"})).await;
    assert!(result.is_err() || !result.unwrap().ok);
    assert_eq!(native.state().await["windows"][1], before["windows"][1]);
    host.service.stop_all().await.unwrap();
}
