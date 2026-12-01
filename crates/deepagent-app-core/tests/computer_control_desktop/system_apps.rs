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

pub(super) async fn with_foreground_witness<T>(
    window: u64,
    action: impl std::future::Future<Output = T>,
) -> (T, u64) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetAncestor, GetForegroundWindow, GA_ROOT};
    let target = unsafe { GetAncestor(window as usize as *mut std::ffi::c_void, GA_ROOT) };
    assert!(
        !target.is_null(),
        "foreground witness needs a live target root"
    );
    let finished = tokio_util::sync::CancellationToken::new();
    let work = async {
        let output = action.await;
        finished.cancel();
        output
    };
    let witness = async {
        let mut samples = 0;
        loop {
            let foreground = unsafe { GetAncestor(GetForegroundWindow(), GA_ROOT) };
            assert_ne!(
                foreground, target,
                "background UIA must not activate the selected system app"
            );
            samples += 1;
            tokio::select! {
                _ = finished.cancelled() => break,
                _ = tokio::time::sleep(Duration::from_millis(5)) => {}
            }
        }
        samples
    };
    tokio::join!(work, witness)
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
    let host = host_for_target(Path::new(initial["executable"].as_str().unwrap())).await;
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
    };
    let (_, samples) = with_foreground_witness(foreground_window, input).await;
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
    native.close_system_app().await;
}

#[tokio::test]
#[ignore = "P2 real classic Notepad: explicit human opt-in; isolated Windows image and synthetic file only"]
async fn manual_system_notepad_background_unicode_and_newlines() {
    assert_eq!(
        std::env::var("DEEPAGENT_CUA_SYSTEM_APPS_ACCEPTANCE").as_deref(),
        Ok("1")
    );
    for seeded in [false, true] {
        let mut native = NativeFixture::launch_notepad(seeded);
        let seed = if seeded { "p2-seed:" } else { "" };
        let initial = native
            .until(|state| state["windows"][0]["text"] == seed)
            .await;
        let executable = Path::new(initial["executable"].as_str().unwrap());
        assert_eq!(executable.parent().unwrap(), native.root.path());
        assert_eq!(
            std::fs::read(executable).unwrap(),
            std::fs::read(
                PathBuf::from(std::env::var_os("WINDIR").unwrap()).join("System32/notepad.exe")
            )
            .unwrap(),
            "test the actual unmodified Windows application image"
        );
        let host = host_for_target(executable).await;
        let tool = host
            .service
            .tool_for_run(
                "p2",
                "system-notepad",
                ApprovalPolicy::FullAccess,
                true,
                false,
            )
            .unwrap();
        let pid = initial["pid"].as_u64().unwrap() as u32;
        let window = initial["windows"][0]["hwnd"].as_u64().unwrap();
        let windows = call(&*tool, json!({"action":"windows"})).await;
        assert!(windows.value["windows"]
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["pid"] == pid && row["window_id"] == window));
        native.until(|state| state["foreground"] != window).await;
        let observed = observe(&*tool, pid, window).await;
        let editor = token(
            &observed,
            initial["windows"][0]["editor_name"].as_str().unwrap(),
        );
        let text = "程序员Eighteen\r\n后台记事本验收";
        let before = native.state().await;
        println!(
            "P2 Notepad addressing before: editor={} queue_focus={} window={window}",
            before["windows"][0]["editor_hwnd"], before["windows"][0]["focused_hwnd"]
        );
        let action = call(
            &*tool,
            json!({"action":"type","pid":pid,"window_id":window,"element_token":editor,"text":text}),
        );
        let (_, samples) = with_foreground_witness(window, action).await;
        let after = native.state().await;
        println!(
            "P2 Notepad addressing after: editor={} queue_focus={} text_matches={}",
            after["windows"][0]["editor_hwnd"],
            after["windows"][0]["focused_hwnd"],
            after["windows"][0]["text"].as_str().unwrap().contains(text)
        );
        let expected = format!("{seed}{text}").replace("\r\n", "\n");
        native
            .until(|state| {
                state["windows"][0]["text"]
                    .as_str()
                    .is_some_and(|actual| actual.replace("\r\n", "\n") == expected)
            })
            .await;
        let observed = observe(&*tool, pid, window).await;
        let tree = structured(&observed)["tree_markdown"].as_str().unwrap();
        assert!(tree.contains("程序员Eighteen") && tree.contains("后台记事本验收"));
        let processes = processes::owned(&host.root.path().join("runtimes"));
        call(&*tool, json!({"action":"end"})).await;
        retired(&host, &processes);
        native.close_system_app().await;
        println!("P2 real classic Notepad: seeded={seeded}; exact Unicode/newlines verified; {samples} foreground samples; owned app and Driver retired");
    }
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
