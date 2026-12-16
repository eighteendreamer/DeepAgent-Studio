//! Scheduled-task persistence (`scheduled_tasks.json`).
//!
//! Rust counterpart to Claude Code's `cronTasks.ts`. Tasks live in a single
//! JSON file under the workspace's `.deepagent/` directory:
//!
//! ```json
//! { "tasks": [ { "id", "cron", "prompt", "createdAt", "recurring"?, "lastFiredAt"?, "permanent"? } ] }
//! ```
//!
//! Two flavors, matching CC:
//! - **One-shot** (`recurring` absent/false) — fire once, then auto-delete.
//! - **Recurring** (`recurring: true`) — fire, reschedule from now, persist
//!   until deleted via `CronDelete` or auto-expiry after 7 days.
//!
//! Missing files yield an empty projection. Invalid document shape or read
//! errors are explicit. Rows with invalid cron or schema are retained, but
//! excluded from dispatch so one bad row does not hide healthy tasks. Edits
//! preserve unknown fields/raw values and create `.deepagent/` if missing.
//! Explicit empty documents remain files so watchers see last-task removal.

use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};

use deepagent_core::error::{CoreError, Result};
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// A persisted scheduled task.
///
/// Field shape mirrors CC's `CronTask` on disk (`camelCase`); only `permanent`
/// is deliberately excluded from the `CronCreate` tool surface (CC goes further
/// and reserves it for assistant-mode built-ins — we keep the field for parity
/// but do not populate it from any tool).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduledTask {
    /// Short id (first 8 hex chars of a v4 UUID).
    pub id: String,
    /// 5-field cron string in local time. New tasks require an executable next
    /// occurrence; legacy snapshots are syntax-checked on read and evaluated
    /// independently on poll without discarding unexecutable rows.
    pub cron: String,
    /// Prompt to run when the task fires.
    pub prompt: String,
    /// Epoch ms when the task was created. Anchor for missed-task detection.
    pub created_at: i64,
    /// Epoch ms of the most recent fire. Written back after each recurring fire
    /// so next-fire reconstruction survives restarts. Never set for one-shots.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_fired_at: Option<i64>,
    /// When true, the task reschedules after firing instead of being deleted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recurring: Option<bool>,
    /// When true, exempt from the 7-day recurring auto-expiry (assistant
    /// escape hatch, CC parity). Not settable through the normal API.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permanent: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub automation: Option<AutomationSettings>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationSettings {
    #[serde(default)]
    pub archived: bool,
    #[serde(default)]
    pub pinned: bool,
    pub revision: u64,
    pub title: Option<String>,
    pub paused: bool,
    pub exhausted: bool,
    pub resume_at: Option<i64>,
    #[serde(default)]
    pub execution: AutomationExecution,
}

/// Task files may only narrow permissions. Credentials and sandbox selection
/// remain with the host.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct AutomationExecution {
    pub sources: Vec<AutomationSource>,
    pub outputs: Vec<AutomationOutput>,
    pub notification: AutomationNotification,
    pub model: Option<AutomationModel>,
    pub project: Option<String>,
    pub read_only: bool,
    pub reuse_session: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum AutomationSource {
    File { path: String },
    Folder { path: String },
    Plugin { id: String },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AutomationOutput {
    Document,
    Slides,
    Spreadsheet,
    Site,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AutomationNotification {
    #[default]
    Important,
    Failures,
    Always,
    Never,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AutomationModel {
    pub provider_id: String,
    pub model_name: String,
    pub reasoning_effort: Option<String>,
}

impl ScheduledTask {
    pub fn is_recurring(&self) -> bool {
        self.recurring.unwrap_or(false)
    }

    /// The anchor for next-fire computation: `last_fired_at` when the task has
    /// fired before (so a restart reconstructs the same next-fire the prior
    /// process had in memory), otherwise `created_at`.
    pub fn schedule_anchor_ms(&self) -> i64 {
        self.last_fired_at.unwrap_or(self.created_at).max(
            self.automation
                .as_ref()
                .and_then(|a| a.resume_at)
                .unwrap_or(self.created_at),
        )
    }
}

#[path = "store/document.rs"]
mod document;
use document::CronDocument;

/// Default recurring auto-expiry: 7 days after creation (CC
/// `DEFAULT_CRON_JITTER_CONFIG.recurringMaxAgeMs`). `0` = unlimited.
pub const RECURRING_MAX_AGE_MS: i64 = 7 * 24 * 60 * 60 * 1000;

/// File-backed store for scheduled tasks.
///
/// The file writes are deliberately synchronous (small, low-frequency) so the
/// store stays dependency-light and trivially testable; the scheduler itself
/// wraps the store in its async tick loop.
#[derive(Clone)]
pub struct ScheduledTaskStore {
    path: PathBuf,
    cache: std::sync::Arc<std::sync::Mutex<Option<TaskSnapshot>>>,
}

struct TaskSnapshot {
    raw: String,
    tasks: std::sync::Arc<[ScheduledTask]>,
}

impl std::fmt::Debug for ScheduledTaskStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ScheduledTaskStore")
            .field("path", &self.path)
            .finish()
    }
}

/// A non-blocking ownership lease for one scheduled-tasks file.
///
/// The lock lives beside the data file rather than on the data file itself:
/// the latter is replaced by the staged-write implementation and
/// would therefore not provide stable ownership. The OS releases this lease
/// when the process exits, including an abnormal exit.
pub(crate) struct ScheduleFileLock {
    file: File,
    path: PathBuf,
}

impl Drop for ScheduleFileLock {
    fn drop(&mut self) {
        if let Err(error) = FileExt::unlock(&self.file) {
            tracing::warn!(path = %self.path.display(), %error, "failed to release scheduler lock");
        }
    }
}

impl ScheduledTaskStore {
    /// Store rooted at `workspace/.deepagent/scheduled-tasks.json`.
    pub fn new(workspace: &Path) -> Self {
        Self::new_at(workspace.join(".deepagent").join("scheduled-tasks.json"))
    }

    /// Store at an explicit path (used by tests).
    pub fn new_at(path: PathBuf) -> Self {
        Self {
            path,
            cache: Default::default(),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Try to become the owner of this schedule file without waiting.
    ///
    /// `None` means another process currently owns the scheduler turn and is
    /// an ordinary standby result, not a persistence failure. The caller must
    /// keep the returned guard alive across its complete read/evaluate/fire/
    /// bookkeeping critical section.
    pub(crate) fn try_lock(&self) -> Result<Option<ScheduleFileLock>> {
        if let Some(parent) = self
            .path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            fs::create_dir_all(parent).map_err(|error| {
                CoreError::other(format!(
                    "failed to create scheduler lock directory {}: {error}",
                    parent.display()
                ))
            })?;
        }
        let lock_path = PathBuf::from(format!("{}.lock", self.path.display()));
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&lock_path)
            .map_err(|error| {
                CoreError::other(format!(
                    "failed to open scheduler lock {}: {error}",
                    lock_path.display()
                ))
            })?;
        match file.try_lock_exclusive() {
            Ok(()) => Ok(Some(ScheduleFileLock {
                file,
                path: lock_path,
            })),
            Err(error)
                if error.kind() == std::io::ErrorKind::WouldBlock
                    || error.raw_os_error() == fs2::lock_contended_error().raw_os_error() =>
            {
                Ok(None)
            }
            Err(error) => Err(CoreError::other(format!(
                "failed to acquire scheduler lock {}: {error}",
                lock_path.display()
            ))),
        }
    }

    /// Read the usable task projection. Missing is empty; invalid document
    /// shape, empty/truncated JSON and I/O errors are errors, never an empty
    /// writable baseline. Bad rows are diagnosed and preserved by every edit.
    pub fn read(&self) -> Result<Vec<ScheduledTask>> {
        Ok(self.snapshot()?.to_vec())
    }

    /// Compare contents, not timestamps: other processes can atomically
    /// replace an equal-length file even within one filesystem clock tick.
    pub fn snapshot(&self) -> Result<std::sync::Arc<[ScheduledTask]>> {
        let raw = match fs::read_to_string(&self.path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Default::default()),
            Err(e) => {
                return Err(CoreError::other(format!(
                    "failed to read {}: {e}",
                    self.path.display()
                )))
            }
        };
        let mut cache = self.cache.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(hit) = cache.as_ref().filter(|s| s.raw == raw) {
            return Ok(hit.tasks.clone());
        }
        let tasks: std::sync::Arc<[ScheduledTask]> =
            CronDocument::parse(&self.path, &raw)?.tasks().into();
        *cache = Some(TaskSnapshot {
            raw,
            tasks: tasks.clone(),
        });
        Ok(tasks)
    }

    fn lock_edit(&self) -> Result<ScheduleFileLock> {
        for ms in [0, 10, 25, 50, 100, 200, 300, 400] {
            if ms > 0 {
                std::thread::sleep(std::time::Duration::from_millis(ms));
            }
            if let Some(lock) = self.try_lock()? {
                return Ok(lock);
            }
        }
        Err(CoreError::other("调度器正在更新任务，请重试"))
    }

    pub fn with_task<T>(
        &self,
        id: &str,
        action: impl FnOnce(&ScheduledTask) -> Result<T>,
    ) -> Result<T> {
        let _guard = self.lock_edit()?;
        let tasks = self.snapshot()?;
        let mut rows = tasks.iter().filter(|t| t.id == id);
        let task = rows
            .next()
            .ok_or_else(|| CoreError::invalid("任务不存在"))?;
        if rows.next().is_some() {
            return Err(CoreError::invalid("任务 ID 冲突"));
        }
        action(task)
    }

    fn with_revision<T>(
        &self,
        id: &str,
        revision: u64,
        action: impl FnOnce(&ScheduledTask) -> Result<T>,
    ) -> Result<T> {
        self.with_task(id, |task| {
            if task.automation.as_ref().map_or(0, |a| a.revision) != revision {
                return Err(CoreError::invalid("任务已更新，请刷新后重试"));
            }
            action(task)
        })
    }

    pub fn remove_versioned(&self, id: &str, revision: u64) -> Result<usize> {
        self.with_revision(id, revision, |_| self.remove_locked(&[id.to_owned()]))
    }

    pub fn fork(&self, id: &str, revision: u64, now_ms: i64) -> Result<ScheduledTask> {
        self.with_revision(id, revision, |task| {
            let old = task.automation.clone().unwrap_or_default();
            let title = old.title.unwrap_or_else(|| {
                task.prompt
                    .trim()
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .chars()
                    .take(48)
                    .collect()
            });
            self.insert_locked(
                task.cron.clone(),
                task.prompt.clone(),
                task.is_recurring(),
                now_ms,
                Some(AutomationSettings {
                    title: Some(format!("{title} · 分叉")),
                    revision: 1,
                    paused: true,
                    execution: old.execution,
                    ..Default::default()
                }),
            )
        })
    }

    pub fn edit(
        &self,
        id: &str,
        revision: u64,
        update: impl FnOnce(&mut ScheduledTask) -> Result<()>,
    ) -> Result<ScheduledTask> {
        self.with_revision(id, revision, |old| {
            let mut next = old.clone();
            let settings = next.automation.get_or_insert_with(Default::default);
            settings.revision += 1;
            update(&mut next)?;
            if next.id != old.id || next.prompt.trim().is_empty() {
                return Err(CoreError::invalid("任务参数无效"));
            }
            super::next_due(&next).map_err(CoreError::invalid)?;
            let mut doc = CronDocument::read(&self.path)?;
            doc.update(next.clone())?;
            self.write_document(doc)?;
            Ok(next)
        })
    }

    /// Replace recognized tasks, preserving opaque rows and unknown fields.
    /// This is not a recovery API for an unreadable document. An empty list
    /// removes only recognized tasks and never deletes the file.
    pub fn write(&self, tasks: &[ScheduledTask]) -> Result<()> {
        let _guard = self.lock_edit()?;
        let mut document = CronDocument::read(&self.path)?;
        document.replace(tasks)?;
        self.write_document(document)
    }

    fn write_document(&self, document: CronDocument) -> Result<()> {
        let json = document.encode()?;
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|error| {
                CoreError::other(format!("failed to create {}: {error}", parent.display()))
            })?;
        }
        self.publish_document(|file| std::io::Write::write_all(file, json.as_bytes()))
            .map_err(|error| {
                CoreError::other(format!("failed to write {}: {error}", self.path.display()))
            })
    }

    fn publish_document(
        &self,
        write: impl FnOnce(&mut File) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        let parent = self
            .path
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        #[cfg(windows)]
        let mut staging = {
            use deepagent_persistence::fs_commit::access::{
                create_snapshot_target, open_policy_source, WindowsDacl,
            };
            let policy = match open_policy_source(&self.path) {
                Ok(source) => Some(WindowsDacl::capture(&source)?),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                Err(error) => return Err(error),
            };
            let staging = tempfile::Builder::new()
                .make_in(parent, |path| create_snapshot_target(path, false))?;
            if let Some(policy) = policy {
                // Reuse the existing DACL boundary and acquire WRITE_DAC at
                // creation. Protect the empty stage before any prompt bytes.
                policy.apply(staging.as_file(), false)?;
            }
            staging
        };
        #[cfg(not(windows))]
        let mut staging = tempfile::NamedTempFile::new_in(parent)?;
        write(staging.as_file_mut())?;
        staging.as_file().sync_all()?;
        // Never truncate the live schedule. A failed write/publication leaves
        // the complete old document available for receipt reconciliation.
        let published = staging.persist(&self.path).map_err(|error| error.error)?;
        drop(published);
        Ok(())
    }

    /// Append a task only after the shared evaluator finds a next occurrence
    /// from its creation anchor. A rejected schedule never changes the file.
    pub fn add(
        &self,
        cron: String,
        prompt: String,
        recurring: bool,
        now_ms: i64,
    ) -> Result<ScheduledTask> {
        self.insert(cron, prompt, recurring, now_ms, None)
    }

    pub fn insert(
        &self,
        cron: String,
        prompt: String,
        recurring: bool,
        now_ms: i64,
        automation: Option<AutomationSettings>,
    ) -> Result<ScheduledTask> {
        let _guard = self.lock_edit()?;
        self.insert_locked(cron, prompt, recurring, now_ms, automation)
    }

    fn insert_locked(
        &self,
        cron: String,
        prompt: String,
        recurring: bool,
        now_ms: i64,
        automation: Option<AutomationSettings>,
    ) -> Result<ScheduledTask> {
        let task = ScheduledTask {
            id: if automation.is_some() {
                Uuid::new_v4().to_string()
            } else {
                Uuid::new_v4().to_string()[..8].to_string()
            },
            cron,
            prompt,
            created_at: now_ms,
            last_fired_at: None,
            recurring: recurring.then_some(true),
            permanent: automation.as_ref().map(|_| true),
            automation,
        };
        super::scheduler::next_due(&task).map_err(|reason| {
            CoreError::invalid(format!(
                "scheduled task has no executable next occurrence ({reason})"
            ))
        })?;
        let mut document = CronDocument::read(&self.path)?;
        document.push(task.clone())?;
        self.write_document(document)?;
        Ok(task)
    }

    /// Remove tasks by id. No-op when none match (another session may have
    /// raced). Returns the number removed.
    pub fn remove(&self, ids: &[String]) -> Result<usize> {
        let _guard = self.lock_edit()?;
        self.remove_locked(ids)
    }

    pub(super) fn remove_locked(&self, ids: &[String]) -> Result<usize> {
        if ids.is_empty() {
            return Ok(0);
        }
        let mut document = CronDocument::read(&self.path)?;
        let removed = document.remove(ids);
        if removed > 0 {
            self.write_document(document)?;
        }
        Ok(removed)
    }

    /// Stamp `last_fired_at` on the matching tasks and write back, so a recurring
    /// task's next-fire anchor survives a restart. No-op if none match (deleted
    /// between fire and write).
    pub fn mark_fired(&self, ids: &[String], fired_at_ms: i64) -> Result<usize> {
        let _guard = self.lock_edit()?;
        self.mark_fired_locked(ids, fired_at_ms)
    }

    pub(super) fn mark_fired_locked(&self, ids: &[String], fired_at_ms: i64) -> Result<usize> {
        if ids.is_empty() {
            return Ok(0);
        }
        let mut document = CronDocument::read(&self.path)?;
        let changed = document.mark_fired(ids, fired_at_ms)?;
        if changed > 0 {
            self.write_document(document)?;
        }
        Ok(changed)
    }
}

#[cfg(test)]
#[path = "store/repair_tests.rs"]
mod repair_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (ScheduledTaskStore, tempfile::TempDir) {
        let dir = tempfile::tempdir().unwrap();
        let s = ScheduledTaskStore::new_at(dir.path().join("sub").join("scheduled-tasks.json"));
        (s, dir)
    }

    #[test]
    fn edit_waits_for_short_lease_and_refreshes_same_size_snapshot() {
        let (s, _dir) = store();
        let task = s.add("0 9 * * *".into(), "a".into(), true, 1000).unwrap();
        let cached = s.snapshot().unwrap();
        assert!(std::sync::Arc::ptr_eq(
            &cached,
            &s.clone().snapshot().unwrap()
        ));
        let guard = s.try_lock().unwrap().unwrap();
        assert!(s.try_lock().unwrap().is_none());
        let release = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(60));
            drop(guard);
        });
        s.edit(&task.id, 0, |row| {
            row.prompt = "b".into();
            Ok(())
        })
        .unwrap();
        release.join().unwrap();
        assert_eq!(cached[0].prompt, "a");
        assert_eq!(s.snapshot().unwrap()[0].prompt, "b");
        let raw = fs::read_to_string(s.path()).unwrap();
        fs::write(s.path(), raw.replace("\"b\"", "\"c\"")).unwrap();
        assert_eq!(s.snapshot().unwrap()[0].prompt, "c");
    }

    #[test]
    fn missing_file_reads_empty() {
        let (s, _dir) = store();
        assert!(s.read().unwrap().is_empty());
    }

    #[test]
    fn add_write_read_roundtrip() {
        let (s, _dir) = store();
        let t = s
            .add(
                "0 9 * * *".into(),
                "morning standup".into(),
                true,
                1_700_000_000_000,
            )
            .unwrap();
        assert_eq!(t.id.len(), 8);
        let loaded = s.read().unwrap();
        assert_eq!(loaded, vec![t]);
    }

    #[test]
    fn remove_only_matching_ids() {
        let (s, _dir) = store();
        let a = s.add("0 9 * * *".into(), "a".into(), false, 1_000).unwrap();
        let b = s
            .add("10 10 * * *".into(), "b".into(), true, 1_000)
            .unwrap();
        assert_eq!(s.remove(std::slice::from_ref(&a.id)).unwrap(), 1);
        let rest = s.read().unwrap();
        assert_eq!(rest.len(), 1);
        assert_eq!(rest[0].id, b.id);
        // Re-removing the same id is a no-op.
        assert_eq!(s.remove(&[a.id]).unwrap(), 0);
    }

    #[test]
    fn mark_fired_sets_last_fired_and_survives_rewrite() {
        let (s, _dir) = store();
        let t = s.add("0 9 * * *".into(), "p".into(), true, 5_000).unwrap();
        assert_eq!(s.mark_fired(std::slice::from_ref(&t.id), 9_000).unwrap(), 1);
        let loaded = s.read().unwrap();
        assert_eq!(loaded[0].last_fired_at, Some(9_000));
        // Anchor switches from created_at to last_fired_at once fired.
        assert_eq!(loaded[0].schedule_anchor_ms(), 9_000);
        assert_ne!(t.schedule_anchor_ms(), loaded[0].schedule_anchor_ms());
    }

    #[test]
    fn invalid_rows_are_skipped_not_poisonous() {
        let (s, _dir) = store();
        let good = s
            .add("0 9 * * *".into(), "ok".into(), false, 1_000)
            .unwrap();
        // Re-write the file including a row with a broken cron string and a
        // row missing a required field; the good row must still load.
        s.write(&[
            good.clone(),
            ScheduledTask {
                id: "beefface".into(),
                cron: "not a cron".into(),
                prompt: "bad".into(),
                created_at: 1,
                last_fired_at: None,
                recurring: None,
                permanent: None,
                automation: None,
            },
        ])
        .unwrap();
        let loaded = s.read().unwrap();
        assert_eq!(loaded, vec![good]);
    }
}
