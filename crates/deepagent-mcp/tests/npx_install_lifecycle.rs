//! Offline regression for npx installation interrupted by MCP startup cancellation.
#[path = "support/node_runtime.rs"]
#[allow(dead_code)]
mod node_runtime;

#[cfg(windows)]
mod windows {
    use deepagent_mcp::{connect_transport, McpClient, McpServerConfig};
    use serde_json::{json, Value};
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    const SERVER: &str = include_str!("fixtures/npx-install-server.cjs");

    struct Fixture {
        root: tempfile::TempDir,
        wrapper: PathBuf,
    }

    impl Fixture {
        async fn new() -> Self {
            let node = super::node_runtime::resolve_node_runtime().await;
            let root = tempfile::tempdir().unwrap();
            let script = root.path().join("server.cjs");
            std::fs::write(&script, SERVER).unwrap();
            let wrapper = root.path().join("npx.cmd");
            std::fs::write(
                &wrapper,
                format!("@\"{}\" \"{}\" %*\r\n", node.display(), script.display()),
            )
            .unwrap();
            Self { root, wrapper }
        }

        fn config(&self, label: &str, mode: &str) -> McpServerConfig {
            serde_json::from_value(json!({
                "command":"cmd.exe", "args":["/d","/c",self.wrapper],
                "env":{
                    "DEEPAGENT_MCP_NPX_CACHE_ROOT":self.root.path().join("managed"),
                    "NPX_REPORT":self.root.path().join(format!("{label}.json")),
                    "NPX_MODE":mode
                }
            }))
            .unwrap()
        }

        async fn report(&self, label: &str) -> Value {
            tokio::time::timeout(Duration::from_secs(10), async {
                loop {
                    if let Ok(bytes) = std::fs::read(self.root.path().join(format!("{label}.json")))
                    {
                        if let Ok(value) = serde_json::from_slice(&bytes) {
                            return value;
                        }
                    }
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .expect("fixture must start without depending on a registry")
        }
    }

    async fn ready(config: &McpServerConfig) -> McpClient {
        let client = McpClient::new(connect_transport(config).unwrap());
        tokio::time::timeout(Duration::from_secs(10), client.initialize("npx-audit"))
            .await
            .unwrap()
            .unwrap();
        client.list_tools().await.unwrap();
        client
    }

    #[tokio::test]
    async fn interrupted_install_is_discarded_and_retry_can_become_reusable() {
        let fixture = Fixture::new().await;
        let client =
            McpClient::new(connect_transport(&fixture.config("interrupted", "hang")).unwrap());
        let report = fixture.report("interrupted").await;
        let path = Path::new(report["cache"].as_str().unwrap());
        assert!(
            tokio::time::timeout(Duration::from_millis(50), client.initialize("audit"))
                .await
                .is_err()
        );
        client.close().await.unwrap();
        assert!(
            !path.exists(),
            "partial installation must not survive a closed attempt"
        );

        let first = ready(&fixture.config("ready", "ready")).await;
        let installed = fixture.report("ready").await;
        assert_eq!(installed["reused"], false);
        first.close().await.unwrap();
        assert!(Path::new(installed["cache"].as_str().unwrap()).exists());

        let next = ready(&fixture.config("reused", "ready")).await;
        let reused = fixture.report("reused").await;
        assert_eq!(reused["cache"], installed["cache"]);
        assert_eq!(reused["reused"], true);
        next.close().await.unwrap();
    }

    #[tokio::test]
    async fn dropped_startup_never_reuses_an_unpublished_installation() {
        let fixture = Fixture::new().await;
        let client = McpClient::new(connect_transport(&fixture.config("dropped", "hang")).unwrap());
        let interrupted = fixture.report("dropped").await;
        drop(client);
        let retry = ready(&fixture.config("retry", "ready")).await;
        let report = fixture.report("retry").await;
        assert_ne!(report["cache"], interrupted["cache"]);
        assert_eq!(report["reused"], false);
        retry.close().await.unwrap();
    }

    #[tokio::test]
    async fn concurrent_probe_does_not_modify_another_connections_installation() {
        let fixture = Fixture::new().await;
        let first = ready(&fixture.config("first", "ready")).await;
        let a = fixture.report("first").await;
        let second = ready(&fixture.config("second", "ready")).await;
        let b = fixture.report("second").await;
        assert_ne!(a["cache"], b["cache"]);
        second.close().await.unwrap();
        first.list_tools().await.unwrap();
        first.close().await.unwrap();
    }

    #[tokio::test]
    async fn explicit_user_cache_is_never_deleted_by_host_cleanup() {
        let fixture = Fixture::new().await;
        let external = fixture.root.path().join("user-cache");
        let mut config = fixture.config("explicit", "hang");
        config
            .env
            .insert("NPM_CONFIG_CACHE".into(), external.display().to_string());
        let client = McpClient::new(connect_transport(&config).unwrap());
        fixture.report("explicit").await;
        client.close().await.unwrap();
        assert!(external.join("fixture-state").exists());
    }
}
