//! H88: real ChatService/Kernel admission reads the current durable credential.
use super::*;
use deepagent_app_core::{SecretStore, SqliteSecretStore};
use tokio::sync::Notify;

const MODELS: &str =
    r#"{"data":[{"id":"deepseek-v4-flash","object":"model","owned_by":"deepseek"}]}"#;
const OLD: &str = "h88-kernel-synthetic-old";
const NEW: &str = "h88-kernel-synthetic-new";

#[derive(Clone, Default)]
struct Discovery {
    armed: Arc<AtomicBool>,
    started: Arc<Notify>,
    release: Arc<Notify>,
}

impl HttpTransport for Discovery {
    fn sdk_runtime(&self) -> Result<deepagent_models::sdk::SdkRuntime> {
        let discovery = self.clone();
        sdk_fixture::asynchronous(
            move |request| {
                let discovery = discovery.clone();
                Box::pin(async move {
                    assert_eq!(request.method(), "GET");
                    assert!(request.url().path().ends_with("/models"));
                    if discovery.armed.swap(false, Ordering::SeqCst) {
                        discovery.started.notify_one();
                        tokio::time::timeout(
                            std::time::Duration::from_secs(10),
                            discovery.release.notified(),
                        )
                        .await
                        .expect("H88 discovery timed out");
                    }
                    Ok(http::Response::builder()
                        .status(200)
                        .header("content-type", "application/json")
                        .body(MODELS)
                        .unwrap()
                        .into())
                })
            },
            Default::default(),
        )
    }
}

#[derive(Default)]
struct Model(Arc<Mutex<Vec<String>>>);

impl HttpTransport for Model {
    fn sdk_runtime(&self) -> Result<deepagent_models::sdk::SdkRuntime> {
        let calls = self.0.clone();
        sdk_fixture::routed(
            |_| sequence_fixture::numbered(response_text("H88 request accepted")),
            move |request| {
                // Keep synthetic credentials out of diagnostics, including assertion failures.
                let key = request
                    .headers()
                    .get("authorization")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|v| v.strip_prefix("Bearer "))
                    .expect("expected bearer authentication");
                calls.lock().unwrap().push(key.to_owned());
            },
        )
    }
}

struct Pending(
    tokio::task::JoinHandle<
        Result<Vec<deepagent_app_core::harness_model_service::HarnessModelView>>,
    >,
);

impl Drop for Pending {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[tokio::test]
async fn h88_next_kernel_request_never_uses_a_revoked_or_half_committed_credential() {
    for case in ["control", "logout", "replace", "aba", "failure"] {
        let directory = tempfile::tempdir().unwrap();
        let workspace = directory.path().join("workspace");
        std::fs::create_dir(&workspace).unwrap();
        let path = directory.path().join("settings.sqlite");
        let db = Arc::new(Database::open(&path).unwrap());
        let wrapping = Arc::new(MemorySecretStore::new());
        wrapping
            .set("deepagent_secret_wrap_key", "H88 synthetic kernel wrapping")
            .unwrap();
        let discovery = Arc::new(Discovery::default());
        let first = Arc::new(SettingsService::new(
            db.clone(),
            discovery.clone(),
            Arc::new(SqliteSecretStore::new(db.clone(), wrapping.clone())),
        ));
        crate::registry_fixture::configure(&first, OLD)
            .await
            .unwrap();
        let model = Arc::new(Model::default());
        let chat = ChatService::new(db.clone(), first.clone(), model.clone(), &workspace);
        let other_db = Arc::new(Database::open(&path).unwrap());
        let second = SettingsService::new(
            other_db.clone(),
            Arc::new(MockTransport::with_get_json(MODELS)),
            Arc::new(SqliteSecretStore::new(other_db, wrapping)),
        );
        discovery.armed.store(true, Ordering::SeqCst);
        let captured = first.clone();
        let mut pending = Pending(tokio::spawn(async move {
            captured.harness_models().fetch_models("deepseek").await
        }));
        tokio::time::timeout(
            std::time::Duration::from_secs(10),
            discovery.started.notified(),
        )
        .await
        .unwrap();
        let expected = match case {
            "control" => Some(OLD),
            "logout" => {
                second.harness_models().clear_credentials().unwrap();
                None
            }
            "replace" => {
                crate::registry_fixture::configure(&second, NEW)
                    .await
                    .unwrap();
                Some(NEW)
            }
            "aba" => {
                second.harness_models().clear_credentials().unwrap();
                crate::registry_fixture::configure(&second, OLD)
                    .await
                    .unwrap();
                Some(OLD)
            }
            "failure" => {
                db.with_conn(|connection| {
                    connection
                        .execute_batch(
                            "CREATE TRIGGER h88_kernel_reject BEFORE UPDATE ON secret_records
                    WHEN NEW.name='harness_provider:deepseek'
                    BEGIN SELECT RAISE(ABORT, 'synthetic settings failure'); END;",
                        )
                        .map_err(|error| CoreError::Persistence(error.to_string()))
                })
                .unwrap();
                assert!(crate::registry_fixture::configure(&second, NEW)
                    .await
                    .is_err());
                Some(OLD)
            }
            _ => unreachable!(),
        };
        discovery.release.notify_one();
        let refreshed = tokio::time::timeout(std::time::Duration::from_secs(10), &mut pending.0)
            .await
            .unwrap()
            .unwrap();
        // Re-saving a provider advances its revision, even for an ABA key change.
        // The pending discovery must not overwrite the newly saved catalog.
        if matches!(case, "replace" | "aba") {
            assert!(refreshed
                .unwrap_err()
                .to_string()
                .contains("provider changed during model update"));
        } else {
            assert!(refreshed.is_ok(), "unexpected metadata conflict for {case}");
        }
        let run_id = format!("h88-{case}");
        let result = chat
            .run_in_session(
                "Reply briefly.",
                None,
                None,
                None,
                Vec::new(),
                None,
                false,
                Some(&run_id),
                |_| {},
                |_| {},
            )
            .await;
        assert_eq!(result.is_ok(), expected.is_some());
        let requests = model.0.lock().unwrap();
        assert_eq!(requests.len(), usize::from(expected.is_some()));
        if let Some(expected) = expected {
            assert!(
                requests.iter().all(|key| key == expected),
                "wire credential must match the current committed identity"
            );
        }
        let terminals: Vec<_> = chat
            .run_events(&run_id, None)
            .unwrap()
            .into_iter()
            .filter(|event| event.event_type == "run_terminal")
            .collect();
        assert_eq!(terminals.len(), 1);
        assert_eq!(
            terminals[0].data["kind"],
            if result.is_ok() {
                "succeeded"
            } else {
                "failed"
            }
        );
    }
}
