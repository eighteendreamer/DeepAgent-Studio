#![cfg(feature = "web")]
//! Real test command -> loopback provider -> SQLite -> fresh SettingsService.
use std::sync::Arc;

use deepagent_app_core::{
    ChatService, MemorySecretStore, PermissionPreset, SettingsService, SqliteSecretStore,
    WebSearchEngineId, WebSearchSettings,
};
use deepagent_models::transport::MockTransport;
use deepagent_persistence::{document_store::DocumentStore, Database};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[path = "support/model_registry.rs"]
mod registry_fixture;

fn service(db: Arc<Database>, wrapping: Arc<MemorySecretStore>) -> Arc<SettingsService> {
    Arc::new(SettingsService::new(
        db.clone(),
        Arc::new(MockTransport::with_get_json(
            r#"{"data":[{"id":"deepseek-flash"}]}"#,
        )),
        Arc::new(SqliteSecretStore::new(db, wrapping)),
    ))
}

fn status(settings: &SettingsService) -> serde_json::Value {
    let view = serde_json::to_value(settings.web_search_settings_view().unwrap()).unwrap();
    view["engine_statuses"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["id"] == "anysearch")
        .unwrap()["last_test"]
        .clone()
}

#[tokio::test]
async fn engine_test_success_and_failure_persist_across_reopen_and_reject_stale_configuration() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("search-status.sqlite3");
    let wrapping = Arc::new(MemorySecretStore::new());
    let db = Arc::new(Database::open(&path).unwrap());
    let settings = service(db.clone(), wrapping.clone());
    registry_fixture::configure(&settings, "synthetic-login-key")
        .await
        .unwrap();
    settings
        .set_anysearch_api_key("synthetic-search-key")
        .unwrap();
    settings
        .set_active_permission_preset(PermissionPreset::FullAccess)
        .unwrap();

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let endpoint = format!("http://{}", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        for code in [200, 503, 200] {
            let (mut stream, _) =
                tokio::time::timeout(std::time::Duration::from_secs(15), listener.accept())
                    .await
                    .unwrap()
                    .unwrap();
            let mut request = Vec::new();
            while !request.windows(4).any(|window| window == b"\r\n\r\n") {
                let mut bytes = [0; 2048];
                let size = stream.read(&mut bytes).await.unwrap();
                assert!(size > 0);
                request.extend_from_slice(&bytes[..size]);
            }
            assert!(request.starts_with(b"POST /v1/search "));
            let body = r#"{"code":0,"message":"ok","request_id":"fixture","data":{"results":[{"title":"Fixture","url":"https://fixture.example/result","snippet":"synthetic"}]}}"#;
            stream.write_all(format!("HTTP/1.1 {code} Fixture\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes()).await.unwrap();
        }
    });
    let mut config = WebSearchSettings::default();
    for engine in &mut config.engines {
        engine.enabled = engine.id == WebSearchEngineId::Anysearch;
        if engine.enabled {
            engine.base_url = Some(endpoint.clone());
        }
    }
    settings.set_web_search_settings(config.clone()).unwrap();
    let chat = ChatService::new(
        db.clone(),
        settings.clone(),
        Arc::new(MockTransport::with_get_json("{}")),
        directory.path(),
    );
    let run = chat
        .test_web_search_engine(
            WebSearchEngineId::Anysearch,
            "status-success",
            |_| {},
            |_| {},
        )
        .await
        .unwrap();
    assert!(run.ok);
    assert_eq!(run.count, Some(1));
    let saved = status(&settings);
    assert_eq!(saved["ok"], true);
    assert!(saved["tested_at_ms"].as_i64().unwrap() > 0);
    drop(chat);
    drop(settings);
    drop(db);

    let db = Arc::new(Database::open(&path).unwrap());
    let settings = service(db.clone(), wrapping.clone());
    assert_eq!(status(&settings), saved);
    let chat = ChatService::new(
        db.clone(),
        settings.clone(),
        Arc::new(MockTransport::with_get_json("{}")),
        directory.path(),
    );
    let failed = chat
        .test_web_search_engine(
            WebSearchEngineId::Anysearch,
            "status-failure",
            |_| {},
            |_| {},
        )
        .await
        .unwrap();
    assert!(!failed.ok);
    let saved = status(&settings);
    assert_eq!(saved["ok"], false);
    drop(chat);
    drop(settings);
    drop(db);

    let db = Arc::new(Database::open(&path).unwrap());
    let settings = service(db.clone(), wrapping);
    assert_eq!(status(&settings), saved);
    db.with_conn(|connection| {
        connection
            .execute_batch(
                "CREATE TRIGGER reject_test_status BEFORE INSERT ON documents
          WHEN NEW.collection='web_search_engine_tests'
          BEGIN SELECT RAISE(ABORT, 'fixture status rejected'); END;",
            )
            .unwrap();
        Ok(())
    })
    .unwrap();
    let chat = ChatService::new(
        db.clone(),
        settings.clone(),
        Arc::new(MockTransport::with_get_json("{}")),
        directory.path(),
    );
    let rejected = chat
        .test_web_search_engine(
            WebSearchEngineId::Anysearch,
            "status-rejected-write",
            |_| {},
            |_| {},
        )
        .await;
    assert!(
        rejected.is_err(),
        "successful network response must not hide failed persistence"
    );
    assert_eq!(status(&settings), saved);
    server.await.unwrap();

    settings
        .set_anysearch_api_key("synthetic-replacement-key")
        .unwrap();
    assert!(status(&settings).is_null(), "new key has never been tested");
    settings
        .set_anysearch_api_key("synthetic-search-key")
        .unwrap();
    assert_eq!(status(&settings), saved);
    config.engines.reverse();
    config.strategy = deepagent_app_core::WebSearchStrategy::Verify;
    settings.set_web_search_settings(config.clone()).unwrap();
    assert_eq!(
        status(&settings),
        saved,
        "priority and strategy do not invalidate an isolated engine test"
    );
    config
        .engines
        .iter_mut()
        .find(|engine| engine.id == WebSearchEngineId::Anysearch)
        .unwrap()
        .base_url = Some("https://changed.fixture.example".into());
    settings.set_web_search_settings(config).unwrap();
    assert!(
        status(&settings).is_null(),
        "new endpoint has never been tested"
    );
    let documents = DocumentStore::new(&db)
        .list("web_search_engine_tests")
        .unwrap();
    assert_eq!(documents.len(), 1);
    assert!(!documents[0].body.contains("synthetic-search-key"));
    assert!(!documents[0].body.contains("error"));
}
