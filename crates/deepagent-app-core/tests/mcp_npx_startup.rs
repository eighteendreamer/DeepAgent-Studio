//! The settings probe and background owner share npx cache and startup policy.
#![cfg(windows)]
use deepagent_app_core::{McpServerDto, McpService};
use deepagent_persistence::Database;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

#[path = "../../deepagent-mcp/tests/support/node_runtime.rs"]
#[allow(dead_code)]
mod node_runtime;

#[cfg(windows)]
#[tokio::test]
async fn probe_timeout_discards_partial_install_and_background_start_reuses_success() {
    let node = node_runtime::resolve_node_runtime().await;
    let root = tempfile::tempdir().unwrap();
    let script = root.path().join("server.cjs");
    std::fs::write(
        &script,
        include_str!("../../deepagent-mcp/tests/fixtures/npx-install-server.cjs"),
    )
    .unwrap();
    let wrapper = root.path().join("npx.cmd");
    std::fs::write(
        &wrapper,
        format!("@\"{}\" \"{}\" %*\r\n", node.display(), script.display()),
    )
    .unwrap();
    let report = root.path().join("report.json");
    let db = Arc::new(Database::open_in_memory().unwrap());
    let service = Arc::new(McpService::new(db.clone()));
    let mut dto: McpServerDto = serde_json::from_value(json!({
        "name":"fixture", "transport":"stdio", "enabled":true,
        "command":"cmd.exe", "args":["/d","/c",wrapper],
        "env":{"NPX_MODE":"hang", "NPX_REPORT":report,
               "DEEPAGENT_MCP_STARTUP_TIMEOUT_SECS":"1"}
    }))
    .unwrap();
    let failed = service.test_server(dto.clone()).await.unwrap();
    assert_eq!(failed.status, "failed");
    assert!(failed.error.unwrap().contains("timed out after 1 seconds"));
    let interrupted: Value = serde_json::from_slice(&std::fs::read(&report).unwrap()).unwrap();
    assert!(!std::path::Path::new(interrupted["cache"].as_str().unwrap()).exists());

    dto.env.insert("NPX_MODE".into(), "ready".into());
    dto.env
        .insert("DEEPAGENT_MCP_STARTUP_TIMEOUT_SECS".into(), "10".into());
    assert_eq!(
        service.test_server(dto.clone()).await.unwrap().status,
        "connected"
    );
    let first: Value = serde_json::from_slice(&std::fs::read(&report).unwrap()).unwrap();
    let cache = std::path::Path::new(first["cache"].as_str().unwrap());
    assert!(cache
        .canonicalize()
        .unwrap()
        .starts_with(db.data_root().join("cache/mcp-npx").canonicalize().unwrap()));

    service.upsert(dto).unwrap();
    service.start_preparation();
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            if service.ready_registry().server_count() == 1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    let background: Value = serde_json::from_slice(&std::fs::read(&report).unwrap()).unwrap();
    assert_eq!(background["cache"], first["cache"]);
    assert_eq!(background["reused"], true);
    service.ready_registry().close_all().await.unwrap();
}
