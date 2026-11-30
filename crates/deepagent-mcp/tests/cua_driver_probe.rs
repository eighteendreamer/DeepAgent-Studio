//! Opt-in P0 contract probe. No UI observation, native input, host configuration,
//! daemon installation, downloads, or model/tool registration happens here.
#![cfg(windows)]

use deepagent_mcp::{McpClient, McpServerConfig, McpTransport, StdioTransport};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::HashSet, path::PathBuf, sync::Arc, time::Duration};

const DRIVER_VERSION: &str = "0.69.0";
const DRIVER_REVISIONS: &[&str] = &[
    "4faf963cb8744a104d920ad1a822a13d02a219d3", // official 0.69.0 tag
    "d96a8caa6ef06502394b703d8f2ee263bdf4e42d", // reviewed local checkout
];
const DEADLINE: Duration = Duration::from_secs(30);

#[tokio::test]
#[ignore = "requires an explicitly selected, SHA-256-verified Windows Cua Driver artifact"]
async fn cua_driver_legacy_read_only_probe() {
    let binary = PathBuf::from(
        std::env::var_os("DEEPAGENT_CUA_PROBE_BINARY").expect("set DEEPAGENT_CUA_PROBE_BINARY"),
    )
    .canonicalize()
    .expect("probe binary must exist");
    let expected = std::env::var("DEEPAGENT_CUA_PROBE_SHA256")
        .expect("set DEEPAGENT_CUA_PROBE_SHA256 from verified build provenance");
    assert_eq!(expected.len(), 64);
    assert!(expected.bytes().all(|b| b.is_ascii_hexdigit()));
    let digest = format!("{:x}", Sha256::digest(std::fs::read(&binary).unwrap()));
    assert_eq!(digest, expected.to_ascii_lowercase(), "artifact mismatch");

    let root = tempfile::tempdir().unwrap();
    let manifest = root.path().join("capabilities.yaml");
    let policy = root.path().join("policy.yaml");
    std::fs::write(&manifest, "version: 3\nexpires_after: 2m\nidle_timeout: 1m\nallow:\n  tools: [health_report]\nresources:\n  desktop:\n    display: false\n").unwrap();
    std::fs::write(&policy, "allow:\n  tools: [health_report]\n").unwrap();
    let cfg: McpServerConfig = serde_json::from_value(json!({
        "command": binary, "args": ["mcp"], "cwd": root.path(),
        "response_limit_bytes": 4 * 1024 * 1024,
        "env": {
            "CUA_DRIVER_RS_HOME": root.path().join("state"),
            "CUA_DRIVER_PERMISSION_MODE": "bounded",
            "CUA_DRIVER_CAPABILITY_MANIFEST_FILE": manifest,
            "CUA_DRIVER_CAPABILITY_MANIFEST_APPROVED": "1",
            "CUA_DRIVER_POLICY_FILE": policy,
            "CUA_DRIVER_RS_UPDATE_CHECK": "0",
            "CUA_DRIVER_RS_TELEMETRY_ENABLED": "0",
            "DO_NOT_TRACK": "1"
        }
    }))
    .unwrap();
    let transport = Arc::new(StdioTransport::spawn(&cfg).unwrap());
    let client = McpClient::new(transport.clone());
    let result = tokio::time::timeout(DEADLINE, async {
        let init = client.initialize("deepagent-cua-p0").await?;
        assert_eq!(init["protocolVersion"], "2025-06-18");
        assert_eq!(init["serverInfo"]["version"], DRIVER_VERSION);
        let tools = client.list_tools().await?;
        assert_eq!(tools.len(), 1, "bounded diagnostics must not expose computer tools");
        let mut names = HashSet::new();
        for tool in &tools {
            assert!(names.insert(&tool.name), "duplicate tool identity");
            assert!(tool.input_schema.is_object(), "missing schema: {}", tool.name);
        }
        assert!(names.contains(&"health_report".to_owned()));
        let health = serde_json::to_value(client.call_tool("health_report", json!({
            "include": ["binary_version", "platform_supported"]
        })).await?)?;
        assert_ne!(health["isError"], true);
        let report = health.get("structuredContent").cloned().unwrap_or_else(|| {
            serde_json::from_str::<Value>(health["content"][0]["text"].as_str().unwrap()).unwrap()
        });
        assert_eq!(report["schema_version"], "1");
        assert_eq!(report["driver_version"], DRIVER_VERSION);
        assert_eq!(report["platform"], "win32");
        let revision = report["build"]["git_sha"].as_str().unwrap();
        assert!(DRIVER_REVISIONS.contains(&revision), "unreviewed Driver revision");
        assert_eq!(report["build"]["exe_sha256"], digest);
        let checks = report["checks"].as_array().unwrap();
        for name in ["binary_version", "platform_supported"] {
            assert!(checks.iter().any(|check| check["name"] == name && check["status"] == "pass"), "missing health evidence: {name}");
        }
        for check in checks {
            let expected = if matches!(check["name"].as_str(), Some("binary_version" | "platform_supported")) { "pass" } else { "skip" };
            assert_eq!(check["status"], expected, "unexpected desktop probe: {}", check["name"]);
        }
        // Listing metadata must not imply authority to read the user's desktop.
        // This intentionally unlisted observation is rejected before OS access.
        let denied = serde_json::to_value(client.call_tool("get_desktop_state", json!({})).await?)?;
        assert_eq!(denied["isError"], true);
        assert!(denied.to_string().contains("permission_denied"));
        println!("Cua {DRIVER_VERSION}: protocol=2025-06-18 tools={} sha256={digest}; metadata-only health checks and out-of-scope denial verified", tools.len());
        Ok::<(), deepagent_core::CoreError>(())
    }).await;
    // Always close even on timeout/RPC failure; production stdio owns the Job.
    tokio::time::timeout(Duration::from_secs(5), client.close())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        transport.connection_status(),
        deepagent_mcp::McpConnectionStatus::Closed
    );
    result
        .expect("Cua P0 deadline")
        .expect("Cua MCP contract probe");
    let mut small_budget = cfg;
    small_budget.response_limit_bytes = Some(64);
    let limited = McpClient::new(Arc::new(StdioTransport::spawn(&small_budget).unwrap()));
    let oversized =
        tokio::time::timeout(DEADLINE, limited.initialize("deepagent-cua-budget")).await;
    tokio::time::timeout(Duration::from_secs(5), limited.close())
        .await
        .unwrap()
        .unwrap();
    assert!(matches!(
        oversized.unwrap(),
        Err(deepagent_core::CoreError::McpResponseTooLarge {
            limit_bytes: 64,
            ..
        })
    ));
    root.close()
        .expect("Driver must release its temporary state files");
}
