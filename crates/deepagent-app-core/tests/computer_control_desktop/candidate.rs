//! Opt-in upstream build experiment, never a production trust override.
use super::*;
use base64::Engine;
use deepagent_mcp::{McpClient, McpServerConfig, StdioTransport};
use sha2::{Digest, Sha256};

#[tokio::test]
#[ignore = "explicit candidate binary + SHA256; only synthetic windows are exposed"]
async fn candidate_capture_pixels_match_native_geometry() {
    let binary = PathBuf::from(
        std::env::var_os("DEEPAGENT_CUA_CANDIDATE_BINARY").expect("select candidate build"),
    )
    .canonicalize()
    .unwrap();
    let digest =
        std::env::var("DEEPAGENT_CUA_CANDIDATE_SHA256").expect("select recorded candidate SHA256");
    assert_eq!(
        format!("{:x}", Sha256::digest(std::fs::read(&binary).unwrap())),
        digest
    );
    for dpi in ["legacy", "system", "permonitor", "aware"] {
        let native = NativeFixture::launch_with_dpi(dpi);
        let initial = native.state().await;
        let files = tempfile::tempdir().unwrap();
        let config = candidate_config(
            &binary,
            &native.executable,
            files.path(),
            &["get_window_state", "click"],
        );
        let client = McpClient::new(Arc::new(StdioTransport::spawn(&config).unwrap()));
        let result = tokio::time::timeout(
            Duration::from_secs(180),
            check_candidate(&client, &native, &initial, dpi),
        )
        .await;
        client.close().await.unwrap();
        files.close().unwrap();
        result
            .expect("candidate deadline")
            .expect("candidate pixel acceptance");
    }
}

pub(super) fn candidate_config(
    binary: &Path,
    target: &Path,
    directory: &Path,
    tools: &[&str],
) -> McpServerConfig {
    let manifest = directory.join("manifest.json");
    let policy = directory.join("policy.yaml");
    let capabilities = json!({
        "version": 3,
        "expires_after": "5m",
        "idle_timeout": "2m",
        "allow": { "tools": tools },
        "resources": {
            "apps": [{ "executable": target, "windows": "all", "launch": false }],
            "desktop": { "display": false }
        }
    });
    let rules = json!({
        "allow": {
            "tools": ["get_window_state"],
            "rules": tools.iter().filter(|name| **name != "get_window_state").map(|name| json!({
                "tool": name,
                "constraints": { "delivery_mode": { "optional": true, "allowed": ["background"] } }
            })).collect::<Vec<_>>()
        }
    });
    std::fs::write(&manifest, serde_json::to_vec(&capabilities).unwrap()).unwrap();
    std::fs::write(&policy, serde_json::to_vec(&rules).unwrap()).unwrap();
    serde_json::from_value(json!({
        "command": binary,
        "args": ["mcp"],
        "cwd": directory,
        "response_limit_bytes": 16 * 1024 * 1024,
        "env": {
            "CUA_DRIVER_RS_HOME": directory.join("state"),
            "CUA_DRIVER_PERMISSION_MODE": "bounded",
            "CUA_DRIVER_CAPABILITY_MANIFEST_FILE": manifest,
            "CUA_DRIVER_CAPABILITY_MANIFEST_APPROVED": "1",
            "CUA_DRIVER_POLICY_FILE": policy,
            "CUA_DRIVER_RS_TELEMETRY_ENABLED": "0",
            "CUA_DRIVER_RS_UPDATE_CHECK": "0",
            "DO_NOT_TRACK": "1"
        }
    }))
    .unwrap()
}

async fn check_candidate(
    client: &McpClient,
    native: &NativeFixture,
    initial: &Value,
    dpi: &str,
) -> std::result::Result<(), &'static str> {
    let pid = native.child.id();
    let window = initial["windows"][0]["hwnd"].as_u64().unwrap();
    client.initialize("deepagent-p2-candidate").await.unwrap();
    assert_eq!(client.list_tools().await.unwrap().len(), 2);
    let mut clicks = 0;
    for monitor in 0..initial["monitors"].as_u64().unwrap() {
        native.command(&format!("monitor:0:{monitor}")).await;
        for covered in [false, true] {
            if covered {
                native.command("cover:0").await;
            }
            clicks += 1;
            check_candidate_frame(client, native, dpi, monitor, covered, clicks).await?;
            if covered {
                native.command("uncover:0").await;
            }
        }
    }
    native.command("minimize:0").await;
    let before = native.state().await;
    let reply = candidate_observation(client, pid, window).await;
    assert!(reply["content"]
        .as_array()
        .unwrap()
        .iter()
        .all(|part| part["type"] != "image"));
    assert!(reply["structuredContent"]["screenshot_error"]
        .as_str()
        .unwrap()
        .contains("minimized"));
    assert!(reply["structuredContent"].get("capture_id").is_none());
    unchanged(&before, &native.state().await);
    Ok(())
}

async fn candidate_observation(client: &McpClient, pid: u32, window: u64) -> Value {
    let observation = client
        .call_tool(
            "get_window_state",
            json!({
                "pid": pid, "window_id": window,
                "include_screenshot": true, "include_accessibility_tree": true
            }),
        )
        .await
        .unwrap();
    assert!(!observation.is_error, "candidate observation refused");
    serde_json::to_value(observation).unwrap()
}

async fn check_candidate_frame(
    client: &McpClient,
    native: &NativeFixture,
    dpi: &str,
    monitor: u64,
    covered: bool,
    clicks: u64,
) -> std::result::Result<(), &'static str> {
    let pid = native.child.id();
    let before = native.state().await;
    if let Ok(scale) = std::env::var("DEEPAGENT_CUA_EXPECTED_SCALE_PERCENT") {
        let scale: u64 = scale.parse().expect("expected scale must be an integer");
        assert!(
            [100, 150, 200].contains(&scale),
            "unsupported scale test row"
        );
        if matches!(dpi, "permonitor" | "aware") {
            assert_eq!(
                before["windows"][0]["window_dpi"].as_u64(),
                Some(96 * scale / 100),
                "system scale did not take effect on monitor {monitor}"
            );
        }
    }
    let window = before["windows"][0]["hwnd"].as_u64().unwrap();
    let reply = candidate_observation(client, pid, window).await;
    let content = reply["content"]
        .as_array()
        .unwrap()
        .iter()
        .find(|part| part["type"] == "image")
        .expect("candidate window image");
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(content["data"].as_str().unwrap())
        .unwrap();
    if let Some(directory) = std::env::var_os("DEEPAGENT_CUA_CANDIDATE_EVIDENCE") {
        let directory = PathBuf::from(directory);
        std::fs::create_dir_all(&directory).unwrap();
        std::fs::write(
            directory.join(format!("{dpi}-monitor-{monitor}-covered-{covered}.png")),
            &bytes,
        )
        .unwrap();
    }
    let image = image::load_from_memory(&bytes).unwrap().to_rgb8();
    let geometry = &before["windows"][0]["physical"];
    let map = |point: &Value| {
        let bounds = &geometry["bounds"];
        (
            (point["x"].as_f64().unwrap() - bounds["x"].as_f64().unwrap()) * image.width() as f64
                / bounds["width"].as_f64().unwrap(),
            (point["y"].as_f64().unwrap() - bounds["y"].as_f64().unwrap()) * image.height() as f64
                / bounds["height"].as_f64().unwrap(),
        )
    };
    let mut sum = (0u64, 0u64, 0u64);
    for (x, y, color) in image.enumerate_pixels() {
        if color[0] > 220 && color[1] < 40 && color[2] > 220 {
            sum.0 += x as u64;
            sum.1 += y as u64;
            sum.2 += 1;
        }
    }
    assert!(sum.2 > 50);
    let actual = (sum.0 as f64 / sum.2 as f64, sum.1 as f64 / sum.2 as f64);
    let expected = map(&geometry["marker"]);
    println!("candidate dpi={dpi} monitor={monitor} window_dpi={} covered={covered} marker={actual:?} expected={expected:?}", before["windows"][0]["window_dpi"]);
    if (actual.0 - expected.0).abs() >= 2. || (actual.1 - expected.1).abs() >= 2. {
        return Err("candidate pixels disagree with geometry");
    }
    let (x, y) = map(&geometry["button"]);
    let action = client
        .call_tool(
            "click",
            json!({
                "pid": pid, "window_id": window,
                "capture_id": reply["structuredContent"]["capture_id"],
                "x": x, "y": y, "delivery_mode": "background"
            }),
        )
        .await
        .unwrap();
    assert!(!action.is_error, "candidate click refused");
    let after = native
        .until(|state| state["windows"][0]["clicks"] == clicks)
        .await;
    unchanged(&before, &after);
    assert_eq!(after["windows"][1]["clicks"], 0);
    Ok(())
}
