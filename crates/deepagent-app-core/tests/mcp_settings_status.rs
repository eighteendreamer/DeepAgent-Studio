//! Startup and explicit settings checks persist results without a polling loop.
use deepagent_app_core::{McpServerDto, McpService};
use deepagent_mcp::McpConfig;
use deepagent_persistence::{document_store::DocumentStore, Database};
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[path = "../../deepagent-mcp/tests/support/node_runtime.rs"]
#[allow(dead_code)]
mod node_runtime;

#[tokio::test]
async fn startup_persists_once_manual_refresh_pings_existing_service_and_restart_rechecks() {
    let node = node_runtime::resolve_node_runtime().await;
    let root = tempfile::tempdir().unwrap();
    let script = root.path().join("settings-server.cjs");
    let trace = root.path().join("trace");
    let gate = root.path().join("gate");
    let fail = root.path().join("fail");
    std::fs::write(&script, r#"
const fs=require('node:fs');
fs.appendFileSync(process.env.TRACE,'start\n');
require('node:readline').createInterface({input:process.stdin}).on('line',line=>{
 const req=JSON.parse(line); if(req.id===undefined)return;
 fs.appendFileSync(process.env.TRACE,req.method+'\n');
 const reply=result=>process.stdout.write(JSON.stringify({jsonrpc:'2.0',id:req.id,result})+'\n');
 if(req.method==='initialize'){
  const timer=setInterval(()=>{if(fs.existsSync(process.env.GATE)){clearInterval(timer);reply({protocolVersion:req.params.protocolVersion,capabilities:{tools:{}},serverInfo:{name:'settings',version:'1'}})}},10);
 }else if(req.method==='tools/list')reply({tools:[{name:'echo',description:'DO_NOT_PERSIST_DESCRIPTION',inputSchema:{type:'object'}}]});
 else if(req.method==='ping'){
  const mode=fs.existsSync(process.env.FAIL)?fs.readFileSync(process.env.FAIL,'utf8'):'';
  if(mode==='unsupported'||mode==='application-error')process.stdout.write(JSON.stringify({jsonrpc:'2.0',id:req.id,error:{code:mode==='unsupported'?-32601:-32000,message:'synthetic health failure'}})+'\n');
  else if(mode)process.exit(1);else reply({});
 }
 else reply({});
});
"#).unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let service = Arc::new(McpService::new(db.clone()));
    let dto: McpServerDto = serde_json::from_value(json!({
        "name":"settings","transport":"stdio","enabled":true,"command":node,"args":[script],
        "env":{"TRACE":trace,"GATE":gate,"FAIL":fail,"MYSQL_PASS":"DO_NOT_PERSIST_CREDENTIAL"}
    }))
    .unwrap();
    service.upsert(dto.clone()).unwrap();
    let mut completed = service.subscribe_status_changes();
    service.start_preparation();
    tokio::time::timeout(Duration::from_secs(10), async {
        while !std::fs::read_to_string(&trace)
            .unwrap_or_default()
            .contains("initialize")
        {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
    // This is the same ready-snapshot boundary used by model request assembly.
    let started = Instant::now();
    assert_eq!(service.ready_registry().server_count(), 0);
    assert!(started.elapsed() < Duration::from_millis(100));
    std::fs::write(&gate, "open").unwrap();
    tokio::time::timeout(Duration::from_secs(10), completed.changed())
        .await
        .unwrap()
        .unwrap();
    let first = service.connection_status().await.unwrap().remove(0);
    assert_eq!(first.status, "connected");
    assert_eq!(first.lifecycle.tool_count, 1);
    assert!(!first.lifecycle.stale);
    let mut edited = dto.clone();
    edited
        .env
        .insert("CONFIG_REVISION".into(), "changed".into());
    service.upsert(edited).unwrap();
    let invalidated = service.connection_status().await.unwrap().remove(0);
    assert_eq!(invalidated.status, "preparing");
    assert!(invalidated.tools.is_empty());
    service.upsert(dto).unwrap();
    let saved = DocumentStore::new(&db)
        .get("mcp_status", "latest_v1")
        .unwrap()
        .unwrap();
    assert!(!saved.body.contains("DO_NOT_PERSIST"));
    tokio::time::sleep(Duration::from_millis(800)).await;
    let unchanged = DocumentStore::new(&db)
        .get("mcp_status", "latest_v1")
        .unwrap()
        .unwrap();
    assert_eq!(unchanged.updated_at, saved.updated_at);
    assert_eq!(
        std::fs::read_to_string(&trace)
            .unwrap()
            .matches("ping")
            .count(),
        0
    );
    let refreshed = service
        .refresh_connection_status_with_plugin_overlay(
            McpConfig {
                servers: Default::default(),
            },
            &Default::default(),
        )
        .await
        .unwrap();
    assert_eq!(refreshed[0].status, "connected");
    let calls = std::fs::read_to_string(&trace).unwrap();
    assert_eq!(
        calls.matches("start\n").count(),
        1,
        "manual check shares the existing client"
    );
    assert_eq!(
        calls.matches("tools/list").count(),
        1,
        "health check does not rediscover tools"
    );
    assert_eq!(calls.matches("ping").count(), 1);
    for (mode, expected) in [
        ("unsupported", "connected"),
        ("application-error", "failed"),
    ] {
        std::fs::write(&fail, mode).unwrap();
        let checked = service
            .refresh_connection_status_with_plugin_overlay(
                McpConfig {
                    servers: Default::default(),
                },
                &Default::default(),
            )
            .await
            .unwrap();
        assert_eq!(checked[0].status, expected, "{mode}");
    }
    std::fs::remove_file(&fail).unwrap();
    service
        .refresh_connection_status_with_plugin_overlay(
            McpConfig {
                servers: Default::default(),
            },
            &Default::default(),
        )
        .await
        .unwrap();
    service.ready_registry().close_all().await.unwrap();
    drop(service);
    let restarted = Arc::new(McpService::new(db.clone()));
    let previous = restarted.connection_status().await.unwrap().remove(0);
    assert_eq!(previous.status, "preparing");
    assert!(previous.lifecycle.stale);
    assert_eq!(previous.lifecycle.last_status.as_deref(), Some("connected"));
    assert_eq!(previous.lifecycle.tool_count, 1);
    let mut rechecked = restarted.subscribe_status_changes();
    restarted.start_preparation();
    tokio::time::timeout(Duration::from_secs(10), rechecked.changed())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        restarted.connection_status().await.unwrap()[0].status,
        "connected"
    );
    std::fs::write(&fail, "fail").unwrap();
    let failed = restarted
        .refresh_connection_status_with_plugin_overlay(
            McpConfig {
                servers: Default::default(),
            },
            &Default::default(),
        )
        .await
        .unwrap();
    assert_eq!(failed[0].status, "failed");
    assert!(failed[0].error.is_some());
    let record: Value = serde_json::from_str(
        &DocumentStore::new(&db)
            .get("mcp_status", "latest_v1")
            .unwrap()
            .unwrap()
            .body,
    )
    .unwrap();
    assert_eq!(record["settings"]["status"], "failed");
    restarted.ready_registry().close_all().await.unwrap();
}
