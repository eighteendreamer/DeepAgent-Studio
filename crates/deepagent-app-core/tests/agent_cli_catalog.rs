use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

use async_trait::async_trait;
use deepagent_app_core::agent_cli::{AgentCliDiscovery, AgentCliService};
use deepagent_core::error::Result;
use deepagent_persistence::agent_cli_store::AgentCliInstallation;
use deepagent_persistence::Database;

struct FixtureDiscovery(AtomicUsize);

#[async_trait]
impl AgentCliDiscovery for FixtureDiscovery {
    async fn discover(&self, _: Arc<AtomicBool>) -> Result<Vec<AgentCliInstallation>> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Ok(vec![AgentCliInstallation {
            cli_id: "codex".into(),
            path: "/fixture/codex".into(),
            version: Some("1.2.3".into()),
            source: "path".into(),
            probe_status: "detected".into(),
            checked_at: 0,
        }])
    }
}

#[tokio::test]
async fn reads_never_discover_and_a_disabled_plugin_cannot_refresh_or_enable() {
    let probe = Arc::new(FixtureDiscovery(AtomicUsize::new(0)));
    let service =
        AgentCliService::new(Arc::new(Database::open_in_memory().unwrap()), probe.clone()).unwrap();
    let snapshot = service.snapshot().unwrap();
    assert!(!snapshot.plugin_enabled);
    assert_eq!(
        snapshot.entries.len(),
        deepagent_app_core::agent_cli::catalog().unwrap().len()
    );
    assert!(snapshot.entries.iter().all(|entry| !entry.enabled));
    assert!(service.refresh().await.is_err());
    assert!(service.set_enabled("codex", true).is_err());
    assert_eq!(probe.0.load(Ordering::SeqCst), 0);
}

#[test]
fn bundled_catalog_covers_modeling_mail_and_productivity_without_claiming_acp() {
    let definitions = deepagent_app_core::agent_cli::catalog().unwrap();
    for (id, capability) in [
        ("blender", "modeling"),
        ("openscad", "modeling"),
        ("himalaya", "send_email"),
        ("google-workspace", "send_email"),
        ("github-cli", "manage_repositories"),
        ("pandoc", "convert_documents"),
        ("typst", "typeset_documents"),
        ("imagemagick", "process_images"),
        ("ffmpeg", "process_media"),
        ("rclone", "sync_files"),
        ("libreoffice", "office_documents"),
        ("godot", "build_games"),
    ] {
        let definition = definitions
            .iter()
            .find(|entry| entry.id == id)
            .unwrap_or_else(|| panic!("missing bundled CLI {id}"));
        assert_eq!(definition.protocol, "command");
        assert!(definition
            .declared_capabilities
            .iter()
            .any(|value| value == capability));
        let json = serde_json::to_value(definition).unwrap();
        assert!(json["category"].as_str().is_some());
        assert!(json["version_args"]
            .as_array()
            .is_some_and(|args| !args.is_empty()));
    }
}

#[tokio::test]
async fn discovery_persists_without_implicitly_enabling_and_refresh_preserves_choices() {
    let probe = Arc::new(FixtureDiscovery(AtomicUsize::new(0)));
    let service =
        AgentCliService::new(Arc::new(Database::open_in_memory().unwrap()), probe.clone()).unwrap();
    service.set_active(true);
    let snapshot = service.refresh().await.unwrap();
    let codex = snapshot
        .entries
        .iter()
        .find(|entry| entry.id == "codex")
        .unwrap();
    assert_eq!(codex.installations.len(), 1);
    assert!(!codex.enabled);
    service.set_enabled("codex", true).unwrap();
    service.refresh().await.unwrap();
    assert!(
        service
            .snapshot()
            .unwrap()
            .entries
            .iter()
            .find(|entry| entry.id == "codex")
            .unwrap()
            .enabled
    );
    assert!(service.set_enabled("untrusted-cli", true).is_err());
    assert_eq!(probe.0.load(Ordering::SeqCst), 2);
}

struct SlowDiscovery(tokio::sync::Notify, tokio::sync::Notify);

#[async_trait]
impl AgentCliDiscovery for SlowDiscovery {
    async fn discover(&self, _: Arc<AtomicBool>) -> Result<Vec<AgentCliInstallation>> {
        self.0.notify_one();
        self.1.notified().await;
        FixtureDiscovery(AtomicUsize::new(0))
            .discover(Arc::new(AtomicBool::new(false)))
            .await
    }
}

#[tokio::test]
async fn disabling_during_a_probe_discards_its_late_results() {
    let probe = Arc::new(SlowDiscovery(
        tokio::sync::Notify::new(),
        tokio::sync::Notify::new(),
    ));
    let service = Arc::new(
        AgentCliService::new(Arc::new(Database::open_in_memory().unwrap()), probe.clone()).unwrap(),
    );
    service.set_active(true);
    let task = {
        let service = service.clone();
        tokio::spawn(async move { service.refresh().await })
    };
    probe.0.notified().await;
    assert!(service.snapshot().unwrap().refreshing);
    service.set_active(false);
    probe.1.notify_one();
    assert!(task.await.unwrap().is_err());
    let snapshot = service.snapshot().unwrap();
    assert!(!snapshot.refreshing);
    assert!(snapshot
        .entries
        .iter()
        .all(|entry| entry.installations.is_empty()));
}

#[test]
fn a_late_startup_snapshot_does_not_undo_a_user_toggle() {
    let service = AgentCliService::new(
        Arc::new(Database::open_in_memory().unwrap()),
        Arc::new(FixtureDiscovery(AtomicUsize::new(0))),
    )
    .unwrap();
    service.set_active(false);
    assert!(!service.initialize_active(true));
    assert!(!service.snapshot().unwrap().plugin_enabled);
}

#[test]
fn the_bundled_manager_is_available_but_defaults_to_disabled() {
    use deepagent_app_core::plugin_loader::{load_plugins, PluginRoots};
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../apps/desktop/src-tauri/resources/plugins");
    let tmp = tempfile::tempdir().unwrap();
    let plugins = load_plugins(&PluginRoots {
        builtin: root,
        personal: tmp.path().join("personal"),
        workspace: None,
        session: Vec::new(),
    });
    let manager = plugins
        .iter()
        .find(|plugin| plugin.id == deepagent_app_core::agent_cli::PLUGIN_ID)
        .unwrap();
    assert!(manager.available);
    assert!(!manager.enabled_default());
}

#[tokio::test]
#[ignore = "read-only local machine acceptance: invokes installed CLIs with --version only"]
async fn local_machine_discovery_uses_the_shared_runtime_without_enabling_agents() {
    use deepagent_app_core::agent_cli::LocalCliDiscovery;
    use deepagent_app_core::{RuntimeService, UnavailableDownloader};
    let root = tempfile::tempdir().unwrap();
    let paths = deepagent_app_core::data_root::UserPaths::resolve().unwrap();
    let runtime = Arc::new(RuntimeService::new(
        &[paths.runtimes],
        Arc::new(UnavailableDownloader),
    ));
    let db = Arc::new(Database::open(root.path().join("catalog.sqlite")).unwrap());
    let service = AgentCliService::new(
        db,
        Arc::new(LocalCliDiscovery::new(runtime, root.path().to_path_buf())),
    )
    .unwrap();
    service.set_active(true);
    let result = service.refresh().await.unwrap();
    assert!(result.entries.iter().all(|entry| !entry.enabled));
    // Release acceptance can demand specific downloaded CLIs via this process's
    // PATH without installing them globally or mutating the user's database.
    if let Ok(expected) = std::env::var("DEEPAGENT_ACP_EXPECT_DISCOVERY") {
        for id in expected.split(',').filter(|id| !id.is_empty()) {
            let entry = result
                .entries
                .iter()
                .find(|entry| entry.definition.id == id)
                .expect("expected CLI must belong to the built-in catalog");
            assert!(
                entry
                    .installations
                    .iter()
                    .any(|row| row.probe_status == "detected"),
                "{id}: release exists but production version discovery failed"
            );
        }
    }
    for entry in result.entries {
        println!(
            "{}: {} candidates, {} version probes passed",
            entry.definition.name,
            entry.installations.len(),
            entry
                .installations
                .iter()
                .filter(|row| row.probe_status == "detected")
                .count()
        );
    }
}
