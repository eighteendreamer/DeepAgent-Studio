//! Framework compatibility is checked against actual native input outcomes.
use super::*;

#[tokio::test]
#[ignore = "P2: owned WPF window; verifies refusal without a foreground retry"]
async fn unsupported_wpf_input_never_escalates_and_element_input_still_works() {
    let native = NativeFixture::launch_wpf();
    let host = native.host().await;
    let before = native.state().await;
    let pid = native.child.id();
    let window = before["windows"][0]["hwnd"].as_u64().unwrap();
    assert_ne!(
        before["foreground"], window,
        "WPF target must start in the background"
    );
    for (run, input) in [
        (
            "wpf-text",
            json!({"action":"type","text":"MUST_NOT_APPEAR"}),
        ),
        ("wpf-key", json!({"action":"key","key":"Ctrl+A"})),
    ] {
        let tool = host
            .service
            .tool_for_run("p2", run, ApprovalPolicy::FullAccess, true, false)
            .unwrap();
        observe(&*tool, pid, window).await;
        let mut input = input;
        input["pid"] = pid.into();
        input["window_id"] = window.into();
        let output = tool.invoke(input).await.unwrap();
        assert!(!output.ok, "unsupported background action must be refused");
        assert_eq!(structured(&output)["code"], "background_unavailable");
        assert_eq!(structured(&output)["effect"], "refused");
        // Neither a caller nor the model can enable Driver's suggested retry.
        assert!(tool.validate_input(json!({"action":"type","pid":pid,"window_id":window,"text":"MUST_NOT_APPEAR","delivery_mode":"foreground"})).is_err());
        let after = native.state().await;
        assert_eq!(after["windows"], before["windows"]);
        call(&*tool, json!({"action":"end"})).await;
    }
    let tool = host
        .service
        .tool_for_run("p2", "wpf-element", ApprovalPolicy::FullAccess, true, false)
        .unwrap();
    let state = observe(&*tool, pid, window).await;
    let editor = token(&state, "Synthetic WPF editor");
    call(&*tool, json!({"action":"type","pid":pid,"window_id":window,"element_token":editor,"text":"元素输入"})).await;
    let after = native
        .until(|state| state["windows"][0]["text"] == "wpf-seed元素输入")
        .await;
    assert_eq!(after["windows"][0]["keys"], 0);
    assert_eq!(
        after["windows"][0]["activations"], before["windows"][0]["activations"],
        "background UIA input never activates the target"
    );
    let processes = processes::owned(&host.root.path().join("runtimes"));
    call(&*tool, json!({"action":"end"})).await;
    retired(&host, &processes);
}

#[tokio::test]
#[ignore = "P2: human uses OTHER apps for 20 seconds; set DEEPAGENT_CUA_MANUAL_COEXISTENCE=1"]
async fn human_mouse_activity_does_not_redirect_background_element_input() {
    assert_eq!(
        std::env::var("DEEPAGENT_CUA_MANUAL_COEXISTENCE").as_deref(),
        Ok("1"),
        "requires explicit human participation; do not touch the synthetic window"
    );
    let native = NativeFixture::launch_wpf();
    let host = native.host().await;
    let before = native.state().await;
    let pid = native.child.id();
    let window = before["windows"][0]["hwnd"].as_u64().unwrap();
    assert_ne!(before["foreground"], window);
    let tool = host
        .service
        .tool_for_run(
            "p2",
            "human-coexistence",
            ApprovalPolicy::FullAccess,
            true,
            false,
        )
        .unwrap();
    let initial = observe(&*tool, pid, window).await;
    token(&initial, "Synthetic WPF editor");
    println!(
        "P2 coexistence ready: use other applications for 20 seconds; no global input injection"
    );
    let deadline = Instant::now() + Duration::from_secs(20);
    let write = async {
        let mut expected = "wpf-seed".to_string();
        let mut writes = 0;
        while Instant::now() < deadline {
            let state = observe(&*tool, pid, window).await;
            let editor = token(&state, "Synthetic WPF editor");
            let text = format!("[{writes}]");
            expected.push_str(&text);
            call(&*tool, json!({"action":"type","pid":pid,"window_id":window,"element_token":editor,"text":text})).await;
            let state = native
                .until(|state| state["windows"][0]["text"] == expected)
                .await;
            assert_eq!(state["windows"][0]["keys"], 0);
            assert_eq!(
                state["windows"][0]["activations"], before["windows"][0]["activations"],
                "the target must never gain foreground during concurrent human activity"
            );
            writes += 1;
            tokio::time::sleep(Duration::from_millis(350)).await;
        }
        writes
    };
    let witness = async {
        let mut previous = before.clone();
        let mut changes = 0;
        while Instant::now() < deadline {
            let current = native.state().await;
            if current["cursor"] != previous["cursor"]
                || current["foreground"] != previous["foreground"]
            {
                changes += 1;
            }
            assert_eq!(
                current["windows"][0]["activations"],
                before["windows"][0]["activations"]
            );
            previous = current;
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        changes
    };
    let (writes, human_changes) = tokio::join!(write, witness);
    let processes = processes::owned(&host.root.path().join("runtimes"));
    call(&*tool, json!({"action":"end"})).await;
    retired(&host, &processes);
    assert!(writes >= 3, "exercise repeated real background writes");
    assert!(
        human_changes > 0,
        "no concurrent activity observed; this is not a passed coexistence test"
    );
    println!("P2 coexistence verified: {writes} background writes; {human_changes} changed cursor/foreground samples; target never activated");
}
