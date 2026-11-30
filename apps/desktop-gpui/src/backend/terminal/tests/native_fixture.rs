//! Explicit bounded server for native-window visual acceptance, ignored in normal tests.
use crate::test_support::ssh_terminal::Server;
#[test]
#[ignore = "manual loopback native-window fixture; requires DEEPAGENT_NATIVE_TERMINAL_FIXTURE_DIR"]
fn serve_native_terminal_fixture() {
    serve_fixture("gpui-terminal-r046");
}
#[test]
#[ignore = "manual loopback SFTP native-window fixture; requires DEEPAGENT_NATIVE_TERMINAL_FIXTURE_DIR"]
fn serve_native_file_fixture() {
    serve_fixture("gpui-files-r047");
}
#[test]
#[ignore = "manual loopback transfer native-window fixture; requires explicit fixture directory"]
fn serve_native_file_operations_fixture() {
    serve_fixture("gpui-files-r048");
}
#[test]
#[ignore = "manual loopback multi-terminal/forwarding native fixture; requires explicit fixture directory"]
fn serve_native_workspace_fixture() {
    serve_fixture("gpui-terminals-r049");
}
fn serve_fixture(folder: &str) {
    let target = std::path::PathBuf::from(
        std::env::var_os("DEEPAGENT_NATIVE_TERMINAL_FIXTURE_DIR")
            .expect("explicit fixture directory"),
    );
    let expected = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(format!("../../.tmp/{folder}/native"));
    std::fs::create_dir_all(&expected).unwrap();
    assert_eq!(
        target.canonicalize().unwrap(),
        expected.canonicalize().unwrap()
    );
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let server=Server::start().await;
        let root=target.join("user-data");let ssh=deepagent_app_core::data_root::UserPaths::under(&root).ssh;std::fs::create_dir_all(&ssh).unwrap();
        let known=ssh.join("known_hosts");
        std::fs::write(&known,format!("[127.0.0.1]:{} {}\n",server.port,server.public)).unwrap();
        let config:deepagent_ssh::SshConnectionConfig=serde_json::from_value(serde_json::json!({
            "id":"native-terminal-fixture","name":"本机终端验收","host":"127.0.0.1","port":server.port,"username":"fixture","auth_type":"password","password":"fixture-only-secret","key_path":null,"known_hosts_path":known
        })).unwrap();
        std::fs::write(ssh.join("connections.json"),serde_json::to_vec(&std::collections::HashMap::from([(config.id.clone(),config)])).unwrap()).unwrap();
        std::fs::write(target.join("ready"),b"loopback fixture ready").unwrap();
        // Only the test process hosts this bounded SSH protocol fixture. It never
        // interprets input as commands or starts a real shell process.
        tokio::time::sleep(std::time::Duration::from_secs(480)).await;
        drop(server);
    });
}
