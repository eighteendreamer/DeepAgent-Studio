use serde_json::json;

use crate::model_catalog::{ModelCatalogModel, ModelCatalogSnapshot};
use crate::Database;

fn small_snapshot(version: &str, model_id: &str) -> ModelCatalogSnapshot {
    ModelCatalogSnapshot {
        source: "test-catalog".into(),
        source_version: version.into(),
        source_fetched_at: "2026-12-12T00:00:00Z".into(),
        source_sha256: "a".repeat(64),
        models: vec![ModelCatalogModel {
            vendor_id: "example".into(),
            vendor_name: "Example".into(),
            model_id: model_id.into(),
            model_name: "Example Reasoner".into(),
            context_window: Some(1_000_000),
            output_limit: Some(65_536),
            input_modalities: vec!["text".into(), "image".into()],
            reasoning: true,
            reasoning_options: vec![json!({"type":"effort","values":["low","high"]})],
        }],
    }
}

#[test]
fn bundled_catalog_import_is_complete_and_idempotent() {
    let db = Database::open_in_memory().unwrap();
    let first = db.ensure_bundled_model_catalog().unwrap();
    assert!(first.imported);
    assert_eq!(first.metadata.model_count, 10_092);
    assert_eq!(first.metadata.source, "models.dev");
    assert!(first.metadata.source_version.starts_with("W/"));

    let candidates = db.find_model_catalog_candidates("claude-opus-4-6").unwrap();
    assert!(!candidates.is_empty());
    assert_eq!(candidates[0].vendor_id, "anthropic");
    let claude = db
        .find_model_catalog_model("anthropic", "claude-opus-4-6")
        .unwrap()
        .unwrap();
    assert!(claude.reasoning);
    assert!(claude
        .input_modalities
        .iter()
        .any(|modality| modality == "image"));
    assert!(claude
        .reasoning_options
        .iter()
        .any(|option| option.get("type") == Some(&json!("effort"))));

    let second = db.ensure_bundled_model_catalog().unwrap();
    assert!(!second.imported);
    assert_eq!(second.metadata, first.metadata);
}

#[test]
fn replacing_catalog_snapshot_updates_rows_and_metadata_together() {
    let db = Database::open_in_memory().unwrap();
    db.replace_model_catalog_snapshot(&small_snapshot("test-v1", "old-model"))
        .unwrap();
    db.replace_model_catalog_snapshot(&small_snapshot("test-v2", "example-reasoner"))
        .unwrap();

    let metadata = db.model_catalog_metadata().unwrap().unwrap();
    assert_eq!(metadata.source_version, "test-v2");
    assert_eq!(metadata.model_count, 1);
    assert!(db
        .find_model_catalog_model("anthropic", "claude-opus-4-6")
        .unwrap()
        .is_none());
    assert_eq!(
        db.search_model_catalog("reasoner", 10).unwrap()[0].model_id,
        "example-reasoner"
    );
}

#[test]
fn invalid_catalog_snapshot_is_rejected_without_replacing_existing_rows() {
    let db = Database::open_in_memory().unwrap();
    db.replace_model_catalog_snapshot(&small_snapshot("test-v1", "valid-model"))
        .unwrap();
    let installed = db.model_catalog_metadata().unwrap().unwrap();
    let invalid = ModelCatalogSnapshot {
        source: "test-catalog".into(),
        source_version: "broken".into(),
        source_fetched_at: "2026-12-12T00:00:00Z".into(),
        source_sha256: "b".repeat(64),
        models: vec![
            ModelCatalogModel {
                vendor_id: "example".into(),
                vendor_name: "Example".into(),
                model_id: "duplicate".into(),
                model_name: "Duplicate".into(),
                context_window: Some(1),
                output_limit: None,
                input_modalities: vec![],
                reasoning: false,
                reasoning_options: vec![],
            },
            ModelCatalogModel {
                vendor_id: "example".into(),
                vendor_name: "Example".into(),
                model_id: "duplicate".into(),
                model_name: "Duplicate".into(),
                context_window: Some(1),
                output_limit: None,
                input_modalities: vec![],
                reasoning: false,
                reasoning_options: vec![],
            },
        ],
    };
    assert!(db.replace_model_catalog_snapshot(&invalid).is_err());
    assert_eq!(db.model_catalog_metadata().unwrap().unwrap(), installed);
    assert!(db
        .find_model_catalog_model("example", "valid-model")
        .unwrap()
        .is_some());
    assert!(!db
        .find_model_catalog_candidates("duplicate")
        .unwrap()
        .iter()
        .any(|model| model.vendor_id == "example"));
}

#[test]
fn catalog_search_requires_a_bounded_positive_limit() {
    let db = Database::open_in_memory().unwrap();
    db.replace_model_catalog_snapshot(&small_snapshot("test-v1", "example-reasoner"))
        .unwrap();
    assert!(db.search_model_catalog("claude", 0).is_err());
    assert!(db.search_model_catalog("claude", 501).is_err());
    assert!(db.search_model_catalog("   ", 10).unwrap().is_empty());
}
