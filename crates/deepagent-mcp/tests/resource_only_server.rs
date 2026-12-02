use deepagent_mcp::{protocol::MCP_PROTOCOL_VERSION, McpClient, McpRegistry, MockTransport};
use serde_json::json;
use std::sync::Arc;

#[tokio::test]
async fn resource_only_server_registers_without_invoking_unsupported_tools_list() {
    let transport = Arc::new(MockTransport::new().with_result(
        "initialize",
        json!({
            "protocolVersion":MCP_PROTOCOL_VERSION,"capabilities":{"resources":{}},
            "serverInfo":{"name":"resource-only-fixture","version":"1"}
        }),
    ));
    let client = Arc::new(McpClient::new(transport.clone()));
    client.initialize("resource-contract-test").await.unwrap();
    let mut registry = McpRegistry::new();
    assert_eq!(registry.register("docs", client).await.unwrap(), 0);
    assert_eq!(registry.server_names(), ["docs"]);
    assert!(
        !transport
            .sent_methods()
            .iter()
            .any(|method| method == "tools/list"),
        "resource-only peers never advertised tools"
    );
}
