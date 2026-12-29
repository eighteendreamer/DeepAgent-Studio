//! Native acceptance scenarios.
use super::*;

#[tokio::test]
#[ignore = "P2: successful text observations cannot grant stale or unverified pixel authority"]
async fn text_observation_does_not_authorize_unverified_coordinates() {
    let native = NativeFixture::launch_with_dpi("legacy");
    let host = native.host().await;
    let before = native.state().await;
    let pid = native.child.id();
    let window = before["windows"][0]["hwnd"].as_u64().unwrap();
    let tool = host
        .service
        .tool_for_run(
            "p2",
            "unverified-pixel",
            ApprovalPolicy::FullAccess,
            true,
            true,
        )
        .unwrap();
    observe(&*tool, pid, window).await;
    let output = tool.invoke(json!({"action":"click","pid":pid,"window_id":window,"capture_id":"unverified","x":20,"y":20})).await;
    let message = match output {
        Err(error) => error.to_string(),
        Ok(output) => {
            assert!(
                !output.ok,
                "unverified captured coordinates must fail closed"
            );
            assert!(output.content.is_empty());
            output.value.to_string()
        }
    };
    assert!(message.contains("capture"), "capture rejection: {message}");
    assert_eq!(native.state().await["windows"], before["windows"]);
    host.service.stop_all().await.unwrap();
}

#[tokio::test]
#[ignore = "P2: reviewed WGC release must ground legacy-window screenshots and background input"]
async fn legacy_capture_matches_pixels_and_native_coordinates() {
    pixel_scenario("legacy").await;
}

#[tokio::test]
#[ignore = "P2: per-monitor-aware synthetic native window image/control acceptance"]
async fn per_monitor_aware_capture_matches_pixels_and_native_coordinates() {
    pixel_scenario("aware").await;
}

async fn pixel_scenario(dpi: &str) {
    use deepagent_core::tool_content::ToolResultPart;
    use sha2::Digest;
    let native = NativeFixture::launch_with_dpi(dpi);
    let host = native.host().await;
    let tool = host
        .service
        .tool_for_run("p2", "pixels", ApprovalPolicy::FullAccess, true, true)
        .unwrap();
    let pid = native.child.id();
    let initial = native.state().await;
    let monitors = initial["monitors"].as_u64().unwrap();
    let window = initial["windows"][0]["hwnd"].as_u64().unwrap();
    for monitor in 0..monitors {
        native.command(&format!("monitor:0:{monitor}")).await;
        let before = native.state().await;
        let state = call(
            &*tool,
            json!({"action":"observe","pid":pid,"window_id":window,"screenshot":true}),
        )
        .await;
        let attachment = state
            .content
            .iter()
            .find_map(|part| match part {
                ToolResultPart::Image { attachment } => Some(attachment),
                _ => None,
            })
            .expect("real window screenshot must reach the existing host attachment store");
        let path = PathBuf::from(attachment.path.as_ref().unwrap());
        assert!(path
            .canonicalize()
            .unwrap()
            .starts_with(host.root.path().canonicalize().unwrap()));
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(
            format!("{:x}", sha2::Sha256::digest(&bytes)),
            attachment.sha256.as_deref().unwrap()
        );
        assert!(!state.value.to_string().contains("base64"));
        let image = image::load_from_memory(&bytes).unwrap();
        let meta = structured(&state);
        assert_eq!(
            image.width() as u64,
            meta["screenshot_width"].as_u64().unwrap()
        );
        assert_eq!(
            image.height() as u64,
            meta["screenshot_height"].as_u64().unwrap()
        );
        let geometry = &before["windows"][0]["physical"];
        let x = (geometry["button"]["x"].as_f64().unwrap()
            - geometry["bounds"]["x"].as_f64().unwrap())
            * image.width() as f64
            / geometry["bounds"]["width"].as_f64().unwrap();
        let y = (geometry["button"]["y"].as_f64().unwrap()
            - geometry["bounds"]["y"].as_f64().unwrap())
            * image.height() as f64
            / geometry["bounds"]["height"].as_f64().unwrap();
        // Pixels must agree with the image the model will actually see, not
        // merely with an external geometry oracle that can mask a DPI defect.
        let marker_x = (geometry["marker"]["x"].as_f64().unwrap()
            - geometry["bounds"]["x"].as_f64().unwrap())
            * image.width() as f64
            / geometry["bounds"]["width"].as_f64().unwrap();
        let marker_y = (geometry["marker"]["y"].as_f64().unwrap()
            - geometry["bounds"]["y"].as_f64().unwrap())
            * image.height() as f64
            / geometry["bounds"]["height"].as_f64().unwrap();
        let rgb = image.to_rgb8();
        let mut sum_x = 0u64;
        let mut sum_y = 0u64;
        let mut count = 0u64;
        for (px, py, color) in rgb.enumerate_pixels() {
            if color[0] > 220 && color[1] < 40 && color[2] > 220 {
                sum_x += px as u64;
                sum_y += py as u64;
                count += 1;
            }
        }
        assert!(count > 50, "the synthetic magenta marker must be rendered");
        let actual_x = sum_x as f64 / count as f64;
        let actual_y = sum_y as f64 / count as f64;
        if let Some(directory) = std::env::var_os("DEEPAGENT_CUA_TEST_EVIDENCE") {
            let directory = PathBuf::from(directory);
            std::fs::create_dir_all(&directory).unwrap();
            std::fs::copy(
                &path,
                directory.join(format!("{dpi}-monitor-{monitor}.png")),
            )
            .unwrap();
        }
        if (actual_x - marker_x).abs() >= 2. || (actual_y - marker_y).abs() >= 2. {
            let processes = processes::owned(&host.root.path().join("runtimes"));
            call(&*tool, json!({"action":"end"})).await;
            retired(&host, &processes);
            panic!("pixel grounding mismatch on monitor {monitor}: image marker=({actual_x:.1},{actual_y:.1}), native geometry mapped to screenshot=({marker_x:.1},{marker_y:.1}); no pixel input dispatched; private processes and state released");
        }
        call(&*tool,json!({"action":"click","pid":pid,"window_id":window,"capture_id":meta["capture_id"],"x":x,"y":y})).await;
        let after = native
            .until(|state| state["windows"][0]["clicks"].as_u64().unwrap() == monitor + 1)
            .await;
        assert_eq!(after["windows"][1]["clicks"], 0);
        unchanged(&before, &after);
        observe(&*tool, pid, window).await;
        println!("P2 monitor={monitor} native logical DPI={} screenshot={}x{} scale={:.2}; captured coordinate click verified",before["dpi"],image.width(),image.height(),image.width() as f64/geometry["bounds"]["width"].as_f64().unwrap());
    }
    call(&*tool, json!({"action":"end"})).await;
}

/// Sample only the owned Driver's layered click-through window, without capturing
/// any desktop pixels or interacting with unrelated applications.
fn visible_cursor(pid: u32) -> bool {
    use windows_sys::Win32::{
        Foundation::{BOOL, HWND, LPARAM},
        UI::WindowsAndMessaging::*,
    };
    unsafe extern "system" fn visit(window: HWND, context: LPARAM) -> BOOL {
        let state = &mut *(context as *mut (u32, bool));
        let mut owner = 0;
        GetWindowThreadProcessId(window, &mut owner);
        if owner == state.0 && IsWindowVisible(window) != 0 {
            let flags = GetWindowLongW(window, GWL_EXSTYLE) as u32;
            let overlay = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE;
            if flags & overlay == overlay {
                state.1 = true;
                return 0;
            }
        }
        1
    }
    let mut state = (pid, false);
    unsafe { EnumWindows(Some(visit), &mut state as *mut _ as LPARAM) };
    state.1
}

#[tokio::test]
#[ignore = "Interactive Windows: real foreground click on an owned synthetic button"]
async fn foreground_click_uses_fresh_capture_and_visible_driver_cursor() {
    let native = NativeFixture::launch_with_dpi("aware");
    let host = native.host().await;
    host.service
        .authorize_with_foreground(
            native.executable.display().to_string(),
            true,
            true,
            &CountingGate::allow(),
        )
        .await
        .unwrap();
    let tool = host
        .service
        .tool_for_run(
            "foreground",
            "pixels",
            ApprovalPolicy::FullAccess,
            true,
            true,
        )
        .unwrap();
    let before = native.state().await;
    let pid = native.child.id();
    let window = before["windows"][0]["hwnd"].as_u64().unwrap();
    let initial = observe(&*tool, pid, window).await;
    let focus = call(
        &*tool,
        json!({"action":"bring_to_front","pid":pid,"window_id":window,
        "delivery_mode":"foreground","state_id":initial.value["state_id"]}),
    )
    .await;
    assert_eq!(structured(&focus)["landed_on_target"], true);
    native.until(|s| s["foreground"] == window).await;
    let state = call(
        &*tool,
        json!({"action":"observe","pid":pid,"window_id":window,"screenshot":true}),
    )
    .await;
    let meta = structured(&state);
    let geometry = &before["windows"][0]["physical"];
    let point = |axis: &str, dimension: &str| {
        (geometry["button"][axis].as_f64().unwrap() - geometry["bounds"][axis].as_f64().unwrap())
            * meta[format!("screenshot_{dimension}")].as_f64().unwrap()
            / geometry["bounds"][dimension].as_f64().unwrap()
    };
    let owned = processes::owned(&host.root.path().join("runtimes"));
    let driver = owned
        .iter()
        .find(|p| p.name == "cua-driver.exe")
        .unwrap()
        .pid;
    let args = json!({"action":"click","pid":pid,"window_id":window,"delivery_mode":"foreground",
        "state_id":state.value["state_id"],"capture_id":meta["capture_id"],"x":point("x","width"),"y":point("y","height")});
    let mut cursor = false;
    let action = call(&*tool, args);
    tokio::pin!(action);
    let receipt = loop {
        tokio::select! {
            result = &mut action => break result,
            _ = tokio::time::sleep(Duration::from_millis(20)) => cursor |= visible_cursor(driver),
        }
    };
    assert_eq!(receipt.value["post_action"]["observed"], true);
    let after = native.until(|s| s["windows"][0]["clicks"] == 1).await;
    assert_eq!(after["windows"][1]["clicks"], 0);
    assert_eq!(after["foreground"], window);
    observe(&*tool, pid, window).await;
    assert_eq!(native.state().await["foreground"], window);
    let end = call(&*tool, json!({"action":"end"})).await;
    assert_eq!(end.value["stopped"], true);
    assert!(end.value["focus_return"].is_string());
    retired(&host, &owned);
    if end.value["focus_return"] == "restored" && before["foreground"] != 0 {
        native
            .until(|s| s["foreground"] == before["foreground"])
            .await;
    }
    assert!(cursor, "expected the Driver's visible click-through cursor");
}

#[tokio::test]
#[ignore = "Interactive Windows: a user switch must interrupt the owned foreground session"]
async fn focus_loss_stops_collaboration_before_another_input() {
    let native = NativeFixture::launch_with_dpi("aware");
    let host = native.host().await;
    host.service
        .authorize_with_foreground(
            native.executable.display().to_string(),
            true,
            true,
            &CountingGate::allow(),
        )
        .await
        .unwrap();
    let tool = host
        .service
        .tool_for_run(
            "foreground",
            "takeover",
            ApprovalPolicy::FullAccess,
            true,
            false,
        )
        .unwrap();
    let pid = native.child.id();
    let window = native.state().await["windows"][0]["hwnd"].as_u64().unwrap();
    let initial = observe(&*tool, pid, window).await;
    call(
        &*tool,
        json!({"action":"bring_to_front","pid":pid,"window_id":window,
        "delivery_mode":"foreground","state_id":initial.value["state_id"]}),
    )
    .await;
    let fresh = observe(&*tool, pid, window).await;
    let owned = processes::owned(&host.root.path().join("runtimes"));
    native.command("activate:1").await;
    let other = native
        .until(|s| s["foreground"] == s["windows"][1]["hwnd"])
        .await;
    let error = tool
        .invoke(json!({"action":"type","pid":pid,"window_id":window,
        "delivery_mode":"foreground","state_id":fresh.value["state_id"],"text":"never sent"}))
        .await
        .err()
        .expect("focus loss must stop the lease");
    assert!(error.to_string().contains("focus changed"));
    let after = native.state().await;
    assert_eq!(after["foreground"], other["foreground"]);
    assert_eq!(after["windows"][0]["text"], other["windows"][0]["text"]);
    assert_eq!(after["windows"][1]["text"], other["windows"][1]["text"]);
    retired(&host, &owned);
}
