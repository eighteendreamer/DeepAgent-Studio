//! H66: search configuration uses the existing document CAS and never turns a
//! rejected publication into a successful cache value. Synthetic SQLite only.
use super::*;
use crate::secret_store::MemorySecretStore;
use deepagent_models::transport::MockTransport;

fn service_at(db: Arc<Database>, secrets: Arc<MemorySecretStore>) -> SettingsService {
    SettingsService::new(
        db,
        Arc::new(MockTransport::with_get_json(
            r#"{"data":[{"id":"deepseek-flash"}]}"#,
        )),
        secrets,
    )
}

fn last_test(
    settings: &SettingsService,
    id: WebSearchEngineId,
) -> Option<WebSearchEngineTestStatus> {
    settings
        .web_search_settings_view()
        .unwrap()
        .engine_statuses
        .into_iter()
        .find(|status| status.id == id)
        .unwrap()
        .last_test
}

fn record_test(settings: &SettingsService, id: WebSearchEngineId, ok: bool) {
    let config = settings.web_search_runtime_config().unwrap();
    settings
        .record_web_search_test(
            id,
            SettingsService::web_search_test_fingerprint(&config, id).unwrap(),
            ok,
        )
        .unwrap();
}

#[test]
fn web_search_test_statuses_survive_database_reopen_without_private_values() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("engine-status.sqlite3");
    let secrets = Arc::new(MemorySecretStore::new());
    let settings = service_at(Arc::new(Database::open(&path).unwrap()), secrets.clone());
    settings
        .set_anysearch_api_key("private-fixture-key")
        .unwrap();
    let mut config = settings.web_search_settings().unwrap();
    config.engines.iter_mut().for_each(|engine| {
        engine.enabled = true;
        if engine.id == WebSearchEngineId::Searxng {
            engine.base_url = Some("https://private-fixture.example".into());
        }
    });
    settings.set_web_search_settings(config).unwrap();
    record_test(&settings, WebSearchEngineId::Anysearch, true);
    record_test(&settings, WebSearchEngineId::Searxng, false);
    record_test(&settings, WebSearchEngineId::Duckduckgo, true);
    let before = settings.web_search_settings_view().unwrap();
    for doc in DocumentStore::new(&settings.db)
        .list("web_search_engine_tests")
        .unwrap()
    {
        assert!(!doc.body.contains("private-fixture"));
        assert!(!doc.body.contains("error"));
    }
    drop(settings);
    let reopened = service_at(Arc::new(Database::open(&path).unwrap()), secrets);
    assert_eq!(reopened.web_search_settings_view().unwrap(), before);
    assert!(
        last_test(&reopened, WebSearchEngineId::Anysearch)
            .unwrap()
            .ok
    );
    assert!(!last_test(&reopened, WebSearchEngineId::Searxng).unwrap().ok);
    assert!(
        last_test(&reopened, WebSearchEngineId::Duckduckgo)
            .unwrap()
            .tested_at_ms
            > 0
    );
}

#[test]
fn web_search_test_status_matches_engine_endpoint_and_credentials_only() {
    let secrets = Arc::new(MemorySecretStore::new());
    let settings = service_at(Arc::new(Database::open_in_memory().unwrap()), secrets);
    settings
        .set_anysearch_api_key("fixture-original-key")
        .unwrap();
    let mut config = settings.web_search_settings().unwrap();
    config.engines.iter_mut().for_each(|engine| {
        engine.enabled = true;
        if engine.id == WebSearchEngineId::Searxng {
            engine.base_url = Some("https://first.fixture.example".into());
        }
    });
    settings.set_web_search_settings(config.clone()).unwrap();
    record_test(&settings, WebSearchEngineId::Anysearch, true);
    record_test(&settings, WebSearchEngineId::Searxng, true);
    config.engines.reverse();
    config.strategy = WebSearchStrategy::Verify;
    settings.set_web_search_settings(config.clone()).unwrap();
    assert!(last_test(&settings, WebSearchEngineId::Anysearch).is_some());
    assert!(last_test(&settings, WebSearchEngineId::Searxng).is_some());
    settings
        .set_anysearch_api_key("fixture-replacement-key")
        .unwrap();
    assert!(last_test(&settings, WebSearchEngineId::Anysearch).is_none());
    assert!(last_test(&settings, WebSearchEngineId::Searxng).is_some());
    config
        .engines
        .iter_mut()
        .find(|engine| engine.id == WebSearchEngineId::Searxng)
        .unwrap()
        .base_url = Some("https://second.fixture.example".into());
    settings.set_web_search_settings(config).unwrap();
    assert!(last_test(&settings, WebSearchEngineId::Searxng).is_none());
}

#[test]
fn web_search_late_test_of_old_config_does_not_mark_new_config_successful() {
    let settings = service_at(
        Arc::new(Database::open_in_memory().unwrap()),
        Arc::new(MemorySecretStore::new()),
    );
    settings.set_anysearch_api_key("fixture-old-key").unwrap();
    let mut config = settings.web_search_settings().unwrap();
    config
        .engines
        .iter_mut()
        .find(|engine| engine.id == WebSearchEngineId::Anysearch)
        .unwrap()
        .enabled = true;
    settings.set_web_search_settings(config).unwrap();
    let old = settings.web_search_runtime_config().unwrap();
    let fingerprint =
        SettingsService::web_search_test_fingerprint(&old, WebSearchEngineId::Anysearch).unwrap();
    settings.set_anysearch_api_key("fixture-new-key").unwrap();
    settings
        .record_web_search_test(WebSearchEngineId::Anysearch, fingerprint, true)
        .unwrap();
    assert!(last_test(&settings, WebSearchEngineId::Anysearch).is_none());
}

#[test]
fn web_search_rejected_test_status_write_retains_previous_receipt() {
    let settings = service_at(
        Arc::new(Database::open_in_memory().unwrap()),
        Arc::new(MemorySecretStore::new()),
    );
    record_test(&settings, WebSearchEngineId::Duckduckgo, false);
    let before = last_test(&settings, WebSearchEngineId::Duckduckgo);
    settings
        .db
        .with_conn(|connection| {
            connection
                .execute_batch(
                    "CREATE TRIGGER reject_engine_status BEFORE INSERT ON documents
          WHEN NEW.collection='web_search_engine_tests'
          BEGIN SELECT RAISE(ABORT, 'fixture status write rejected'); END;",
                )
                .unwrap();
            Ok(())
        })
        .unwrap();
    let config = settings.web_search_runtime_config().unwrap();
    let fingerprint =
        SettingsService::web_search_test_fingerprint(&config, WebSearchEngineId::Duckduckgo)
            .unwrap();
    assert!(settings
        .record_web_search_test(WebSearchEngineId::Duckduckgo, fingerprint, true)
        .is_err());
    assert_eq!(last_test(&settings, WebSearchEngineId::Duckduckgo), before);
}

#[tokio::test]
async fn web_search_rejected_write_keeps_exact_document_and_cache_across_reopen() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("search-settings.sqlite3");
    let db = Arc::new(Database::open(&path).unwrap());
    let secrets = Arc::new(MemorySecretStore::new());
    let settings = service_at(db.clone(), secrets.clone());
    crate::registry_fixture::configure(&settings, "synthetic-search-login")
        .await
        .unwrap();
    let previous = settings.web_search_settings().unwrap();
    let body = DocumentStore::new(&db)
        .get(SETTINGS_COLLECTION, SETTINGS_ID)
        .unwrap()
        .unwrap()
        .body;
    db.with_conn(|connection| {
        connection
            .execute_batch(
                "CREATE TRIGGER reject_search_settings BEFORE UPDATE ON documents
             WHEN NEW.collection='settings' AND NEW.id='app'
             BEGIN SELECT RAISE(ABORT, 'synthetic search settings failure'); END;",
            )
            .map_err(|error| CoreError::Persistence(error.to_string()))
    })
    .unwrap();
    let mut replacement = previous.clone();
    replacement.strategy = WebSearchStrategy::Verify;
    replacement.engines.reverse();
    for engine in &mut replacement.engines {
        engine.enabled = false;
    }
    assert!(settings
        .set_web_search_settings(replacement.clone())
        .is_err());
    assert_eq!(settings.web_search_settings().unwrap(), previous);
    assert_eq!(
        DocumentStore::new(&db)
            .get(SETTINGS_COLLECTION, SETTINGS_ID)
            .unwrap()
            .unwrap()
            .body,
        body
    );
    drop(settings);
    drop(db);

    let db = Arc::new(Database::open(&path).unwrap());
    let settings = service_at(db.clone(), secrets);
    assert_eq!(settings.web_search_settings().unwrap(), previous);
    db.with_conn(|connection| {
        connection
            .execute_batch("DROP TRIGGER reject_search_settings")
            .map_err(|error| CoreError::Persistence(error.to_string()))
    })
    .unwrap();
    settings
        .set_web_search_settings(replacement.clone())
        .unwrap();
    assert_eq!(settings.web_search_settings().unwrap(), replacement);
}

#[tokio::test]
async fn web_search_concurrent_service_updates_preserve_other_settings_and_cold_priority_order() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("search-concurrent.sqlite3");
    let secrets = Arc::new(MemorySecretStore::new());
    let first = service_at(Arc::new(Database::open(&path).unwrap()), secrets.clone());
    crate::registry_fixture::configure(&first, "synthetic-search-login")
        .await
        .unwrap();
    let second = service_at(Arc::new(Database::open(&path).unwrap()), secrets.clone());
    let mut config = WebSearchSettings::default();
    for round in 0..8 {
        config.engines.rotate_right(1);
        config.engines[0].enabled = round % 2 == 0;
        config.strategy = if round % 2 == 0 {
            WebSearchStrategy::Verify
        } else {
            WebSearchStrategy::Fallback
        };
        let name = format!("synthetic-{round}");
        let barrier = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            let barrier = &barrier;
            let search = scope.spawn(|| {
                barrier.wait();
                first.set_web_search_settings(config.clone())
            });
            let unrelated = scope.spawn(|| {
                barrier.wait();
                second.set_welcome_name(&name)
            });
            search.join().unwrap().unwrap();
            unrelated.join().unwrap().unwrap();
        });
        assert_eq!(first.web_search_settings().unwrap(), config);
        assert_eq!(first.welcome_name().unwrap(), name);
        assert_eq!(second.web_search_settings().unwrap(), config);
    }
    drop(first);
    drop(second);
    let reopened = service_at(Arc::new(Database::open(&path).unwrap()), secrets);
    assert_eq!(reopened.web_search_settings().unwrap(), config);
    assert_eq!(reopened.welcome_name().unwrap(), "synthetic-7");
}
