//! Native acceptance scenarios.
use super::*;

#[tokio::test]
#[ignore = "P2: successful text observations cannot grant unsupported pixel authority"]
async fn legacy_visual_actions_are_refused_after_text_observation() {
    let native = NativeFixture::launch_with_dpi("legacy");
    let host = native.host().await;
    let before = native.state().await;
    let pid = native.child.id();
    let window = before["windows"][0]["hwnd"].as_u64().unwrap();
    for (run, args) in [
        (
            "legacy-screenshot",
            json!({"action":"observe","pid":pid,"window_id":window,"screenshot":true}),
        ),
        (
            "legacy-pixel",
            json!({"action":"click","pid":pid,"window_id":window,"capture_id":"unverified","x":20,"y":20}),
        ),
    ] {
        let tool = host
            .service
            .tool_for_run("p2", run, ApprovalPolicy::FullAccess, true, true)
            .unwrap();
        // A successful text observation must not grant pixel authority.
        observe(&*tool, pid, window).await;
        let output = tool.invoke(args).await;
        let message = match output {
            Err(error) => error.to_string(),
            Ok(output) => {
                assert!(
                    !output.ok,
                    "unverified legacy screenshot/pixel path must fail closed"
                );
                assert!(
                    output.content.is_empty(),
                    "do not publish a known-invalid image"
                );
                output.value.to_string()
            }
        };
        assert!(
            message.contains("computer_visual_target_unsupported"),
            "typed rejection: {message}"
        );
    }
    assert_eq!(native.state().await["windows"], before["windows"]);
    host.service.stop_all().await.unwrap();
}

#[tokio::test]
#[ignore = "P2: legacy screenshot must be rejected even before starting the first Driver"]
async fn legacy_screenshot_does_not_start_driver_or_create_image_attachments() {
    let native = NativeFixture::launch_with_dpi("legacy");
    let host = native.host().await;
    let state = native.state().await;
    let tool = host
        .service
        .tool_for_run("p2", "legacy-first", ApprovalPolicy::FullAccess, true, true)
        .unwrap();
    let result=tool.invoke(json!({"action":"observe","pid":native.child.id(),"window_id":state["windows"][0]["hwnd"],"screenshot":true})).await;
    assert!(
        result.is_err(),
        "refuse known-invalid visual target before dispatch"
    );
    assert!(result
        .unwrap_err()
        .to_string()
        .contains("computer_visual_target_unsupported"));
    assert!(!host.root.path().join("control").exists());
    assert!(!host.root.path().join("files/attachments").exists());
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
        let geometry = &before["windows"][0];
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
        if (actual_x - marker_x).abs() >= 12. || (actual_y - marker_y).abs() >= 12. {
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
