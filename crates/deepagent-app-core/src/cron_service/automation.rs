use super::*;
use deepagent_core::error::CoreError;
use deepagent_persistence::run_store::RunRecord;
use deepagent_runtime::schedule::{store::AutomationSettings, ScheduledOccurrence, ScheduledTask};

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduledPage {
    pub rows: Vec<ScheduledSummary>,
    pub more: bool,
    pub recent: Vec<ScheduledTitle>,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduledTitle {
    pub id: String,
    pub title: String,
    pub created_at: i64,
}

impl From<&ScheduledTask> for ScheduledTitle {
    fn from(task: &ScheduledTask) -> Self {
        let title = task
            .automation
            .as_ref()
            .and_then(|a| a.title.clone())
            .unwrap_or_else(|| {
                task.prompt
                    .trim()
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .chars()
                    .take(48)
                    .collect()
            });
        Self {
            id: task.id.clone(),
            title,
            created_at: task.created_at,
        }
    }
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduledSummary {
    #[serde(flatten)]
    pub title: ScheduledTitle,
    pub revision: u64,
    pub pinned: bool,
    pub paused: bool,
    pub archived: bool,
    pub exhausted: bool,
    pub cron: String,
    pub recurring: bool,
    pub next_run_at: Option<i64>,
    pub last_run: Option<ScheduledRunView>,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduledRunEntry {
    #[serde(flatten)]
    pub run: ScheduledRunView,
    pub accepted_at: i64,
    pub manual: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduledRunView {
    pub run_id: String,
    pub session_id: String,
    pub state: String,
    pub finished: bool,
}

impl From<RunRecord> for ScheduledRunView {
    fn from(r: RunRecord) -> Self {
        Self {
            run_id: r.id,
            session_id: r.session_id,
            state: r.terminal_kind.unwrap_or(r.state),
            finished: r.finished_at.is_some(),
        }
    }
}

fn now_ms() -> i64 {
    (time::OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000) as i64
}

impl CronService {
    pub fn task_detail(&self, id: &str) -> Result<Option<ScheduledTaskView>> {
        let tasks = self.scheduler.store().snapshot()?;
        let Some(task) = tasks.iter().find(|t| t.id == id) else {
            return Ok(None);
        };
        let mut view = ScheduledTaskView::from_task(task);
        view.last_run = RunStore::new(&self.chat.database())
            .scheduled_history(id, None, 1)?
            .pop()
            .map(|(run, _)| run.into());
        Ok(Some(view))
    }

    pub fn page(&self, query: &str, filter: u8, offset: usize) -> Result<ScheduledPage> {
        let tasks = self.scheduler.store().snapshot()?;
        let query = query.trim().to_lowercase();
        let mut recent = Vec::new();
        let mut matches = Vec::new();
        for task in tasks.iter() {
            let settings = task.automation.as_ref();
            let group = match settings {
                Some(a) if a.archived => 3,
                Some(a) if a.exhausted => 4,
                Some(a) if a.paused => 2,
                _ => 1,
            };
            if group != 3 && offset == 0 {
                recent.push(task);
            }
            if !(if filter == 0 {
                group != 3
            } else {
                filter == group
            }) {
                continue;
            }
            if !query.is_empty()
                && !task.prompt.to_lowercase().contains(&query)
                && !settings
                    .and_then(|a| a.title.as_ref())
                    .is_some_and(|s| s.to_lowercase().contains(&query))
            {
                continue;
            }
            matches.push((
                group,
                !settings.is_some_and(|s| s.pinned),
                std::cmp::Reverse(task.created_at),
                task,
            ));
        }
        recent.sort_by_key(|t| std::cmp::Reverse(t.created_at));
        matches.sort_by_key(|(group, pin, time, _)| (*group, *pin, *time));
        let more = matches.len() > offset.saturating_add(30);
        let mut runs = RunStore::new(&self.chat.database()).latest_scheduled()?;
        let rows = matches
            .into_iter()
            .skip(offset)
            .take(30)
            .map(|(_, _, _, task)| {
                let view = ScheduledTaskView::from_task(task);
                ScheduledSummary {
                    title: task.into(),
                    revision: view.revision,
                    pinned: view.pinned,
                    paused: view.paused,
                    archived: view.archived,
                    exhausted: view.exhausted,
                    cron: view.cron,
                    recurring: view.recurring,
                    next_run_at: view.next_run_at,
                    last_run: runs.remove(&task.id).map(Into::into),
                }
            })
            .collect();
        Ok(ScheduledPage {
            rows,
            more,
            recent: recent.into_iter().take(5).map(Into::into).collect(),
        })
    }

    pub fn run_view(&self, id: &str, run_id: &str) -> Result<ScheduledRunView> {
        let db = self.chat.database();
        let store = RunStore::new(&db);
        if !store
            .scheduled_origin(run_id)?
            .is_some_and(|origin| origin.task_id == id)
        {
            return Err(CoreError::invalid("找不到该任务的执行记录"));
        }
        store
            .get(run_id)?
            .map(Into::into)
            .ok_or_else(|| CoreError::invalid("执行记录已移除"))
    }

    pub fn delete_versioned(&self, id: &str, revision: u64) -> Result<usize> {
        let count = self.scheduler.store().remove_versioned(id, revision)?;
        (self.changed)();
        Ok(count)
    }

    pub fn fork_task(&self, id: &str, revision: u64) -> Result<ScheduledTaskView> {
        let task = self.scheduler.store().fork(id, revision, now_ms())?;
        (self.changed)();
        Ok(ScheduledTaskView::from_task(&task))
    }

    pub fn set_archived(
        &self,
        id: &str,
        revision: u64,
        archived: bool,
    ) -> Result<ScheduledTaskView> {
        let task = self.scheduler.store().edit(id, revision, |task| {
            let settings = task.automation.as_mut().unwrap();
            settings.archived = archived;
            settings.paused = true;
            Ok(())
        })?;
        (self.changed)();
        Ok(ScheduledTaskView::from_task(&task))
    }

    pub fn set_pinned(&self, id: &str, revision: u64, pinned: bool) -> Result<ScheduledTaskView> {
        let task = self.scheduler.store().edit(id, revision, |task| {
            task.automation.as_mut().unwrap().pinned = pinned;
            Ok(())
        })?;
        (self.changed)();
        Ok(ScheduledTaskView::from_task(&task))
    }

    pub fn output_files(&self, id: &str, run_id: &str) -> Result<Vec<String>> {
        let run = self.run_view(id, run_id)?;
        self.chat.scheduled_files(&run.session_id, run_id)
    }

    pub fn history(&self, id: &str, before: Option<&str>) -> Result<Vec<ScheduledRunEntry>> {
        if !self.read_tasks()?.iter().any(|task| task.id == id) {
            return Err(CoreError::invalid("任务不存在"));
        }
        let rows = RunStore::new(&self.chat.database()).scheduled_history(id, before, 21)?;
        Ok(rows
            .into_iter()
            .map(|(run, origin)| ScheduledRunEntry {
                run: run.into(),
                accepted_at: origin.accepted_at_ms,
                manual: origin.scheduled_for == "manual",
            })
            .collect())
    }

    pub fn list_views(&self) -> Result<Vec<ScheduledTaskView>> {
        let tasks = self.read_tasks()?;
        if tasks.is_empty() {
            return Ok(Vec::new());
        }
        let mut runs = RunStore::new(&self.chat.database()).latest_scheduled()?;
        Ok(tasks
            .iter()
            .map(|task| {
                let mut view = ScheduledTaskView::from_task(task);
                view.last_run = runs.remove(&task.id).map(Into::into);
                view
            })
            .collect())
    }

    pub fn create_automation(
        &self,
        cron: String,
        prompt: String,
        recurring: bool,
    ) -> Result<ScheduledTask> {
        self.create_configured(cron, prompt, recurring, Default::default())
    }

    pub(crate) fn create_configured(
        &self,
        cron: String,
        prompt: String,
        recurring: bool,
        execution: crate::AutomationExecution,
    ) -> Result<ScheduledTask> {
        self.chat.scheduled_overrides(&execution)?;
        self.chat.scheduled_context(&execution, "")?;
        if prompt.trim().is_empty() {
            return Err(CoreError::invalid("请输入任务说明"));
        }
        let task = self.scheduler.store().insert(
            cron,
            prompt,
            recurring,
            now_ms(),
            Some(AutomationSettings {
                revision: 1,
                execution,
                ..Default::default()
            }),
        )?;
        (self.changed)();
        Ok(task)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_task(
        &self,
        id: &str,
        revision: u64,
        cron: String,
        prompt: String,
        recurring: bool,
        title: Option<String>,
        execution: Option<crate::AutomationExecution>,
    ) -> Result<ScheduledTaskView> {
        if let Some(config) = &execution {
            self.chat.scheduled_overrides(config)?;
            self.chat.scheduled_context(config, "")?;
        }
        let task = self.scheduler.store().edit(id, revision, |task| {
            let settings = task.automation.as_mut().unwrap();
            if let Some(config) = execution {
                settings.execution = config;
            }
            if task.cron != cron.trim() || task.recurring.unwrap_or(false) != recurring {
                settings.resume_at = Some(now_ms());
                settings.exhausted = false;
            }
            settings.title = title.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
            task.cron = cron.trim().to_owned();
            task.prompt = prompt.trim().to_owned();
            task.recurring = recurring.then_some(true);
            Ok(())
        })?;
        (self.changed)();
        Ok(ScheduledTaskView::from_task(&task))
    }

    pub fn set_enabled(&self, id: &str, revision: u64, enabled: bool) -> Result<ScheduledTaskView> {
        let task = self.scheduler.store().edit(id, revision, |task| {
            let settings = task.automation.as_mut().unwrap();
            if settings.archived {
                return Err(CoreError::invalid("请先取消归档"));
            }
            if settings.exhausted {
                return Err(CoreError::invalid("单次计划已结束"));
            }
            if enabled && settings.paused {
                settings.resume_at = Some(now_ms());
            }
            settings.paused = !enabled;
            Ok(())
        })?;
        (self.changed)();
        Ok(ScheduledTaskView::from_task(&task))
    }

    pub fn run_now(&self, id: &str, request_id: &str) -> Result<ScheduledRunView> {
        let request =
            uuid::Uuid::parse_str(request_id).map_err(|_| CoreError::invalid("无效请求 ID"))?;
        self.scheduler.store().with_task(id, |task| {
            let run_id = format!("manual-{request}");
            let db = self.chat.database();
            let store = RunStore::new(&db);
            if let Some(origin) = store.scheduled_origin(&run_id)? {
                if origin.task_id != id {
                    return Err(CoreError::invalid("请求 ID 冲突"));
                }
            } else {
                if task.automation.as_ref().is_some_and(|s| s.archived) {
                    return Err(CoreError::invalid("请先取消归档"));
                }
                let owner = self.owner.lock().unwrap_or_else(|p| p.into_inner());
                let owned = owner
                    .upgrade()
                    .ok_or_else(|| CoreError::other("调度器已停止"))?;
                let occurrence = ScheduledOccurrence {
                    run_id: run_id.clone(),
                    scheduled_for: "manual".into(),
                    schedule_anchor_ms: task.schedule_anchor_ms(),
                    polled_at_ms: now_ms().max(task.schedule_anchor_ms().saturating_add(1)),
                };
                self.dispatch(task, &occurrence, &owned)?
                    .ok_or_else(|| CoreError::other("任务正在执行中"))?;
            }
            store
                .get(&run_id)?
                .map(Into::into)
                .ok_or_else(|| CoreError::other("未找到运行记录"))
        })
    }
}
