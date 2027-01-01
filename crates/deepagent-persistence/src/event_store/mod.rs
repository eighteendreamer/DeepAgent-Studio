//! The append-only event store.
//!
//! This is the durable backbone of the runtime (开发提示词.md §3). It exposes a
//! deliberately small surface:
//! - [`EventStore::create_session`] — register a session row.
//! - [`EventStore::append`] — append an event, assigning the next gapless
//!   sequence number atomically.
//! - [`EventStore::load_session`] / [`EventStore::read_from`] — read the stream
//!   back for replay.
//!
//! Invariants enforced here:
//! 1. Sequence numbers are contiguous and start at 0 per session.
//! 2. Events are written to a per-session compressed JSONL file; SQLite keeps
//!    only queryable session metadata and a rebuildable file cursor.
//! 3. Appending and computing the next sequence are serialized per database,
//!    while one stable per-session OS lock covers file and projection commits
//!    across processes.

mod resume_cache;

use deepagent_core::clock::Timestamp;
use deepagent_core::error::{CoreError, Result};
use deepagent_core::event::{Event, EventPayload, Sequence};
use deepagent_core::id::{EventId, SessionId, TaskId};
use deepagent_core::message::Role;
use deepagent_core::session_mode::SessionMode;
use rusqlite::{params, OptionalExtension};
use sha2::{Digest, Sha256};

use crate::session_files::{self, SessionFileCursor, SessionFileHeader};
use crate::{map_sqlite, Database};

mod call_index;
use crate::event_projection::CallKind;
pub(crate) use call_index::CallIndex;
mod catalog;
mod goal;
mod plan_mode;
pub use catalog::{
    SessionCatalogFilter, SessionCatalogPage, SessionCatalogPosition, SessionCatalogRow,
};
mod search_health;
mod search_selection;
pub use search_health::{
    SearchValidation, SessionSearchControl, SessionSearchIssue, SessionSearchIssueKind,
    SessionSearchReport,
};
use search_selection::SearchSelection;
pub use search_selection::SessionSearchFilter;
#[cfg(test)]
mod search_repair_tests;
#[cfg(test)]
mod search_selection_tests;
#[cfg(test)]
mod search_validation_tests;
pub use crate::session_files::page::{SessionEventPage, SessionPageBudget, SessionPageCursor};
pub use crate::session_files::turn_page::{TurnHistoryCursor, TurnHistoryPage};
pub use goal::{active_goal_for_run, GoalChange};
pub use plan_mode::{PlanProposal, PlanReviewState, SessionPlanMode};

/// Existing repository facade over session metadata and file-backed events.
pub struct EventStore<'db> {
    db: &'db Database,
}

/// Immutable version observed before a potentially long compaction request.
/// The sequence, count and content digest together cover append and rewrite
/// races even when the session file generation is unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionVersion {
    pub generation: u64,
    pub last_sequence: Option<u64>,
    pub event_count: u64,
    pub history_digest: [u8; 32],
    pub window_number: u64,
    mode: SessionMode,
    project_digest: Option<[u8; 32]>,
    execution_config_digest: [u8; 32],
    ended_at: Option<Timestamp>,
    session_id: SessionId,
}

impl SessionVersion {
    pub fn digest_label(&self) -> String {
        format_history_digest(&self.history_digest)
    }
}

/// Shared, process-scoped permission to use a session's current history.
/// Keep this guard through the last session write, including terminal/failure
/// projection. It does not schedule inputs; InputLeaseRegistry still does that.
#[must_use]
pub struct SessionActivityGuard {
    _lock: session_files::SessionLock,
}

/// Exclusive dispatch ownership across independent coordinators/processes.
/// Separate from history control: the owner may append while holding this
/// guard. Keep it alive through outer terminal projection. Lock files have
/// stable identities and are not unlinked on release; process exit closes the
/// OS handle, so there is no expiring TTL that can admit a second live owner.
#[must_use]
pub struct SessionDispatchGuard {
    _lock: session_files::SessionLock,
}

/// An idle session reserved against admission and history rewrites for the
/// entire recovery, including lifecycle terminal writes. This is not a probe:
/// both OS handles stay held until this scope is dropped.
#[must_use]
pub struct SessionRecovery<'db> {
    db: &'db Database,
    session_id: SessionId,
    _activity: session_files::SessionLock,
    _dispatch: session_files::SessionLock,
}

impl SessionRecovery<'_> {
    /// Preflight under the existing dispatch/activity reservation before any
    /// recovery terminal/control side effects. A damaged/unavailable authority
    /// is retained for a later explicit repair, not interpreted as an empty run.
    /// SQLite/health-owner errors still propagate.
    pub fn authority_is_available(&self) -> Result<bool> {
        let control = SessionSearchControl::default();
        EventStore::new(self.db).visit_available_authority(
            self.session_id,
            &control.file_read(std::time::Instant::now() + control.timeout),
            &mut |_, _| Ok(()),
        )
    }

    pub fn recover_controls(&self, now: i64) -> Result<crate::run_control::RunControlRecovery> {
        crate::run_control::RunControlStore::new(self.db)
            .recover_session(&self.session_id.to_string(), now)
    }

    pub fn cancel_orphaned_children(&self, now: i64) -> Result<usize> {
        crate::subagent_store::SubagentRunStore::new(self.db)
            .cancel_orphaned_for_session(&self.session_id.to_string(), now)
    }

    /// Re-read only after acquiring ownership: another runtime may have
    /// finished between candidate discovery and lock acquisition.
    pub fn unfinished_runs(&self) -> Result<Vec<crate::run_store::RunRecord>> {
        Ok(crate::run_store::RunStore::new(self.db)
            .list_for_session(&self.session_id.to_string())?
            .into_iter()
            .filter(|run| run.finished_at.is_none())
            .collect())
    }
}

/// Exclusive history-control scope. No new run or raw append can enter until
/// this scope ends. It deliberately does not hold the SQLite/event-I/O mutex.
#[must_use]
pub struct SessionControl<'db> {
    db: &'db Database,
    session_id: SessionId,
    _lock: session_files::SessionLock,
}

impl SessionControl<'_> {
    /// Publish a real session end once under the existing exclusive control.
    pub fn end(&self, reason: Option<&str>, now: Timestamp) -> Result<bool> {
        EventStore::new(self.db).end_session_locked(self.session_id, None, reason, now)
    }
    /// Commit a rewind without recursively acquiring the exclusive gate. An
    /// error still means the authoritative prefix has not been published, as
    /// required by workspace checkpoint compensation.
    pub fn truncate_after(&self, keep_through: Sequence) -> Result<u64> {
        EventStore::new(self.db).truncate_after_in_control(self.session_id, keep_through)
    }

    /// Keep the same exclusive scope across workspace restoration and fork.
    pub fn fork_session(
        &self,
        new_id: SessionId,
        until_seq: Sequence,
        now: Timestamp,
    ) -> Result<()> {
        EventStore::new(self.db).fork_session_in_control(self.session_id, new_id, until_seq, now)
    }
}

/// A summary row describing a persisted session.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionRecord {
    /// Session id.
    pub id: SessionId,
    /// Optional title.
    pub title: Option<String>,
    /// The session run mode.
    pub mode: SessionMode,
    /// The project this session belongs to (absolute folder path), if any.
    pub project: Option<String>,
    /// Creation time.
    pub created_at: Timestamp,
    /// Last-updated time (time of most recent appended event).
    pub updated_at: Timestamp,
    /// Set once the session is ended.
    pub ended_at: Option<Timestamp>,
}

/// One conversation-body match projected from the rebuildable SQLite index.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionSearchHit {
    /// Existing session summary for the matched conversation.
    pub session: SessionRecord,
    /// Exact event position in the authoritative session file.
    pub sequence: Sequence,
    /// Message role when the indexed event is a conversation message.
    pub role: Option<Role>,
    /// Timestamp of the matched event.
    pub timestamp: Timestamp,
    /// Short excerpt reconstructed from the source event, not the FTS table.
    pub snippet: String,
    /// Nearby source events from the same validated read as the snippet.
    /// Consumers project/redact these; they are not a second authority log.
    pub context: Vec<Event>,
}

/// Scope for a session-body query. `NoProject` is distinct from `All` so an
/// unscoped desktop conversation cannot search registered projects by default.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionSearchScope<'a> {
    All,
    Project(&'a str),
    NoProject,
}

impl<'db> EventStore<'db> {
    /// Capture the current append-only session version for a later CAS write.
    pub fn session_version(&self, session_id: SessionId) -> Result<SessionVersion> {
        let _io = self.db.lock_session_io()?;
        let _lock = session_files::lock_session(&self.db.session_files_root(), session_id)?;
        self.version_locked(session_id)
    }

    fn version_locked(&self, session_id: SessionId) -> Result<SessionVersion> {
        let root = self.db.session_files_root();
        let physical = session_files::current_cursor(&root, session_id)?
            .ok_or_else(|| CoreError::not_found(format!("session {session_id}")))?;
        let events = self.model_window_locked(session_id)?;
        let config = self.execution_config_locked(session_id)?;
        let record = self
            .get_session(session_id)?
            .ok_or_else(|| CoreError::not_found(format!("session {session_id}")))?;
        let last_sequence = events.last().map(|event| event.sequence);
        // Each installed checkpoint already commits to its source digest.
        // Rehash only that anchor and its suffix. A rewrite advances the file
        // generation even if it recreates the same count and last sequence.
        Ok(SessionVersion {
            generation: physical.generation,
            last_sequence,
            event_count: last_sequence.map_or(0, |seq| seq.saturating_add(1)),
            history_digest: history_digest(&events)?,
            window_number: events
                .first()
                .and_then(|event| match &event.payload {
                    EventPayload::CompactionCheckpoint { checkpoint } => {
                        Some(checkpoint.window_number)
                    }
                    _ => None,
                })
                .unwrap_or(0),
            mode: record.mode,
            project_digest: record
                .project
                .as_deref()
                .map(|p| Sha256::digest(p.as_bytes()).into()),
            execution_config_digest: Sha256::digest(serde_json::to_vec(&config)?).into(),
            ended_at: record.ended_at,
            session_id,
        })
    }

    /// Read the latest complete anchor and subsequent records from the log.
    pub fn load_model_window(&self, session_id: SessionId) -> Result<Vec<Event>> {
        let root = self.db.session_files_root();
        let _lock = session_files::lock_session(&root, session_id)?;
        let mut events = self.model_window_locked(session_id)?;
        if let Some(event) = events.first_mut() {
            resume_cache::restore(&root, event);
        }
        Ok(events)
    }

    fn model_window_locked(&self, session_id: SessionId) -> Result<Vec<Event>> {
        let hint = self.db.with_conn(|c| {
            c.query_row(
                "SELECT generation,frame_offset,sequence,event_id FROM session_model_cursors
             WHERE session_id=?1 AND typeof(generation)='integer' AND generation>0
             AND typeof(frame_offset)='integer' AND frame_offset>0
             AND typeof(sequence)='integer' AND sequence>=0 AND typeof(event_id)='text'",
                [session_id.to_string()],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()
            .map_err(map_sqlite)
        })?;
        Ok(
            session_files::model_window(&self.db.session_files_root(), session_id, hint)?
                .unwrap_or_default(),
        )
    }

    /// Append only when the session still has the version captured before a
    /// compaction request. A changed history returns `Ok(None)` and the caller
    /// must discard the candidate instead of replacing newer live context.
    pub fn append_if_current(
        &self,
        session_id: SessionId,
        expected: SessionVersion,
        payload: EventPayload,
        now: Timestamp,
    ) -> Result<Option<Event>> {
        self.append_checked(session_id, expected, payload, now, None)
    }

    /// Install the checkpoint and its timeline metric in one checksummed frame.
    pub fn install_compaction(
        &self,
        expected: SessionVersion,
        checkpoint: deepagent_core::event::CompactionCheckpoint,
        before: u64,
        after: u64,
        strategy: &str,
        now: Timestamp,
    ) -> Result<bool> {
        let metric = EventPayload::ContextCompacted {
            tokens_before: before,
            tokens_after: after,
            strategy: strategy.into(),
            summary: Some(checkpoint.summary.clone()),
            first_kept_sequence: Some(checkpoint.first_kept_sequence),
        };
        Ok(self
            .append_checked(
                checkpoint.session_id,
                expected,
                EventPayload::CompactionCheckpoint { checkpoint },
                now,
                Some(metric),
            )?
            .is_some())
    }

    fn append_checked(
        &self,
        session_id: SessionId,
        expected: SessionVersion,
        payload: EventPayload,
        now: Timestamp,
        companion: Option<EventPayload>,
    ) -> Result<Option<Event>> {
        validate_compaction_candidate(session_id, expected, &payload)?;
        let _activity = self.acquire_activity(session_id)?;
        let _io = self.db.lock_session_io()?;
        let _file_lock = session_files::lock_session(&self.db.session_files_root(), session_id)?;
        let current = self.version_locked(session_id)?;
        if current != expected {
            return Ok(None);
        }
        // Publish the rebuildable projection only after winning the CAS. The
        // durable reference is committed by the same frame as the replacement.
        let mut payload = payload;
        if let EventPayload::CompactionCheckpoint { checkpoint } = &mut payload {
            resume_cache::publish(&self.db.session_files_root(), checkpoint)?;
        }
        self.append_group(session_id, payload, None, now, companion)
            .map(|mut events| Some(events.remove(0)))
    }

    /// Wrap a database handle.
    pub fn new(db: &'db Database) -> Self {
        Self { db }
    }

    /// Standalone explicit close. Busy history is refused, never cancelled here.
    pub fn end_session(&self, id: SessionId, reason: Option<&str>, now: Timestamp) -> Result<bool> {
        self.begin_control(id)?.end(reason, now)
    }

    /// The admitted /end already holds activity/dispatch ownership. Its ledger
    /// reservation fences every subsequent turn, without releasing that owner
    /// before hooks and the kernel's final terminal/session projection finish.
    pub fn end_session_for_run(
        &self,
        id: SessionId,
        run_id: &str,
        reason: Option<&str>,
        now: Timestamp,
    ) -> Result<bool> {
        let _activity = self.acquire_activity(id)?;
        self.end_session_locked(id, Some(run_id), reason, now)
    }

    fn end_session_locked(
        &self,
        id: SessionId,
        run_id: Option<&str>,
        reason: Option<&str>,
        now: Timestamp,
    ) -> Result<bool> {
        let _io = self.db.lock_session_io()?;
        let _file_lock = session_files::lock_session(&self.db.session_files_root(), id)?;
        let store = crate::run_store::RunStore::new(self.db);
        store.validate_session_end_publication(&id.to_string(), run_id)?;
        let loaded = session_files::load(&self.db.session_files_root(), id)?
            .ok_or_else(|| CoreError::not_found(format!("session {id}")))?;
        if loaded
            .events
            .iter()
            .rev()
            .find_map(|event| event.payload.session_lifecycle_ended())
            .unwrap_or(false)
        {
            return Ok(false);
        }
        self.append_locked(
            id,
            EventPayload::SessionEnded {
                reason: reason.map(str::to_owned),
            },
            now,
        )?;
        Ok(true)
    }

    /// Reserve history before recovering a run's model/session snapshot.
    /// Compatible with other admitted/queued runs; exclusive control is
    /// refused until every owner releases its guard, including on cancellation.
    pub fn acquire_activity(&self, session_id: SessionId) -> Result<SessionActivityGuard> {
        Ok(SessionActivityGuard {
            _lock: session_files::try_lock_session_control(
                &self.db.session_files_root(),
                session_id,
                false,
            )?,
        })
    }

    /// Claim the session before durable admission or snapshot recovery. Local
    /// queues may share the returned guard, never acquire another OS handle.
    /// Retain `acquire_activity` separately to exclude history control too.
    pub fn acquire_dispatch(&self, session_id: SessionId) -> Result<SessionDispatchGuard> {
        Ok(SessionDispatchGuard {
            _lock: session_files::try_lock_session_dispatch(
                &self.db.session_files_root(),
                session_id,
            )?,
        })
    }

    /// Share the exact admission gates and acquisition order. `None` means a
    /// live dispatcher/history controller owns the session; real errors escape.
    pub fn try_begin_recovery(
        &self,
        session_id: SessionId,
    ) -> Result<Option<SessionRecovery<'db>>> {
        let root = self.db.session_files_root();
        let Some(activity) =
            session_files::try_lock_session_scope(&root, session_id, "control.lock", false)?
        else {
            return Ok(None);
        };
        let Some(dispatch) =
            session_files::try_lock_session_scope(&root, session_id, "dispatch.lock", true)?
        else {
            return Ok(None);
        };
        Ok(Some(SessionRecovery {
            db: self.db,
            session_id,
            _activity: activity,
            _dispatch: dispatch,
        }))
    }

    /// Refuse busy history control atomically, rather than check a registry
    /// and race a newly admitted run. The same file gate spans Database handles
    /// and cooperating host processes. It is advisory, not an OS sandbox.
    pub fn begin_control(&self, session_id: SessionId) -> Result<SessionControl<'db>> {
        Ok(SessionControl {
            db: self.db,
            session_id,
            _lock: session_files::try_lock_session_control(
                &self.db.session_files_root(),
                session_id,
                true,
            )?,
        })
    }

    /// Create a new session row in [`SessionMode::Normal`]. The caller still
    /// appends a `SessionStarted` event to the stream.
    pub fn create_session(&self, id: SessionId, title: Option<&str>, now: Timestamp) -> Result<()> {
        self.create_session_with_mode(id, title, SessionMode::Normal, now)
    }

    /// Create a new session row with an explicit run mode (no project).
    pub fn create_session_with_mode(
        &self,
        id: SessionId,
        title: Option<&str>,
        mode: SessionMode,
        now: Timestamp,
    ) -> Result<()> {
        self.create_session_full(id, title, mode, None, now)
    }

    /// Create a new session row with an explicit run mode and project. The
    /// caller still appends a `SessionStarted` event to the stream.
    pub fn create_session_full(
        &self,
        id: SessionId,
        title: Option<&str>,
        mode: SessionMode,
        project: Option<&str>,
        now: Timestamp,
    ) -> Result<()> {
        self.create_session_configured(id, title, mode, project, None, now)
    }

    /// Commit explicit execution configuration in the same authoritative file
    /// header as session identity, before exposing the newly created session.
    pub fn create_session_configured(
        &self,
        id: SessionId,
        title: Option<&str>,
        mode: SessionMode,
        project: Option<&str>,
        execution_config: Option<deepagent_core::execution_config::SessionExecutionConfig>,
        now: Timestamp,
    ) -> Result<()> {
        if let Some(config) = &execution_config {
            config.validate()?;
        }
        let _io = self.db.lock_session_io()?;
        let _file_lock = session_files::lock_session(&self.db.session_files_root(), id)?;
        let created = session_files::create(
            &self.db.session_files_root(),
            SessionFileHeader {
                id,
                title: title.map(str::to_owned),
                mode,
                project: project.map(str::to_owned),
                created_at: now,
                execution_config,
                plan_mode_version: Some(plan_mode::VERSION),
            },
        )?;
        let result =
            self.db.with_conn(|c| {
                let tx = c.unchecked_transaction().map_err(map_sqlite)?;
                tx.execute(
                "INSERT INTO sessions (id, title, mode, project, created_at, updated_at, ended_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?5, NULL)",
                params![id.to_string(), title, mode.label(), project, now.as_millis()],
            )
            .map_err(map_sqlite)?;
                tx.execute(
                    "INSERT INTO session_file_state
                    (session_id, generation, last_sequence, byte_size, updated_at)
                 VALUES (?1, ?2, NULL, ?3, ?4)",
                    params![
                        id.to_string(),
                        created.generation as i64,
                        created.byte_len as i64,
                        now.as_millis()
                    ],
                )
                .map_err(map_sqlite)?;
                tx.commit().map_err(map_sqlite)
            });
        if let Err(error) = &result {
            tracing::error!(%id, %error, "session file committed but metadata insert failed; retaining source for startup repair");
        }
        result
    }

    /// Read pinned overrides from the existing session source, not SQLite or
    /// a new settings store. Invalid/unsupported metadata is a hard error.
    pub fn session_execution_config(
        &self,
        id: SessionId,
    ) -> Result<Option<deepagent_core::execution_config::SessionExecutionConfig>> {
        let _lock = session_files::lock_session(&self.db.session_files_root(), id)?;
        self.execution_config_locked(id)
    }

    fn execution_config_locked(
        &self,
        id: SessionId,
    ) -> Result<Option<deepagent_core::execution_config::SessionExecutionConfig>> {
        // Parse and validate the authoritative header without loading the body.
        Ok(
            session_files::page::catalog_header(&self.db.session_files_root(), id)?
                .ok_or_else(|| CoreError::not_found(format!("session {id}")))?
                .execution_config,
        )
    }

    /// Append `payload` to `session_id`'s stream, returning the full [`Event`]
    /// (with its assigned sequence number and id).
    pub fn append(
        &self,
        session_id: SessionId,
        payload: EventPayload,
        now: Timestamp,
    ) -> Result<Event> {
        let _activity = self.acquire_activity(session_id)?;
        let _io = self.db.lock_session_io()?;
        let _file_lock = session_files::lock_session(&self.db.session_files_root(), session_id)?;
        self.append_locked(session_id, payload, now)
    }

    /// Commit the source plus its complete projection decision in one frame.
    /// `project=false` records that provider-native items already own history.
    pub fn append_with_response_projection(
        &self,
        session_id: SessionId,
        payload: EventPayload,
        project: bool,
        now: Timestamp,
    ) -> Result<Vec<Event>> {
        self.append_with_tool_schema_projection(session_id, payload, project, now, &|_| None)
    }

    /// The same atomic source/native frame, with catalog lookup supplied by
    /// the executing host. The lookup is synchronous and must not perform I/O.
    pub fn append_with_tool_schema_projection(
        &self,
        session_id: SessionId,
        payload: EventPayload,
        project: bool,
        now: Timestamp,
        schema: &dyn Fn(&str) -> Option<serde_json::Value>,
    ) -> Result<Vec<Event>> {
        let _activity = self.acquire_activity(session_id)?;
        let _io = self.db.lock_session_io()?;
        let _file_lock = session_files::lock_session(&self.db.session_files_root(), session_id)?;
        let items = if project {
            let kind = match &payload {
                EventPayload::ToolCallCompleted { call_id, .. } => {
                    self.completion_kind(session_id, call_id)?
                }
                _ => CallKind::Function,
            };
            crate::event_projection::response_items_with_tool_schemas(kind, &payload, schema)?
        } else {
            Vec::new()
        };
        self.append_locked_projection(session_id, payload, Some(items), now)
    }

    /// Admit source input and native hook context in the existing atomic
    /// Projection frame. Failed writes must not leave an orphan context item.
    pub fn append_user_prompt_with_context(
        &self,
        session_id: SessionId,
        message: deepagent_core::message::Message,
        context: deepagent_core::response_item::ResponseItem,
        now: Timestamp,
    ) -> Result<Vec<Event>> {
        use deepagent_core::response_item::ResponseItem;
        if message.role != deepagent_core::message::Role::User
            || !matches!(&context,ResponseItem::Message {role,content} if role=="user" && !content.is_empty() && content.len()<=512*1024)
        {
            return Err(CoreError::invalid(
                "admitted prompt context must be bounded user data",
            ));
        }
        let _activity = self.acquire_activity(session_id)?;
        let _io = self.db.lock_session_io()?;
        let _file_lock = session_files::lock_session(&self.db.session_files_root(), session_id)?;
        let items = vec![ResponseItem::from_message_content(&message), context];
        self.append_locked_projection(
            session_id,
            EventPayload::MessageAppended { message },
            Some(items),
            now,
        )
    }

    /// Project the committed run outcome, never a finalizer's competing proposal.
    /// File inspection, deduplication, append and ledger acknowledgement share
    /// the existing session lock. The file is authoritative even if SQLite's
    /// cursor failed to advance after a successful append.
    pub fn project_run_terminal(&self, run_id: &str, now: Timestamp) -> Result<()> {
        let store = crate::run_store::RunStore::new(self.db);
        let run = store
            .get(run_id)?
            .ok_or_else(|| CoreError::not_found(format!("run {run_id}")))?;
        let Some(terminal) = store.terminal_to_project(run_id)? else {
            return Ok(());
        };
        let kind = terminal
            .get("kind")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| {
                CoreError::Persistence(format!("run {run_id} has an invalid terminal kind"))
            })?;
        if run.finished_at.is_none() || run.terminal_kind.as_deref() != Some(kind) {
            return Err(CoreError::Persistence(format!(
                "run {run_id} terminal conflicts with its run record"
            )));
        }
        let reason = terminal.get("reason").and_then(serde_json::Value::as_str);
        let session_id: SessionId = run.session_id.parse()?;
        let task_id: Option<TaskId> = run.task_id.as_deref().map(str::parse).transpose()?;
        let _activity = self.acquire_activity(session_id)?;
        let _io = self.db.lock_session_io()?;
        let _file_lock = session_files::lock_session(&self.db.session_files_root(), session_id)?;
        let loaded = session_files::load(&self.db.session_files_root(), session_id)?
            .ok_or_else(|| CoreError::not_found(format!("session file {session_id}")))?;
        verify_contiguous(&loaded.events, session_id, 0)?;
        if let Some(task_id) = task_id {
            if !loaded.events.iter().any(|event| {
                matches!(&event.payload,
                EventPayload::TaskCreated { task_id: found, .. } if *found == task_id)
            }) {
                // Rewind may remove a task but retain its run ledger. Preserve
                // the keyed outcome, never its removed messages or turn.
                tracing::info!(%run_id, %task_id, "projecting terminal for task absent from current history");
            }
        }
        let existing = find_terminal_projection(&loaded.events, run_id, task_id, kind, reason)?;
        let event = match existing {
            Some(event) => event,
            None => self.append_locked(
                session_id,
                EventPayload::RunTerminal {
                    run_id: Some(run_id.to_owned()),
                    task_id,
                    kind: kind.to_owned(),
                    reason: reason.map(str::to_owned),
                },
                now,
            )?,
        };
        store.confirm_terminal_projection(run_id, &event, now.as_millis())
    }

    /// Caller owns the activity, I/O and per-session file guards.
    fn append_locked(
        &self,
        session_id: SessionId,
        payload: EventPayload,
        now: Timestamp,
    ) -> Result<Event> {
        self.append_locked_projection(session_id, payload, None, now)
            .map(|mut events| events.remove(0))
    }

    fn append_locked_projection(
        &self,
        session_id: SessionId,
        payload: EventPayload,
        items: Option<Vec<deepagent_core::response_item::ResponseItem>>,
        now: Timestamp,
    ) -> Result<Vec<Event>> {
        self.append_group(session_id, payload, items, now, None)
    }

    fn append_group(
        &self,
        session_id: SessionId,
        payload: EventPayload,
        items: Option<Vec<deepagent_core::response_item::ResponseItem>>,
        now: Timestamp,
        companion: Option<EventPayload>,
    ) -> Result<Vec<Event>> {
        if self
            .get_session(session_id)
            .map_err(|error| CoreError::Persistence(format!("read session metadata: {error}")))?
            .is_none()
        {
            return Err(CoreError::not_found(format!(
                "session {session_id} does not exist"
            )));
        }
        let cursor = self
            .projected_cursor(session_id)
            .map_err(|error| CoreError::Persistence(format!("read session cursor: {error}")))?;
        let search_cursor = self
            .db
            .with_conn(|c| {
                c.query_row(
                    "SELECT generation, last_sequence, dirty
                 FROM session_search_cursors WHERE session_id = ?1",
                    params![session_id.to_string()],
                    |row| {
                        let generation: i64 = row.get(0)?;
                        let last_sequence: Option<i64> = row.get(1)?;
                        let dirty: i64 = row.get(2)?;
                        Ok((
                            generation as u64,
                            last_sequence.map(|value| value as u64),
                            dirty != 0,
                        ))
                    },
                )
                .optional()
                .map_err(map_sqlite)
            })
            .map_err(|error| CoreError::Persistence(format!("read search cursor: {error}")))?;
        let candidate_sequence = cursor
            .and_then(|cursor| cursor.last_sequence)
            .map_or(0, |sequence| sequence + 1);
        let event = Event {
            id: EventId::new(),
            session_id,
            sequence: candidate_sequence,
            timestamp: now,
            payload,
        };
        let committed = session_files::append_frame(
            &self.db.session_files_root(),
            session_id,
            event,
            items,
            cursor,
            companion,
        )
        .map_err(|error| CoreError::Persistence(format!("append session file: {error}")))?;
        self.advance_call_index(session_id, cursor, &committed);
        let appended_rebuild_events = committed.rebuild_events;
        let event = committed.event;
        let last_sequence = committed.items.last().unwrap_or(&event).sequence;
        if committed.recovered_tail_bytes > 0 {
            tracing::warn!(
                %session_id,
                recovered_bytes = committed.recovered_tail_bytes,
                "discarded an incomplete session-file tail before append"
            );
        }
        let search_is_incremental = match search_cursor {
            None => event.sequence == 0,
            Some((generation, last_sequence, dirty)) => {
                !dirty
                    && generation == committed.generation
                    && last_sequence.map_or(event.sequence == 0, |sequence| {
                        sequence + 1 == event.sequence
                    })
            }
        };
        let rebuild_events = if search_is_incremental {
            None
        } else {
            appended_rebuild_events
        };

        let projection_result = self.db.with_conn(|c| {
            let tx = c.unchecked_transaction().map_err(map_sqlite)?;
            tx.execute(
                "UPDATE sessions SET updated_at = ?2 WHERE id = ?1",
                params![session_id.to_string(), now.as_millis()],
            )
            .map_err(map_sqlite)?;
            if matches!(&event.payload, EventPayload::SessionEnded { .. }) {
                tx.execute(
                    "UPDATE sessions SET ended_at = ?2 WHERE id = ?1",
                    params![session_id.to_string(), now.as_millis()],
                )
                .map_err(map_sqlite)?;
            }
            if matches!(&event.payload, EventPayload::SessionStarted { .. }) {
                tx.execute(
                    "UPDATE sessions SET ended_at = NULL WHERE id = ?1",
                    [session_id.to_string()],
                )
                .map_err(map_sqlite)?;
            }
            tx.execute(
                "INSERT INTO session_file_state
                    (session_id, generation, last_sequence, byte_size, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(session_id) DO UPDATE SET
                    generation=excluded.generation,
                    last_sequence=excluded.last_sequence,
                    byte_size=excluded.byte_size,
                    updated_at=excluded.updated_at",
                params![
                    session_id.to_string(),
                    committed.generation as i64,
                    last_sequence as i64,
                    committed.byte_len as i64,
                    now.as_millis()
                ],
            )
            .map_err(map_sqlite)?;
            if matches!(&event.payload,EventPayload::CompactionCheckpoint{checkpoint} if checkpoint.is_complete()) {
                tx.execute("INSERT OR REPLACE INTO session_model_cursors(session_id,generation,frame_offset,sequence,event_id,created_at,updated_at) VALUES (?1,?2,?3,?4,?5,?6,?6)",
                    params![session_id.to_string(),committed.generation,committed.frame_offset,event.sequence,event.id.to_string(),now.as_millis()]).map_err(map_sqlite)?;
            }
            if let Some(events) = rebuild_events.as_deref() {
                replace_search_index(&tx, session_id, events)?;
            } else {
                index_search_event(&tx, &event)?;
                for item in &committed.items {
                    index_search_event(&tx, item)?;
                }
            }
            tx.execute(
                "INSERT INTO session_search_cursors
                    (session_id, generation, last_sequence, dirty, updated_at)
                 VALUES (?1, ?2, ?3, 0, ?4)
                 ON CONFLICT(session_id) DO UPDATE SET
                    generation=excluded.generation,
                    last_sequence=excluded.last_sequence,
                    dirty=0,
                    updated_at=excluded.updated_at",
                params![
                    session_id.to_string(),
                    committed.generation as i64,
                    last_sequence as i64,
                    now.as_millis()
                ],
            )
            .map_err(map_sqlite)?;
            tx.commit().map_err(map_sqlite)
        });
        if let Err(error) = projection_result {
            tracing::error!(
                %session_id,
                sequence = event.sequence,
                %error,
                "session event committed but SQLite projection update failed"
            );
            if let Err(mark_error) = self.mark_search_dirty(
                session_id,
                committed.generation,
                search_cursor.and_then(|(_, sequence, _)| sequence),
                now,
            ) {
                tracing::error!(
                    %session_id,
                    %mark_error,
                    "failed to mark conversation search projection dirty"
                );
            }
        }
        Ok(std::iter::once(event).chain(committed.items).collect())
    }

    fn projected_cursor(&self, session_id: SessionId) -> Result<Option<SessionFileCursor>> {
        self.db.with_conn(|c| {
            c.query_row(
                "SELECT generation, last_sequence, byte_size
                 FROM session_file_state WHERE session_id = ?1",
                params![session_id.to_string()],
                |row| {
                    let generation: i64 = row.get(0)?;
                    let last_sequence: Option<i64> = row.get(1)?;
                    let byte_len: i64 = row.get(2)?;
                    Ok(SessionFileCursor {
                        generation: generation as u64,
                        last_sequence: last_sequence.map(|value| value as u64),
                        byte_len: byte_len as u64,
                    })
                },
            )
            .optional()
            .map_err(map_sqlite)
        })
    }

    /// Load all events for a session, ordered by sequence (for replay).
    pub fn load_session(&self, session_id: SessionId) -> Result<Vec<Event>> {
        self.read_from(session_id, 0)
    }

    /// Read one bounded page from the authoritative file under the same I/O and
    /// cross-process locks as replay. Never repairs or changes historical data.
    pub fn read_session_page(
        &self,
        session_id: SessionId,
        after_sequence: Option<u64>,
        cursor: Option<SessionPageCursor>,
        budget: SessionPageBudget,
    ) -> Result<SessionEventPage> {
        let _io = self
            .db
            .lock_session_io_for(std::time::Duration::from_secs(5))?;
        let root = self.db.session_files_root();
        let _file_lock = session_files::lock_session(&root, session_id)?;
        session_files::page::read(&root, session_id, after_sequence, cursor, budget)
    }

    /// Newest complete user turns, then older seeked windows of a frozen file cut.
    pub fn read_turn_history(
        &self,
        session_id: SessionId,
        cursor: Option<TurnHistoryCursor>,
        max_turns: usize,
    ) -> Result<TurnHistoryPage> {
        // This read mutates no session/SQLite projection. The existing per-session
        // OS lock already serializes append, rewrite and recycle across hosts;
        // do not hold the database-wide writer gate during a cold scan.
        let root = self.db.session_files_root();
        let _lock = session_files::lock_session(&root, session_id)?;
        session_files::turn_page::read(self.db, &root, session_id, cursor, max_turns)
    }

    /// A replay used for model continuation must not silently omit a torn
    /// legacy source/native group. Raw read_from remains available for diagnosis.
    pub fn load_session_for_model(&self, session_id: SessionId) -> Result<Vec<Event>> {
        let Some(loaded) = self.load_session_file(session_id)? else {
            return Ok(Vec::new());
        };
        crate::event_projection::projection_spans(&loaded.events, &loaded.projections, None)?;
        Ok(loaded.events)
    }

    /// Map a raw cursor to the end of its complete source/native commit group.
    /// Callers controlling workspace side effects hold SessionControl throughout.
    pub fn resolve_branch_sequence(
        &self,
        session_id: SessionId,
        sequence: Sequence,
    ) -> Result<Sequence> {
        let loaded = self
            .load_session_file(session_id)?
            .ok_or_else(|| CoreError::not_found(format!("session {session_id}")))?;
        if self.get_session(session_id)?.is_none() || loaded.events.is_empty() {
            return Err(CoreError::not_found(format!("session {session_id}")));
        }
        resolve_branch_sequence_from_loaded(session_id, &loaded, sequence)
    }

    /// Read events for a session starting at `from_sequence` (inclusive).
    /// Useful for incremental replay / tailing.
    pub fn read_from(&self, session_id: SessionId, from_sequence: Sequence) -> Result<Vec<Event>> {
        let Some(loaded) = self.load_session_file(session_id)? else {
            return Ok(Vec::new());
        };
        Ok(loaded
            .events
            .into_iter()
            .filter(|event| event.sequence >= from_sequence)
            .collect())
    }

    fn load_session_file(
        &self,
        session_id: SessionId,
    ) -> Result<Option<session_files::LoadedSessionFile>> {
        let _io = self
            .db
            .lock_session_io_for(std::time::Duration::from_secs(5))?;
        let _file_lock = session_files::lock_session(&self.db.session_files_root(), session_id)?;
        let Some(loaded) = session_files::load(&self.db.session_files_root(), session_id)? else {
            return Ok(None);
        };
        verify_contiguous(&loaded.events, session_id, 0)?;
        if loaded.recovered_tail_bytes > 0 {
            tracing::warn!(
                %session_id,
                recovered_bytes = loaded.recovered_tail_bytes,
                "discarded an incomplete session-file tail after an interrupted write"
            );
        }
        Ok(Some(loaded))
    }

    /// Fetch the session record.
    pub fn get_session(&self, session_id: SessionId) -> Result<Option<SessionRecord>> {
        self.get_session_with_budget(session_id, None)
    }

    pub fn get_session_bounded(
        &self,
        session_id: SessionId,
        max_bytes: usize,
    ) -> Result<Option<SessionRecord>> {
        self.get_session_with_budget(session_id, Some(max_bytes))
    }

    fn get_session_with_budget(
        &self,
        session_id: SessionId,
        max_bytes: Option<usize>,
    ) -> Result<Option<SessionRecord>> {
        self.db
            .with_conn(|connection| Self::read_session_record(connection, session_id, max_bytes))
    }

    fn read_session_record(
        connection: &rusqlite::Connection,
        session_id: SessionId,
        max_bytes: Option<usize>,
    ) -> Result<Option<SessionRecord>> {
        crate::bounded_read::one_on_connection(
            connection,
            "SELECT id,title,mode,project,created_at,updated_at,ended_at FROM sessions WHERE id=?1",
            params![session_id.to_string()],
            max_bytes,
            |row| {
                let id: String = row.get(0).map_err(map_sqlite)?;
                let mode: String = row.get(2).map_err(map_sqlite)?;
                let ended: Option<i64> = row.get(6).map_err(map_sqlite)?;
                Ok(SessionRecord {
                    id: id
                        .parse::<SessionId>()
                        .map_err(|error| CoreError::Persistence(error.to_string()))?,
                    title: row.get(1).map_err(map_sqlite)?,
                    mode: parse_mode(&mode),
                    project: row.get(3).map_err(map_sqlite)?,
                    created_at: Timestamp::from_millis(row.get(4).map_err(map_sqlite)?),
                    updated_at: Timestamp::from_millis(row.get(5).map_err(map_sqlite)?),
                    ended_at: ended.map(Timestamp::from_millis),
                })
            },
        )
    }

    /// Keep the current interactive environment separate from the immutable
    /// creation mode recorded by SessionStarted. Never convert special sessions.
    pub fn set_remote_execution(&self, session_id: SessionId, remote: bool) -> Result<()> {
        let _lock = session_files::lock_session(&self.db.session_files_root(), session_id)?;
        let mode = if remote {
            SessionMode::Remote
        } else {
            SessionMode::Normal
        };
        self.db.with_conn(|c| {
            let changed = c
                .execute(
                    "UPDATE sessions SET mode = ?2 WHERE id = ?1
                 AND mode IN ('normal', 'remote') AND ended_at IS NULL",
                    params![session_id.to_string(), mode.label()],
                )
                .map_err(map_sqlite)?;
            if changed != 1 {
                return Err(CoreError::invalid(
                    "session cannot change execution environment",
                ));
            }
            Ok(())
        })
    }

    /// Update a session's display title.
    pub fn rename_session(
        &self,
        session_id: SessionId,
        title: Option<&str>,
        now: Timestamp,
    ) -> Result<bool> {
        self.db.with_conn(|c| {
            let changed = c
                .execute(
                    "UPDATE sessions SET title = ?2, updated_at = ?3 WHERE id = ?1",
                    params![session_id.to_string(), title, now.as_millis()],
                )
                .map_err(map_sqlite)?;
            Ok(changed > 0)
        })
    }

    /// List active file-backed sessions, most recently updated first. Legacy
    /// rows without a source file and recycled sessions remain hidden from
    /// every caller, including CLI and harness thread listings.
    pub fn list_sessions(&self) -> Result<Vec<SessionRecord>> {
        self.list_projected_sessions(false)
    }

    /// Metadata-only summaries for the desktop. Projected event presence is
    /// not a promise that the transcript is readable or valid; opening it is
    /// still strict. Do not turn listing into a full-library replay.
    pub fn list_nonempty_sessions(&self) -> Result<Vec<SessionRecord>> {
        self.list_projected_sessions(true)
    }

    fn list_projected_sessions(&self, nonempty: bool) -> Result<Vec<SessionRecord>> {
        let records = self.db.with_conn(|c| {
            let mut stmt = c
                .prepare(
                    "SELECT s.id, s.title, s.mode, s.project, s.created_at,
                            s.updated_at, s.ended_at
                     FROM sessions s
                     JOIN session_file_state f ON f.session_id = s.id
                     WHERE (?1=0 OR f.last_sequence IS NOT NULL)
                     ORDER BY s.updated_at DESC",
                )
                .map_err(map_sqlite)?;
            let rows = stmt
                .query_map([nonempty], |row| {
                    let id_str: String = row.get(0)?;
                    let title: Option<String> = row.get(1)?;
                    let mode: String = row.get(2)?;
                    let project: Option<String> = row.get(3)?;
                    let created: i64 = row.get(4)?;
                    let updated: i64 = row.get(5)?;
                    let ended: Option<i64> = row.get(6)?;
                    Ok((id_str, title, mode, project, created, updated, ended))
                })
                .map_err(map_sqlite)?;

            let mut out = Vec::new();
            for row in rows {
                let (id_str, title, mode, project, created, updated, ended) =
                    row.map_err(map_sqlite)?;
                let id = id_str
                    .parse::<SessionId>()
                    .map_err(|e| CoreError::Persistence(e.to_string()))?;
                out.push(SessionRecord {
                    id,
                    title,
                    mode: parse_mode(&mode),
                    project,
                    created_at: Timestamp::from_millis(created),
                    updated_at: Timestamp::from_millis(updated),
                    ended_at: ended.map(Timestamp::from_millis),
                });
            }
            Ok(out)
        })?;
        let root = self.db.session_files_root();
        let mut visible = Vec::with_capacity(records.len());
        for record in records {
            match session_files::current_cursor(&root, record.id) {
                Ok(Some(_)) => visible.push(record),
                Ok(None) => {}
                Err(error) => {
                    // A metadata-only view may retain an unavailable history
                    // as a selectable summary, never publish its content. The
                    // same health owner records the file-local failure.
                    self.quarantine_search_file(record.id, &error)?;
                    visible.push(record);
                }
            }
        }
        Ok(visible)
    }

    /// Count of events in a session.
    pub fn event_count(&self, session_id: SessionId) -> Result<u64> {
        let _io = self.db.lock_session_io()?;
        let _file_lock = session_files::lock_session(&self.db.session_files_root(), session_id)?;
        let Some(physical) =
            session_files::current_cursor(&self.db.session_files_root(), session_id)?
        else {
            return Ok(0);
        };
        if let Some(projected) = self.projected_cursor(session_id)? {
            if projected.generation == physical.generation
                && projected.byte_len == physical.byte_len
            {
                return Ok(projected.last_sequence.map_or(0, |sequence| sequence + 1));
            }
        }
        Ok(
            session_files::load(&self.db.session_files_root(), session_id)?
                .map(|loaded| loaded.events.len() as u64)
                .unwrap_or(0),
        )
    }

    /// Atomically move a session's authoritative files into the managed
    /// recycle area. Metadata remains intact so archive restore stays on the
    /// existing session id and projection chain.
    pub fn trash_session(&self, session_id: SessionId, deleted_at: Timestamp) -> Result<bool> {
        let _io = self.db.lock_session_io()?;
        let _file_lock = session_files::lock_session(&self.db.session_files_root(), session_id)?;
        if self.get_session(session_id)?.is_none() {
            return Err(CoreError::not_found(format!(
                "session {session_id} does not exist"
            )));
        }
        let changed = session_files::move_to_trash(
            &self.db.session_files_root(),
            session_id,
            deleted_at.as_millis(),
        )?;
        if changed {
            self.db.with_conn(|c| {
                c.execute(
                    "UPDATE session_search_cursors SET dirty=1 WHERE session_id=?1",
                    [session_id.to_string()],
                )
                .map_err(map_sqlite)?;
                Ok(())
            })?;
            self.catalog_changed()?;
        }
        Ok(changed)
    }

    /// Ensure the authoritative file is active, restoring its newest recycled
    /// generation if needed. Returns false only when neither location has it.
    pub fn restore_trashed_session(&self, session_id: SessionId) -> Result<bool> {
        let _io = self.db.lock_session_io()?;
        let _file_lock = session_files::lock_session(&self.db.session_files_root(), session_id)?;
        if session_files::current_cursor(&self.db.session_files_root(), session_id)?.is_some() {
            return Ok(true);
        }
        let changed = session_files::restore_from_trash(&self.db.session_files_root(), session_id)?;
        if changed {
            self.db.with_conn(|c| {
                c.execute(
                    "UPDATE session_search_cursors SET dirty=1 WHERE session_id=?1",
                    [session_id.to_string()],
                )
                .map_err(map_sqlite)?;
                Ok(())
            })?;
            self.catalog_changed()?;
        }
        Ok(changed)
    }

    /// Inspect the recycle area for a session without altering its files.
    pub fn trashed_session_deleted_at(&self, session_id: SessionId) -> Result<Option<Timestamp>> {
        let _io = self.db.lock_session_io()?;
        let _file_lock = session_files::lock_session(&self.db.session_files_root(), session_id)?;
        if session_files::current_cursor(&self.db.session_files_root(), session_id)?.is_some() {
            return Ok(None);
        }
        Ok(
            session_files::latest_trash_timestamp(&self.db.session_files_root(), session_id)?
                .map(Timestamp::from_millis),
        )
    }

    /// Permanently remove recycled session directories older than `cutoff`.
    pub fn purge_trashed_sessions_before(&self, cutoff: Timestamp) -> Result<u64> {
        let _retention = self.db.lock_tool_result_retention()?;
        let _io = self.db.lock_session_io()?;
        session_files::purge_trash_before(&self.db.session_files_root(), cutoff.as_millis())
    }

    /// Remove the SQLite metadata and rebuildable projections for a session
    /// whose recycled source file has passed its retention window.
    pub fn purge_deleted_session_metadata(&self, session_id: SessionId) -> Result<bool> {
        let _retention = self.db.lock_tool_result_retention()?;
        let _io = self.db.lock_session_io()?;
        let root = self.db.session_files_root();
        let _file_lock = session_files::lock_session(&root, session_id)?;
        if session_files::current_cursor(&root, session_id)?.is_some()
            || session_files::latest_trash_timestamp(&root, session_id)?.is_some()
        {
            return Ok(false);
        }
        self.db.with_conn(|c| {
            let tx = c.unchecked_transaction().map_err(map_sqlite)?;
            // Forks may still carry these exact immutable result references.
            // Keep the existing artifact index through the run FK cascade;
            // reachability GC, not owner deletion, decides when bytes expire.
            tx.execute(
                "UPDATE artifacts SET run_id=NULL WHERE kind='tool_result' AND run_id IN
                    (SELECT id FROM runs WHERE session_id=?1)",
                params![session_id.to_string()],
            )
            .map_err(map_sqlite)?;
            tx.execute(
                "DELETE FROM session_search_fts
                 WHERE CAST(doc_id AS INTEGER) IN
                    (SELECT id FROM session_search_docs WHERE session_id = ?1)",
                params![session_id.to_string()],
            )
            .map_err(map_sqlite)?;
            let deleted = tx
                .execute(
                    "DELETE FROM sessions WHERE id = ?1",
                    params![session_id.to_string()],
                )
                .map_err(map_sqlite)?;
            tx.commit().map_err(map_sqlite)?;
            Ok(deleted > 0)
        })
    }

    /// Search settled conversation content through the rebuildable FTS index.
    /// Exact snippets are reconstructed from the authoritative session file.
    pub fn search(
        &self,
        query: &str,
        scope: SessionSearchScope<'_>,
        limit: usize,
    ) -> Result<Vec<SessionSearchHit>> {
        self.search_with_status(query, scope, limit)?
            .require_complete()
    }

    /// Explicitly incomplete results never pretend that unavailable histories
    /// were searched. Legacy `search` remains strict for existing Rust callers.
    pub fn search_with_status(
        &self,
        query: &str,
        scope: SessionSearchScope<'_>,
        limit: usize,
    ) -> Result<SessionSearchReport> {
        self.search_with_control(query, scope, limit, &SessionSearchControl::default())
    }

    pub fn search_with_control(
        &self,
        query: &str,
        scope: SessionSearchScope<'_>,
        limit: usize,
        control: &SessionSearchControl<'_>,
    ) -> Result<SessionSearchReport> {
        self.search_with_control_filtered(query, scope, limit, control, None)
    }

    /// Apply caller-owned visibility before maintenance, ranking/limit and
    /// health reporting. Legacy/tool callers keep their unfiltered semantics.
    pub fn search_with_control_filtered(
        &self,
        query: &str,
        scope: SessionSearchScope<'_>,
        limit: usize,
        control: &SessionSearchControl<'_>,
        filter: Option<SessionSearchFilter<'_>>,
    ) -> Result<SessionSearchReport> {
        control.check_cancelled()?;
        let started = std::time::Instant::now();
        let selection = SearchSelection::new(scope, filter)?;
        let deadline = started + control.timeout;
        let query = query.trim();
        if query.is_empty() {
            if control.validation == SearchValidation::AllHistories {
                return Err(CoreError::invalid(
                    "history validation requires a nonempty search query",
                ));
            }
            return Ok(SessionSearchReport {
                validation: control.validation,
                ..Default::default()
            });
        }
        // Retain the existing cooperative maintenance/snippet budgets.
        self.repair_search_indexes(&selection, control, started + control.timeout * 2 / 3)?;
        control.check_cancelled()?;
        let limit = limit.clamp(1, 100) as i64;
        let candidates = self.search_candidates(query, limit, &selection, control)?;

        let mut hits = Vec::with_capacity(candidates.len());
        let mut deferred = std::collections::BTreeSet::new();
        for (session, sequence, role, timestamp) in candidates {
            control.check_cancelled()?;
            let session_id = session.id;
            let Some(events) = self.read_search_context(
                session_id,
                sequence.saturating_sub(2),
                sequence.saturating_add(2),
                &control.file_read(deadline),
            )?
            else {
                // A valid source can be recycled after maintenance/selection.
                // Keep that request explicitly partial without persisting a
                // false missing/corrupt marker for intentional recycle.
                deferred.insert(session_id);
                continue;
            };
            let Some(event) = events.iter().find(|event| event.sequence == sequence) else {
                self.quarantine_search_file(
                    session_id,
                    &CoreError::not_found("search source event unavailable"),
                )?;
                continue;
            };
            let Some((_, content)) = search_document(event) else {
                deferred.insert(session_id);
                continue;
            };
            hits.push(SessionSearchHit {
                session,
                sequence,
                role,
                timestamp,
                snippet: make_snippet(&content, query, 240),
                context: events,
            });
        }
        control.check_cancelled()?;
        let mut unavailable: std::collections::BTreeMap<_, _> = self
            .search_file_issues_selected(&selection)?
            .into_iter()
            .map(|issue| (issue.session_id, issue))
            .collect();
        for session_id in deferred {
            // Preserve a more specific health cause (corrupt/busy/etc.). The
            // transient fallback belongs only to this report, not the store.
            unavailable.entry(session_id).or_insert(SessionSearchIssue {
                session_id,
                kind: SessionSearchIssueKind::Deferred,
            });
        }
        Ok(SessionSearchReport {
            hits,
            unavailable: unavailable.into_values().collect(),
            validation: control.validation,
        })
    }

    fn mark_search_dirty(
        &self,
        session_id: SessionId,
        generation: u64,
        last_sequence: Option<u64>,
        now: Timestamp,
    ) -> Result<()> {
        self.db.with_conn(|c| {
            c.execute(
                "INSERT INTO session_search_cursors
                    (session_id, generation, last_sequence, dirty, updated_at)
                 VALUES (?1, ?2, ?3, 1, ?4)
                 ON CONFLICT(session_id) DO UPDATE SET dirty=1, updated_at=excluded.updated_at",
                params![
                    session_id.to_string(),
                    generation as i64,
                    last_sequence.map(|value| value as i64),
                    now.as_millis()
                ],
            )
            .map_err(map_sqlite)?;
            Ok(())
        })
    }

    pub(crate) fn recover_orphaned_session_files(&self) -> Result<()> {
        for session_id in session_files::list_active_session_ids(&self.db.session_files_root())? {
            if self.projected_cursor(session_id)?.is_some() {
                continue;
            }
            let Some(_io) = self.db.try_lock_session_io()? else {
                self.mark_search_unavailable(session_id, SessionSearchIssueKind::Busy)?;
                continue;
            };
            let _file_lock = match session_files::try_lock_session_scope(
                &self.db.session_files_root(),
                session_id,
                "lock",
                true,
            ) {
                Ok(Some(guard)) => guard,
                Ok(None) => {
                    self.mark_search_unavailable(session_id, SessionSearchIssueKind::Busy)?;
                    continue;
                }
                Err(error) => {
                    self.quarantine_search_file(session_id, &error)?;
                    continue;
                }
            };
            if self.projected_cursor(session_id)?.is_some() {
                continue;
            }
            let loaded = match session_files::try_visit_for_maintenance(
                &self.db.session_files_root(),
                session_id,
                &SessionSearchControl::default()
                    .file_read(std::time::Instant::now() + std::time::Duration::from_secs(1)),
                &mut |_, _| Ok(()),
            ) {
                Ok(Some(loaded)) => loaded,
                Ok(None) => continue,
                Err(error) => {
                    self.quarantine_maintenance_read(session_id, &error)?;
                    continue;
                }
            };
            let updated_at = loaded.updated_at.as_millis();
            let ended_at = loaded.ended_at.map(|t| t.as_millis());
            self.db.with_conn(|c| {
                let tx = c.unchecked_transaction().map_err(map_sqlite)?;
                tx.execute(
                    "INSERT INTO sessions
                        (id, title, mode, project, created_at, updated_at, ended_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                     ON CONFLICT(id) DO UPDATE SET
                        title=excluded.title,
                        mode=CASE WHEN sessions.mode IN ('normal', 'remote')
                             AND excluded.mode IN ('normal', 'remote')
                             THEN sessions.mode ELSE excluded.mode END,
                        project=excluded.project,
                        created_at=excluded.created_at,
                        updated_at=excluded.updated_at,
                        ended_at=excluded.ended_at",
                    params![
                        session_id.to_string(),
                        loaded.header.title,
                        loaded.header.mode.label(),
                        loaded.header.project,
                        loaded.header.created_at.as_millis(),
                        updated_at,
                        ended_at,
                    ],
                )
                .map_err(map_sqlite)?;
                tx.execute(
                    "INSERT INTO session_file_state
                        (session_id, generation, last_sequence, byte_size, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        session_id.to_string(),
                        loaded.generation as i64,
                        loaded.last_sequence.map(|s| s as i64),
                        loaded.byte_len as i64,
                        updated_at,
                    ],
                )
                .map_err(map_sqlite)?;
                tx.execute(
                    "DELETE FROM documents WHERE collection='session_file_health_v1' AND id=?1",
                    [session_id.to_string()],
                )
                .map_err(map_sqlite)?;
                tx.commit().map_err(map_sqlite)
            })?;
            tracing::warn!(%session_id, "recovered session metadata from authoritative file");
        }
        Ok(())
    }

    /// Distinct project paths that have at least one session, each with its
    /// most-recent session update time (for ordering projects in the sidebar).
    /// Sessions with no project are excluded.
    pub fn distinct_projects(&self) -> Result<Vec<(String, Timestamp)>> {
        self.db.with_conn(|c| {
            let mut stmt = c
                .prepare(
                    "SELECT project, MAX(updated_at) AS last_updated
                     FROM sessions
                     WHERE project IS NOT NULL AND project <> ''
                     GROUP BY project
                     ORDER BY last_updated DESC",
                )
                .map_err(map_sqlite)?;
            let rows = stmt
                .query_map([], |row| {
                    let project: String = row.get(0)?;
                    let last: i64 = row.get(1)?;
                    Ok((project, last))
                })
                .map_err(map_sqlite)?;
            let mut out = Vec::new();
            for row in rows {
                let (project, last) = row.map_err(map_sqlite)?;
                out.push((project, Timestamp::from_millis(last)));
            }
            Ok(out)
        })
    }

    /// Copy events `0..=until_seq` of `source_id` into a freshly-created
    /// session `new_id`, preserving payloads, ordering, and original
    /// timestamps. The new session carries the source's title + run mode.
    /// An anchor inside a source/projection group keeps that complete group.
    ///
    /// This is the **non-destructive** storage primitive behind session
    /// *fork* (branching) and *rewind-to-new-branch*: the source stream is
    /// never touched, so the full history remains replayable.
    pub fn fork_session(
        &self,
        source_id: SessionId,
        new_id: SessionId,
        until_seq: Sequence,
        now: Timestamp,
    ) -> Result<()> {
        self.begin_control(source_id)?
            .fork_session(new_id, until_seq, now)
    }

    fn fork_session_in_control(
        &self,
        source_id: SessionId,
        new_id: SessionId,
        until_seq: Sequence,
        now: Timestamp,
    ) -> Result<()> {
        let _retention = self.db.lock_tool_result_retention()?;
        let record = self
            .get_session(source_id)?
            .ok_or_else(|| CoreError::not_found(format!("session {source_id} does not exist")))?;
        let loaded = self
            .load_session_file(source_id)?
            .ok_or_else(|| CoreError::not_found(format!("session {source_id}")))?;
        let until_seq = resolve_branch_sequence_from_loaded(source_id, &loaded, until_seq)?;
        let projections = crate::event_projection::projection_spans(
            &loaded.events,
            &loaded.projections,
            Some(until_seq),
        )?;
        let until_seq = crate::event_projection::complete_boundary(until_seq, &projections);
        let projections: Vec<_> = projections
            .into_iter()
            .filter(|span| span.end <= until_seq)
            .collect();
        let events = loaded.events;
        if events.is_empty() {
            return Err(CoreError::not_found(format!("session {source_id}")));
        }

        let mut events = events
            .into_iter()
            .filter(|event| event.sequence <= until_seq)
            .enumerate()
            .map(|(sequence, event)| Event {
                id: EventId::new(),
                session_id: new_id,
                sequence: sequence as u64,
                timestamp: event.timestamp,
                payload: event.payload,
            })
            .collect::<Vec<_>>();
        if events
            .iter()
            .rev()
            .find_map(|event| event.payload.session_lifecycle_ended())
            .unwrap_or(false)
        {
            events.push(Event {
                id: EventId::new(),
                session_id: new_id,
                sequence: events.len() as u64,
                timestamp: now,
                payload: EventPayload::SessionStarted {
                    title: record.title.clone(),
                    mode: record.mode,
                },
            });
        }
        let _io = self.db.lock_session_io()?;
        let root = self.db.session_files_root();
        let _file_lock = session_files::lock_session(&root, new_id)?;
        if self.get_session(new_id)?.is_some()
            || session_files::current_cursor(&root, new_id)?.is_some()
        {
            return Err(CoreError::invalid(format!(
                "fork target already exists: {new_id}"
            )));
        }
        let (staging, prepared) = session_files::prepare_fork(
            &root,
            SessionFileHeader {
                id: new_id,
                title: record.title.clone(),
                mode: record.mode,
                project: record.project.clone(),
                created_at: now,
                execution_config: loaded.header.execution_config,
                plan_mode_version: loaded.header.plan_mode_version,
            },
            events,
            projections,
        )?;
        let destination = session_files::session_dir(&root, new_id);
        self.db.with_conn(|connection| {
            let tx = connection.unchecked_transaction().map_err(map_sqlite)?;
            let updated_at = prepared.events.last().map_or(now.as_millis(), |event| event.timestamp.as_millis());
            let ended_at = prepared.events.iter().rev().find_map(|event|
                event.payload.session_lifecycle_ended().map(|ended| ended.then_some(event.timestamp.as_millis()))).flatten();
            tx.execute("INSERT INTO sessions (id, title, mode, project, created_at, updated_at, ended_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![new_id.to_string(), record.title, record.mode.label(), record.project, now.as_millis(), updated_at, ended_at]).map_err(map_sqlite)?;
            let last_sequence = prepared.events.last().map(|event| event.sequence as i64);
            tx.execute("INSERT INTO session_file_state (session_id, generation, last_sequence, byte_size, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![new_id.to_string(), prepared.generation as i64, last_sequence, prepared.byte_len as i64, updated_at]).map_err(map_sqlite)?;
            replace_search_index(&tx, new_id, &prepared.events)?;
            tx.execute("INSERT INTO session_search_cursors (session_id, generation, last_sequence, dirty, updated_at) VALUES (?1, ?2, ?3, 0, ?4)",
                params![new_id.to_string(), prepared.generation as i64, last_sequence, updated_at]).map_err(map_sqlite)?;
            crate::fs_commit::rename_no_replace(staging.path(), &destination).map_err(|error| CoreError::Persistence(format!("publish fork prefix: {error}")))?;
            if let Err(error) = tx.commit() {
                // A failed SQLite commit must not leave an active partial child
                // for startup discovery. The staged prefix is derived data;
                // source history and workspace recovery copies remain intact.
                if let Err(rollback) = crate::fs_commit::rename_no_replace(&destination, staging.path()) {
                    return Err(CoreError::Persistence(format!("fork metadata commit failed: {error}; unpublish failed: {rollback}; derived fork retained at {}", destination.display())));
                }
                return Err(map_sqlite(error));
            }
            Ok(())
        })
    }

    /// Discard every event of `session_id` with sequence strictly greater than
    /// `keep_through`, returning the number of events removed. Sequences
    /// stay contiguous through the complete projection group containing the
    /// requested anchor, so later appends continue gaplessly.
    ///
    /// This is the one deliberate exception to the append-only rule and is
    /// reachable only through an explicit, user-initiated **rewind** of an open
    /// session. Ended/ending sessions are read-only; fork instead. `updated_at`
    /// is reset to the timestamp of the new tail event.
    pub fn truncate_after(&self, session_id: SessionId, keep_through: Sequence) -> Result<u64> {
        self.begin_control(session_id)?.truncate_after(keep_through)
    }

    fn truncate_after_in_control(
        &self,
        session_id: SessionId,
        keep_through: Sequence,
    ) -> Result<u64> {
        crate::run_store::RunStore::new(self.db).require_session_open(&session_id.to_string())?;
        let _io = self.db.lock_session_io()?;
        let _file_lock = session_files::lock_session(&self.db.session_files_root(), session_id)?;
        if self.get_session(session_id)?.is_none() {
            return Err(CoreError::not_found(format!(
                "session {session_id} does not exist"
            )));
        }
        let loaded = session_files::load(&self.db.session_files_root(), session_id)?
            .ok_or_else(|| CoreError::not_found(format!("session {session_id}")))?;
        let keep_through = resolve_branch_sequence_from_loaded(session_id, &loaded, keep_through)?;
        let (rewritten, removed) =
            session_files::rewrite_prefix(&self.db.session_files_root(), session_id, keep_through)?;
        let tail_ts = rewritten
            .events
            .last()
            .map(|event| event.timestamp.as_millis());
        let updated_at = tail_ts.unwrap_or(rewritten.header.created_at.as_millis());
        let last_sequence = rewritten.events.last().map(|event| event.sequence as i64);
        let projection_result = self.db.with_conn(|c| {
            let tx = c.unchecked_transaction().map_err(map_sqlite)?;
            tx.execute(
                "UPDATE sessions SET ended_at = NULL, updated_at = ?2 WHERE id = ?1",
                params![session_id.to_string(), updated_at],
            )
            .map_err(map_sqlite)?;
            tx.execute(
                "UPDATE session_file_state
                 SET generation = ?2, last_sequence = ?3, byte_size = ?4, updated_at = ?5
                 WHERE session_id = ?1",
                params![
                    session_id.to_string(),
                    rewritten.generation as i64,
                    last_sequence,
                    rewritten.byte_len as i64,
                    updated_at
                ],
            )
            .map_err(map_sqlite)?;
            replace_search_index(&tx, session_id, &rewritten.events)?;
            tx.execute(
                "INSERT INTO session_search_cursors
                    (session_id, generation, last_sequence, dirty, updated_at)
                 VALUES (?1, ?2, ?3, 0, ?4)
                 ON CONFLICT(session_id) DO UPDATE SET
                    generation=excluded.generation,
                    last_sequence=excluded.last_sequence,
                    dirty=0,
                    updated_at=excluded.updated_at",
                params![
                    session_id.to_string(),
                    rewritten.generation as i64,
                    last_sequence,
                    updated_at
                ],
            )
            .map_err(map_sqlite)?;
            tx.commit().map_err(map_sqlite)
        });
        if let Err(error) = projection_result {
            tracing::error!(
                %session_id,
                %error,
                "session rewind committed but SQLite projection update failed"
            );
        } else if let Err(error) = session_files::prune_older_generations(
            &self.db.session_files_root(),
            session_id,
            rewritten.generation,
        ) {
            tracing::warn!(%session_id, %error, "could not remove obsolete session generations");
        }
        Ok(removed)
    }

    /// Re-point every session of `old_project` at `new_project` and return how
    /// many moved.
    ///
    /// The session file header is the truth for the project binding —
    /// [`Self::recover_orphaned_session_files`] re-derives the row from it — so
    /// each file is re-stamped first and the SQLite projection follows. A
    /// failed projection update leaves the row on the old project, which the
    /// next attempt selects again.
    pub fn move_project_sessions(&self, old_project: &str, new_project: &str) -> Result<u32> {
        let targets: Vec<SessionId> = self.db.with_conn(|c| {
            let mut stmt = c
                .prepare(
                    "SELECT s.id FROM sessions s
                     JOIN session_file_state f ON f.session_id = s.id
                     WHERE s.project = ?1",
                )
                .map_err(map_sqlite)?;
            let rows = stmt
                .query_map(params![old_project], |row| row.get::<_, String>(0))
                .map_err(map_sqlite)?;
            let mut ids = Vec::new();
            for row in rows {
                let raw = row.map_err(map_sqlite)?;
                let id = raw
                    .parse::<SessionId>()
                    .map_err(|e| CoreError::Persistence(e.to_string()))?;
                ids.push(id);
            }
            Ok(ids)
        })?;
        for session_id in &targets {
            self.move_session_project(*session_id, new_project)?;
        }
        Ok(targets.len() as u32)
    }

    fn move_session_project(&self, session_id: SessionId, new_project: &str) -> Result<()> {
        let _io = self.db.lock_session_io()?;
        let _file_lock = session_files::lock_session(&self.db.session_files_root(), session_id)?;
        let rewritten = session_files::rewrite_header_project(
            &self.db.session_files_root(),
            session_id,
            new_project,
        )?;
        let projection_result = self.db.with_conn(|c| {
            let tx = c.unchecked_transaction().map_err(map_sqlite)?;
            tx.execute(
                "UPDATE sessions SET project = ?2 WHERE id = ?1",
                params![session_id.to_string(), new_project],
            )
            .map_err(map_sqlite)?;
            tx.execute(
                "UPDATE session_file_state SET generation = ?2, byte_size = ?3 WHERE session_id = ?1",
                params![
                    session_id.to_string(),
                    rewritten.generation as i64,
                    rewritten.byte_len as i64
                ],
            )
            .map_err(map_sqlite)?;
            tx.commit().map_err(map_sqlite)
        });
        if let Err(error) = projection_result {
            tracing::error!(
                %session_id,
                %error,
                "session project header moved but SQLite projection update failed"
            );
            return Err(error);
        }
        if let Err(error) = session_files::prune_older_generations(
            &self.db.session_files_root(),
            session_id,
            rewritten.generation,
        ) {
            tracing::warn!(%session_id, %error, "could not remove obsolete session generations");
        }
        Ok(())
    }
}

fn history_digest(events: &[Event]) -> Result<[u8; 32]> {
    let mut digest = Sha256::new();
    for event in events {
        let bytes = serde_json::to_vec(event)?;
        digest.update((bytes.len() as u64).to_le_bytes());
        digest.update(bytes);
    }
    Ok(digest.finalize().into())
}

fn validate_compaction_candidate(
    session_id: SessionId,
    expected: SessionVersion,
    payload: &EventPayload,
) -> Result<()> {
    let EventPayload::CompactionCheckpoint { checkpoint } = payload else {
        return Ok(());
    };
    if checkpoint.checkpoint_id.trim().is_empty() {
        return Err(CoreError::invalid("compaction checkpoint id is empty"));
    }
    if checkpoint.session_id != session_id || expected.session_id != session_id {
        return Err(CoreError::invalid(
            "compaction checkpoint belongs to a different session",
        ));
    }
    if checkpoint.generation_before != expected.generation
        || checkpoint.generation_after != expected.generation
        || checkpoint.source_last_sequence != expected.last_sequence
        || checkpoint.source_event_count != expected.event_count
        || checkpoint.source_history_digest != format_history_digest(&expected.history_digest)
    {
        return Err(CoreError::invalid(
            "compaction checkpoint source version does not match the captured session version",
        ));
    }
    if !checkpoint.is_complete()
        || checkpoint.window_number != expected.window_number.saturating_add(1)
        || checkpoint.first_kept_sequence > expected.event_count
    {
        return Err(CoreError::invalid(
            "incomplete compaction checkpoint or invalid window",
        ));
    }
    Ok(())
}

fn format_history_digest(digest: &[u8; 32]) -> String {
    let mut text = String::from("sha256:");
    for byte in digest {
        use std::fmt::Write;
        let _ = write!(text, "{byte:02x}");
    }
    text
}

fn replace_search_index(
    connection: &rusqlite::Connection,
    session_id: SessionId,
    events: &[Event],
) -> Result<()> {
    replace_search_index_controlled(connection, session_id, events, &|| Ok(()))
}

fn replace_search_index_controlled(
    connection: &rusqlite::Connection,
    session_id: SessionId,
    events: &[Event],
    checkpoint: &dyn Fn() -> Result<()>,
) -> Result<()> {
    checkpoint()?;
    connection
        .execute(
            "DELETE FROM session_search_fts
             WHERE CAST(doc_id AS INTEGER) IN
                (SELECT id FROM session_search_docs WHERE session_id = ?1)",
            params![session_id.to_string()],
        )
        .map_err(map_sqlite)?;
    connection
        .execute(
            "DELETE FROM session_search_cjk_bigrams
             WHERE doc_id IN
                (SELECT id FROM session_search_docs WHERE session_id = ?1)",
            params![session_id.to_string()],
        )
        .map_err(map_sqlite)?;
    connection
        .execute(
            "DELETE FROM session_search_docs WHERE session_id = ?1",
            params![session_id.to_string()],
        )
        .map_err(map_sqlite)?;
    for event in events {
        checkpoint()?;
        index_search_event_controlled(connection, event, checkpoint)?;
    }
    Ok(())
}

fn index_search_event(connection: &rusqlite::Connection, event: &Event) -> Result<()> {
    index_search_event_controlled(connection, event, &|| Ok(()))
}

fn index_search_event_controlled(
    connection: &rusqlite::Connection,
    event: &Event,
    checkpoint: &dyn Fn() -> Result<()>,
) -> Result<()> {
    checkpoint()?;
    let Some((role, content)) = search_document(event) else {
        return Ok(());
    };
    if content.trim().is_empty() {
        return Ok(());
    }
    let mut digest = Sha256::new();
    for chunk in content.as_bytes().chunks(64 * 1024) {
        checkpoint()?;
        digest.update(chunk);
    }
    let content_hash = format!("{:x}", digest.finalize());
    let inserted = connection
        .execute(
            "INSERT OR IGNORE INTO session_search_docs
                (session_id, sequence, role, timestamp, content_hash)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                event.session_id.to_string(),
                event.sequence as i64,
                role.map(|value| value.as_str()),
                event.timestamp.as_millis(),
                content_hash
            ],
        )
        .map_err(map_sqlite)?;
    if inserted == 0 {
        return Ok(());
    }
    let doc_id: i64 = connection
        .query_row(
            "SELECT id FROM session_search_docs WHERE session_id = ?1 AND sequence = ?2",
            params![event.session_id.to_string(), event.sequence as i64],
            |row| row.get(0),
        )
        .map_err(map_sqlite)?;
    connection
        .execute(
            "INSERT INTO session_search_fts(doc_id, content) VALUES (?1, ?2)",
            params![doc_id, content],
        )
        .map_err(map_sqlite)?;
    let mut bigrams = std::collections::BTreeSet::new();
    let mut previous = None;
    for (index, character) in content.chars().enumerate() {
        if index % 1024 == 0 {
            checkpoint()?;
        }
        if let Some(before) = previous.filter(|before| is_cjk(*before) && is_cjk(character)) {
            bigrams.insert(format!("{before}{character}"));
        }
        previous = Some(character);
    }
    for gram in bigrams {
        checkpoint()?;
        connection
            .execute(
                "INSERT OR IGNORE INTO session_search_cjk_bigrams(doc_id, gram)
                 VALUES (?1, ?2)",
                params![doc_id, gram],
            )
            .map_err(map_sqlite)?;
    }
    Ok(())
}

fn search_document(event: &Event) -> Option<(Option<Role>, String)> {
    match &event.payload {
        EventPayload::MessageAppended { message }
            if matches!(message.role, Role::User | Role::Assistant)
                || (message.role == Role::System
                    && message
                        .content
                        .starts_with("[Earlier conversation compacted")) =>
        {
            Some((Some(message.role), message.content.clone()))
        }
        EventPayload::ToolCallRequested { call } => {
            let arguments = json_shape(&call.arguments);
            Some((None, format!("tool {} requested {arguments}", call.name)))
        }
        EventPayload::ToolCallCompleted {
            call_id,
            ok,
            output,
            ..
        } => Some((
            None,
            format!(
                "tool call {call_id} {} {}{}",
                if *ok { "completed" } else { "failed" },
                json_shape(output),
                tool_output_preview(output)
                    .map(|preview| format!(" preview {preview}"))
                    .unwrap_or_default()
            ),
        )),
        _ => None,
    }
}

/// Only explicit status/summary fields are eligible for the FTS projection.
/// In particular, file contents, stdout, patches, and arbitrary result bodies
/// remain solely in the authoritative session file.
fn tool_output_preview(output: &serde_json::Value) -> Option<String> {
    let object = output.as_object()?;
    let text = ["summary", "message", "status"]
        .iter()
        .filter_map(|key| object.get(*key).and_then(serde_json::Value::as_str))
        .find(|value| !value.trim().is_empty())?;
    let mut redacted = String::new();
    let mut redact_next = false;
    for token in text.split_whitespace() {
        if !redacted.is_empty() {
            redacted.push(' ');
        }
        let lower = token.to_ascii_lowercase();
        let sensitive_label = [
            "api_key",
            "apikey",
            "password",
            "secret",
            "authorization",
            "token",
        ]
        .iter()
        .any(|secret| lower.contains(secret));
        if redact_next || lower.starts_with("sk-") || sensitive_label {
            redacted.push_str("<redacted>");
        } else {
            redacted.push_str(token);
        }
        redact_next = lower == "bearer"
            || (sensitive_label && (lower.ends_with(':') || lower.ends_with('=')));
    }
    let preview: String = redacted.chars().take(160).collect();
    (!preview.is_empty()).then_some(preview)
}

fn json_shape(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::Object(map) => {
            // Arbitrary JSON keys can themselves contain credentials or private
            // data. Only fixed schema labels are safe to duplicate into FTS.
            const SAFE_KEYS: &[&str] = &[
                "path", "status", "summary", "message", "content", "error", "result", "ok",
                "count", "query", "limit",
            ];
            let keys: Vec<&str> = map
                .keys()
                .map(String::as_str)
                .filter(|key| SAFE_KEYS.contains(key))
                .collect();
            format!("object with {} fields [{}]", map.len(), keys.join(", "))
        }
        serde_json::Value::Array(values) => format!("array length {}", values.len()),
        serde_json::Value::String(_) => "string output".into(),
        serde_json::Value::Number(_) => "number output".into(),
        serde_json::Value::Bool(_) => "boolean output".into(),
        serde_json::Value::Null => "null output".into(),
    }
}

fn parse_role(role: &str) -> Option<Role> {
    match role {
        "system" => Some(Role::System),
        "user" => Some(Role::User),
        "assistant" => Some(Role::Assistant),
        "tool" => Some(Role::Tool),
        _ => None,
    }
}

fn is_cjk(character: char) -> bool {
    matches!(
        character,
        '\u{3400}'..='\u{4dbf}'
            | '\u{4e00}'..='\u{9fff}'
            | '\u{f900}'..='\u{faff}'
            | '\u{20000}'..='\u{2fa1f}'
    )
}

fn escape_like(query: &str) -> String {
    query
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

fn make_snippet(content: &str, query: &str, max_chars: usize) -> String {
    let content_chars: Vec<char> = content.chars().collect();
    if content_chars.len() <= max_chars {
        return content.to_owned();
    }
    let query_chars: Vec<char> = query.chars().collect();
    let lower_content: Vec<char> = content.to_lowercase().chars().collect();
    let lower_query: Vec<char> = query.to_lowercase().chars().collect();
    let match_start = if lower_query.is_empty() || lower_query.len() > lower_content.len() {
        0
    } else {
        lower_content
            .windows(lower_query.len())
            .position(|window| window == lower_query.as_slice())
            .unwrap_or(0)
    };
    let padding = max_chars.saturating_sub(query_chars.len()) / 2;
    let start = match_start.saturating_sub(padding);
    let end = (start + max_chars).min(content_chars.len());
    let mut snippet: String = content_chars[start..end].iter().collect();
    if start > 0 {
        snippet.insert(0, '…');
    }
    if end < content_chars.len() {
        snippet.push('…');
    }
    snippet
}

/// Parse a stored mode label back into [`SessionMode`], defaulting to Normal
/// for unknown/legacy values.
fn parse_mode(s: &str) -> SessionMode {
    match s {
        "resumed" => SessionMode::Resumed,
        "remote" => SessionMode::Remote,
        "direct_connect" => SessionMode::DirectConnect,
        "assistant_viewer" => SessionMode::AssistantViewer,
        "coordinator" => SessionMode::Coordinator,
        "background_task" => SessionMode::BackgroundTask,
        _ => SessionMode::Normal,
    }
}

/// Resolve a keyed projection or an unambiguous legacy task-local projection.
fn find_terminal_projection(
    events: &[Event],
    run_id: &str,
    task_id: Option<TaskId>,
    kind: &str,
    reason: Option<&str>,
) -> Result<Option<Event>> {
    let mut current_task = None;
    let mut keyed = None;
    let mut legacy = None;
    for event in events {
        match &event.payload {
            EventPayload::MessageAppended { message } if message.role == Role::User => {
                current_task = None
            }
            EventPayload::TaskCreated { task_id, .. } => current_task = Some(*task_id),
            EventPayload::RunTerminal {
                run_id: id,
                task_id: task,
                kind: found_kind,
                reason: found_reason,
            } => {
                let is_keyed = id.as_deref() == Some(run_id);
                let is_legacy =
                    id.is_none() && task.is_none() && task_id.is_some() && current_task == task_id;
                if !is_keyed && !is_legacy {
                    continue;
                }
                if found_kind != kind
                    || found_reason.as_deref() != reason
                    || (is_keyed && *task != task_id)
                {
                    return Err(CoreError::Persistence(format!(
                        "conflicting session terminal for run {run_id}"
                    )));
                }
                if is_keyed {
                    if keyed.replace(event.clone()).is_some() {
                        return Err(CoreError::Persistence(format!(
                            "duplicate session terminal for run {run_id}"
                        )));
                    }
                } else if legacy.replace(event.clone()).is_some() {
                    return Err(CoreError::Persistence(format!(
                        "ambiguous legacy terminal for run {run_id}"
                    )));
                }
            }
            _ => {}
        }
    }
    if keyed.is_some() && legacy.is_some() {
        return Err(CoreError::Persistence(format!(
            "ambiguous terminal projections for run {run_id}"
        )));
    }
    Ok(keyed.or(legacy))
}

/// Resolve a user-supplied branch cursor only after binding it to an actual
/// persisted event. A cursor beyond the tail must not be treated as an
/// implicit full-history fork or passed to a checkpoint query.
fn resolve_branch_sequence_from_loaded(
    session_id: SessionId,
    loaded: &session_files::LoadedSessionFile,
    sequence: Sequence,
) -> Result<Sequence> {
    if loaded.events.is_empty() {
        return Err(CoreError::not_found(format!("session {session_id}")));
    }
    if !loaded.events.iter().any(|event| event.sequence == sequence) {
        return Err(CoreError::invalid(format!(
            "branch sequence {sequence} does not exist in session {session_id}"
        )));
    }
    let spans = crate::event_projection::projection_spans(
        &loaded.events,
        &loaded.projections,
        Some(sequence),
    )?;
    let resolved = crate::event_projection::complete_boundary(sequence, &spans);
    if resolved != sequence {
        tracing::info!(%session_id, requested_sequence = sequence, effective_sequence = resolved, "resolved complete response projection branch boundary");
    }
    Ok(resolved)
}

/// Defensive check for gaps/corruption in an authoritative file prefix.
fn verify_contiguous(events: &[Event], session_id: SessionId, from: Sequence) -> Result<()> {
    for (i, e) in events.iter().enumerate() {
        let expected = from + i as Sequence;
        if e.sequence != expected {
            return Err(CoreError::EventLog(format!(
                "sequence gap in session {session_id}: expected {expected}, found {}",
                e.sequence
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use deepagent_core::clock::{Clock, FixedClock};
    use deepagent_core::message::Message;

    fn store_with_session() -> (Database, SessionId, FixedClock) {
        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1_000);
        let sid = SessionId::new();
        {
            let store = EventStore::new(&db);
            store
                .create_session(sid, Some("test"), clock.now())
                .unwrap();
        }
        (db, sid, clock)
    }

    #[test]
    fn append_assigns_gapless_sequences() {
        let (db, sid, clock) = store_with_session();
        let store = EventStore::new(&db);

        let e0 = store
            .append(
                sid,
                EventPayload::SessionStarted {
                    title: None,
                    mode: deepagent_core::session_mode::SessionMode::Normal,
                },
                clock.now(),
            )
            .unwrap();
        clock.advance(10);
        let e1 = store
            .append(
                sid,
                EventPayload::MessageAppended {
                    message: Message::user("hi"),
                },
                clock.now(),
            )
            .unwrap();

        assert_eq!(e0.sequence, 0);
        assert_eq!(e1.sequence, 1);
        assert_eq!(store.event_count(sid).unwrap(), 2);
    }

    #[test]
    fn append_if_current_rejects_a_stale_compaction_candidate() {
        let (db, sid, clock) = store_with_session();
        let store = EventStore::new(&db);
        let expected = store.session_version(sid).unwrap();
        store
            .append(
                sid,
                EventPayload::MessageAppended {
                    message: Message::user("newer input"),
                },
                clock.now(),
            )
            .unwrap();
        let candidate = store
            .append_if_current(
                sid,
                expected,
                EventPayload::Note {
                    text: "stale checkpoint".into(),
                },
                clock.now(),
            )
            .unwrap();
        assert!(candidate.is_none());
        assert_eq!(store.event_count(sid).unwrap(), 1);
    }

    #[test]
    fn append_if_current_rejects_a_candidate_with_a_changed_history_digest() {
        let (db, sid, clock) = store_with_session();
        let store = EventStore::new(&db);
        let mut expected = store.session_version(sid).unwrap();
        expected.history_digest[0] ^= 0xff;
        let candidate = store
            .append_if_current(
                sid,
                expected,
                EventPayload::Note {
                    text: "candidate with forged source version".into(),
                },
                clock.now(),
            )
            .unwrap();
        assert!(candidate.is_none());
        assert!(store.load_session(sid).unwrap().is_empty());
    }

    #[test]
    fn compaction_checkpoint_source_metadata_must_match_captured_version() {
        let (db, sid, clock) = store_with_session();
        let store = EventStore::new(&db);
        let expected = store.session_version(sid).unwrap();
        let error = store
            .append_if_current(
                sid,
                expected,
                EventPayload::CompactionCheckpoint {
                    checkpoint: deepagent_core::event::CompactionCheckpoint {
                        user_tag_high_water: 0,
                        origin: None,
                        checkpoint_id: "checkpoint".into(),
                        session_id: sid,
                        generation_before: expected.generation,
                        generation_after: expected.generation,
                        source_last_sequence: expected.last_sequence,
                        source_event_count: expected.event_count + 1,
                        source_history_digest: format_history_digest(&expected.history_digest),
                        summary: "summary".into(),
                        replacement_history: Vec::new(),
                        first_kept_sequence: 0,
                        retained_context: deepagent_core::event::RetainedContext {
                            retain_across_windows: true,
                            retain_in_children: true,
                            max_tokens: 1,
                            keep_tool_pair: true,
                        },
                        window_number: 0,
                        window_id: "window".into(),
                        compaction_response_id: None,
                        latest_token_usage: None,
                        resume_metadata: None,
                    },
                },
                clock.now(),
            )
            .unwrap_err();
        assert!(error.to_string().contains("source version"));
        assert!(store.load_session(sid).unwrap().is_empty());
    }

    #[test]
    fn checkpoint_window_seeks_after_reopen_and_rejects_environment_races() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("checkpoint.sqlite");
        let sid = SessionId::new();
        let now = Timestamp::from_millis(1);
        {
            let db = Database::open(&path).unwrap();
            let store = EventStore::new(&db);
            store.create_session(sid, None, now).unwrap();
            store
                .append(
                    sid,
                    EventPayload::Note {
                        text: "raw prefix".into(),
                    },
                    now,
                )
                .unwrap();
            let expected = store.session_version(sid).unwrap();
            let checkpoint = deepagent_core::event::CompactionCheckpoint {
                checkpoint_id: "checkpoint".into(),
                session_id: sid,
                generation_before: expected.generation,
                generation_after: expected.generation,
                source_last_sequence: expected.last_sequence,
                source_event_count: expected.event_count,
                source_history_digest: expected.digest_label(),
                user_tag_high_water: 3,
                origin: None,
                summary: "summary".into(),
                replacement_history: vec![deepagent_core::response_item::ResponseItem::Message {
                    role: "user".into(),
                    content: "summary".into(),
                }],
                first_kept_sequence: 1,
                retained_context: deepagent_core::event::RetainedContext {
                    retain_across_windows: true,
                    retain_in_children: true,
                    max_tokens: 100,
                    keep_tool_pair: true,
                },
                window_number: 1,
                window_id: "window".into(),
                compaction_response_id: None,
                latest_token_usage: None,
                resume_metadata: None,
            };
            store.set_remote_execution(sid, true).unwrap();
            assert!(!store
                .install_compaction(expected, checkpoint.clone(), 10, 3, "test", now)
                .unwrap());
            assert_eq!(store.event_count(sid).unwrap(), 1);
            let expected = store.session_version(sid).unwrap();
            assert!(store
                .install_compaction(expected, checkpoint, 10, 3, "test", now)
                .unwrap());
            store
                .append_with_response_projection(
                    sid,
                    EventPayload::MessageAppended {
                        message: Message::user("next"),
                    },
                    true,
                    now,
                )
                .unwrap();
        }
        let db = Database::open(path).unwrap();
        let store = EventStore::new(&db);
        let full = store.load_session(sid).unwrap();
        assert_eq!(full.len(), 5);
        assert!(matches!(
            full[1].payload,
            EventPayload::CompactionCheckpoint { .. }
        ));
        assert!(matches!(
            full[2].payload,
            EventPayload::ContextCompacted { .. }
        ));
        assert_eq!(store.load_model_window(sid).unwrap(), full[1..]);
        let anchored = store.session_version(sid).unwrap();
        assert_eq!(anchored.event_count, full.len() as u64);
        assert_eq!(anchored.history_digest, history_digest(&full[1..]).unwrap());
        assert_eq!(anchored.window_number, 1);
        db.with_conn(|c| {
            assert_eq!(
                c.execute("UPDATE session_model_cursors SET frame_offset=1", [])
                    .map_err(map_sqlite)?,
                1
            );
            Ok(())
        })
        .unwrap();
        assert_eq!(store.load_model_window(sid).unwrap(), full[1..]);
        assert_eq!(store.session_version(sid).unwrap(), anchored);
        db.with_conn(|c| {
            c.execute("UPDATE session_model_cursors SET frame_offset=-1", [])
                .map_err(map_sqlite)?;
            Ok(())
        })
        .unwrap();
        assert_eq!(store.session_version(sid).unwrap(), anchored);
        store.truncate_after(sid, 0).unwrap();
        assert_eq!(store.load_model_window(sid).unwrap(), full[..1]);
    }

    #[test]
    fn load_returns_events_in_order() {
        let (db, sid, clock) = store_with_session();
        let store = EventStore::new(&db);
        for i in 0..5 {
            store
                .append(
                    sid,
                    EventPayload::Note {
                        text: format!("n{i}"),
                    },
                    clock.now(),
                )
                .unwrap();
            clock.advance(1);
        }
        let events = store.load_session(sid).unwrap();
        assert_eq!(events.len(), 5);
        for (i, e) in events.iter().enumerate() {
            assert_eq!(e.sequence, i as u64);
        }
    }

    #[test]
    fn disk_database_reopens_from_session_file_without_sqlite_event_bodies() {
        let temp = tempfile::tempdir().unwrap();
        let db_path = temp.path().join("deepagent.db");
        let session_id = SessionId::new();
        {
            let db = Database::open(&db_path).unwrap();
            let store = EventStore::new(&db);
            store
                .create_session(session_id, Some("disk"), Timestamp::from_millis(10))
                .unwrap();
            store
                .append(
                    session_id,
                    EventPayload::Note {
                        text: "persisted in file".into(),
                    },
                    Timestamp::from_millis(20),
                )
                .unwrap();
            let sqlite_events: i64 = db
                .with_conn(|connection| {
                    connection
                        .query_row("SELECT count(*) FROM events", [], |row| row.get(0))
                        .map_err(map_sqlite)
                })
                .unwrap();
            assert_eq!(sqlite_events, 0);
        }

        let reopened = Database::open(&db_path).unwrap();
        let events = EventStore::new(&reopened).load_session(session_id).unwrap();
        assert_eq!(events.len(), 1);
        assert!(matches!(
            &events[0].payload,
            EventPayload::Note { text } if text == "persisted in file"
        ));
        assert!(temp.path().join("files").join("sessions").exists());
    }

    #[test]
    fn disk_databases_share_the_per_session_lock_for_concurrent_appends() {
        let temp = tempfile::tempdir().unwrap();
        let db_path = temp.path().join("state.sqlite3");
        let first = std::sync::Arc::new(Database::open(&db_path).unwrap());
        let session_id = SessionId::new();
        EventStore::new(&first)
            .create_session(session_id, Some("concurrent"), Timestamp::from_millis(1))
            .unwrap();
        let second = std::sync::Arc::new(Database::open(&db_path).unwrap());
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(3));

        let workers: Vec<_> = [first.clone(), second]
            .into_iter()
            .enumerate()
            .map(|(worker, db)| {
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    for index in 0..25 {
                        EventStore::new(&db)
                            .append(
                                session_id,
                                EventPayload::MessageAppended {
                                    message: Message::user(format!("worker-{worker}-{index}")),
                                },
                                Timestamp::from_millis(10 + index),
                            )
                            .unwrap();
                    }
                })
            })
            .collect();
        barrier.wait();
        for worker in workers {
            worker.join().unwrap();
        }

        let events = EventStore::new(&first).load_session(session_id).unwrap();
        assert_eq!(events.len(), 50);
        assert!(events
            .iter()
            .enumerate()
            .all(|(index, event)| event.sequence == index as u64));
    }

    #[test]
    fn reopen_repairs_projection_after_file_commit_before_sqlite_commit() {
        let temp = tempfile::tempdir().unwrap();
        let db_path = temp.path().join("state.sqlite3");
        let session_id = SessionId::new();
        {
            let db = Database::open(&db_path).unwrap();
            let store = EventStore::new(&db);
            store
                .create_session(session_id, Some("crash window"), Timestamp::from_millis(1))
                .unwrap();
            store
                .append(
                    session_id,
                    EventPayload::MessageAppended {
                        message: Message::user("before crash"),
                    },
                    Timestamp::from_millis(2),
                )
                .unwrap();
            let cursor = db
                .with_conn(|connection| {
                    connection
                        .query_row(
                            "SELECT generation, last_sequence, byte_size
                             FROM session_file_state WHERE session_id = ?1",
                            params![session_id.to_string()],
                            |row| {
                                Ok(SessionFileCursor {
                                    generation: row.get::<_, i64>(0)? as u64,
                                    last_sequence: row
                                        .get::<_, Option<i64>>(1)?
                                        .map(|value| value as u64),
                                    byte_len: row.get::<_, i64>(2)? as u64,
                                })
                            },
                        )
                        .map_err(map_sqlite)
                })
                .unwrap();
            let event = Event {
                id: EventId::new(),
                session_id,
                sequence: 0,
                timestamp: Timestamp::from_millis(3),
                payload: EventPayload::MessageAppended {
                    message: Message::assistant("projection crash marker"),
                },
            };
            {
                let _file_lock =
                    session_files::lock_session(&db.session_files_root(), session_id).unwrap();
                session_files::append(&db.session_files_root(), session_id, event, Some(cursor))
                    .unwrap();
            }
            assert_eq!(store.event_count(session_id).unwrap(), 2);
            // Deliberately omit every SQLite update, matching a process exit
            // after the authoritative frame fsync and before projection commit.
        }

        let reopened = Database::open(&db_path).unwrap();
        let store = EventStore::new(&reopened);
        assert_eq!(store.load_session(session_id).unwrap().len(), 2);
        assert_eq!(
            store.get_session(session_id).unwrap().unwrap().updated_at,
            Timestamp::from_millis(3)
        );
        let hits = store
            .search("projection crash marker", SessionSearchScope::All, 10)
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].sequence, 1);
    }

    #[test]
    fn reopen_recovers_session_created_before_metadata_commit() {
        let temp = tempfile::tempdir().unwrap();
        let db_path = temp.path().join("state.sqlite3");
        let session_id = SessionId::new();
        {
            let db = Database::open(&db_path).unwrap();
            let root = db.session_files_root();
            let _file_lock = session_files::lock_session(&root, session_id).unwrap();
            session_files::create(
                &root,
                SessionFileHeader {
                    id: session_id,
                    title: Some("orphaned creation".into()),
                    plan_mode_version: Some(plan_mode::VERSION),
                    mode: SessionMode::Normal,
                    project: Some("G:/workspace/orphan".into()),
                    created_at: Timestamp::from_millis(42),
                    execution_config: Some(
                        deepagent_core::execution_config::SessionExecutionConfig::new(
                            deepagent_core::execution_config::ExecutionOverrides {
                                permission_profile: Some("read_only".into()),
                                ..Default::default()
                            },
                        ),
                    ),
                },
            )
            .unwrap();
            assert!(EventStore::new(&db)
                .get_session(session_id)
                .unwrap()
                .is_none());
            // Simulate a process exit after the file fsync and before SQLite
            // inserts the session and its cursor.
        }

        let reopened = Database::open(&db_path).unwrap();
        let store = EventStore::new(&reopened);
        let record = store.get_session(session_id).unwrap().unwrap();
        assert_eq!(
            store
                .session_execution_config(session_id)
                .unwrap()
                .unwrap()
                .overrides
                .permission_profile
                .as_deref(),
            Some("read_only")
        );
        assert_eq!(record.title.as_deref(), Some("orphaned creation"));
        assert_eq!(record.project.as_deref(), Some("G:/workspace/orphan"));
        assert_eq!(record.created_at, Timestamp::from_millis(42));
        assert_eq!(store.event_count(session_id).unwrap(), 0);
        let appended = store
            .append(
                session_id,
                EventPayload::MessageAppended {
                    message: Message::user("found after orphan recovery"),
                },
                Timestamp::from_millis(43),
            )
            .unwrap();
        assert_eq!(appended.sequence, 0);
        assert_eq!(
            store
                .search("orphan recovery", SessionSearchScope::All, 10)
                .unwrap()
                .len(),
            1
        );
    }

    #[test]
    fn failed_session_metadata_insert_keeps_file_and_repairs_existing_row_on_reopen() {
        let temp = tempfile::tempdir().unwrap();
        let db_path = temp.path().join("state.sqlite3");
        let session_id = SessionId::new();
        {
            let db = Database::open(&db_path).unwrap();
            db.with_conn(|connection| {
                connection
                    .execute(
                        "INSERT INTO sessions
                            (id, title, mode, project, created_at, updated_at, ended_at)
                         VALUES (?1, 'stale row', 'normal', NULL, 1, 1, NULL)",
                        params![session_id.to_string()],
                    )
                    .map_err(map_sqlite)?;
                Ok(())
            })
            .unwrap();
            let store = EventStore::new(&db);
            assert!(store
                .create_session(session_id, Some("file truth"), Timestamp::from_millis(2))
                .is_err());
            assert!(
                session_files::current_cursor(&db.session_files_root(), session_id)
                    .unwrap()
                    .is_some()
            );
        }

        let reopened = Database::open(&db_path).unwrap();
        let store = EventStore::new(&reopened);
        assert_eq!(
            store
                .get_session(session_id)
                .unwrap()
                .unwrap()
                .title
                .as_deref(),
            Some("file truth")
        );
        assert_eq!(
            store
                .append(
                    session_id,
                    EventPayload::Note {
                        text: "recovered".into()
                    },
                    Timestamp::from_millis(3),
                )
                .unwrap()
                .sequence,
            0
        );
    }

    #[test]
    fn trash_and_restore_preserve_the_same_session_history() {
        let (db, session_id, clock) = store_with_session();
        let store = EventStore::new(&db);
        store
            .append(
                session_id,
                EventPayload::MessageAppended {
                    message: Message::user("recover me"),
                },
                clock.now(),
            )
            .unwrap();
        assert!(store
            .trash_session(session_id, Timestamp::from_millis(2_000))
            .unwrap());
        assert!(store.load_session(session_id).unwrap().is_empty());
        assert!(store.restore_trashed_session(session_id).unwrap());
        let restored = store.load_session(session_id).unwrap();
        assert_eq!(restored.len(), 1);
        assert!(matches!(
            &restored[0].payload,
            EventPayload::MessageAppended { message } if message.content == "recover me"
        ));
    }

    #[test]
    fn read_from_offset() {
        let (db, sid, clock) = store_with_session();
        let store = EventStore::new(&db);
        for i in 0..5 {
            store
                .append(
                    sid,
                    EventPayload::Note {
                        text: format!("n{i}"),
                    },
                    clock.now(),
                )
                .unwrap();
        }
        let tail = store.read_from(sid, 3).unwrap();
        assert_eq!(tail.len(), 2);
        assert_eq!(tail[0].sequence, 3);
    }

    #[test]
    fn search_matches_chinese_english_paths_and_code_identifiers() {
        let db = Database::open_in_memory().unwrap();
        let store = EventStore::new(&db);
        let session_id = SessionId::new();
        store
            .create_session_full(
                session_id,
                Some("search"),
                SessionMode::Normal,
                Some("G:/workspace/project-a"),
                Timestamp::from_millis(1),
            )
            .unwrap();
        store
            .append(
                session_id,
                EventPayload::MessageAppended {
                    message: Message::user(
                        "请检查缓存稳定性，并查看 src/runtime/cache.rs 里的 parse_config 函数",
                    ),
                },
                Timestamp::from_millis(2),
            )
            .unwrap();
        store
            .append(
                session_id,
                EventPayload::MessageAppended {
                    message: Message::assistant("Cache prefix remains stable after the fix."),
                },
                Timestamp::from_millis(3),
            )
            .unwrap();

        for query in ["缓存", "稳定性", "prefix", "src/runtime", "parse_config"] {
            let hits = store
                .search(
                    query,
                    SessionSearchScope::Project("G:/workspace/project-a"),
                    10,
                )
                .unwrap();
            assert!(!hits.is_empty(), "query {query:?} should match");
            assert_eq!(hits[0].session.id, session_id);
            assert!(hits[0].snippet.contains(query) || query == "prefix");
        }
        assert!(store
            .search(
                "缓存",
                SessionSearchScope::Project("G:/workspace/other"),
                10
            )
            .unwrap()
            .is_empty());
    }

    #[test]
    fn tool_search_indexes_only_bounded_redacted_summary_not_result_body() {
        let db = Database::open_in_memory().unwrap();
        let store = EventStore::new(&db);
        let session_id = SessionId::new();
        store
            .create_session(session_id, Some("tool preview"), Timestamp::from_millis(1))
            .unwrap();
        store
            .append(
                session_id,
                EventPayload::ToolCallCompleted {
                    content: Vec::new(),
                    call_id: "call-1".into(),
                    ok: true,
                    output: serde_json::json!({
                        "summary": "review-marker Bearer secretvalue password=hunter2 api_key: keyvalue",
                        "content": "private-result-marker",
                        "sk-private-key-marker": "value"
                    }),
                    duration_ms: 1,
                },
                Timestamp::from_millis(2),
            )
            .unwrap();
        let hits = store
            .search("review-marker", SessionSearchScope::All, 10)
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert!(hits[0].snippet.contains("review-marker"));
        for secret in [
            "secretvalue",
            "hunter2",
            "keyvalue",
            "private-result-marker",
            "private-key-marker",
        ] {
            assert!(
                store
                    .search(secret, SessionSearchScope::All, 10)
                    .unwrap()
                    .is_empty(),
                "{secret} must not enter the search projection"
            );
        }
    }

    #[test]
    fn no_project_scope_applies_before_limit_for_all_search_query_lengths() {
        let db = Database::open_in_memory().unwrap();
        let store = EventStore::new(&db);
        for (index, project) in [None, Some("G:/workspace/project-a")]
            .into_iter()
            .enumerate()
        {
            let session_id = SessionId::new();
            store
                .create_session_full(
                    session_id,
                    Some("search"),
                    SessionMode::Normal,
                    project,
                    Timestamp::from_millis(index as i64 + 1),
                )
                .unwrap();
            store
                .append(
                    session_id,
                    EventPayload::MessageAppended {
                        message: Message::user("缓存 alpha z"),
                    },
                    Timestamp::from_millis(index as i64 + 3),
                )
                .unwrap();
        }
        for query in ["缓存", "alpha", "z"] {
            let hits = store
                .search(query, SessionSearchScope::NoProject, 1)
                .unwrap();
            assert_eq!(hits.len(), 1, "query {query:?}");
            assert_eq!(hits[0].session.project, None, "query {query:?}");
            assert_eq!(
                store
                    .search(query, SessionSearchScope::All, 10)
                    .unwrap()
                    .len(),
                2,
                "query {query:?}"
            );
        }
    }

    #[test]
    fn v20_rebuilds_tool_previews_from_files_without_rewriting_the_source() {
        let temp = tempfile::tempdir().unwrap();
        let db_path = temp.path().join("state.sqlite3");
        let session_id = SessionId::new();
        let source_bytes;
        {
            let db = Database::open(&db_path).unwrap();
            let store = EventStore::new(&db);
            store
                .create_session(session_id, Some("tool preview"), Timestamp::from_millis(1))
                .unwrap();
            store
                .append(
                    session_id,
                    EventPayload::ToolCallCompleted {
                        content: Vec::new(),
                        call_id: "call-1".into(),
                        ok: true,
                        output: serde_json::json!({"summary": "migration-preview-marker"}),
                        duration_ms: 1,
                    },
                    Timestamp::from_millis(2),
                )
                .unwrap();
            source_bytes = std::fs::read(
                session_files::session_dir(&db.session_files_root(), session_id)
                    .join("session.g000001.v1.jsonl.zst"),
            )
            .unwrap();
            db.with_conn(|connection| {
                connection
                    .execute_batch(
                        "UPDATE session_search_fts SET content = 'old tool shape';
                         PRAGMA user_version = 19;",
                    )
                    .map_err(map_sqlite)?;
                Ok(())
            })
            .unwrap();
        }

        let db = Database::open(&db_path).unwrap();
        let hits = EventStore::new(&db)
            .search("migration-preview-marker", SessionSearchScope::All, 10)
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].session.id, session_id);
        assert_eq!(
            std::fs::read(
                session_files::session_dir(&db.session_files_root(), session_id)
                    .join("session.g000001.v1.jsonl.zst")
            )
            .unwrap(),
            source_bytes
        );
    }

    #[test]
    fn deleted_search_projection_is_rebuilt_from_session_file() {
        let (db, session_id, clock) = store_with_session();
        let store = EventStore::new(&db);
        store
            .append(
                session_id,
                EventPayload::MessageAppended {
                    message: Message::user("rebuildable needle text"),
                },
                clock.now(),
            )
            .unwrap();
        assert_eq!(
            store
                .search("needle", SessionSearchScope::All, 10)
                .unwrap()
                .len(),
            1
        );
        db.with_conn(|connection| {
            connection
                .execute_batch(
                    "DELETE FROM session_search_fts;
                     DELETE FROM session_search_cjk_bigrams;
                     DELETE FROM session_search_docs;
                     DELETE FROM session_search_cursors;",
                )
                .map_err(map_sqlite)?;
            Ok(())
        })
        .unwrap();

        let rebuilt = store.search("needle", SessionSearchScope::All, 10).unwrap();
        assert_eq!(rebuilt.len(), 1);
        assert_eq!(rebuilt[0].session.id, session_id);
    }

    #[test]
    fn dropped_fts_table_is_recreated_and_reindexed_on_open() {
        let temp = tempfile::tempdir().unwrap();
        let db_path = temp.path().join("state.sqlite3");
        let session_id = SessionId::new();
        {
            let db = Database::open(&db_path).unwrap();
            let store = EventStore::new(&db);
            store
                .create_session(session_id, Some("search reset"), Timestamp::from_millis(1))
                .unwrap();
            store
                .append(
                    session_id,
                    EventPayload::MessageAppended {
                        message: Message::user("rebuild this search projection"),
                    },
                    Timestamp::from_millis(2),
                )
                .unwrap();
            assert_eq!(
                store
                    .search("projection", SessionSearchScope::All, 10)
                    .unwrap()
                    .len(),
                1
            );
            db.with_conn(|connection| {
                connection
                    .execute_batch("DROP TABLE session_search_fts;")
                    .map_err(map_sqlite)
            })
            .unwrap();
        }

        let reopened = Database::open(&db_path).unwrap();
        let hits = EventStore::new(&reopened)
            .search("projection", SessionSearchScope::All, 10)
            .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].session.id, session_id);
    }

    #[test]
    fn append_to_missing_session_fails() {
        let db = Database::open_in_memory().unwrap();
        let store = EventStore::new(&db);
        let err = store
            .append(
                SessionId::new(),
                EventPayload::Note { text: "x".into() },
                Timestamp::from_millis(1),
            )
            .unwrap_err();
        assert!(matches!(err, CoreError::NotFound(_)));
    }

    #[test]
    fn session_ended_sets_ended_at() {
        let (db, sid, clock) = store_with_session();
        let store = EventStore::new(&db);
        clock.advance(50);
        store
            .append(
                sid,
                EventPayload::SessionEnded {
                    reason: Some("done".into()),
                },
                clock.now(),
            )
            .unwrap();
        let rec = store.get_session(sid).unwrap().unwrap();
        assert!(rec.ended_at.is_some());
        assert_eq!(rec.title.as_deref(), Some("test"));
    }

    #[test]
    fn list_sessions_returns_created() {
        let (db, sid, _clock) = store_with_session();
        let store = EventStore::new(&db);
        let all = store.list_sessions().unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].id, sid);
    }

    /// The session file header is the truth that
    /// [`EventStore::recover_orphaned_session_files`] re-derives a row from, so
    /// a project move must land in both stores and must not break the append
    /// cursor that the generation bump invalidates.
    #[test]
    fn move_project_sessions_moves_header_and_projection_together() {
        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1_000);
        let moved_id = SessionId::new();
        let untouched_id = SessionId::new();
        let store = EventStore::new(&db);
        store
            .create_session_full(
                moved_id,
                Some("moved"),
                deepagent_core::session_mode::SessionMode::Normal,
                Some("/old/proj"),
                clock.now(),
            )
            .unwrap();
        store
            .create_session_full(
                untouched_id,
                Some("untouched"),
                deepagent_core::session_mode::SessionMode::Normal,
                Some("/other/proj"),
                clock.now(),
            )
            .unwrap();
        for _ in 0..2 {
            store
                .append(
                    moved_id,
                    EventPayload::MessageAppended {
                        message: Message::user("hi"),
                    },
                    clock.now(),
                )
                .unwrap();
        }

        assert_eq!(
            store
                .move_project_sessions("/old/proj", "/new/proj")
                .unwrap(),
            1
        );

        let project_of = |id: SessionId| {
            store
                .list_sessions()
                .unwrap()
                .into_iter()
                .find(|s| s.id == id)
                .and_then(|s| s.project)
        };
        assert_eq!(project_of(moved_id).as_deref(), Some("/new/proj"));
        assert_eq!(project_of(untouched_id).as_deref(), Some("/other/proj"));

        let loaded = session_files::load(&db.session_files_root(), moved_id)
            .unwrap()
            .expect("session file");
        assert_eq!(loaded.header.project.as_deref(), Some("/new/proj"));
        assert_eq!(loaded.events.len(), 2, "event stream must stay intact");

        let next = store
            .append(
                moved_id,
                EventPayload::MessageAppended {
                    message: Message::user("again"),
                },
                clock.now(),
            )
            .unwrap();
        assert_eq!(next.sequence, 2, "append continues gaplessly");
        let after = session_files::load(&db.session_files_root(), moved_id)
            .unwrap()
            .expect("session file");
        assert_eq!(
            after.events.len(),
            3,
            "rewritten generation keeps the stream"
        );
        assert_eq!(after.header.project.as_deref(), Some("/new/proj"));

        store.recover_orphaned_session_files().unwrap();
        assert_eq!(
            project_of(moved_id).as_deref(),
            Some("/new/proj"),
            "recovery must not resurrect the old binding"
        );
    }

    #[test]
    fn list_sessions_excludes_legacy_rows_and_recycled_files() {
        let (db, active, clock) = store_with_session();
        let store = EventStore::new(&db);
        let legacy = SessionId::new();
        db.with_conn(|connection| {
            connection
                .execute(
                    "INSERT INTO sessions
                        (id, title, mode, project, created_at, updated_at, ended_at)
                     VALUES (?1, 'legacy', 'normal', NULL, 1, 1, NULL)",
                    params![legacy.to_string()],
                )
                .map_err(map_sqlite)?;
            Ok(())
        })
        .unwrap();
        let recycled = SessionId::new();
        store
            .create_session(recycled, Some("recycled"), clock.now())
            .unwrap();
        store.trash_session(recycled, clock.now()).unwrap();

        let listed = store.list_sessions().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, active);
        assert!(store.get_session(legacy).unwrap().is_some());
        assert!(store.get_session(recycled).unwrap().is_some());
    }

    #[test]
    fn fork_copies_prefix_into_new_session() {
        let (db, sid, clock) = store_with_session();
        let store = EventStore::new(&db);
        for i in 0..5 {
            store
                .append(
                    sid,
                    EventPayload::Note {
                        text: format!("n{i}"),
                    },
                    clock.now(),
                )
                .unwrap();
            clock.advance(1);
        }

        let new_id = SessionId::new();
        store.fork_session(sid, new_id, 2, clock.now()).unwrap();

        // Source untouched.
        assert_eq!(store.event_count(sid).unwrap(), 5);
        // Forked copy has events 0..=2 (3 events), contiguous from 0.
        let forked = store.load_session(new_id).unwrap();
        assert_eq!(forked.len(), 3);
        for (i, e) in forked.iter().enumerate() {
            assert_eq!(e.sequence, i as u64);
        }
        // Payloads preserved.
        assert!(matches!(
            &forked[0].payload,
            EventPayload::Note { text } if text == "n0"
        ));
        // Title + mode carried forward.
        let rec = store.get_session(new_id).unwrap().unwrap();
        assert_eq!(rec.title.as_deref(), Some("test"));
        // New session can keep appending gaplessly.
        let next = store
            .append(
                new_id,
                EventPayload::Note {
                    text: "branch".into(),
                },
                clock.now(),
            )
            .unwrap();
        assert_eq!(next.sequence, 3);
    }

    #[test]
    fn branch_operations_reject_nonexistent_sequences_before_mutation() {
        let (db, sid, clock) = store_with_session();
        let store = EventStore::new(&db);
        for text in ["first", "second", "third"] {
            store
                .append(sid, EventPayload::Note { text: text.into() }, clock.now())
                .unwrap();
        }
        let before = store.load_session(sid).unwrap();
        let tail = before.last().unwrap().sequence;

        for sequence in [tail + 1, i64::MAX as u64 + 1, u64::MAX] {
            assert!(store.resolve_branch_sequence(sid, sequence).is_err());
            let child = SessionId::new();
            assert!(store
                .fork_session(sid, child, sequence, clock.now())
                .is_err());
            assert!(store.get_session(child).unwrap().is_none());
            assert_eq!(store.load_session(sid).unwrap(), before);

            assert!(store.truncate_after(sid, sequence).is_err());
            assert_eq!(store.load_session(sid).unwrap(), before);
        }
    }

    #[test]
    fn truncate_after_removes_open_tail_and_continues_gaplessly() {
        let (db, sid, clock) = store_with_session();
        let store = EventStore::new(&db);
        for i in 0..5 {
            store
                .append(
                    sid,
                    EventPayload::Note {
                        text: format!("n{i}"),
                    },
                    clock.now(),
                )
                .unwrap();
            clock.advance(1);
        }
        // Neutral tail marker: lifecycle-ended sessions are now read-only.
        store
            .append(
                sid,
                EventPayload::Note {
                    text: "tail marker".into(),
                },
                clock.now(),
            )
            .unwrap();
        assert!(store.get_session(sid).unwrap().unwrap().ended_at.is_none());

        let removed = store.truncate_after(sid, 2).unwrap();
        // Removed events 3,4,5 (the marker plus n3,n4).
        assert_eq!(removed, 3);
        let dir = session_files::session_dir(&db.session_files_root(), sid);
        assert!(!dir.join("session.g000001.v1.jsonl.zst").exists());
        assert!(dir.join("session.g000002.v1.jsonl.zst").exists());

        let remaining = store.load_session(sid).unwrap();
        assert_eq!(remaining.len(), 3);
        for (i, e) in remaining.iter().enumerate() {
            assert_eq!(e.sequence, i as u64);
        }
        // Reopened.
        assert!(store.get_session(sid).unwrap().unwrap().ended_at.is_none());

        // Appending continues gaplessly from the kept tail.
        let next = store
            .append(
                sid,
                EventPayload::Note {
                    text: "after".into(),
                },
                clock.now(),
            )
            .unwrap();
        assert_eq!(next.sequence, 3);
    }

    #[test]
    fn truncate_after_missing_session_fails() {
        let db = Database::open_in_memory().unwrap();
        let store = EventStore::new(&db);
        let err = store.truncate_after(SessionId::new(), 0).unwrap_err();
        assert!(matches!(err, CoreError::NotFound(_)));
    }

    #[test]
    fn project_is_stored_and_grouped() {
        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1_000);
        let store = EventStore::new(&db);

        let a = SessionId::new();
        let b = SessionId::new();
        let c = SessionId::new();
        store
            .create_session_full(
                a,
                Some("s1"),
                SessionMode::Normal,
                Some("/proj/x"),
                clock.now(),
            )
            .unwrap();
        clock.advance(10);
        store
            .create_session_full(
                b,
                Some("s2"),
                SessionMode::Normal,
                Some("/proj/x"),
                clock.now(),
            )
            .unwrap();
        clock.advance(10);
        store
            .create_session_full(
                c,
                Some("s3"),
                SessionMode::Normal,
                Some("/proj/y"),
                clock.now(),
            )
            .unwrap();

        // Each record carries its project.
        assert_eq!(
            store.get_session(a).unwrap().unwrap().project.as_deref(),
            Some("/proj/x")
        );

        // Distinct projects, most-recently-updated first → y (newer) before x.
        let projects = store.distinct_projects().unwrap();
        let names: Vec<&str> = projects.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(names, vec!["/proj/y", "/proj/x"]);
    }

    #[test]
    fn legacy_session_has_no_project() {
        let (db, sid, clock) = store_with_session();
        let store = EventStore::new(&db);
        let _ = clock;
        // store_with_session used create_session (no project) → None.
        assert!(store.get_session(sid).unwrap().unwrap().project.is_none());
    }

    #[test]
    fn execution_config_survives_fork_rewind_project_move_and_reopen() {
        use deepagent_core::execution_config::{ExecutionOverrides, SessionExecutionConfig};
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("config.sqlite");
        let source = SessionId::new();
        let child = SessionId::new();
        let config = SessionExecutionConfig::new(ExecutionOverrides {
            provider: Some("deepseek".into()),
            model: Some("deepseek-flash".into()),
            permission_profile: Some("read_only".into()),
            sandbox_backend: Some("windows_sandbox".into()),
            ..Default::default()
        });
        {
            let db = Database::open(&path).unwrap();
            let store = EventStore::new(&db);
            store
                .create_session_configured(
                    source,
                    None,
                    SessionMode::Normal,
                    Some("/old/project"),
                    Some(config.clone()),
                    Timestamp::from_millis(1),
                )
                .unwrap();
            for text in ["first", "second"] {
                store
                    .append(
                        source,
                        EventPayload::Note { text: text.into() },
                        Timestamp::from_millis(2),
                    )
                    .unwrap();
            }
            store
                .fork_session(source, child, 0, Timestamp::from_millis(3))
                .unwrap();
            assert_eq!(
                store.session_execution_config(child).unwrap(),
                Some(config.clone())
            );
            assert_eq!(store.event_count(child).unwrap(), 1);
            store.truncate_after(source, 0).unwrap();
            assert_eq!(
                store
                    .move_project_sessions("/old/project", "/new/project")
                    .unwrap(),
                2
            );
        }
        let db = Database::open(&path).unwrap();
        let store = EventStore::new(&db);
        for id in [source, child] {
            assert_eq!(
                store.session_execution_config(id).unwrap(),
                Some(config.clone())
            );
            assert_eq!(
                store.get_session(id).unwrap().unwrap().project.as_deref(),
                Some("/new/project")
            );
            assert_eq!(store.event_count(id).unwrap(), 1);
        }
        let legacy = SessionId::new();
        store
            .create_session(legacy, None, Timestamp::from_millis(4))
            .unwrap();
        assert_eq!(store.session_execution_config(legacy).unwrap(), None);
        let mut unsupported = config;
        unsupported.version = 2;
        let refused = SessionId::new();
        assert!(store
            .create_session_configured(
                refused,
                None,
                SessionMode::Normal,
                None,
                Some(unsupported),
                Timestamp::from_millis(5)
            )
            .is_err());
        assert!(store.get_session(refused).unwrap().is_none());
    }
}
