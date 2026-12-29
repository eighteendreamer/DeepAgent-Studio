//! H96: real prepared admission, Kernel and file SQLite, offline provider.
use super::*;
use crate::{MemorySecretStore, SettingsService};
use deepagent_core::error::CoreError;
use deepagent_models::transport::{EventSink, HttpTransport, MockTransport, TransportRequest};
use deepagent_persistence::{run_store::RunStore, Database};
use deepagent_runtime::schedule::cron::local_to_epoch_ms;
use serde_json::Value;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

pub(super) struct CountingTransport(pub(super) Arc<AtomicUsize>);

#[async_trait]
impl HttpTransport for CountingTransport {
    fn sdk_runtime(&self) -> Result<deepagent_models::sdk::SdkRuntime> {
        let calls = self.0.clone();
        crate::sdk_http_fixture::runtime(
            crate::responses_fixture::completed(
                "h96-local",
                "deepseek-flash",
                crate::responses_fixture::text("h96-answer", "H96 done"),
                Value::Null,
            ),
            move |_| {
                calls.fetch_add(1, Ordering::SeqCst);
            },
        )
    }
    async fn stream(&self, _: TransportRequest, _: &mut dyn EventSink) -> Result<()> {
        panic!("cron delivery fixture must use SDK HTTP")
    }
}

pub(super) struct Fixture {
    pub(super) root: std::path::PathBuf,
    _owner: Option<tempfile::TempDir>,
    pub(super) db: Arc<Database>,
    settings: Arc<SettingsService>,
    pub(super) transport: Arc<CountingTransport>,
    pub(super) chat: Arc<ChatService>,
}

impl Fixture {
    pub(super) async fn new() -> Self {
        let owner = tempfile::tempdir().unwrap();
        let mut fixture = Self::open(owner.path()).await;
        fixture._owner = Some(owner);
        fixture
    }
    pub(super) async fn open(root: &Path) -> Self {
        let root = root.to_path_buf();
        let db = Arc::new(Database::open(root.as_path().join("state.sqlite")).unwrap());
        let settings = Arc::new(SettingsService::new(
            db.clone(),
            Arc::new(MockTransport::with_get_json(
                r#"{"data":[{"id":"deepseek-v4-flash","object":"model","owned_by":"deepseek"}]}"#,
            )),
            Arc::new(MemorySecretStore::new()),
        ));
        crate::registry_fixture::configure(&settings, "h96-synthetic-credential")
            .await
            .unwrap();
        let transport = Arc::new(CountingTransport(Arc::new(AtomicUsize::new(0))));
        let chat = Arc::new(ChatService::new_for_test(
            db.clone(),
            settings.clone(),
            transport.clone(),
            root.as_path(),
        ));
        Self {
            root,
            _owner: None,
            db,
            settings,
            transport,
            chat,
        }
    }
    fn reopen_chat(&self) -> Arc<ChatService> {
        let db = Arc::new(Database::open(self.root.as_path().join("state.sqlite")).unwrap());
        Arc::new(ChatService::new_for_test(
            db,
            self.settings.clone(),
            self.transport.clone(),
            self.root.as_path(),
        ))
    }
}

#[cfg(windows)]
pub(super) struct Restore(pub(super) std::path::PathBuf);
#[cfg(windows)]
impl Drop for Restore {
    fn drop(&mut self) {
        let _ = set_readonly(&self.0, false);
    }
}
#[cfg(windows)]
pub(super) fn set_readonly(path: &Path, value: bool) -> std::io::Result<()> {
    let mut permissions = std::fs::metadata(path)?.permissions();
    permissions.set_readonly(value);
    std::fs::set_permissions(path, permissions)
}

#[cfg(windows)]
#[tokio::test]
async fn h96_actual_kernel_delivery_is_not_repeated_after_bookkeeping_failure_and_reopen() {
    for recurring in [false, true] {
        let fixture = Fixture::new().await;
        let scheduler = CronScheduler::for_workspace(fixture.root.as_path());
        let now = time::macros::datetime!(2026-11-04 12:00:00);
        let at = local_to_epoch_ms(now);
        scheduler
            .store()
            .add(
                "* * * * *".into(),
                "H96 model-only synthetic prompt".into(),
                recurring,
                at - 120_000,
            )
            .unwrap();
        let path = scheduler.store().path().to_owned();
        let _restore = Restore(path.clone());
        let mut admitted = None;
        let mut run_id = String::new();
        let failed = scheduler.poll(now, |task, occurrence| {
            run_id.clone_from(&occurrence.run_id);
            let result = fixture.chat.admit_scheduled(task, occurrence)?;
            admitted = result.1;
            set_readonly(&path, true).unwrap();
            Ok(result.0)
        });
        assert!(failed.is_err());
        let origin = RunStore::new(&fixture.db)
            .scheduled_origin(&run_id)
            .unwrap()
            .unwrap();
        assert_eq!(origin.accepted_at_ms, at);
        fixture
            .chat
            .run_prepared(
                admitted.take().unwrap(),
                "H96 model-only synthetic prompt",
                |_| {},
                |_| {},
            )
            .await
            .unwrap();
        assert_eq!(fixture.transport.0.load(Ordering::SeqCst), 1);
        set_readonly(&path, false).unwrap();
        let reopened = CronScheduler::for_workspace(fixture.root.as_path());
        let chat = fixture.reopen_chat();
        reopened
            .poll(now, |task, occurrence| {
                let (receipt, prepared) = chat.admit_scheduled(task, occurrence)?;
                assert!(
                    prepared.is_none(),
                    "cold service cannot execute admitted occurrence again"
                );
                assert_eq!(occurrence.run_id, run_id);
                Ok(receipt)
            })
            .unwrap();
        assert_eq!(fixture.transport.0.load(Ordering::SeqCst), 1);
        let events = RunStore::new(&fixture.db)
            .events_after(&run_id, None)
            .unwrap();
        assert_eq!(
            events
                .iter()
                .filter(|event| event.event_type == "run_accepted")
                .count(),
            1
        );
        assert_eq!(
            events
                .iter()
                .filter(|event| event.event_type == "schedule.accepted")
                .count(),
            1
        );
        assert_eq!(
            events
                .iter()
                .filter(|event| event.event_type == "run_terminal")
                .count(),
            1
        );
        assert!(!events
            .iter()
            .filter(|event| event.event_type == "schedule.accepted")
            .any(|event| event.data.to_string().contains("synthetic prompt")));
        if recurring {
            assert_eq!(reopened.store().read().unwrap()[0].last_fired_at, Some(at));
            let mut next = None;
            reopened
                .poll(now + time::Duration::minutes(1), |task, occurrence| {
                    assert_ne!(occurrence.run_id, run_id);
                    let (receipt, prepared) = chat.admit_scheduled(task, occurrence)?;
                    next = prepared.map(|prepared| (prepared, task.prompt.clone()));
                    Ok(receipt)
                })
                .unwrap();
            let (prepared, prompt) = next.unwrap();
            chat.run_prepared(prepared, &prompt, |_| {}, |_| {})
                .await
                .unwrap();
            assert_eq!(fixture.transport.0.load(Ordering::SeqCst), 2);
        } else {
            assert!(reopened.store().read().unwrap().is_empty());
        }
    }
}

#[tokio::test]
async fn h96_failed_admission_remains_due_and_does_not_publish_a_run_or_call_the_model() {
    let fixture = Fixture::new().await;
    let scheduler = CronScheduler::for_workspace(fixture.root.as_path());
    let now = time::macros::datetime!(2026-11-04 12:00:00);
    scheduler
        .store()
        .add(
            "* * * * *".into(),
            "H96 admission rollback".into(),
            false,
            local_to_epoch_ms(now) - 120_000,
        )
        .unwrap();
    fixture.db.with_conn(|connection| connection.execute_batch("CREATE TRIGGER h96_fail BEFORE INSERT ON run_events WHEN NEW.event_type='schedule.accepted' BEGIN SELECT RAISE(ABORT, 'H96 synthetic admission failure'); END;")
        .map_err(|error| CoreError::Persistence(error.to_string()))).unwrap();
    let mut run = String::new();
    assert!(scheduler
        .poll(now, |task, occurrence| {
            run.clone_from(&occurrence.run_id);
            fixture
                .chat
                .admit_scheduled(task, occurrence)
                .map(|(receipt, _)| receipt)
        })
        .is_err());
    assert!(RunStore::new(&fixture.db).get(&run).unwrap().is_none());
    assert!(RunStore::new(&fixture.db)
        .events_after(&run, None)
        .unwrap()
        .is_empty());
    assert_eq!(fixture.transport.0.load(Ordering::SeqCst), 0);
    assert_eq!(scheduler.store().read().unwrap().len(), 1);
    fixture
        .db
        .with_conn(|connection| {
            connection
                .execute_batch("DROP TRIGGER h96_fail")
                .map_err(|error| CoreError::Persistence(error.to_string()))
        })
        .unwrap();
    let mut prepared = None;
    scheduler
        .poll(now, |task, occurrence| {
            assert_eq!(occurrence.run_id, run);
            let (receipt, fresh) = fixture.chat.admit_scheduled(task, occurrence)?;
            prepared = fresh;
            Ok(receipt)
        })
        .unwrap();
    fixture
        .chat
        .run_prepared(prepared.unwrap(), "H96 admission rollback", |_| {}, |_| {})
        .await
        .unwrap();
    assert_eq!(fixture.transport.0.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn automation_execution_is_strict_and_survives_store_edits() {
    let fixture = Fixture::new().await;
    let cron = CronService::new(&fixture.root, fixture.chat.clone());
    let execution = serde_json::json!({"readOnly":true,"reuseSession":true});
    let mut task = cron
        .create_automation("* * * * *".into(), "test".into(), true)
        .unwrap();
    let mut value = serde_json::to_value(&task).unwrap();
    value["automation"]["execution"] = execution.clone();
    task = serde_json::from_value(value.clone()).unwrap();
    let view = serde_json::to_value(ScheduledTaskView::from_task(&task)).unwrap();
    assert_eq!(view["execution"]["readOnly"], true);
    assert_eq!(view["execution"]["reuseSession"], true);
    value["automation"]["execution"]["permissionProfile"] = "full_access".into();
    assert!(serde_json::from_value::<deepagent_runtime::schedule::ScheduledTask>(value).is_err());
}

#[tokio::test]
async fn task_pages_omit_details_and_search_unloaded_rows() {
    let fixture = Fixture::new().await;
    let cron = CronService::new(&fixture.root, fixture.chat.clone());
    let base = cron
        .create_automation("* * * * *".into(), "fixture".into(), true)
        .unwrap();
    let tasks: Vec<_> = (0..65)
        .map(|i| {
            let mut t = base.clone();
            t.id = format!("row-{i}");
            t.created_at -= i;
            t.prompt = format!("fixture\nbody-{i}");
            t.automation.as_mut().unwrap().pinned = i == 63;
            t
        })
        .collect();
    cron.scheduler.store().write(&tasks).unwrap();
    let page = cron.page("", 0, 0).unwrap();
    assert_eq!(page.rows.len(), 30);
    assert!(page.more);
    let row = serde_json::to_value(&page.rows[0]).unwrap();
    assert_eq!(row["id"], "row-63");
    assert!(row.get("prompt").is_none() && row.get("execution").is_none());
    let last = cron.page("", 0, 60).unwrap();
    assert!(!last.more);
    assert_eq!(last.rows.len(), 5);
    assert_eq!(cron.page("BODY-64", 0, 0).unwrap().rows.len(), 1);
    assert_eq!(
        cron.task_detail("row-64").unwrap().unwrap().prompt,
        "fixture\nbody-64"
    );
}

#[tokio::test]
async fn management_survives_reopen_and_checks_revisions() {
    let fixture = Fixture::new().await;
    let cron = CronService::new(&fixture.root, fixture.chat.clone());
    let task = cron
        .create_configured(
            "* * * * *".into(),
            "original".into(),
            true,
            crate::AutomationExecution {
                read_only: true,
                reuse_session: true,
                ..Default::default()
            },
        )
        .unwrap();
    let id = &task.id;
    let pinned = cron.set_pinned(id, 1, true).unwrap();
    assert!(pinned.pinned);
    assert!(cron.set_archived(id, 1, true).is_err());
    let archived = cron.set_archived(id, 2, true).unwrap();
    assert!(archived.archived && archived.paused && archived.next_run_at.is_none());
    let reopened = CronService::new(&fixture.root, fixture.chat.clone());
    let original = reopened.list_views().unwrap().remove(0);
    assert_eq!(archived, original);
    assert!(reopened.set_enabled(id, 3, true).is_err());
    assert!(reopened
        .run_now(id, &uuid::Uuid::new_v4().to_string())
        .unwrap_err()
        .to_string()
        .contains("取消归档"));
    assert!(reopened.fork_task(id, 2).is_err());
    let copy = reopened.fork_task(id, 3).unwrap();
    assert_ne!(&copy.id, id);
    assert_eq!(copy.execution, original.execution);
    assert!(copy.paused && !copy.archived && !copy.pinned && copy.last_run.is_none());
    assert!(reopened.delete_versioned(id, 2).is_err());
    let restored = reopened.set_archived(id, 3, false).unwrap();
    assert!(!restored.archived && restored.paused);
    assert_eq!(reopened.delete_versioned(&copy.id, 1).unwrap(), 1);
}

#[tokio::test]
async fn paused_automation_manual_retry_is_idempotent_and_does_not_resume() {
    let fixture = Fixture::new().await;
    let cron = Arc::new(CronService::new(&fixture.root, fixture.chat.clone()));
    let task = cron
        .create_automation("* * * * *".into(), "test".into(), true)
        .unwrap();
    let paused = cron.set_enabled(&task.id, 1, false).unwrap();
    assert!(cron.set_enabled(&task.id, 1, true).is_err());
    assert_eq!(paused.next_run_at, None);
    let shutdown = CancellationToken::new();
    let worker = tokio::spawn(cron.clone().run_tick_loop(shutdown.clone()));
    tokio::task::yield_now().await;
    let request = uuid::Uuid::new_v4().to_string();
    let run = cron.run_now(&task.id, &request).unwrap();
    assert_eq!(run.run_id, cron.run_now(&task.id, &request).unwrap().run_id);
    tokio::time::timeout(Duration::from_secs(10), async {
        while !cron.list_views().unwrap()[0]
            .last_run
            .as_ref()
            .unwrap()
            .finished
        {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    let latest = cron.list_views().unwrap().remove(0);
    assert!(latest.paused);
    assert_eq!(latest.last_run.unwrap().session_id, run.session_id);
    assert_eq!(fixture.transport.0.load(Ordering::SeqCst), 1);
    shutdown.cancel();
    worker.await.unwrap().unwrap();
}

#[tokio::test]
async fn h96_real_tick_dispatch_executes_the_same_accepted_run_once() {
    let fixture = Fixture::new().await;
    let cron = Arc::new(CronService::new(
        fixture.root.as_path(),
        fixture.chat.clone(),
    ));
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    cron.scheduler
        .store()
        .add(
            "* * * * *".into(),
            "H96 actual tick".into(),
            false,
            now - 120_000,
        )
        .unwrap();
    let shutdown = CancellationToken::new();
    let owner = cron.clone();
    let stop = shutdown.clone();
    let worker = tokio::spawn(async move { owner.run_tick_loop(stop).await });
    let result = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let complete = fixture
                .db
                .with_conn(|connection| {
                    connection
                        .query_row(
                            "SELECT count(*) FROM runs WHERE finished_at IS NOT NULL",
                            [],
                            |row| row.get::<_, usize>(0),
                        )
                        .map_err(|error| CoreError::Persistence(error.to_string()))
                })
                .unwrap();
            if complete == 1 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await;
    shutdown.cancel();
    worker.await.unwrap().unwrap();
    result.unwrap();
    assert_eq!(fixture.transport.0.load(Ordering::SeqCst), 1);
    assert!(cron.list().await.unwrap().is_empty());
}
