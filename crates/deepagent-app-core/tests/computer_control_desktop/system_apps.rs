//! Real packaged app acceptance is separately opted in; no user document is opened.
use super::*;

fn calculator_window(state: &Value, window: u64) -> &Value {
    state["windows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["hwnd"] == window)
        .expect("selected frame must belong to the independently qualified Calculator")
}

#[tokio::test]
#[ignore = "P2 real Calculator: explicit human opt-in; close existing Calculator first"]
async fn manual_system_calculator_background_buttons_produce_42() {
    assert_eq!(
        std::env::var("DEEPAGENT_CUA_SYSTEM_APPS_ACCEPTANCE").as_deref(),
        Ok("1"),
        "coordinate real system app launch with the human first"
    );
    let mut native = NativeFixture::launch_calculator();
    let initial = native.state().await;
    let pid = initial["pid"].as_u64().unwrap() as u32;
    let mut host = Fixture::new(Some(PathBuf::from(
        std::env::var_os("DEEPAGENT_CUA_TEST_ARCHIVE").unwrap(),
    )));
    host.target = PathBuf::from(initial["executable"].as_str().unwrap());
    host.runtime
        .install(resource::ID, Arc::new(|_, _| {}))
        .await
        .unwrap();
    host.permit(true).await.unwrap();
    let tool = host
        .service
        .tool_for_run(
            "p2",
            "system-calculator",
            ApprovalPolicy::FullAccess,
            true,
            false,
        )
        .unwrap();
    let windows = call(&*tool, json!({"action":"windows"})).await;
    let window = windows.value["windows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["pid"] == pid)
        .unwrap_or_else(|| {
            panic!(
                "real packaged window must be discoverable: {}",
                windows.value
            )
        })["window_id"]
        .as_u64()
        .unwrap();
    let qualified = native
        .until(|state| {
            state["windows"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["hwnd"] == window)
        })
        .await;
    let foreground_window = calculator_window(&qualified, window)["foreground_window"]
        .as_u64()
        .unwrap();
    println!("P2 real Calculator ready; switch to another application for background acceptance");
    native
        .until(|state| state["foreground"] != foreground_window)
        .await;
    let finished = tokio_util::sync::CancellationToken::new();
    let input = async {
        for id in [
            "clearButton",
            "num1Button",
            "num8Button",
            "plusButton",
            "num2Button",
            "num4Button",
            "equalButton",
        ] {
            let actual = native.state().await;
            assert_ne!(
                actual["foreground"], foreground_window,
                "target must remain in background"
            );
            let label = calculator_window(&actual, window)["buttons"][id]
                .as_str()
                .expect("Calculator UIA button ID must exist");
            let observed = observe(&*tool, pid, window).await;
            let receipt = call(&*tool, json!({"action":"click","pid":pid,"window_id":window,"element_token":token(&observed,label)})).await;
            assert_eq!(structured(&receipt)["route"], "accessibility");
            assert_ne!(native.state().await["foreground"], foreground_window);
        }
        finished.cancel();
    };
    let witness = async {
        let mut samples = 0;
        loop {
            let foreground =
                unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
            assert_ne!(
                foreground as usize as u64, foreground_window,
                "background UIA must not activate Calculator"
            );
            samples += 1;
            tokio::select! {
                _ = finished.cancelled() => break,
                _ = tokio::time::sleep(Duration::from_millis(5)) => {}
            }
        }
        samples
    };
    let (_, samples) = tokio::join!(input, witness);
    println!("P2 real Calculator background foreground samples: {samples}");
    let actual = native
        .until(|state| {
            calculator_window(state, window)["result"]
                .as_str()
                .is_some_and(|s| s.split_whitespace().last() == Some("42"))
        })
        .await;
    println!(
        "P2 independent Calculator UIA result: {}",
        calculator_window(&actual, window)["result"]
    );
    let observed = observe(&*tool, pid, window).await;
    assert!(structured(&observed)["tree_markdown"]
        .as_str()
        .unwrap()
        .contains("42"));
    let processes = processes::owned(&host.root.path().join("runtimes"));
    call(&*tool, json!({"action":"end"})).await;
    retired(&host, &processes);
    std::fs::write(native.root.path().join("fixture-stop"), "stop").unwrap();
    tokio::time::timeout(Duration::from_secs(8), async {
        while native.child.try_wait().unwrap().is_none() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("owned calculator launcher must finish cleanup");
    assert!(native.root.path().join("fixture-closed").is_file());
}

#[tokio::test]
#[ignore = "P2: two owned WPF apps with the same window title; no physical input required"]
async fn discovery_excludes_ungranted_same_title_application() {
    let allowed = NativeFixture::launch_wpf();
    let foreign = NativeFixture::launch_wpf();
    let expected = allowed.state().await;
    foreign.state().await;
    let host = allowed.host().await;
    let tool = host
        .service
        .tool_for_run(
            "p2",
            "discovery-scope",
            ApprovalPolicy::FullAccess,
            true,
            false,
        )
        .unwrap();
    let output = call(&*tool, json!({"action":"windows"})).await;
    let rows = output.value["windows"].as_array().unwrap();
    assert_eq!(
        rows.len(),
        1,
        "same-title app in another executable root is not authorized"
    );
    assert_eq!(rows[0]["pid"], allowed.child.id());
    assert_eq!(rows[0]["window_id"], expected["windows"][0]["hwnd"]);
    let processes = processes::owned(&host.root.path().join("runtimes"));
    call(&*tool, json!({"action":"end"})).await;
    retired(&host, &processes);
}
