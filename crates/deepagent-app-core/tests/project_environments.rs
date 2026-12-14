use deepagent_app_core::{
    project_service::{
        ActionIcon, ActionPlatform, EnvironmentAction, EnvironmentScripts, EnvironmentSnapshot,
        ProjectEnvironment,
    },
    ProjectService,
};
use deepagent_core::clock::{Clock, SystemClock};
use deepagent_persistence::document_store::DocumentStore;
const COLLECTION: &str = "project_environments";
const MAX_BODY_BYTES: usize = 1024 * 1024;
use deepagent_persistence::Database;
use std::sync::Arc;

fn config(name: &str) -> ProjectEnvironment {
    ProjectEnvironment {
        name: name.into(),
        setup: EnvironmentScripts {
            default: "echo setup\necho second".into(),
            windows: "Write-Output 'Windows'".into(),
            ..Default::default()
        },
        cleanup: EnvironmentScripts {
            linux: "echo cleanup".into(),
            ..Default::default()
        },
        actions: vec![EnvironmentAction::new("测试".into(), "echo test".into())],
    }
}

#[test]
fn real_file_reopen_isolates_projects_and_preserves_scripts_without_execution() {
    let root = tempfile::tempdir().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let a = root.path().to_str().unwrap();
    let b = dir.path().to_str().unwrap();
    let path = root.path().join("environment.db");
    {
        let service = ProjectService::new(Arc::new(Database::open(&path).unwrap()));
        service.add_project(a).unwrap();
        service.add_project(b).unwrap();
        assert_eq!(
            service.environment(a).unwrap(),
            EnvironmentSnapshot::default()
        );
        let mut first = config("A");
        first.actions[0].icon = ActionIcon::Test;
        first.actions[0].platform = ActionPlatform::Windows;
        first.setup.default = format!("touch {}", root.path().join("never-created").display());
        let saved = service.save_environment(a, 0, first.clone()).unwrap();
        assert_eq!(saved.value.unwrap(), first);
        assert!(!root.path().join("never-created").exists());
        assert!(service.environment(b).unwrap().value.is_none());
    }
    let service = ProjectService::new(Arc::new(Database::open(&path).unwrap()));
    let saved = service.environment(a).unwrap();
    assert_ne!(saved.revision, 0);
    let file = root.path().join("environment.toml");
    let stored = std::fs::read_to_string(&file).unwrap();
    assert_eq!(
        toml::from_str::<ProjectEnvironment>(&stored).unwrap(),
        saved.value.clone().unwrap()
    );
    assert!(!dir.path().join("environment.toml").exists());
    assert!(service
        .environment_summaries()
        .unwrap()
        .iter()
        .any(|r| r.path == a && r.name.as_deref() == Some("A")));
    let mut value = saved.value.unwrap();
    assert_eq!(value.actions[0].icon, ActionIcon::Test);
    assert_eq!(value.actions[0].platform, ActionPlatform::Windows);
    assert_eq!(value.setup.windows, "Write-Output 'Windows'");
    value.actions.clear();
    let updated = service.save_environment(a, saved.revision, value).unwrap();
    assert_ne!(updated.revision, saved.revision);
    assert!(service
        .environment(a)
        .unwrap()
        .value
        .unwrap()
        .actions
        .is_empty());
}

#[test]
fn old_actions_default_to_tools_on_every_platform() {
    let action: EnvironmentAction =
        serde_json::from_str(r#"{"id":"old","name":"Check","script":"echo check"}"#).unwrap();
    assert_eq!(action.icon, ActionIcon::Tool);
    assert_eq!(action.platform, ActionPlatform::All);
}

#[test]
fn stale_invalid_and_unknown_project_writes_preserve_saved_value() {
    let root = tempfile::tempdir().unwrap();
    let a = root.path().to_str().unwrap();
    let service = ProjectService::new(Arc::new(Database::open_in_memory().unwrap()));
    assert!(service
        .save_environment("/missing", 0, config("A"))
        .is_err());
    service.add_project(a).unwrap();
    let saved = service.save_environment(a, 0, config("A")).unwrap();
    assert!(service.save_environment(a, 0, config("stale")).is_err());
    let mut invalid = config(" ");
    assert!(service
        .save_environment(a, saved.revision, invalid.clone())
        .is_err());
    invalid.name = "A".into();
    invalid.actions.push(invalid.actions[0].clone());
    assert!(service
        .save_environment(a, saved.revision, invalid)
        .is_err());
    let mut oversized = config("A");
    oversized.setup.default = "x".repeat(MAX_BODY_BYTES);
    assert!(service
        .save_environment(a, saved.revision, oversized)
        .is_err());
    assert_eq!(service.environment(a).unwrap(), saved);
}

#[test]
fn corrupt_or_future_document_is_not_silently_replaced() {
    let root = tempfile::tempdir().unwrap();
    let a = root.path().to_str().unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let service = ProjectService::new(db.clone());
    service.add_project(a).unwrap();
    for body in ["not json", r#"{"version":99,"revision":1,"value":{}}"#] {
        DocumentStore::new(&db)
            .put(COLLECTION, a, body, None, SystemClock.now())
            .unwrap();
        assert!(service.environment(a).is_err());
        assert!(service.save_environment(a, 0, config("A")).is_err());
        assert_eq!(
            DocumentStore::new(&db)
                .get(COLLECTION, a)
                .unwrap()
                .unwrap()
                .body,
            body
        );
    }
}

#[test]
fn external_edits_invalid_files_and_concurrent_writers_are_preserved() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().to_str().unwrap();
    let file = root.path().join("environment.toml");
    let service = ProjectService::new(Arc::new(Database::open_in_memory().unwrap()));
    service.add_project(path).unwrap();
    let saved = service.save_environment(path, 0, config("First")).unwrap();
    let edited = std::fs::read_to_string(&file)
        .unwrap()
        .replace("First", "External");
    std::fs::write(&file, &edited).unwrap();
    assert!(service
        .save_environment(path, saved.revision, config("Stale"))
        .is_err());
    let current = service.environment(path).unwrap();
    assert_eq!(current.value.unwrap().name, "External");
    let lock = root.path().join(".environment.toml.lock");
    std::fs::write(&lock, "held").unwrap();
    assert!(service
        .save_environment(path, current.revision, config("Busy"))
        .is_err());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), edited);
    std::fs::remove_file(lock).unwrap();
    for bad in [
        "unexpected = true",
        "invalid toml",
        &"a".repeat(MAX_BODY_BYTES + 1),
    ] {
        std::fs::write(&file, bad).unwrap();
        assert!(service.environment(path).is_err());
        assert!(service.environment_summaries().unwrap()[0].error.is_some());
        assert!(service.save_environment(path, 0, config("New")).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), bad);
    }
}

#[test]
fn legacy_definition_moves_only_on_save_and_does_not_return_after_file_deletion() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().to_str().unwrap();
    let file = root.path().join("environment.toml");
    let db = Arc::new(Database::open_in_memory().unwrap());
    let service = ProjectService::new(db.clone());
    service.add_project(path).unwrap();
    let value = config("Legacy");
    let old = serde_json::json!({"version":1,"revision":4,"value":value});
    DocumentStore::new(&db)
        .put(COLLECTION, path, &old.to_string(), None, SystemClock.now())
        .unwrap();
    let snapshot = service.environment(path).unwrap();
    assert!(snapshot.legacy && !file.exists());
    service
        .save_environment(path, snapshot.revision, snapshot.value.unwrap())
        .unwrap();
    assert_eq!(service.environment(path).unwrap().value.unwrap(), value);
    std::fs::remove_file(file).unwrap();
    assert_eq!(
        service.environment(path).unwrap(),
        EnvironmentSnapshot::default()
    );
}
