use deepagent_persistence::agent_cli_store::{AgentCliInstallation, AgentCliStore};
use deepagent_persistence::Database;

fn found(path: &str) -> AgentCliInstallation {
    AgentCliInstallation {
        cli_id: "codex".into(),
        path: path.into(),
        version: Some("1.2.3".into()),
        source: "path".into(),
        probe_status: "detected".into(),
        checked_at: 100,
    }
}

#[test]
fn discovery_survives_reopen_without_enabling_the_cli() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("catalog.sqlite");
    {
        let db = Database::open(&path).unwrap();
        AgentCliStore::new(&db)
            .replace_discovery(&[found("/tools/codex")], 100)
            .unwrap();
    }
    let db = Database::open(&path).unwrap();
    let snapshot = AgentCliStore::new(&db).snapshot().unwrap();
    assert_eq!(snapshot.installations, vec![found("/tools/codex")]);
    assert!(snapshot.enabled.is_empty());
    assert_eq!(snapshot.checked_at, Some(100));
}

#[test]
fn refresh_replaces_missing_instances_but_preserves_explicit_preferences() {
    let db = Database::open_in_memory().unwrap();
    let store = AgentCliStore::new(&db);
    store.set_enabled("codex", true).unwrap();
    store
        .replace_discovery(&[found("/one"), found("/two")], 100)
        .unwrap();
    store.set_enabled("codex", false).unwrap();
    store.replace_discovery(&[], 200).unwrap();
    let snapshot = store.snapshot().unwrap();
    assert!(snapshot.installations.is_empty());
    assert_eq!(snapshot.enabled.get("codex"), Some(&false));
    assert_eq!(snapshot.checked_at, Some(200));
}

#[test]
fn failed_discovery_commit_rolls_back_the_previous_snapshot() {
    let db = Database::open_in_memory().unwrap();
    let store = AgentCliStore::new(&db);
    store.replace_discovery(&[found("/old")], 100).unwrap();
    assert!(store
        .replace_discovery(&[found("/duplicate"), found("/duplicate")], 200)
        .is_err());
    let snapshot = store.snapshot().unwrap();
    assert_eq!(snapshot.installations[0].path, "/old");
    assert_eq!(snapshot.checked_at, Some(100));
}

#[test]
fn management_only_projects_the_selected_cli_and_preserves_remaining_enabled_instances() {
    let db = Database::open_in_memory().unwrap();
    let store = AgentCliStore::new(&db);
    let mut other = found("/gemini");
    other.cli_id = "gemini".into();
    store
        .replace_discovery(&[found("/external"), other.clone()], 100)
        .unwrap();
    store.set_enabled("codex", true).unwrap();
    let mut managed = found("/managed");
    managed.source = "managed".into();
    store
        .apply_management("codex", &[managed.clone()], &[], false)
        .unwrap();
    assert_eq!(store.snapshot().unwrap().checked_at, Some(100));
    store
        .apply_management("codex", &[], &[managed.path], true)
        .unwrap();
    assert_eq!(store.snapshot().unwrap().enabled.get("codex"), Some(&true));
    assert!(store
        .apply_management("codex", &[other.clone()], &["/external".into()], true)
        .is_err());
    assert!(store
        .snapshot()
        .unwrap()
        .installations
        .contains(&found("/external")));
    store
        .apply_management("codex", &[], &["/external".into()], true)
        .unwrap();
    let snapshot = store.snapshot().unwrap();
    assert_eq!(snapshot.installations, vec![other]);
    assert_eq!(snapshot.enabled.get("codex"), Some(&false));
}
