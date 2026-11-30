//! One host-tool pipeline exercised over both real SDK transports.
use deepagent_core::{message::MessageAttachment, tool_content::ToolResultPart, Result};
use deepagent_mcp::{
    adapter::{McpImage, McpImageStore},
    connect_transport, namespaced_name, ConfigReconnectFactory, McpClient, McpRegistry,
    McpServerConfig, McpToolAdapter, ReconnectingTransport,
};
use deepagent_tools::{
    permission::{Permission, PermissionSet},
    Tool, ToolExecutionContext, ToolRegistry,
};
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    process::Stdio,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::io::AsyncReadExt;
const OWNER: &str = "plugin__sdk_fixture__docs";
const LOCAL: &str = "inspect/页面";
const DEADLINE: Duration = Duration::from_secs(8);
#[cfg(feature = "http")]
const MODES: &[&str] = &["stdio", "http"];
#[cfg(not(feature = "http"))]
const MODES: &[&str] = &["stdio"];
#[path = "support/node_runtime.rs"]
#[allow(dead_code)]
mod node_runtime;
struct Fixture {
    root: tempfile::TempDir,
    report: PathBuf,
    config: McpServerConfig,
    child: Option<tokio::process::Child>,
}
impl Fixture {
    async fn start(mode: &str, break_page: bool) -> Self {
        let root = tempfile::tempdir().unwrap();
        let report = root.path().join("requests.jsonl");
        let script = root.path().join("server.cjs");
        let marker = root.path().join("committed");
        let ready = root.path().join("ready");
        std::fs::write(&script, include_str!("fixtures/sdk-tool-server.cjs")).unwrap();
        let node = node_runtime::resolve_node_runtime().await;
        let args = vec![
            script.to_string_lossy().into_owned(),
            mode.into(),
            report.to_string_lossy().into_owned(),
            marker.to_string_lossy().into_owned(),
            ready.to_string_lossy().into_owned(),
            if break_page { "yes" } else { "no" }.into(),
        ];
        let (config, child) = if mode == "stdio" {
            (
                serde_json::from_value(json!({"command":node,"args":args})).unwrap(),
                None,
            )
        } else {
            let mut command = tokio::process::Command::new(node);
            command
                .args(&args)
                .env_clear()
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .kill_on_drop(true);
            if let Some(system_root) = std::env::var_os("SYSTEMROOT") {
                command.env("SYSTEMROOT", system_root);
            }
            #[cfg(windows)]
            command.creation_flags(0x08000000);
            let mut child = command.spawn().unwrap();
            until(|| child.try_wait().unwrap().is_some() || ready.is_file()).await;
            if !ready.is_file() {
                let mut diagnostic = String::new();
                child
                    .stderr
                    .take()
                    .unwrap()
                    .take(4096)
                    .read_to_string(&mut diagnostic)
                    .await
                    .unwrap();
                panic!("fixture exited before ready: {diagnostic}");
            }
            let url = std::fs::read_to_string(ready).unwrap();
            (
                serde_json::from_value(json!({"type":"http","url":url})).unwrap(),
                Some(child),
            )
        };
        Self {
            root,
            report,
            config,
            child,
        }
    }
    async fn client(&self) -> Arc<McpClient> {
        let transport = Arc::new(
            ReconnectingTransport::new(
                connect_transport(&self.config).unwrap(),
                Arc::new(ConfigReconnectFactory::new(self.config.clone(), "pipeline")),
            )
            .with_backoff(vec![Duration::ZERO]),
        );
        let client = Arc::new(McpClient::new(transport));
        tokio::time::timeout(DEADLINE, client.initialize("pipeline"))
            .await
            .unwrap()
            .unwrap();
        client
    }
    fn requests(&self) -> Vec<Value> {
        std::fs::read_to_string(&self.report)
            .unwrap_or_default()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }
    fn calls(&self) -> Vec<Value> {
        self.requests()
            .into_iter()
            .filter(|r| r["method"] == "tools/call")
            .collect()
    }
    async fn stop(mut self) {
        if let Some(child) = &mut self.child {
            child.start_kill().unwrap();
            child.wait().await.unwrap();
        }
        self.root.close().unwrap();
    }
}
async fn until(mut condition: impl FnMut() -> bool) {
    tokio::time::timeout(DEADLINE, async {
        while !condition() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await
    .expect("SDK tool pipeline did not settle");
}
fn network() -> PermissionSet {
    PermissionSet::from_iter_perms([Permission::Network])
}
#[derive(Default)]
struct Images(Mutex<Vec<String>>);
impl McpImageStore for Images {
    fn ingest(&self, images: &[McpImage<'_>]) -> Result<Vec<MessageAttachment>> {
        assert_eq!(images.len(), 1);
        assert_eq!(images[0].mime_type, "image/png");
        assert!(images[0].data.starts_with("iVBOR"));
        self.0.lock().unwrap().push(images[0].data.into());
        Ok(vec![MessageAttachment {
            id: "fixture-image".into(),
            kind: "image".into(),
            media_type: Some("image/png".into()),
            path: None,
            sha256: None,
        }])
    }
}

#[tokio::test]
async fn sdk_transports_share_schema_owner_permission_projection_and_catalog_snapshots() {
    for mode in MODES {
        let fixture = Fixture::start(mode, false).await;
        let client = fixture.client().await;
        let mut registry = McpRegistry::new();
        let init = client.initialize("pipeline").await.unwrap();
        assert_eq!(
            registry
                .register_with_instructions(
                    OWNER,
                    client.clone(),
                    init["instructions"].as_str().map(str::to_owned)
                )
                .await
                .unwrap(),
            2
        );
        assert_eq!(
            registry.server_instructions(),
            vec![(OWNER.into(), "Synthetic server instructions".into())]
        );
        let registry = Arc::new(registry);
        let frozen = Arc::new(registry.discovery_snapshot());
        let generation = frozen.catalog_generation();
        let alias = namespaced_name(OWNER, LOCAL);
        let remote = frozen.find_tool(&alias).unwrap();
        assert_eq!(remote.server, OWNER);
        assert_eq!(remote.local_name, LOCAL);
        let images = Arc::new(Images::default());
        let adapter =
            Arc::new(McpToolAdapter::new(remote, frozen.clone()).with_image_store(images.clone()));
        assert!(adapter.should_defer());
        assert_eq!(adapter.discovery_source(), Some(OWNER));
        let mut tools = ToolRegistry::new();
        tools.register(adapter).unwrap();
        assert!(tools
            .invoke(
                &alias,
                json!({"mode":"view"}),
                &PermissionSet::empty(),
                true
            )
            .await
            .is_err());
        assert!(tools
            .invoke(&alias, json!({}), &network(), true)
            .await
            .is_err());
        assert!(
            fixture.calls().is_empty(),
            "denied/invalid calls must never reach either SDK transport"
        );
        let output = tools
            .invoke(&alias, json!({"mode":"view"}), &network(), true)
            .await
            .unwrap();
        assert!(output.ok);
        assert_eq!(output.value["content"][0]["futureText"]["n"], 19);
        assert_eq!(output.value["content"][1]["type"], "vendor:future");
        assert_eq!(
            output.value["structuredContent"]["_meta"],
            "public business"
        );
        let metadata = output.client_metadata.as_ref().unwrap();
        assert_eq!(metadata["mcp"]["futureResult"]["n"], 29);
        assert_eq!(
            metadata["mcp"]["_meta"]["owner"],
            "PRIVATE_SDK_PIPELINE_CANARY"
        );
        assert!(!serde_json::to_string(&output)
            .unwrap()
            .contains("PRIVATE_SDK_PIPELINE_CANARY"));
        let output = tools
            .invoke(&alias, json!({"mode":"image"}), &network(), true)
            .await
            .unwrap();
        assert!(
            matches!(&output.content[..],[ToolResultPart::Text{..},ToolResultPart::Image{attachment},ToolResultPart::Text{..}] if attachment.id=="fixture-image")
        );
        assert_eq!(images.0.lock().unwrap().len(), 1);
        assert!(!serde_json::to_string(&output).unwrap().contains("iVBOR"));
        let error = tools
            .invoke(&alias, json!({"mode":"rpc_error"}), &network(), true)
            .await
            .unwrap_err()
            .to_string();
        assert!(error.contains("-32602") && error.contains("synthetic argument failure"));
        let output = tools
            .invoke(&alias, json!({"mode":"tool_error"}), &network(), true)
            .await
            .unwrap();
        assert!(!output.ok);
        assert_eq!(output.value["error"], "public evidence");
        if *mode == "http" {
            until(|| {
                fixture
                    .requests()
                    .iter()
                    .any(|r| r["method"] == "fixture/get")
            })
            .await;
        }
        tools
            .invoke(&alias, json!({"mode":"advance"}), &network(), true)
            .await
            .unwrap();
        until(|| {
            registry
                .find_tool(&namespaced_name(OWNER, "after"))
                .is_some()
        })
        .await;
        assert!(registry
            .find_tool(&namespaced_name(OWNER, "before"))
            .is_none());
        assert!(frozen
            .find_tool(&namespaced_name(OWNER, "before"))
            .is_some());
        assert_eq!(frozen.catalog_generation(), generation);
        assert_ne!(registry.catalog_generation(), generation);
        assert!(fixture.calls().iter().all(|r| r["params"]["name"] == LOCAL));
        assert_eq!(
            fixture
                .requests()
                .iter()
                .filter(|r| r["method"] == "initialize")
                .count(),
            1
        );
        registry.close_all().await.unwrap();
        drop((tools, frozen, registry, client));
        fixture.stop().await;
    }
}

#[tokio::test]
async fn sdk_transports_reject_mixed_generation_catalogs_and_recover_next_discovery() {
    for mode in MODES {
        let fixture = Fixture::start(mode, true).await;
        let client = fixture.client().await;
        let mut registry = McpRegistry::new();
        let error = registry.register(OWNER, client.clone()).await.unwrap_err();
        assert!(
            error
                .to_string()
                .contains("crossed a physical connection generation"),
            "{error}"
        );
        assert_eq!(
            registry.server_count(),
            0,
            "mixed pages must not publish a partial catalog"
        );
        assert_eq!(registry.register(OWNER, client.clone()).await.unwrap(), 2);
        assert!(registry
            .find_tool(&namespaced_name(OWNER, "before"))
            .is_none());
        assert!(registry
            .find_tool(&namespaced_name(OWNER, "after_restart"))
            .is_some());
        assert_eq!(
            fixture
                .requests()
                .iter()
                .filter(|r| r["method"] == "initialize")
                .count(),
            2
        );
        registry.close_all().await.unwrap();
        drop((registry, client));
        fixture.stop().await;
    }
}

#[tokio::test]
async fn sdk_transports_keep_cancelled_run_and_failed_action_outcomes_in_existing_tool_output() {
    for mode in MODES {
        let fixture = Fixture::start(mode, false).await;
        let client = fixture.client().await;
        let mut registry = McpRegistry::new();
        registry.register(OWNER, client.clone()).await.unwrap();
        let registry = Arc::new(registry);
        let alias = namespaced_name(OWNER, LOCAL);
        let adapter = Arc::new(McpToolAdapter::new(
            registry.find_tool(&alias).unwrap(),
            registry.clone(),
        ));
        let context = ToolExecutionContext::default();
        let cancel = context.cancellation_token();
        let hold = tokio::spawn({
            let adapter = adapter.clone();
            async move {
                adapter
                    .invoke_with_context(json!({"mode":"hold"}), context)
                    .await
            }
        });
        until(|| {
            fixture
                .calls()
                .iter()
                .any(|r| r["params"]["arguments"]["mode"] == "hold")
        })
        .await;
        cancel.cancel();
        let output = tokio::time::timeout(Duration::from_millis(300), hold)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert!(!output.ok);
        assert_eq!(output.value["error_type"], "mcp_unknown_outcome");
        until(|| {
            fixture
                .requests()
                .iter()
                .any(|r| r["method"] == "notifications/cancelled")
        })
        .await;
        let held = fixture
            .calls()
            .into_iter()
            .find(|r| r["params"]["arguments"]["mode"] == "hold")
            .unwrap();
        let cancelled = fixture
            .requests()
            .into_iter()
            .find(|r| r["method"] == "notifications/cancelled")
            .unwrap();
        assert_eq!(cancelled["params"]["requestId"], held["id"]);
        client.ping().await.unwrap();
        let output = adapter.invoke(json!({"mode":"disconnect"})).await.unwrap();
        assert!(!output.ok);
        assert_eq!(output.value["outcome"], "unknown");
        client.ping().await.unwrap();
        until(|| {
            registry
                .find_tool(&namespaced_name(OWNER, "after_restart"))
                .is_some()
        })
        .await;
        assert!(adapter.invoke(json!({"mode":"view"})).await.unwrap().ok);
        assert_eq!(
            fixture
                .calls()
                .iter()
                .filter(|r| r["params"]["arguments"]["mode"] == "disconnect")
                .count(),
            1
        );
        assert_eq!(
            fixture
                .requests()
                .iter()
                .filter(|r| r["method"] == "initialize")
                .count(),
            2
        );
        registry.close_all().await.unwrap();
        drop((adapter, registry, client));
        fixture.stop().await;
    }
}
