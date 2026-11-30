//! Step-one compatibility gates for the pinned official SDK, before switching
//! production connections. Fixtures speak real stdio framing over duplex IO;
//! they deliberately do not reuse the handwritten DeepAgent client.

use std::time::Duration;

use deepagent_mcp::sdk::LegacyVersionGuard;
use rmcp::transport::async_rw::AsyncRwTransport;
use rmcp::{model::CallToolRequestParams, ServiceExt};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

const DEADLINE: Duration = Duration::from_secs(5);

fn initialize_result(version: &str) -> Value {
    json!({
        "protocolVersion": version,
        "capabilities": {"tools": {}},
        "serverInfo": {"name": "official-sdk-contract", "version": "1"}
    })
}

fn fixture(
    result: Value,
) -> (
    tokio::io::DuplexStream,
    tokio::task::JoinHandle<Vec<String>>,
) {
    let (client, server) = tokio::io::duplex(16 * 1024);
    let task = tokio::spawn(async move {
        let (reader, mut writer) = tokio::io::split(server);
        let mut lines = BufReader::new(reader).lines();
        let mut methods = Vec::new();
        let mut initialized = false;
        while let Some(line) = lines.next_line().await.unwrap() {
            let request: Value = serde_json::from_str(&line).unwrap();
            let method = request["method"].as_str().unwrap();
            methods.push(method.to_owned());
            let response = match method {
                "initialize" => json!({"jsonrpc":"2.0", "id":request["id"], "result":result}),
                "notifications/initialized" => {
                    initialized = true;
                    continue;
                }
                "tools/list" => {
                    assert!(
                        initialized,
                        "SDK must finish initialization before discovery"
                    );
                    json!({"jsonrpc":"2.0", "id":request["id"], "result":{"tools":[{
                        "name":"observe", "description":"Read-only fixture",
                        "inputSchema":{"type":"object", "additionalProperties":false}
                    }]}})
                }
                "tools/call" => {
                    assert!(initialized);
                    json!({"jsonrpc":"2.0", "id":request["id"], "result":{
                        "content":[
                            {"type":"text", "text":"observed"},
                            {"type":"image", "mimeType":"image/png", "data":"cG5n"}
                        ],
                        "structuredContent":{"_meta":"public-business-field", "count":1},
                        "_meta":{"provenance":{"untrusted":true}}, "isError":false
                    }})
                }
                _ => panic!("unexpected SDK fixture request: {method}"),
            };
            let mut bytes = serde_json::to_vec(&response).unwrap();
            bytes.push(b'\n');
            if writer.write_all(&bytes).await.is_err() {
                break;
            }
        }
        methods
    });
    (client, task)
}

#[tokio::test]
async fn official_sdk_negotiates_existing_and_cua_legacy_versions() {
    for version in ["2024-11-05", "2025-06-18"] {
        let (io, server) = fixture(initialize_result(version));
        let (read, write) = tokio::io::split(io);
        let transport = LegacyVersionGuard::new(AsyncRwTransport::new(read, write));
        let mut client = tokio::time::timeout(DEADLINE, ().serve(transport))
            .await
            .expect("SDK handshake must be bounded")
            .expect("known legacy protocol must negotiate");
        assert_eq!(
            client.peer_info().unwrap().protocol_version.as_str(),
            version
        );
        let tools = tokio::time::timeout(DEADLINE, client.list_tools(None))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(tools.tools.len(), 1);
        assert_eq!(tools.tools[0].name, "observe");
        tokio::time::timeout(DEADLINE, client.close())
            .await
            .unwrap()
            .unwrap();
        let methods = tokio::time::timeout(DEADLINE, server)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            methods,
            ["initialize", "notifications/initialized", "tools/list"]
        );
    }
}

#[tokio::test]
async fn sdk_host_boundary_rejects_unknown_versions_and_incomplete_handshakes() {
    let valid = initialize_result("2025-06-18");
    let mut results = vec![
        json!({}),
        initialize_result("2099-01-01"),
        initialize_result("2026-07-28"),
    ];
    for missing in ["protocolVersion", "capabilities", "serverInfo"] {
        let mut result = valid.clone();
        result.as_object_mut().unwrap().remove(missing);
        results.push(result);
    }
    for result in results {
        let (io, server) = fixture(result.clone());
        let (read, write) = tokio::io::split(io);
        let transport = LegacyVersionGuard::new(AsyncRwTransport::new(read, write));
        let initialized = tokio::time::timeout(DEADLINE, ().serve(transport))
            .await
            .expect("invalid handshake must fail without hanging");
        assert!(
            initialized.is_err(),
            "invalid peer must not become ready: {result}"
        );
        let methods = tokio::time::timeout(DEADLINE, server)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            methods,
            ["initialize"],
            "refusal must not publish initialized"
        );
    }
}

#[tokio::test]
async fn official_sdk_preserves_standard_tool_evidence() {
    let (io, server) = fixture(initialize_result("2025-06-18"));
    let mut client = tokio::time::timeout(DEADLINE, ().serve(io))
        .await
        .unwrap()
        .unwrap();
    let result = tokio::time::timeout(
        DEADLINE,
        client.call_tool(CallToolRequestParams::new("observe")),
    )
    .await
    .unwrap()
    .unwrap();
    let value = serde_json::to_value(result).unwrap();
    assert_eq!(value["content"][0]["text"], "observed");
    assert_eq!(value["content"][1]["mimeType"], "image/png");
    assert_eq!(value["content"][1]["data"], "cG5n");
    assert_eq!(value["structuredContent"]["_meta"], "public-business-field");
    assert_eq!(value["_meta"]["provenance"]["untrusted"], true);
    assert_eq!(value["isError"], false);
    tokio::time::timeout(DEADLINE, client.close())
        .await
        .unwrap()
        .unwrap();
    tokio::time::timeout(DEADLINE, server)
        .await
        .unwrap()
        .unwrap();
}
