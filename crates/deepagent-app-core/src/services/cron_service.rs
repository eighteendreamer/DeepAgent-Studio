//! Scheduled-prompt runtime (D2): CronBackend impl + tick-loop launcher.
//!
//! The backend owns the store and provides the fire→run bridge, spawning each
//! fired prompt through the normal prepared ChatService admission/executor.

use std::path::Path;
use std::sync::Arc;

use async_trait::async_trait;
use tokio_util::sync::CancellationToken;

use deepagent_builtins::{CronBackend, CronTaskSummary};
use deepagent_core::error::Result;
use deepagent_runtime::schedule::{scheduler::run_bounded_loop, CronScheduler};

use crate::chat_service::ChatService;
use deepagent_persistence::run_store::RunStore;
use std::sync::{Mutex, Weak};
#[path = "cron_service/automation.rs"]
mod automation;
pub use automation::{ScheduledPage, ScheduledRunEntry, ScheduledRunView};

#[path = "cron_service/owned_runs.rs"]
mod owned_runs;

#[cfg(test)]
#[path = "cron_service/shutdown_tests.rs"]
mod shutdown_tests;

type CronFinishedCallback = Arc<dyn Fn(&str, &str, &str) + Send + Sync>;

/// Production backend: file-backed store + fire→run via ChatService.
pub struct CronService {
    finished: CronFinishedCallback,
    wake: Arc<dyn Fn() + Send + Sync>,
    changed: Arc<dyn Fn() + Send + Sync>,
    scheduler: CronScheduler,
    chat: Arc<ChatService>,
    owner: Mutex<Weak<owned_runs::OwnedRuns>>,
}

impl CronService {
    pub fn new(workspace: &Path, chat: Arc<ChatService>) -> Self {
        Self {
            finished: Arc::new(|_, _, _| {}),
            wake: Arc::new(|| {}),
            changed: Arc::new(|| {}),
            scheduler: CronScheduler::for_workspace(workspace),
            chat,
            owner: Mutex::default(),
        }
    }

    /// Wake durable event readers on progress; only invalidate lists at run boundaries.
    pub fn with_run_notifications(
        mut self,
        wake: impl Fn() + Send + Sync + 'static,
        changed: impl Fn() + Send + Sync + 'static,
        finished: impl Fn(&str, &str, &str) + Send + Sync + 'static,
    ) -> Self {
        self.wake = Arc::new(wake);
        self.changed = Arc::new(changed);
        self.finished = Arc::new(finished);
        self
    }

    /// Launch the tick loop. Sessions are fresh unless opted into reuse. The loop runs
    /// until `shutdown` fires or an unrecoverable schedule read error occurs.
    pub async fn run_tick_loop(self: Arc<Self>, shutdown: CancellationToken) -> Result<()> {
        let tick = std::time::Duration::from_secs(5);
        let clock = || {
            let offset = time::OffsetDateTime::now_local()
                .map(|local| local.offset())
                .unwrap_or(time::UtcOffset::UTC);
            let local = time::OffsetDateTime::now_utc().to_offset(offset);
            time::PrimitiveDateTime::new(local.date(), local.time())
        };

        let owned = Arc::new(owned_runs::OwnedRuns::new(self.chat.clone()));
        *self.owner.lock().unwrap_or_else(|p| p.into_inner()) = Arc::downgrade(&owned);
        let result = run_bounded_loop(
            self.scheduler.clone(),
            tick,
            clock,
            |task, occurrence| self.dispatch(task, occurrence, &owned),
            || owned.has_capacity(),
            shutdown,
        )
        .await;
        *self.owner.lock().unwrap_or_else(|p| p.into_inner()) = Weak::new();
        let drained = owned.drain().await;
        match (result, drained) {
            (Ok(()), drained) => drained,
            (Err(error), Ok(())) => Err(error),
            (Err(error), Err(cleanup)) => Err(deepagent_core::CoreError::other(format!(
                "schedule polling failed: {error}; shutdown failed: {cleanup}"
            ))),
        }
    }

    fn dispatch(
        &self,
        task: &deepagent_runtime::schedule::ScheduledTask,
        occurrence: &deepagent_runtime::schedule::ScheduledOccurrence,
        owned: &owned_runs::OwnedRuns,
    ) -> Result<Option<deepagent_runtime::schedule::DispatchReceipt>> {
        let db = self.chat.database();
        let store = RunStore::new(&db);
        if store.has_other_scheduled_run(&task.id, &occurrence.run_id)? {
            tracing::info!(task_id = %task.id, "schedule already running");
            return Ok(None);
        }
        use deepagent_runtime::schedule::store::AutomationNotification;
        let mut task = task.clone();
        let mut policy = AutomationNotification::default();
        if let Some(settings) = &task.automation {
            policy = settings.execution.notification;
            if (!settings.execution.sources.is_empty() || !settings.execution.outputs.is_empty())
                && store.scheduled_origin(&occurrence.run_id)?.is_none()
            {
                self.chat.validate_scheduled_project(&settings.execution)?;
                task.prompt.push_str(
                    &self
                        .chat
                        .scheduled_context(&settings.execution, &occurrence.run_id)?,
                );
            }
        }
        let (receipt, prepared) = self.chat.admit_scheduled(&task, occurrence)?;
        let Some(prepared) = prepared else {
            return Ok(Some(receipt));
        };
        let chat = self.chat.clone();
        let prompt = task.prompt.clone();
        let task_id = task.id.clone();
        let run_id = occurrence.run_id.clone();
        let pending = chat.pending_approvals();
        let approval_task_id = task_id.clone();
        let wake = self.wake.clone();
        let changed = self.changed.clone();
        let finished = self.finished.clone();
        owned.spawn(run_id.clone(), async move {
            changed();
            tracing::info!(task_id = %task_id, run_id = %run_id, "executing admitted scheduled task");
            let result = chat.run_prepared(prepared, &prompt, move |_| wake(), move |approval| {
                let resolved = pending.resolve_approved(&approval.call_id, false);
                tracing::info!(task_id = %approval_task_id, call_id = %approval.call_id, resolved,
                    "denied approval for unattended scheduled run");
            }).await;
            changed();
            if policy != AutomationNotification::Never {
                match RunStore::new(&db).get(&run_id) {
                    Ok(Some(row)) if row.finished_at.is_some() => {
                        match row.terminal_kind.as_deref().unwrap_or(&row.state) {
                            "failed" => finished(&task_id, &run_id, "failed"),
                            "interrupted" if policy != AutomationNotification::Failures =>
                                finished(&task_id, &run_id, "interrupted"),
                            "succeeded" | "completed" if policy == AutomationNotification::Always =>
                                finished(&task_id, &run_id, "completed"),
                            _ => {}
                        }
                    }
                    Err(error) => tracing::warn!(%run_id, %error, "scheduled result unavailable"),
                    _ => {}
                }
            }
            if let Err(error) = result {
                tracing::warn!(task_id = %task_id, run_id = %run_id, %error, "scheduled task run failed");
            }
        });
        Ok(Some(receipt))
    }
}

#[async_trait]
impl CronBackend for CronService {
    async fn create(&self, cron: String, prompt: String, recurring: bool) -> Result<String> {
        Ok(self.create_task(cron, prompt, recurring)?.id)
    }

    async fn delete(&self, ids: Vec<String>) -> Result<usize> {
        self.delete_tasks(&ids)
    }

    async fn list(&self) -> Result<Vec<CronTaskSummary>> {
        Ok(self
            .read_tasks()?
            .into_iter()
            .map(|task| {
                let recurring = task.is_recurring();
                CronTaskSummary {
                    id: task.id,
                    cron: task.cron,
                    prompt: task.prompt,
                    recurring,
                }
            })
            .collect())
    }
}

impl CronService {
    /// Read the same schedule document the cron tools mutate.
    pub fn read_tasks(&self) -> Result<Vec<deepagent_runtime::schedule::ScheduledTask>> {
        self.scheduler.store().read()
    }

    /// Persist one task after the shared evaluator accepts its next occurrence.
    pub fn create_task(
        &self,
        cron: String,
        prompt: String,
        recurring: bool,
    ) -> Result<deepagent_runtime::schedule::ScheduledTask> {
        let now_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as i64;
        let task = self
            .scheduler
            .store()
            .add(cron, prompt, recurring, now_ms)?;
        (self.changed)();
        Ok(task)
    }

    /// Remove tasks by id. Unknown ids are a no-op and return how many matched.
    pub fn delete_tasks(&self, ids: &[String]) -> Result<usize> {
        let count = self.scheduler.store().remove(ids)?;
        if count > 0 {
            (self.changed)();
        }
        Ok(count)
    }
}

/// Desktop projection of one persisted schedule. `next_run_at` uses the same
/// evaluator as creation and polling.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduledTaskView {
    pub archived: bool,
    pub pinned: bool,
    pub execution: crate::AutomationExecution,
    pub title: Option<String>,
    pub revision: u64,
    pub paused: bool,
    pub exhausted: bool,
    pub last_run: Option<ScheduledRunView>,
    pub id: String,
    pub cron: String,
    pub prompt: String,
    pub recurring: bool,
    pub created_at: i64,
    pub next_run_at: Option<i64>,
}

impl ScheduledTaskView {
    pub fn from_task(task: &deepagent_runtime::schedule::ScheduledTask) -> Self {
        let options = task.automation.clone().unwrap_or_default();
        let next_run_at = (!options.archived && !options.paused && !options.exhausted)
            .then(|| deepagent_runtime::schedule::next_due(task))
            .and_then(|r| r.ok())
            .map(deepagent_runtime::schedule::cron::local_to_epoch_ms);
        Self {
            title: options.title,
            execution: options.execution,
            archived: options.archived,
            pinned: options.pinned,
            revision: options.revision,
            paused: options.paused,
            exhausted: options.exhausted,
            last_run: None,
            id: task.id.clone(),
            cron: task.cron.clone(),
            prompt: task.prompt.clone(),
            recurring: task.is_recurring(),
            created_at: task.created_at,
            next_run_at,
        }
    }
}

#[cfg(test)]
#[path = "cron_store_audit.rs"]
mod store_audit;

#[cfg(test)]
#[path = "cron_calendar_audit.rs"]
mod calendar_audit;

#[cfg(test)]
#[path = "cron_service/delivery_tests.rs"]
mod delivery_tests;

#[cfg(test)]
mod audit_tests {
    use super::*;
    use crate::{ApprovalPolicy, MemorySecretStore, SettingsService};
    use deepagent_builtins::bash_tool::{CommandExecutor, CommandOutcome};
    use deepagent_models::transport::{EventSink, HttpTransport, MockTransport, TransportRequest};
    use deepagent_persistence::{run_store::RunStore, Database};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    struct NeverExecutes(Arc<AtomicUsize>);
    #[async_trait]
    impl CommandExecutor for NeverExecutes {
        async fn run(&self, _command: &str, _cwd: &str) -> Result<CommandOutcome> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Err(deepagent_core::error::CoreError::other(
                "audit command must not execute",
            ))
        }
    }

    #[tokio::test]
    async fn audit_unattended_cron_does_not_leave_an_unreachable_approval() {
        let root = tempfile::tempdir().unwrap();
        let db = Arc::new(Database::open_in_memory().unwrap());
        let settings = Arc::new(SettingsService::new(
            db.clone(),
            Arc::new(MockTransport::with_get_json(
                r#"{"data":[{"id":"deepseek-v4-flash","object":"model","owned_by":"deepseek"}]}"#,
            )),
            Arc::new(MemorySecretStore::new()),
        ));
        crate::registry_fixture::configure(&settings, "sk-audit-placeholder")
            .await
            .unwrap();
        settings
            .set_approval_policy(ApprovalPolicy::AlwaysAsk)
            .unwrap();
        let item = serde_json::json!({
            "type":"function_call", "id":"audit-cron-item", "call_id":"audit-cron-approval",
            "name":"bash", "arguments":r#"{"command":"npm install audit-no-execution"}"#
        });
        let transport = crate::test_sequence::mock([
            serde_json::json!({"type":"response.output_item.added","item":item}).to_string(),
            serde_json::json!({"type":"response.output_item.done","item":item}).to_string(),
            serde_json::json!({"type":"response.completed","response":{"id":"fixture-response","object":"response","created_at":1,"model":"deepseek-flash","output":[item],"status":"completed"}})
                .to_string(),
        ]);
        let commands = Arc::new(AtomicUsize::new(0));
        let chat = Arc::new(
            ChatService::new_for_test(db.clone(), settings, Arc::new(transport), root.path())
                .with_local_command_executor(Arc::new(NeverExecutes(commands.clone()))),
        );
        let cron = Arc::new(CronService::new(root.path(), chat.clone()));
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as i64;
        cron.scheduler
            .store()
            .add(
                "* * * * *".into(),
                "Run the audit command.".into(),
                false,
                now_ms - 120_000,
            )
            .unwrap();
        let shutdown = CancellationToken::new();
        let runner = cron.clone();
        let stop = shutdown.clone();
        let tick = tokio::spawn(async move { runner.run_tick_loop(stop).await });
        let (run_id, finished, terminal_kind): (String, bool, Option<String>) =
            tokio::time::timeout(Duration::from_secs(5), async {
                loop {
                    let observed = db
                        .with_conn(|conn| {
                            conn.query_row(
                                "SELECT id, finished_at IS NOT NULL, terminal_kind FROM runs ORDER BY created_at DESC LIMIT 1",
                                [],
                                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                            )
                            .map_err(|error| {
                                deepagent_core::error::CoreError::Persistence(error.to_string())
                            })
                        })
                        .ok();
                    if let Some((run_id, finished, terminal_kind)) = observed {
                        if finished {
                            break (run_id, finished, terminal_kind);
                        }
                    }
                tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .expect("scheduled run must reject unattended approval and reach a terminal state");
        shutdown.cancel();
        tick.await.unwrap().unwrap();
        let unreachable_pending = chat.pending_approvals().pending_count();
        let task_removed = cron.list().await.unwrap().is_empty();
        let persisted = RunStore::new(&db).get(&run_id).unwrap().unwrap();
        eprintln!("cron_task_removed={task_removed} scheduler_stopped=true pending={unreachable_pending} run_finished_before_cancel={finished} terminal_kind={terminal_kind:?} command_calls={}", commands.load(Ordering::SeqCst));
        assert_eq!(commands.load(Ordering::SeqCst), 0);
        assert_eq!(
            unreachable_pending, 0,
            "unattended work must reject approval through the live waiter"
        );
        assert!(task_removed);
        assert!(persisted.finished_at.is_some());
    }

    #[tokio::test]
    async fn audit_scheduler_shutdown_leaves_started_cron_run_active() {
        #[derive(Debug)]
        struct NotifyHangTransport {
            started: Arc<tokio::sync::Notify>,
            cancelled: Arc<tokio::sync::Notify>,
        }

        #[async_trait]
        impl HttpTransport for NotifyHangTransport {
            fn sdk_runtime(&self) -> Result<deepagent_models::sdk::SdkRuntime> {
                let started = self.started.clone();
                let cancelled = self.cancelled.clone();
                crate::sdk_http_fixture::asynchronous(
                    move |_| {
                        struct RequestGuard(Arc<tokio::sync::Notify>);
                        impl Drop for RequestGuard {
                            fn drop(&mut self) {
                                self.0.notify_one();
                            }
                        }
                        let guard = RequestGuard(cancelled.clone());
                        started.notify_one();
                        Box::pin(async move {
                            let _guard = guard;
                            std::future::pending().await
                        })
                    },
                    Default::default(),
                )
            }
            async fn stream(
                &self,
                _request: TransportRequest,
                _sink: &mut dyn EventSink,
            ) -> Result<()> {
                panic!("cron cancellation audit must use SDK HTTP")
            }
        }

        let root = tempfile::tempdir().unwrap();
        let db = Arc::new(Database::open_in_memory().unwrap());
        let settings = Arc::new(SettingsService::new(
            db.clone(),
            Arc::new(MockTransport::with_get_json(
                r#"{"data":[{"id":"deepseek-v4-flash","object":"model","owned_by":"deepseek"}]}"#,
            )),
            Arc::new(MemorySecretStore::new()),
        ));
        crate::registry_fixture::configure(&settings, "sk-audit-placeholder")
            .await
            .unwrap();

        let started = Arc::new(tokio::sync::Notify::new());
        let cancelled = Arc::new(tokio::sync::Notify::new());
        let transport = Arc::new(NotifyHangTransport {
            started: started.clone(),
            cancelled: cancelled.clone(),
        });
        let chat = Arc::new(ChatService::new_for_test(
            db.clone(),
            settings,
            transport,
            root.path(),
        ));
        let cron = Arc::new(CronService::new(root.path(), chat.clone()));
        let now_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as i64;
        cron.scheduler
            .store()
            .add(
                "* * * * *".into(),
                "Wait for the scheduled run to be cancelled.".into(),
                false,
                now_ms - 120_000,
            )
            .unwrap();

        let shutdown = CancellationToken::new();
        let runner = cron.clone();
        let stop = shutdown.clone();
        let tick = tokio::spawn(async move { runner.run_tick_loop(stop).await });
        tokio::time::timeout(Duration::from_secs(5), started.notified())
            .await
            .expect("scheduled ChatService run must reach the model transport");

        shutdown.cancel();
        tokio::time::timeout(Duration::from_secs(2), tick)
            .await
            .expect("scheduler loop should stop")
            .unwrap()
            .unwrap();

        let (run_id, finished): (String, bool) = db
            .with_conn(|conn| {
                conn.query_row(
                    "SELECT id, finished_at IS NOT NULL FROM runs ORDER BY created_at DESC LIMIT 1",
                    [],
                    |row| Ok((row.get(0)?, row.get(1)?)),
                )
                .map_err(|error| deepagent_core::error::CoreError::Persistence(error.to_string()))
            })
            .unwrap();
        let scheduler_cancelled_run =
            tokio::time::timeout(Duration::from_millis(100), cancelled.notified())
                .await
                .is_ok();
        eprintln!(
            "scheduler_returned=true run_finished={finished} model_cancel_observed={scheduler_cancelled_run}"
        );

        // Always clean up the red test before checking the desired contract.
        if !finished {
            assert!(chat.request_cancel(&run_id).unwrap().accepted);
            tokio::time::timeout(Duration::from_secs(3), async {
                while RunStore::new(&db)
                    .get(&run_id)
                    .unwrap()
                    .unwrap()
                    .finished_at
                    .is_none()
                {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .expect("red test must not leave a live scheduled run");
        }
        assert!(
            finished,
            "shutdown returned before its admitted run reached durable terminal"
        );
        assert!(
            scheduler_cancelled_run,
            "shutdown must route cancellation to its own run"
        );
        let events = RunStore::new(&db).events_after(&run_id, None).unwrap();
        assert_eq!(
            events
                .iter()
                .filter(|event| event.event_type == "run_terminal")
                .count(),
            1
        );
        assert_eq!(
            RunStore::new(&db)
                .get(&run_id)
                .unwrap()
                .unwrap()
                .terminal_kind
                .as_deref(),
            Some("cancelled")
        );
    }
}

#[cfg(all(test, windows))]
#[path = "cron_service/process_tests.rs"]
mod process_tests;
