//! Real process gates for the production stdio -> official SDK migration.
use std::{sync::Arc, time::Duration};

use deepagent_mcp::{
    ConfigReconnectFactory, McpClient, McpServerConfig, ReconnectingTransport, StdioTransport,
};
use serde_json::{json, Value};

const DEADLINE: Duration = Duration::from_secs(5);
const SERVER: &str = r#"
const fs = require('node:fs');
const [version, log] = process.argv.slice(2);
let ready = false, name;
const reply = (id, result) => process.stdout.write(JSON.stringify({jsonrpc:'2.0',id,result})+'\n');
require('node:readline').createInterface({input:process.stdin}).on('line', line => {
 const r=JSON.parse(line);
 fs.appendFileSync(log, JSON.stringify({method:r.method,id:r.id,pid:process.pid})+'\n');
 if(r.method==='initialize') {
  name=r.params.clientInfo.name;
  const init={protocolVersion:version,capabilities:{tools:{}},serverInfo:{name:'sdk-migration',version:'1'},
   instructions:'fixture instructions',_meta:{host:'private'},futureInit:{id:17}};
  if(process.env.INVALID_INIT==='missing-server-info')delete init.serverInfo;
  if(process.env.INVALID_INIT==='invalid-capabilities')init.capabilities=[];
  if(process.env.INVALID_INIT==='missing-version')delete init.protocolVersion;
  reply(r.id,init);
  if(process.env.DUPLICATE_INIT==='1') reply(r.id, {protocolVersion:version,capabilities:{},
   serverInfo:{name:'duplicate',version:'1'},futureInit:{id:999}});
 } else if(r.method==='notifications/initialized') ready=true;
 else if(r.method==='tools/list') {
  if(!ready) throw new Error('missing initialized');
  reply(r.id,{tools:[{name:'observe',description:'fixture',inputSchema:{type:'object'}}]});
 } else if(r.method==='tools/call' && process.env.CRASH_ONCE==='1' && !fs.existsSync(log+'.crashed')) {
  fs.writeFileSync(log+'.crashed','effect committed');
  process.exit(7);
 } else if(r.method==='tools/call') reply(r.id,{
  content:[{type:'text',text:name,annotations:{audience:['assistant']},futureText:{id:19}},
   {type:'future-content',value:23}],isError:false,
  structuredContent:{_meta:'business'},_meta:{host:'private'},futureResult:{id:29}
 });
 else if(r.method==='ping') reply(r.id,{});
});
"#;

fn config(root: &std::path::Path, version: &str) -> McpServerConfig {
    serde_json::from_value(json!({
        "command":"node",
        "args":[root.join("server.cjs"), version, root.join("requests.jsonl")],
    }))
    .unwrap()
}

#[tokio::test]
async fn sdk_stdio_initializes_once_and_preserves_extension_evidence() {
    for version in ["2024-11-05", "2025-06-18"] {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("server.cjs"), SERVER).unwrap();
        let mut config = config(root.path(), version);
        config.env.insert("DUPLICATE_INIT".into(), "1".into());
        let raw = Arc::new(StdioTransport::spawn(&config).unwrap());
        let connection = Arc::new(ReconnectingTransport::new(
            raw,
            Arc::new(ConfigReconnectFactory::new(config, "migration-client")),
        ));
        let client = McpClient::new(connection);
        let run = async {
            let init = client.initialize("migration-client").await.unwrap();
            assert_eq!(init["protocolVersion"], version);
            assert_eq!(init["instructions"], "fixture instructions");
            assert_eq!(init["_meta"]["host"], "private");
            assert_eq!(init["futureInit"]["id"], 17);
            assert_eq!(client.initialize("migration-client").await.unwrap(), init);
            assert_eq!(client.list_tools().await.unwrap().len(), 1);
            let result =
                serde_json::to_value(client.call_tool("observe", json!({})).await.unwrap())
                    .unwrap();
            assert_eq!(result["content"][0]["text"], "migration-client");
            assert_eq!(result["content"][0]["futureText"]["id"], 19);
            assert_eq!(
                result["content"][0]["annotations"]["audience"][0],
                "assistant"
            );
            assert_eq!(result["content"][1]["type"], "future-content");
            assert_eq!(result["structuredContent"]["_meta"], "business");
            assert_eq!(result["_meta"]["host"], "private");
            assert_eq!(result["futureResult"]["id"], 29);
            client.close().await.unwrap();
        };
        tokio::time::timeout(DEADLINE, run).await.unwrap();
        let requests = std::fs::read_to_string(root.path().join("requests.jsonl")).unwrap();
        let methods = requests
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap()["method"].clone())
            .collect::<Vec<_>>();
        assert_eq!(
            methods,
            vec![
                json!("initialize"),
                json!("notifications/initialized"),
                json!("tools/list"),
                json!("tools/call")
            ]
        );
    }
}

#[tokio::test]
async fn sdk_stdio_reconnect_initializes_each_generation_once_without_replay() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("server.cjs"), SERVER).unwrap();
    let mut config = config(root.path(), "2025-06-18");
    config.env.insert("CRASH_ONCE".into(), "1".into());
    let connection = Arc::new(
        ReconnectingTransport::new(
            Arc::new(StdioTransport::spawn(&config).unwrap()),
            Arc::new(ConfigReconnectFactory::new(config, "migration-client")),
        )
        .with_backoff(vec![Duration::ZERO]),
    );
    let client = McpClient::new(connection);
    tokio::time::timeout(DEADLINE, async {
        client.initialize("migration-client").await.unwrap();
        assert!(matches!(
            client.call_tool("observe", json!({})).await,
            Err(deepagent_core::CoreError::RemoteOutcomeUnknown { .. })
        ));
        // Recover with the liveness control request before taking a catalog
        // snapshot; discovery deliberately rejects pages spanning generations.
        client.ping().await.unwrap();
        assert_eq!(client.list_tools().await.unwrap().len(), 1);
        assert_eq!(
            client.initialize("migration-client").await.unwrap()["protocolVersion"],
            "2025-06-18"
        );
        client.call_tool("observe", json!({})).await.unwrap();
        client.close().await.unwrap();
    })
    .await
    .unwrap();
    let requests = std::fs::read_to_string(root.path().join("requests.jsonl")).unwrap();
    let frames = requests
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .collect::<Vec<_>>();
    let initializations = frames
        .iter()
        .filter(|f| f["method"] == "initialize")
        .collect::<Vec<_>>();
    assert_eq!(initializations.len(), 2);
    assert_ne!(initializations[0]["pid"], initializations[1]["pid"]);
    for initialization in initializations {
        assert_eq!(
            frames
                .iter()
                .filter(|f| f["pid"] == initialization["pid"]
                    && f["method"] == "notifications/initialized")
                .count(),
            1
        );
    }
    assert_eq!(
        frames
            .iter()
            .filter(|f| f["method"] == "tools/call")
            .count(),
        2
    );
}

#[tokio::test]
async fn sdk_initialize_preserves_typed_response_budget_failure() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("server.cjs"), SERVER).unwrap();
    let mut config = config(root.path(), "2025-06-18");
    config.response_limit_bytes = Some(64);
    let client = McpClient::new(Arc::new(StdioTransport::spawn(&config).unwrap()));
    assert!(matches!(
        tokio::time::timeout(DEADLINE, client.initialize("migration-client"))
            .await
            .unwrap(),
        Err(deepagent_core::CoreError::McpResponseTooLarge {
            limit_bytes: 64,
            ..
        })
    ));
    client.close().await.unwrap();
}

#[tokio::test]
async fn sdk_stdio_refuses_unknown_protocol_before_initialized() {
    for version in ["2099-01-01", "2026-07-28"] {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("server.cjs"), SERVER).unwrap();
        let client = McpClient::new(Arc::new(
            StdioTransport::spawn(&config(root.path(), version)).unwrap(),
        ));
        assert!(
            tokio::time::timeout(DEADLINE, client.initialize("migration-client"))
                .await
                .unwrap()
                .is_err(),
            "{version} must not enter this host's legacy MCP integration"
        );
        client.close().await.unwrap();
        let requests = std::fs::read_to_string(root.path().join("requests.jsonl")).unwrap();
        assert_eq!(requests.lines().count(), 1);
    }
}

#[tokio::test]
async fn sdk_stdio_refuses_malformed_initialize_before_initialized() {
    for invalid in [
        "missing-server-info",
        "invalid-capabilities",
        "missing-version",
    ] {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("server.cjs"), SERVER).unwrap();
        let mut cfg = config(root.path(), "2025-06-18");
        cfg.env.insert("INVALID_INIT".into(), invalid.into());
        let client = McpClient::new(Arc::new(StdioTransport::spawn(&cfg).unwrap()));
        let result = tokio::time::timeout(DEADLINE, client.initialize("migration-client")).await;
        client.close().await.unwrap();
        assert!(result.unwrap().is_err(), "{invalid}");
        let requests = std::fs::read_to_string(root.path().join("requests.jsonl")).unwrap();
        assert_eq!(requests.lines().count(), 1, "{invalid}");
    }
}
