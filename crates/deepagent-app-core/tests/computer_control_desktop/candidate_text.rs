//! Fixed-hash development Driver probe; never a production trust override.
use super::*;
use deepagent_mcp::{McpClient, StdioTransport};
use sha2::{Digest, Sha256};

#[tokio::test]
#[ignore = "P2 explicit candidate hash and system app opt-in; owned classic Notepad only"]
async fn candidate_text_token_reaches_notepad_editor() {
    assert_eq!(
        std::env::var("DEEPAGENT_CUA_SYSTEM_APPS_ACCEPTANCE").as_deref(),
        Ok("1")
    );
    let binary = PathBuf::from(std::env::var_os("DEEPAGENT_CUA_CANDIDATE_BINARY").unwrap())
        .canonicalize()
        .unwrap();
    assert_eq!(
        format!("{:x}", Sha256::digest(std::fs::read(&binary).unwrap())),
        std::env::var("DEEPAGENT_CUA_CANDIDATE_SHA256").unwrap()
    );
    for seeded in [false, true] {
        let mut native = NativeFixture::launch_notepad(seeded);
        let initial = native.state().await;
        assert_ne!(
            initial["foreground"], initial["windows"][0]["hwnd"],
            "fixture must establish the background precondition before starting Driver"
        );
        let target = Path::new(initial["executable"].as_str().unwrap());
        assert_eq!(target.parent().unwrap(), native.root.path());
        let files = tempfile::tempdir().unwrap();
        let config = candidate::candidate_config(
            &binary,
            target,
            files.path(),
            &["get_window_state", "type_text"],
        );
        let client = McpClient::new(Arc::new(StdioTransport::spawn(&config).unwrap()));
        let result = tokio::time::timeout(
            Duration::from_secs(60),
            check_text(&client, &native, &initial, seeded),
        )
        .await;
        let driver_processes = processes::owned(binary.parent().unwrap());
        client.close().await.unwrap();
        native.close_system_app().await;
        assert!(driver_processes.iter().all(|process| !process.running()));
        files.close().unwrap();
        result.expect("candidate text probe deadline").unwrap();
    }
}

async fn check_text(
    client: &McpClient,
    native: &NativeFixture,
    initial: &Value,
    seeded: bool,
) -> Result<()> {
    client.initialize("deepagent-p2-text").await?;
    assert_eq!(client.list_tools().await?.len(), 2);
    let pid = initial["pid"].as_u64().unwrap();
    let window = initial["windows"][0]["hwnd"].as_u64().unwrap();
    let mut expected = if seeded {
        "p2-seed:".to_string()
    } else {
        String::new()
    };
    for text in ["程序员Eighteen\r\n后台记事本验收", "\r\n第二次😀"] {
        let observed = client.call_tool("get_window_state", json!({"pid":pid,"window_id":window,"include_screenshot":false,"include_accessibility_tree":true})).await?;
        assert!(!observed.is_error);
        let state = native.state().await;
        assert_ne!(state["foreground"], window);
        let observed =
            ToolOutput::success(json!({"structuredContent":observed.extra["structuredContent"]}));
        let editor = token(
            &observed,
            initial["windows"][0]["editor_name"].as_str().unwrap(),
        );
        let action = client.call_tool("type_text", json!({"pid":pid,"window_id":window,"element_token":editor,"text":text,"delivery_mode":"background"}));
        let (receipt, samples) = system_apps::with_foreground_witness(window, action).await;
        let receipt = receipt?;
        assert!(
            !receipt.is_error,
            "candidate text refused: {:?}",
            receipt.extra
        );
        assert_eq!(
            receipt.extra["structuredContent"]["route"], "synthetic_events",
            "classic Notepad must exercise the native fallback, not an unrelated UIA result"
        );
        expected.push_str(text);
        let matched = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let state = native.state().await;
                if state["windows"][0]["text"]
                    .as_str()
                    .unwrap()
                    .replace("\r\n", "\n")
                    == expected.replace("\r\n", "\n")
                {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await;
        let after = native.state().await;
        if matched.is_err() {
            println!(
                "P2 candidate text mismatch: actual={} expected={} receipt={}",
                after["windows"][0]["text"], expected, receipt.extra["structuredContent"]
            );
        }
        println!("P2 candidate text seeded={seeded} matched={} editor={} queue_focus={} samples={samples} effect={}", matched.is_ok(), after["windows"][0]["editor_hwnd"], after["windows"][0]["focused_hwnd"], receipt.extra["structuredContent"]["effect"]);
        if matched.is_err() {
            return Err(CoreError::other(
                "exact-token background text did not reach the independently observed editor",
            ));
        }
        let verified = client.call_tool("get_window_state", json!({"pid":pid,"window_id":window,"include_screenshot":false,"include_accessibility_tree":true})).await?;
        assert!(!verified.is_error);
        assert!(verified.extra["structuredContent"]["tree_markdown"]
            .as_str()
            .unwrap()
            .contains("后台记事本验收"));
    }
    Ok(())
}

#[tokio::test]
#[ignore = "P2 explicit candidate hash; owned pending ValuePattern write must not trigger a native retry"]
async fn candidate_text_pending_value_write_never_replays_native_input() {
    let binary = PathBuf::from(std::env::var_os("DEEPAGENT_CUA_CANDIDATE_BINARY").unwrap())
        .canonicalize()
        .unwrap();
    assert_eq!(
        format!("{:x}", Sha256::digest(std::fs::read(&binary).unwrap())),
        std::env::var("DEEPAGENT_CUA_CANDIDATE_SHA256").unwrap()
    );
    let native = NativeFixture::launch();
    native.command("unfocus-editor:0").await;
    let initial = native.state().await;
    assert_eq!(initial["windows"][0]["focused_hwnd"], 0);
    let window = initial["windows"][0]["hwnd"].as_u64().unwrap();
    let pid = native.child.id();
    let files = tempfile::tempdir().unwrap();
    let config = candidate::candidate_config(
        &binary,
        &native.executable,
        files.path(),
        &["get_window_state", "type_text"],
    );
    let client = McpClient::new(Arc::new(StdioTransport::spawn(&config).unwrap()));
    client.initialize("deepagent-p2-exact-text").await.unwrap();
    let observed = client.call_tool("get_window_state", json!({"pid":pid,"window_id":window,"include_screenshot":false,"include_accessibility_tree":true})).await.unwrap();
    assert!(!observed.is_error);
    let observed =
        ToolOutput::success(json!({"structuredContent":observed.extra["structuredContent"]}));
    let editor = token(&observed, "Synthetic editor");
    let text = "无焦点中文\r\n第二行😀";
    let action = client.call_tool("type_text", json!({"pid":pid,"window_id":window,"element_token":editor,"text":text,"delivery_mode":"background"}));
    let (receipt, samples) = system_apps::with_foreground_witness(window, action).await;
    let receipt = receipt.unwrap();
    assert!(!receipt.is_error);
    let after = native
        .until(|state| state["windows"][0]["writes"].as_u64().unwrap() > 0)
        .await;
    let driver_processes = processes::owned(binary.parent().unwrap());
    client.close().await.unwrap();
    files.close().unwrap();
    assert!(driver_processes.iter().all(|process| !process.running()));
    assert_eq!(after["windows"][1]["text"], "seed-1");
    assert_eq!(after["windows"][0]["focused_hwnd"], 0);
    assert_eq!(
        after["windows"][0]["native_inputs"], 0,
        "no WM_CHAR/WM_KEYDOWN/WM_KEYUP may be replayed after the provider accepted the write"
    );
    assert_eq!(after["windows"][1]["native_inputs"], 0);
    assert_eq!(receipt.extra["structuredContent"]["route"], "accessibility");
    assert_eq!(receipt.extra["structuredContent"]["effect"], "unverifiable");
    assert_eq!(
        after["windows"][0]["text"], "seed-0",
        "an accepted but unreadable UIA write must never fall back or replay native input"
    );
    println!("P2 pending provider write kept unverifiable; no native replay; foreground_samples={samples}");
}
