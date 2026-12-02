use deepagent_mcp::{McpClient, McpRegistry, McpServerConfig, StdioTransport};
use serde_json::json;
use std::{sync::Arc, time::Duration};

#[tokio::test]
async fn real_sdk_resource_only_stdio_roundtrips_list_template_and_read() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("resource-fixture.cjs");
    std::fs::write(&script,r#"
let initialized=false;
require('node:readline').createInterface({input:process.stdin}).on('line',line=>{
 const req=JSON.parse(line);
 const reply=result=>process.stdout.write(JSON.stringify({jsonrpc:'2.0',id:req.id,result})+'\n');
 if(req.method==='initialize') reply({protocolVersion:req.params.protocolVersion,capabilities:{resources:{}},serverInfo:{name:'resources-fixture',version:'1'}});
 else if(req.method==='notifications/initialized') initialized=true;
 else {
  if(!initialized) throw Error('request before SDK initialized');
  if(req.method==='tools/list') throw Error('resource-only peer has no tools');
  if(req.method==='resources/list') reply({resources:[{uri:'fixture://item',name:'item'}]});
  else if(req.method==='resources/templates/list') reply({resourceTemplates:[{uriTemplate:'fixture://item/{id}',name:'item'}]});
  else if(req.method==='resources/read') reply({contents:[{uri:req.params.uri,mimeType:'text/plain',text:'SDK resource receipt'}]});
  else if(req.method==='ping') reply({});
 }
});
"#).unwrap();
    let program = std::env::var("DEEPAGENT_MCP_FIXTURE_NODE").unwrap_or_else(|_| "node".into());
    let config: McpServerConfig =
        serde_json::from_value(json!({"command":program,"args":[script]})).unwrap();
    let client = Arc::new(McpClient::new(Arc::new(
        StdioTransport::spawn(&config).unwrap(),
    )));
    tokio::time::timeout(Duration::from_secs(10), async {
        client.initialize("resource-stdio-test").await.unwrap();
        let mut registry = McpRegistry::new();
        registry.register("fixture", client.clone()).await.unwrap();
        let tools = deepagent_mcp::adapters::resources::resource_tools(Arc::new(registry));
        for (name, arguments, key, expected) in [
            (
                "list_mcp_resources",
                json!({"server":"fixture"}),
                "resources",
                "fixture://item",
            ),
            (
                "list_mcp_resource_templates",
                json!({"server":"fixture"}),
                "resourceTemplates",
                "fixture://item/{id}",
            ),
            (
                "read_mcp_resource",
                json!({"server":"fixture","uri":"fixture://item"}),
                "contents",
                "SDK resource receipt",
            ),
        ] {
            let output = tools
                .iter()
                .find(|t| t.descriptor().name == name)
                .unwrap()
                .invoke(arguments)
                .await
                .unwrap();
            assert!(
                output.value[key].to_string().contains(expected),
                "{output:?}"
            );
        }
    })
    .await
    .expect("finite SDK resource fixture");
    client.close().await.unwrap();
}
