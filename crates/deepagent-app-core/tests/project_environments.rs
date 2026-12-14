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
    let path = root.path().join("environment.db");
    {
        let service = ProjectService::new(Arc::new(Database::open(&path).unwrap()));
        service.add_project("/a").unwrap();
        service.add_project("/b").unwrap();
        assert_eq!(
            service.environment("/a").unwrap(),
            EnvironmentSnapshot::default()
        );
        let mut first = config("A");
        first.actions[0].icon = ActionIcon::Test;
        first.actions[0].platform = ActionPlatform::Windows;
        first.setup.default = format!("touch {}", root.path().join("never-created").display());
        let saved = service.save_environment("/a", 0, first.clone()).unwrap();
        assert_eq!(saved.value.unwrap(), first);
        assert!(!root.path().join("never-created").exists());
        assert!(service.environment("/b").unwrap().value.is_none());
    }
    let service = ProjectService::new(Arc::new(Database::open(&path).unwrap()));
    let saved = service.environment("/a").unwrap();
    assert_eq!(saved.revision, 1);
    let mut value = saved.value.unwrap();
    assert_eq!(value.actions[0].icon, ActionIcon::Test);
    assert_eq!(value.actions[0].platform, ActionPlatform::Windows);
    assert_eq!(value.setup.windows, "Write-Output 'Windows'");
    value.actions.clear();
    let updated = service.save_environment("/a", 1, value).unwrap();
    assert_eq!(updated.revision, 2);
    assert!(service
        .environment("/a")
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
    let service = ProjectService::new(Arc::new(Database::open_in_memory().unwrap()));
    assert!(service
        .save_environment("/missing", 0, config("A"))
        .is_err());
    service.add_project("/a").unwrap();
    let saved = service.save_environment("/a", 0, config("A")).unwrap();
    assert!(service.save_environment("/a", 0, config("stale")).is_err());
    let mut invalid = config(" ");
    assert!(service.save_environment("/a", 1, invalid.clone()).is_err());
    invalid.name = "A".into();
    invalid.actions.push(invalid.actions[0].clone());
    assert!(service.save_environment("/a", 1, invalid).is_err());
    let mut oversized = config("A");
    oversized.setup.default = "x".repeat(MAX_BODY_BYTES);
    assert!(service.save_environment("/a", 1, oversized).is_err());
    assert_eq!(service.environment("/a").unwrap(), saved);
}

#[test]
fn corrupt_or_future_document_is_not_silently_replaced() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let service = ProjectService::new(db.clone());
    service.add_project("/a").unwrap();
    for body in ["not json", r#"{"version":99,"revision":1,"value":{}}"#] {
        DocumentStore::new(&db)
            .put(COLLECTION, "/a", body, None, SystemClock.now())
            .unwrap();
        assert!(service.environment("/a").is_err());
        assert!(service.save_environment("/a", 0, config("A")).is_err());
        assert_eq!(
            DocumentStore::new(&db)
                .get(COLLECTION, "/a")
                .unwrap()
                .unwrap()
                .body,
            body
        );
    }
}
