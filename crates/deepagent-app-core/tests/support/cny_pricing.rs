//! Synthetic CNY ledger rates, explicitly installed only by accounting tests.
//! These values are fixtures, not a production pricing source.
use deepagent_core::clock::{Clock, SystemClock};
use deepagent_persistence::{document_store::DocumentStore, Database};

pub fn install(db: &Database) {
    let store = DocumentStore::new(db);
    let document = store
        .get("settings", "app")
        .unwrap()
        .expect("settings initialized");
    let mut value: serde_json::Value = serde_json::from_str(&document.body).unwrap();
    value["pricing_catalog"] = serde_json::json!({
        "models": {
            "deepseek-flash": { "input_cache_hit_per_million": 0.02, "input_cache_miss_per_million": 1.0, "output_per_million": 4.0 },
            "deepseek-v4-pro": { "input_cache_hit_per_million": 0.15, "input_cache_miss_per_million": 4.5, "output_per_million": 13.5 }
        },
        "source_url": "synthetic-test-fixture", "fetched_at": 1
    });
    store
        .put(
            "settings",
            "app",
            &value.to_string(),
            None,
            SystemClock.now(),
        )
        .unwrap();
}
