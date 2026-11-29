//! Same CronService and schedule file as Tauri. The host owns lifecycle only;
//! admission, duplicate-fire locks, approvals and cancellation remain in AppCore.
use super::{Result, Services};
use deepagent_app_core::{ChatService, CronService, ScheduledTaskView};
use std::{
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio_util::sync::CancellationToken;

pub fn list(s: &Services) -> Result<Vec<ScheduledTaskView>> {
    s.chat.list_scheduled_tasks().map_err(|e| e.to_string())
}
pub fn create(
    s: &Services,
    cron: String,
    prompt: String,
    recurring: bool,
) -> Result<ScheduledTaskView> {
    s.chat
        .create_scheduled_task(cron, prompt, recurring)
        .map_err(|e| e.to_string())
}
pub fn delete(s: &Services, id: &str) -> Result<usize> {
    s.chat.delete_scheduled_task(id).map_err(|e| e.to_string())
}
pub struct Lifecycle {
    stop: CancellationToken,
    worker: Mutex<Worker>,
}
enum Worker {
    Dormant,
    Running(tokio::task::JoinHandle<Result<()>>),
    Finished(Result<()>),
}
impl Lifecycle {
    pub fn attach(
        chat: Arc<ChatService>,
        root: &Path,
        rt: &tokio::runtime::Runtime,
        start: bool,
    ) -> (Arc<ChatService>, Self) {
        // Matches Tauri's with_cron attachment; one store and executor, no new
        // scheduler implementation or alternate on-disk document.
        let cron = Arc::new(CronService::new(root, chat.clone()));
        let inner = Arc::try_unwrap(chat).unwrap_or_else(|chat| (*chat).clone());
        let chat = Arc::new(inner.with_cron(cron.clone()));
        let stop = CancellationToken::new();
        let worker = if start {
            let shutdown = stop.clone();
            Worker::Running(rt.spawn(async move {
                cron.run_tick_loop(shutdown).await.map_err(|e| {
                    eprintln!("native automation scheduler failed: {e}");
                    e.to_string()
                })
            }))
        } else {
            Worker::Dormant
        };
        (
            chat,
            Self {
                stop,
                worker: Mutex::new(worker),
            },
        )
    }
    pub fn shutdown(&self, rt: &tokio::runtime::Runtime) -> Result<()> {
        self.stop.cancel();
        let mut state = self.worker.lock().map_err(|e| e.to_string())?;
        let worker = match &mut *state {
            Worker::Dormant => return Ok(()),
            Worker::Finished(result) => return result.clone(),
            Worker::Running(worker) => worker,
        };
        // GPUI only awaits quit futures for 200ms. This synchronous quit hook
        // waits for the shared kernel's 10s drain before returning that future,
        // just as Tauri's synchronous ExitRequested owner does (11s budget).
        let result = rt.block_on(async {
            tokio::time::timeout(Duration::from_secs(11), worker)
                .await
                .map_err(|_| "自动化退出等待超过11秒，运行终态尚未确认".to_owned())?
                .map_err(|e| format!("自动化调度任务退出失败：{e}"))?
        });
        *state = Worker::Finished(result.clone());
        result
    }
}
impl Drop for Lifecycle {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    #[test]
    fn task_crud_shares_chat_store_and_invalid_input_preserves_disk() {
        let s = Services::open().unwrap();
        assert!(list(&s).unwrap().is_empty());
        let task = create(
            &s,
            "0 9 * * 1-5".into(),
            "  独立执行的测试提示  ".into(),
            false,
        )
        .unwrap();
        assert_eq!(task.prompt, "独立执行的测试提示");
        assert!(!task.recurring);
        assert!(task.next_run_at.is_some());
        let path = s.db.data_root().join(".deepagent/scheduled-tasks.json");
        let before = fs::read(&path).unwrap();
        for (cron, prompt) in [("bad", "任务"), ("0 9 * * *", " "), ("", "任务")] {
            assert!(create(&s, cron.into(), prompt.into(), true).is_err());
            assert_eq!(fs::read(&path).unwrap(), before);
        }
        assert_eq!(s.chat.list_scheduled_tasks().unwrap(), list(&s).unwrap());
        assert_eq!(delete(&s, &task.id).unwrap(), 1);
        assert_eq!(delete(&s, &task.id).unwrap(), 0);
        assert!(list(&s).unwrap().is_empty());
        assert!(path.is_file());
        fs::write(&path, "{corrupt").unwrap();
        assert!(list(&s).is_err());
        assert!(create(&s, "0 9 * * *".into(), "任务".into(), true).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "{corrupt");
    }
    #[test]
    fn lifecycle_shutdown_retains_failure_and_cancels_without_fabricating_success() {
        let rt = tokio::runtime::Runtime::new().unwrap();
        let lifecycle = Lifecycle {
            stop: CancellationToken::new(),
            worker: Mutex::new(Worker::Running(
                rt.spawn(async { Err("fixture drain failed".into()) }),
            )),
        };
        assert_eq!(lifecycle.shutdown(&rt).unwrap_err(), "fixture drain failed");
        assert!(lifecycle.stop.is_cancelled());
        assert_eq!(lifecycle.shutdown(&rt).unwrap_err(), "fixture drain failed");
    }
    #[test]
    fn real_idle_loop_can_start_and_drain_on_native_exit() {
        let s = Services::open().unwrap();
        let root = tempfile::tempdir().unwrap();
        let (_chat, lifecycle) =
            Lifecycle::attach(s.chat.clone(), root.path(), &s.async_runtime, true);
        lifecycle.shutdown(&s.async_runtime).unwrap();
        lifecycle.shutdown(&s.async_runtime).unwrap();
        assert!(lifecycle.stop.is_cancelled());
        assert!(s.chat.list_scheduled_tasks().unwrap().is_empty());
    }
}
