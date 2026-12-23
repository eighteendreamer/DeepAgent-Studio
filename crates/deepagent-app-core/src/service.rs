//! The application service: the single entry point the UI calls.
//!
//! [`AppService`] owns the [`Database`] and exposes high-level, DTO-returning
//! operations (list sessions, open a session with its timeline + stats). Tauri
//! commands (or a web handler) are thin wrappers over these methods.

use std::str::FromStr;

#[path = "workspace_changes.rs"]
pub mod workspace_changes;

#[path = "service/cancelled_output.rs"]
mod cancelled_output;

#[cfg(test)]
#[path = "service/history_page_tests.rs"]
mod history_page_tests;
#[cfg(test)]
#[path = "service/query_performance_tests.rs"]
mod query_performance_tests;
#[cfg(test)]
#[path = "service/search_validation_tests.rs"]
mod search_validation_tests;

use deepagent_core::clock::{Clock, SystemClock};
use deepagent_core::error::{CoreError, Result};
use deepagent_core::id::{SessionId, TaskId};
use deepagent_core::task::TaskState;
use deepagent_observation::{build_timeline, export_transcript, SessionStats, TranscriptFormat};
use deepagent_persistence::checkpoint_store::CheckpointStore;
use deepagent_persistence::cost_store::CostStore;
use deepagent_persistence::event_store::{EventStore, SessionRecord};
use deepagent_persistence::run_control::RunControlStore;
use deepagent_persistence::run_store::RunStore;
use deepagent_persistence::Database;
use deepagent_runtime::{tool_ui_metadata, CheckpointManager};
use deepagent_session::Session;

use crate::commands::{builtin_commands, commands_from_roots, filter_commands};
use crate::diff::{diff_lines, DiffResult};
use crate::dto::{
    ActiveRunDto, AttachmentDto, CommandDto, ConversationMessageDto, ConversationPartDto,
    ConversationTurnDto, ConversationUsageBucketsDto, ConversationUsageDto, ForkResultDto,
    RewindResultDto, RunRecoveryDto, SessionDetailDto, SessionSearchHitDto, SessionSearchIssueDto,
    SessionSearchReportDto, SessionStatsDto, SessionSummaryDto, TimelineEntryDto, TranscriptDto,
};
use crate::host_lock::{self, HostRole};
use crate::{ArchiveService, ProjectService, SessionStateService};

#[path = "execution/run_interruption.rs"]
mod run_interruption;

#[cfg(test)]
#[path = "service/fork_preparation_tests.rs"]
mod fork_preparation_tests;

/// Elect this process as the data root's primary host, or mark it standby.
///
/// A lock failure is reported and treated as primary for compatibility. This
/// role is not recovery authorization: each session still needs its dispatch
/// and activity gates, and any failure acquiring those is propagated.
fn claim_host(db: &Database) -> HostRole {
    match host_lock::claim(db.data_root()) {
        Ok(role) => role,
        Err(error) => {
            tracing::warn!(%error, "host election unavailable; assuming primary host");
            HostRole::Primary
        }
    }
}

/// The application service backing the UI.
#[derive(Clone)]
pub struct AppService {
    db: std::sync::Arc<Database>,
    host: HostRole,
}

impl AppService {
    /// Open the service over a database at `path` (created + migrated if new).
    pub fn open(path: impl AsRef<std::path::Path>) -> Result<Self> {
        let db = std::sync::Arc::new(Database::open(path)?);
        ArchiveService::new(db.clone()).gc_deleted_sessions(30)?;
        Ok(Self {
            host: claim_host(&db),
            db,
        })
    }

    /// Build over an existing database (e.g. in-memory for tests).
    pub fn new(db: Database) -> Self {
        Self::from_shared(std::sync::Arc::new(db))
    }

    /// Build over a shared database handle (so settings + sessions share one DB).
    pub fn from_shared(db: std::sync::Arc<Database>) -> Self {
        if let Err(error) = ArchiveService::new(db.clone()).gc_deleted_sessions(30) {
            tracing::warn!(%error, "failed to collect expired recycled conversations");
        }
        let host = claim_host(&db);
        Self { db, host }
    }

    /// Whether this process owns the data root it opened.
    pub fn host_role(&self) -> &HostRole {
        &self.host
    }

    /// Borrow the database (for callers that also run the runtime against it).
    pub fn database(&self) -> &Database {
        &self.db
    }

    /// The shared database handle (e.g. to build a `SettingsService` on the same DB).
    pub fn shared_database(&self) -> std::sync::Arc<Database> {
        self.db.clone()
    }

    /// Close out kernel runs that were left non-terminal by a previous process
    /// crash or forced app shutdown. This does not resume model execution yet;
    /// it makes the persisted state truthful and prevents stale running tasks
    /// from blocking cancellation/UI state on the next boot.
    ///
    /// Standby hosts skip the startup sweep. Primary is not sufficient proof of
    /// inactivity either: standby hosts and other services may dispatch turns.
    /// Reserve each idle session through the very same gates as admission.
    pub fn recover_unfinished_runs(&self) -> Result<Vec<RunRecoveryDto>> {
        if let HostRole::Standby { holder } = &self.host {
            tracing::warn!(
                %holder,
                "startup recovery skipped: another process owns this data root"
            );
            return Ok(Vec::new());
        }
        let clock = SystemClock;
        let recovery_now = now_millis();
        let revoked_leases = RunControlStore::new(&self.db).revoke_expired_leases(recovery_now)?;
        let store = RunStore::new(&self.db);
        let mut recovered = Vec::new();
        for session_id in store.recovery_sessions(recovery_now)? {
            let id = SessionId::from_str(&session_id).map_err(|error| {
                CoreError::Persistence(format!("invalid recovery session: {error}"))
            })?;
            let Some(scope) = EventStore::new(&self.db).try_begin_recovery(id)? else {
                tracing::info!(%session_id, "startup recovery skipped: session has an active owner");
                continue;
            };
            if !scope.authority_is_available()? {
                // Includes intentional recycle, busy and invalid authority.
                // Never invent a failed terminal for an unreadable history.
                tracing::warn!(%session_id, "startup recovery deferred: session authority is unavailable; original run state retained");
                continue;
            }
            let mut control_recovery = scope.recover_controls(recovery_now)?;
            control_recovery.revoked_leases = revoked_leases;
            scope.cancel_orphaned_children(recovery_now)?;
            // A task is evidence for one run only when that association is
            // unique. Do not guess from a timestamp or a shared task's tail.
            let mut task_owners = std::collections::HashMap::new();
            for owner in store.list_for_session(&session_id)? {
                if let Some(task) = owner
                    .task_id
                    .as_deref()
                    .and_then(|task| TaskId::from_str(task).ok())
                {
                    *task_owners.entry(task).or_insert(0usize) += 1;
                }
            }
            // One authority snapshot while the existing recovery scope is held.
            // Reuse the canonical full-history item projection, not UI DTOs or
            // raw source/native mirrors as independent input boundaries.
            let events = EventStore::new(&self.db).load_session(id)?;
            let items = crate::input_runtime::indexed_response_items(&events);
            // Both handles outlive task/session writes and the outer terminal.
            // Re-read under ownership, never finalize an earlier stale snapshot.
            for run in scope.unfinished_runs()? {
                let reason = format!(
                    "run was not terminal when the application started; previous state was {}",
                    run.state
                );
                let checkpoint_ids: Vec<String> = CheckpointStore::new(&self.db)
                    .list_for_run(&run.id)
                    .map(|records| records.into_iter().map(|record| record.id).collect())
                    .unwrap_or_default();
                let task_id = run.task_id.as_deref().map(TaskId::from_str).transpose()?;
                let interruption = task_id
                    .filter(|task| task_owners.get(task) == Some(&1))
                    .and_then(|task| run_interruption::classify_for_task(&events, &items, task))
                    .map(str::to_string);
                let mut session = Session::recover(&self.db, &clock, id)?;
                if let Some(task_id) = task_id {
                    let task = session.state().task(task_id).ok_or_else(|| {
                        CoreError::Persistence(format!(
                            "recovery run {} has no task {task_id} in its session",
                            run.id
                        ))
                    })?;
                    if task.state.is_active() {
                        session.transition_task(task_id, TaskState::Failed)?;
                    }
                }
                store.finish_recovered(
                    &run.id,
                    &reason,
                    &serde_json::json!({
                        "session_id": run.session_id.clone(),
                        "task_id": run.task_id.clone(),
                        "previous_state": run.state.clone(),
                        "terminal_kind": "failed",
                        "reason": reason,
                        "interruption": interruption,
                        // Phase D: incremental checkpoint commits keep backups
                        // reachable across a crash. Surface them so the UI (or a
                        // later auto-resume) can offer rolling files back to the
                        // pre-run state via the standard rewind path.
                        "checkpoint_ids": checkpoint_ids,
                        "has_file_backups": !checkpoint_ids.is_empty(),
                        "control_recovery": {
                            "failed_running_actions": control_recovery.failed_running_actions,
                            "expired_approvals": control_recovery.expired_approvals,
                            "revoked_leases": control_recovery.revoked_leases,
                        },
                    }),
                    recovery_now,
                )?;
                recovered.push(RunRecoveryDto {
                    run_id: run.id,
                    session_id: run.session_id,
                    task_id: run.task_id,
                    previous_state: run.state,
                    terminal_kind: "failed".to_string(),
                    terminal_reason: reason,
                    interruption,
                });
            }
            // Terminal rows remain candidates until the authoritative session
            // file has been projected and acknowledged. Keep ownership through
            // this compensation, including when the original process died
            // after its SQL commit or file append.
            for run_id in store.pending_terminal_projections(&session_id)? {
                store.repair_legacy_recovered_terminal(&run_id)?;
                EventStore::new(&self.db).project_run_terminal(&run_id, clock.now())?;
            }
        }
        Ok(recovered)
    }

    /// List runs without a durable terminal record. A desktop WebView may
    /// reload independently of the Rust runtime, so the UI uses this
    /// read-only projection to restore its running state.
    pub fn list_active_runs(&self) -> Result<Vec<ActiveRunDto>> {
        Ok(RunStore::new(&self.db)
            .list_unfinished()?
            .into_iter()
            .map(|run| ActiveRunDto {
                run_id: run.id,
                session_id: run.session_id,
                task_id: run.task_id,
                state: run.state,
                created_at: run.created_at,
                updated_at: run.updated_at,
            })
            .collect())
    }

    /// List all sessions, newest first, as summaries for the sidebar.
    pub fn list_sessions(&self) -> Result<Vec<SessionSummaryDto>> {
        let store = EventStore::new(&self.db);
        let archived = ArchiveService::new(self.db.clone()).archived_ids()?;
        let pinned = SessionStateService::new(self.db.clone()).pinned_ids()?;
        let projects = ProjectService::new(self.db.clone());
        let (registered_projects, project_names) = projects.session_projection()?;
        Ok(store
            .list_nonempty_sessions()?
            .into_iter()
            .filter(|r| !archived.contains(&r.id.to_string()))
            // V11 Responses cutover clears legacy transcript sessions while
            // retaining their rows for cost foreign keys.
            .filter(|r| !(r.ended_at.is_some() && r.title.is_none()))
            .filter(|r| {
                r.project
                    .as_deref()
                    .map(|path| registered_projects.contains(path))
                    .unwrap_or(true)
            })
            .map(|record| {
                let project = record.project.as_deref().map(|path| {
                    project_names
                        .get(path)
                        .filter(|name| !name.trim().is_empty())
                        .cloned()
                        .unwrap_or_else(|| project_display_name(path))
                });
                let is_pinned = pinned.contains(&record.id.to_string());
                session_summary_dto(record, project, is_pinned)
            })
            .collect())
    }

    /// Search settled conversation bodies while preserving the existing
    /// session-list projection and archive/project visibility rules.
    pub fn search_sessions(
        &self,
        query: &str,
        project: Option<&str>,
        limit: usize,
    ) -> Result<Vec<SessionSearchHitDto>> {
        let report = self.search_sessions_with_status(query, project, limit)?;
        if !report.complete {
            return Err(CoreError::Persistence(format!(
                "session_search_incomplete: {} unavailable histories",
                report.unavailable.len()
            )));
        }
        Ok(report.results)
    }

    /// The desktop consumes explicit partial results. Legacy Rust consumers
    /// above keep the strict Vec contract instead of silently losing status.
    pub fn search_sessions_with_status(
        &self,
        query: &str,
        project: Option<&str>,
        limit: usize,
    ) -> Result<SessionSearchReportDto> {
        self.search_sessions_with_validation(query, project, limit, false)
    }

    /// A deliberate audit shares visibility, cancellation/budget and projection ownership.
    pub fn search_sessions_with_validation(
        &self,
        query: &str,
        project: Option<&str>,
        limit: usize,
        validate_all: bool,
    ) -> Result<SessionSearchReportDto> {
        let store = EventStore::new(&self.db);
        let archived = ArchiveService::new(self.db.clone()).archived_ids()?;
        let pinned = SessionStateService::new(self.db.clone()).pinned_ids()?;
        let projects = ProjectService::new(self.db.clone());
        let (registered_projects, project_names) = projects.session_projection()?;
        let scope = project.map_or(
            deepagent_persistence::event_store::SessionSearchScope::All,
            deepagent_persistence::event_store::SessionSearchScope::Project,
        );
        let control = deepagent_persistence::event_store::SessionSearchControl::default();
        let control = if validate_all {
            control.with_full_validation()
        } else {
            control
        };
        let report = store.search_with_control_filtered(
            query,
            scope,
            limit,
            &control,
            Some(deepagent_persistence::event_store::SessionSearchFilter {
                excluded_sessions: Some(&archived),
                allowed_projects: Some(&registered_projects),
            }),
        )?;
        let mut unavailable = Vec::new();
        for issue in report.unavailable {
            // The selected report already excludes orphan health records.
            // Retain a selected source's transient issue even if its metadata
            // is removed concurrently; dropping it would falsely say complete.
            unavailable.push(SessionSearchIssueDto {
                session_id: issue.session_id.to_string(),
                kind: match issue.kind {
                    deepagent_persistence::event_store::SessionSearchIssueKind::Corrupt => {
                        "corrupt"
                    }
                    deepagent_persistence::event_store::SessionSearchIssueKind::Missing => {
                        "missing"
                    }
                    deepagent_persistence::event_store::SessionSearchIssueKind::Unreadable => {
                        "unreadable"
                    }
                    deepagent_persistence::event_store::SessionSearchIssueKind::Busy => "busy",
                    deepagent_persistence::event_store::SessionSearchIssueKind::Deferred => {
                        "deferred"
                    }
                }
                .into(),
            });
        }
        let results = report
            .hits
            .into_iter()
            .map(|hit| {
                let project = hit.session.project.as_deref().map(|path| {
                    project_names
                        .get(path)
                        .filter(|name| !name.trim().is_empty())
                        .cloned()
                        .unwrap_or_else(|| project_display_name(path))
                });
                let is_pinned = pinned.contains(&hit.session.id.to_string());
                SessionSearchHitDto {
                    session: session_summary_dto(hit.session, project, is_pinned),
                    sequence: hit.sequence,
                    role: hit.role.map(|role| role.as_str().to_owned()),
                    timestamp: hit.timestamp.as_millis(),
                    snippet: hit.snippet,
                }
            })
            .collect();
        Ok(SessionSearchReportDto {
            version: 1,
            validation: match report.validation {
                deepagent_persistence::event_store::SearchValidation::MatchingHistories => {
                    "matching_histories"
                }
                deepagent_persistence::event_store::SearchValidation::AllHistories => {
                    "all_histories"
                }
            }
            .into(),
            complete: unavailable.is_empty(),
            results,
            unavailable,
        })
    }

    /// Open a session: its summary, full timeline, and aggregated stats.
    pub fn session_detail(&self, session_id: &str) -> Result<SessionDetailDto> {
        self.session_detail_read(session_id, None)
    }

    /// UI windows share the full replay projector and canonical accounting.
    pub fn session_history_page(
        &self,
        session_id: &str,
        before: Option<&str>,
    ) -> Result<SessionDetailDto> {
        let detail = self.session_detail_read(session_id, Some(before))?;
        deepagent_persistence::bounded_read::json_len(&detail, 4 * 1024 * 1024)
            .map_err(|_| CoreError::invalid("history_window_too_large: use full history export"))?;
        Ok(detail)
    }

    fn session_detail_read(
        &self,
        session_id: &str,
        paged: Option<Option<&str>>,
    ) -> Result<SessionDetailDto> {
        let id = SessionId::from_str(session_id)
            .map_err(|e| CoreError::invalid(format!("bad session id: {e}")))?;
        let store = EventStore::new(&self.db);
        let projects = ProjectService::new(self.db.clone());
        let pinned = SessionStateService::new(self.db.clone()).pinned_ids()?;
        let record = store
            .get_session(id)?
            .ok_or_else(|| CoreError::not_found(format!("session {session_id}")))?;
        let history = paged
            .map(|before| {
                let cursor = before
                    .map(|token| {
                        deepagent_persistence::history_cursor::decode(
                            &self.db,
                            &format!("desktop:{session_id}"),
                            token,
                        )
                    })
                    .transpose()?;
                store.read_turn_history(id, cursor, 20)
            })
            .transpose()?;
        let full_events;
        let events = if let Some(page) = &history {
            &page.events
        } else {
            full_events = store.load_session(id)?;
            &full_events
        };
        if events.is_empty() {
            return Err(CoreError::not_found(format!("session {session_id}")));
        }

        let timeline = build_timeline(events)
            .into_iter()
            .filter(|t| {
                history
                    .as_ref()
                    .and_then(|p| p.model_view_from)
                    .is_none_or(|from| t.sequence >= from)
            })
            .map(|t| TimelineEntryDto {
                sequence: t.sequence,
                timestamp: t.timestamp.as_millis(),
                kind: t.kind,
                icon: t.icon.to_string(),
                label: t.label,
                detail: t.detail,
                duration_ms: t.duration_ms,
            })
            .collect();

        let s = SessionStats::from_events(events);
        let stats = SessionStatsDto {
            event_count: s.event_count,
            messages: s.messages,
            tool_calls: s.tool_calls,
            tool_successes: s.tool_successes,
            tool_failures: s.tool_failures,
            total_tool_ms: s.total_tool_ms,
            tool_success_rate: s.tool_success_rate(),
            duration_ms: s.duration_ms,
        };
        let conversation =
            self.session_conversation_project(session_id, events, history.as_ref())?;

        Ok(SessionDetailDto {
            version: if history.is_some() { 2 } else { 1 },
            history_page: history
                .as_ref()
                .map(|page| -> Result<_> {
                    Ok(crate::dto::SessionHistoryPageDto {
                        older_cursor: page
                            .older_cursor
                            .as_ref()
                            .map(|cursor| {
                                deepagent_persistence::history_cursor::encode(
                                    &self.db,
                                    &format!("desktop:{session_id}"),
                                    cursor,
                                )
                            })
                            .transpose()?,
                        generation: page.generation,
                        through_bytes: page.through_bytes,
                        first_sequence: events[0].sequence,
                        last_sequence: events.last().unwrap().sequence,
                        stats_scope: "window".into(),
                    })
                })
                .transpose()?,
            project_path: record.project.clone(),
            summary: {
                let project = record.project.as_deref().map(|path| {
                    projects
                        .display_name(path)
                        .unwrap_or_else(|_| project_display_name(path))
                });
                let is_pinned = pinned.contains(&record.id.to_string());
                session_summary_dto(record, project, is_pinned)
            },
            timeline,
            stats,
            conversation,
            context_usage: if let Some(page) = &history {
                self.session_context_snapshot_bounds(
                    session_id,
                    page.last_timestamp,
                    page.last_mutation,
                )?
            } else {
                self.session_context_snapshot(session_id, events)?
            },
        })
    }

    /// Resolve a session's persisted project without replaying its event log.
    /// Used by open-target actions that only need the working directory.
    pub fn session_project_path(&self, session_id: &str) -> Result<Option<String>> {
        let id = SessionId::from_str(session_id)
            .map_err(|e| CoreError::invalid(format!("bad session id: {e}")))?;
        match EventStore::new(&self.db).get_session(id)? {
            Some(record) => Ok(record.project),
            None => Err(CoreError::not_found(format!("session {session_id}"))),
        }
    }

    fn session_context_snapshot(
        &self,
        session_id: &str,
        events: &[deepagent_core::event::Event],
    ) -> Result<Option<deepagent_context::ContextUsageSnapshot>> {
        use deepagent_core::event::EventPayload;
        self.session_context_snapshot_bounds(
            session_id,
            events.last().map(|e| e.timestamp),
            events
                .iter()
                .filter(|e| {
                    matches!(
                        e.payload,
                        EventPayload::ContextSurfacePatched { .. }
                            | EventPayload::ContextSnipped { .. }
                            | EventPayload::ContextCompacted { .. }
                    )
                })
                .map(|e| e.timestamp)
                .max(),
        )
    }

    fn session_context_snapshot_bounds(
        &self,
        session_id: &str,
        last: Option<deepagent_core::clock::Timestamp>,
        mutation: Option<deepagent_core::clock::Timestamp>,
    ) -> Result<Option<deepagent_context::ContextUsageSnapshot>> {
        let runs = RunStore::new(&self.db);
        let Some(event) = runs.latest_event_for_session_run(session_id, "context_usage")? else {
            return Ok(None);
        };
        if last.is_none_or(|last| event.timestamp > last.as_millis())
            || mutation.is_some_and(|last| last.as_millis() > event.timestamp)
        {
            return Ok(None);
        }
        match serde_json::from_value(
            event
                .data
                .get("snapshot")
                .cloned()
                .unwrap_or(serde_json::Value::Null),
        ) {
            Ok(snapshot) => Ok(Some(snapshot)),
            Err(error) => {
                tracing::warn!(run_id = %event.run_id, %error, "saved context snapshot cannot be restored");
                Ok(None)
            }
        }
    }

    /// Rename a session's display title.
    pub fn rename_session(&self, session_id: &str, title: &str) -> Result<SessionSummaryDto> {
        let id = SessionId::from_str(session_id)
            .map_err(|e| CoreError::invalid(format!("bad session id: {e}")))?;
        let trimmed = title.trim();
        if trimmed.is_empty() {
            return Err(CoreError::invalid("session title cannot be empty"));
        }

        let store = EventStore::new(&self.db);
        let now = SystemClock.now();
        if !store.rename_session(id, Some(trimmed), now)? {
            return Err(CoreError::not_found(format!("session {session_id}")));
        }

        Ok(self.session_detail(session_id)?.summary)
    }

    /// The command-palette commands, optionally filtered by a fuzzy `query`.
    pub fn commands(&self, query: &str) -> Vec<CommandDto> {
        filter_commands(query, &builtin_commands())
    }

    /// Command-palette commands merged with dynamic command files discovered
    /// from the provided project/workspace roots.
    pub fn commands_with_roots(
        &self,
        query: &str,
        roots: impl IntoIterator<Item = std::path::PathBuf>,
    ) -> Vec<CommandDto> {
        commands_from_roots(query, roots)
    }

    /// Reconstruct a session's conversation as ordered, styled messages so the
    /// UI can replay a returned-to session with the SAME tool cards / reasoning
    /// / text it showed live — not flattened timeline lines.
    ///
    /// Walks the event log in order: user/assistant `MessageAppended` become
    /// message turns, provider-native reasoning items retain their original
    /// position, and
    /// `ToolCallRequested`/`ToolCallCompleted` fold into a tool card attached
    /// (in chronological position) to the current assistant turn.
    pub fn session_conversation(&self, session_id: &str) -> Result<Vec<ConversationMessageDto>> {
        let id = SessionId::from_str(session_id)
            .map_err(|e| CoreError::invalid(format!("bad session id: {e}")))?;
        let store = EventStore::new(&self.db);
        let events = store.load_session(id)?;
        self.session_conversation_from_events(session_id, &events)
    }

    fn session_conversation_from_events(
        &self,
        session_id: &str,
        events: &[deepagent_core::event::Event],
    ) -> Result<Vec<ConversationMessageDto>> {
        self.session_conversation_project(session_id, events, None)
    }

    fn session_conversation_project(
        &self,
        session_id: &str,
        events: &[deepagent_core::event::Event],
        history: Option<&deepagent_persistence::event_store::TurnHistoryPage>,
    ) -> Result<Vec<ConversationMessageDto>> {
        use deepagent_core::event::EventPayload;
        use deepagent_core::message::Role;

        if events.is_empty() {
            return Err(CoreError::not_found(format!("session {session_id}")));
        }
        let mut messages: Vec<ConversationMessageDto> = Vec::new();
        let run_ids: std::collections::HashMap<_, _> = RunStore::new(&self.db)
            .list_for_session(session_id)?
            .into_iter()
            .filter_map(|run| run.task_id.map(|task| (task, run.id)))
            .collect();
        let mut owned_cost_ids = CostStore::new(&self.db).run_call_ledger_ids(session_id)?;
        let estimates = crate::cost_service::SessionUsageCosts::load(&self.db, session_id)?;
        let mut run_costs = std::collections::HashMap::new();
        for event in history.map_or(events, |page| page.receipts.as_slice()) {
            if let EventPayload::RunCostRecorded {
                version,
                run_id,
                task_id,
                ledger_session_id,
                ledger_ids,
                ..
            } = &event.payload
            {
                if ledger_session_id == session_id {
                    owned_cost_ids.extend(ledger_ids.iter().copied());
                }
                if let Some(task_id) = task_id {
                    let identity_matches = run_ids
                        .get(&task_id.to_string())
                        .is_none_or(|expected| expected == run_id);
                    let cost = if matches!(*version, 1 | 2) && identity_matches {
                        if ledger_session_id == session_id {
                            estimates.turn(ledger_ids)
                        } else {
                            crate::cost_service::SessionUsageCosts::load(
                                &self.db,
                                ledger_session_id,
                            )?
                            .turn(ledger_ids)
                        }
                    } else {
                        tracing::warn!(%run_id, %task_id, version, "unsupported or conflicting run cost receipt");
                        None
                    };
                    run_costs.insert(*task_id, cost);
                }
            }
        }
        // Old logs retain their positional fallback. Explicitly owned rows must
        // never shift that cursor, including after a multi-model workflow.
        let mut recorded_costs = CostStore::new(&self.db)
            .session_costs_detailed(session_id)?
            .into_iter()
            .filter(|cost| !owned_cost_ids.contains(&cost.id))
            .skip(history.map_or(0, |page| page.legacy_usage_skip));
        let mut current_task = history.and_then(|page| page.initial_task);
        let mut turns: Vec<(usize, ConversationTurnDto)> = Vec::new();
        // Index of tool parts by call_id within the current assistant turn, so a
        // completion updates the request card in place.
        let mut tool_pos: std::collections::HashMap<String, (usize, usize)> =
            std::collections::HashMap::new();
        // Native Responses reasoning is persisted separately from the final
        // MessageAppended projection. Replay exact duplicate provider items
        // only once within this user turn, matching the stream accumulator.
        let mut seen_reasoning_items = std::collections::HashSet::new();
        // Assistant text exists in two shapes for the SAME fact: the provider
        // item written per model turn, and the `MessageAppended` written once at
        // completion (`Session::append` additionally projects the message back
        // into an item). Track the texts already turned into a part this user
        // turn so neither shape renders twice.
        let mut seen_assistant_texts = std::collections::HashSet::new();
        let mut native_reasoning_since_tool = String::new();

        // Ensure there is a trailing assistant turn to attach tool cards to.
        let ensure_assistant = |messages: &mut Vec<ConversationMessageDto>| -> usize {
            if let Some(last) = messages.last() {
                if last.role == "assistant" {
                    return messages.len() - 1;
                }
            }
            messages.push(ConversationMessageDto {
                id: None,
                turn: None,
                role: "assistant".to_string(),
                content: String::new(),
                attachments: Vec::new(),
                parts: Vec::new(),
                usage: None,
            });
            messages.len() - 1
        };

        let late_terminals = history.into_iter().flat_map(|page| page.receipts.iter()).filter(|event| {
            event.sequence > events.last().unwrap().sequence && matches!(&event.payload,
                EventPayload::RunTerminal { run_id, task_id, .. } if run_id.is_some() || task_id.is_some())
        });
        for (event_index, ev) in events.iter().chain(late_terminals).enumerate() {
            match &ev.payload {
                EventPayload::MessageAppended { message } => match message.role {
                    Role::User => {
                        let text = message.content.clone();
                        let attachments = conversation_attachments(message, session_id);
                        if text.trim().is_empty() && attachments.is_empty() {
                            continue;
                        }
                        // A new user turn ends the previous assistant turn's
                        // tool-card grouping.
                        tool_pos.clear();
                        seen_reasoning_items.clear();
                        seen_assistant_texts.clear();
                        native_reasoning_since_tool.clear();
                        turns.push((
                            messages.len(),
                            ConversationTurnDto {
                                version: 1,
                                id: format!("{session_id}:{}", ev.id),
                                terminal_kind: None,
                                final_answer: None,
                                subagents: Vec::new(),
                            },
                        ));
                        messages.push(ConversationMessageDto {
                            id: Some(ev.id.to_string()),
                            turn: None,
                            role: "user".to_string(),
                            content: text.clone(),
                            attachments,
                            parts: vec![ConversationPartDto::Text { text }],
                            usage: None,
                        });
                    }
                    Role::Assistant => {
                        let content = message.content.trim();
                        if message.tool_calls.is_empty() && !content.is_empty() {
                            if let Some((_, turn)) = turns.last_mut() {
                                turn.final_answer = Some(content.to_string());
                            }
                        }
                        let reasoning = message
                            .reasoning_content
                            .as_deref()
                            .map(str::trim)
                            .filter(|s| !s.is_empty());
                        if content.is_empty() && reasoning.is_none() {
                            // Pure tool-call assistant turn: cards already added.
                            continue;
                        }
                        let idx = ensure_assistant(&mut messages);
                        if let Some(r) =
                            reasoning.filter(|r| *r != native_reasoning_since_tool.trim())
                        {
                            messages[idx].parts.push(ConversationPartDto::Reasoning {
                                text: r.to_string(),
                            });
                        }
                        native_reasoning_since_tool.clear();
                        if !content.is_empty() {
                            if seen_assistant_texts.insert(content.to_string()) {
                                messages[idx].parts.push(ConversationPartDto::Text {
                                    text: content.to_string(),
                                });
                            }
                            if messages[idx].content.is_empty() {
                                messages[idx].content = content.to_string();
                            } else {
                                messages[idx].content.push('\n');
                                messages[idx].content.push_str(content);
                            }
                        }
                    }
                    _ => {}
                },
                EventPayload::TaskCreated { task_id, .. } => {
                    current_task = Some(*task_id);
                    if let Some((_, turn)) = turns.last_mut() {
                        turn.id = run_ids
                            .get(&task_id.to_string())
                            .cloned()
                            .unwrap_or_else(|| format!("{session_id}:{task_id}"));
                    }
                }
                EventPayload::RunTerminal {
                    run_id,
                    task_id,
                    kind,
                    reason,
                } => {
                    let target = match (run_id, task_id) {
                        (Some(run_id), Some(task_id)) => {
                            match run_ids.get(&task_id.to_string()) {
                                Some(expected) if expected != run_id => {
                                    tracing::warn!(%run_id, %task_id, "ignoring terminal with conflicting task identity");
                                    continue;
                                }
                                Some(_) => Some(run_id.clone()),
                                // Fork copies task-bearing history, not source
                                // run ownership. Target its explicit task-local
                                // turn without inventing a local run record.
                                None => Some(format!("{session_id}:{task_id}")),
                            }
                        }
                        (Some(run_id), None) => Some(run_id.clone()),
                        (None, Some(task_id)) => Some(
                            run_ids
                                .get(&task_id.to_string())
                                .cloned()
                                .unwrap_or_else(|| format!("{session_id}:{task_id}")),
                        ),
                        (None, None) => None,
                    };
                    let turn = if let Some(target) = target {
                        turns.iter_mut().find(|(_, turn)| turn.id == target)
                    } else {
                        turns.last_mut()
                    };
                    if let Some((_, turn)) = turn {
                        turn.terminal_kind = Some(kind.clone());
                        if turn.final_answer.is_none() {
                            turn.final_answer = reason.clone();
                        }
                    }
                }
                EventPayload::ResponseItemAppended {
                    item: deepagent_core::response_item::ResponseItem::Reasoning { id, content, .. },
                    ..
                } if !content.trim().is_empty() => {
                    // Session::append(MessageAppended) also writes a synthetic
                    // Responses item immediately afterwards. That legacy
                    // projection is already represented by the message above.
                    let projected_from_previous_message = event_index > 0
                        && matches!(
                            &events[event_index - 1].payload,
                            EventPayload::MessageAppended { message }
                                if message.role == Role::Assistant
                                    && message.reasoning_content.as_deref() == Some(content)
                        );
                    if projected_from_previous_message
                        || !seen_reasoning_items.insert((id.clone(), content.clone()))
                    {
                        continue;
                    }
                    let idx = ensure_assistant(&mut messages);
                    messages[idx].parts.push(ConversationPartDto::Reasoning {
                        text: content.clone(),
                    });
                    native_reasoning_since_tool.push_str(content);
                }
                EventPayload::ResponseItemAppended {
                    item: deepagent_core::response_item::ResponseItem::Message { role, content },
                    ..
                } if role == "assistant" && !content.trim().is_empty() => {
                    // Narration the model emits before or between tool calls is
                    // ONLY persisted as a provider item — the assistant
                    // `MessageAppended` is written once, at completion — so
                    // replay has to project it here or the UI loses its
                    // intermediate-output rows after a reload. A retried request
                    // can leave the same item twice, and the final answer exists
                    // as both an item and a message, hence the shared per-turn
                    // text set.
                    let text = content.trim();
                    if !seen_assistant_texts.insert(text.to_string()) {
                        continue;
                    }
                    let idx = ensure_assistant(&mut messages);
                    messages[idx].parts.push(ConversationPartDto::Text {
                        text: text.to_string(),
                    });
                }
                EventPayload::ToolCallRequested { call } => {
                    native_reasoning_since_tool.clear();
                    let idx = ensure_assistant(&mut messages);
                    let part_idx = messages[idx].parts.len();
                    let metadata = tool_ui_metadata(&call.name, &call.arguments, None);
                    messages[idx].parts.push(ConversationPartDto::Tool {
                        call_id: call.id.clone(),
                        name: call.name.clone(),
                        args: serde_json::to_string_pretty(&call.arguments)
                            .unwrap_or_else(|_| call.arguments.to_string()),
                        status: "running".to_string(),
                        duration_ms: None,
                        detail: None,
                        output: None,
                        images: Vec::new(),
                        tool_kind: metadata.tool_kind,
                        file_path: metadata.file_path,
                        summary: metadata.summary,
                        meta: metadata.meta,
                    });
                    tool_pos.insert(call.id.clone(), (idx, part_idx));
                }
                EventPayload::ToolCallCompleted {
                    call_id,
                    ok,
                    output,
                    duration_ms,
                    content,
                } => {
                    if let Some(&(idx, part_idx)) = tool_pos.get(call_id) {
                        if let Some(ConversationPartDto::Tool {
                            status,
                            name,
                            args,
                            duration_ms: dm,
                            detail,
                            output: tool_output,
                            images,
                            tool_kind,
                            file_path,
                            summary,
                            meta,
                            ..
                        }) = messages[idx].parts.get_mut(part_idx)
                        {
                            *status = if *ok {
                                "ok".to_string()
                            } else {
                                "error".to_string()
                            };
                            *dm = Some(*duration_ms);
                            *detail = Some(summarize_output_for_tool(name, output));
                            *tool_output = Some(output.clone());
                            if *ok {
                                *images = content
                                    .iter()
                                    .filter_map(|part| match part {
                                        deepagent_core::tool_content::ToolResultPart::Image {
                                            attachment,
                                        } => Some(attachment.clone()),
                                        _ => None,
                                    })
                                    .collect();
                            } else {
                                images.clear();
                            }
                            let arguments =
                                serde_json::from_str(args).unwrap_or(serde_json::Value::Null);
                            let metadata = tool_ui_metadata(name, &arguments, Some(output));
                            *tool_kind = metadata.tool_kind;
                            *file_path = metadata.file_path;
                            *summary = metadata.summary;
                            *meta = metadata.meta;
                        }
                    }
                }
                EventPayload::UsageRecorded {
                    prompt_tokens,
                    completion_tokens,
                    reasoning_tokens,
                    total_tokens,
                    prompt_cache_hit_tokens,
                    prompt_cache_miss_tokens,
                    duration_ms,
                    raw_responses_usage,
                    last_request_completion_tokens,
                    last_request_reasoning_tokens,
                    turn_total_prompt_tokens,
                    turn_total_prompt_cache_hit_tokens,
                    turn_total_prompt_cache_miss_tokens,
                } => {
                    // Attach the run's persisted usage to the current (last)
                    // assistant turn so the replayed footer matches the live one.
                    let idx = ensure_assistant(&mut messages);
                    let last_request = last_request_completion_tokens
                        .as_ref()
                        .zip(last_request_reasoning_tokens.as_ref())
                        .map(
                            |(completion_tokens, reasoning_tokens)| ConversationUsageBucketsDto {
                                prompt_tokens: *prompt_tokens,
                                completion_tokens: *completion_tokens,
                                reasoning_tokens: *reasoning_tokens,
                                total_tokens: *total_tokens,
                                prompt_cache_hit_tokens: *prompt_cache_hit_tokens,
                                prompt_cache_miss_tokens: *prompt_cache_miss_tokens,
                            },
                        );
                    let turn_total = turn_total_prompt_tokens
                        .as_ref()
                        .zip(turn_total_prompt_cache_hit_tokens.as_ref())
                        .zip(turn_total_prompt_cache_miss_tokens.as_ref())
                        .map(
                            |(
                                (prompt_tokens, prompt_cache_hit_tokens),
                                prompt_cache_miss_tokens,
                            )| {
                                ConversationUsageBucketsDto {
                                    prompt_tokens: *prompt_tokens,
                                    completion_tokens: *completion_tokens,
                                    reasoning_tokens: *reasoning_tokens,
                                    total_tokens: (*prompt_tokens)
                                        .saturating_add(*completion_tokens),
                                    prompt_cache_hit_tokens: *prompt_cache_hit_tokens,
                                    prompt_cache_miss_tokens: *prompt_cache_miss_tokens,
                                }
                            },
                        );
                    let cost_usd = current_task
                        .and_then(|task| run_costs.get(&task).copied())
                        .unwrap_or_else(|| {
                            recorded_costs
                                .next()
                                .and_then(|cost| estimates.turn(&[cost.id]))
                        });
                    // A workflow can have ledger rows for only some calls. Consume
                    // the legacy cursor above, then suppress incomplete turn totals.
                    let unreported = raw_responses_usage
                        .as_ref()
                        .and_then(serde_json::Value::as_array)
                        .is_some_and(|calls| {
                            calls.iter().any(|call| {
                                call.pointer("/_deepagent/usageReported")
                                    .and_then(serde_json::Value::as_bool)
                                    == Some(false)
                            })
                        });
                    messages[idx].usage = Some(ConversationUsageDto {
                        prompt_tokens: *prompt_tokens,
                        completion_tokens: *completion_tokens,
                        reasoning_tokens: *reasoning_tokens,
                        total_tokens: *total_tokens,
                        prompt_cache_hit_tokens: *prompt_cache_hit_tokens,
                        prompt_cache_miss_tokens: *prompt_cache_miss_tokens,
                        duration_ms: *duration_ms,
                        raw_responses_usage: raw_responses_usage.clone(),
                        cost_usd: if unreported { None } else { cost_usd },
                        last_request,
                        turn_total,
                    });
                }
                // A durable compaction boundary is part of what the user reads
                // back after a reload; metrics-only records (micro-compaction)
                // changed nothing in the model-facing view, so they stay hidden.
                EventPayload::ContextCompacted {
                    tokens_before,
                    tokens_after,
                    strategy,
                    summary: Some(summary),
                    first_kept_sequence,
                } => {
                    // The boundary closes the current turn's grouping: what
                    // follows is a new context window.
                    tool_pos.clear();
                    seen_reasoning_items.clear();
                    seen_assistant_texts.clear();
                    native_reasoning_since_tool.clear();
                    messages.push(ConversationMessageDto {
                        id: Some(ev.id.to_string()),
                        turn: None,
                        role: "system".to_string(),
                        content: String::new(),
                        attachments: Vec::new(),
                        parts: vec![ConversationPartDto::CompactBoundary {
                            tokens_before: *tokens_before,
                            tokens_after: *tokens_after,
                            strategy: strategy.clone(),
                            summary: summary.clone(),
                            first_kept_sequence: *first_kept_sequence,
                        }],
                        usage: None,
                    });
                }
                EventPayload::MemoriesInjected {
                    ids,
                    count,
                    latency_ms,
                    ..
                } => {
                    if *count == 0 {
                        continue;
                    }
                    messages.push(ConversationMessageDto {
                        id: Some(ev.id.to_string()),
                        turn: None,
                        role: "system".to_string(),
                        content: String::new(),
                        attachments: Vec::new(),
                        parts: vec![ConversationPartDto::Memories {
                            count: *count,
                            ids: ids.clone(),
                            latency_ms: *latency_ms,
                        }],
                        usage: None,
                    });
                }
                // Bookkeeping without a transcript projection. Recorded rather
                // than swallowed: a new content-bearing payload that nobody maps
                // here is exactly how "content disappears after a reload" starts.
                other => {
                    tracing::debug!(
                        kind = other.kind(),
                        session_id,
                        "durable event has no conversation projection"
                    );
                }
            }
        }

        let selected_runs: Vec<_> = turns.iter().map(|(_, turn)| turn.id.clone()).collect();
        let filter = history.map(|_| selected_runs.as_slice());
        let mut subagents = crate::subagent_view::project_subagents(
            RunStore::new(&self.db).subagent_events_for_runs(session_id, filter)?,
        );
        for (index, (start, turn)) in turns.iter().enumerate() {
            let mut turn = turn.clone();
            turn.subagents = subagents.remove(&turn.id).unwrap_or_default();
            let end = turns
                .get(index + 1)
                .map_or(messages.len(), |(start, _)| *start);
            for (offset, message) in messages[*start..end].iter_mut().enumerate() {
                if message.role == "system" {
                    continue;
                }
                message
                    .id
                    .get_or_insert_with(|| format!("{}:message:{offset}", turn.id));
                message.turn = Some(turn.clone());
            }
        }

        // File-change receipts are intentionally excluded from model history.
        // Hydrate only existing cards, keyed by both owning run and call id, so
        // rewound/forked history cannot acquire a later workspace change.
        hydrate_file_change_receipts(
            &mut messages,
            RunStore::new(&self.db).tool_completions_for_runs(session_id, filter)?,
        );
        cancelled_output::hydrate_cancelled_output(
            &mut messages,
            RunStore::new(&self.db).cancelled_output_for_runs(session_id, &selected_runs)?,
        );

        messages.retain(|m| {
            if m.role != "assistant" {
                return true;
            }
            if !m.content.trim().is_empty() {
                return true;
            }
            m.parts.iter().any(|p| match p {
                ConversationPartDto::Text { text } | ConversationPartDto::Reasoning { text } => {
                    !text.trim().is_empty()
                }
                ConversationPartDto::Tool { .. }
                | ConversationPartDto::CompactBoundary { .. }
                | ConversationPartDto::Memories { .. } => true,
            })
        });

        Ok(messages)
    }

    /// **Fork** a session at sequence `at_seq`: restore workspace files to the
    /// same checkpoint horizon, then create a new sibling branch whose stream
    /// copies events `0..=at_seq` from the source. The source event log is left
    /// untouched; the workspace is stateful and follows the fork point.
    pub fn fork_session(&self, session_id: &str, at_seq: u64) -> Result<ForkResultDto> {
        self.fork_session_prepared(session_id, at_seq, || Ok(()))
            .map(|(result, _)| result)
    }

    /// Stage fallible host readiness under the same source control as fork.
    /// Preparation runs before checkpoint restoration or child publication;
    /// callers only install the returned local state after this returns Ok.
    /// The callback must not mutate history or acquire another control guard.
    pub fn fork_session_prepared<T>(
        &self,
        session_id: &str,
        at_seq: u64,
        prepare: impl FnOnce() -> Result<T>,
    ) -> Result<(ForkResultDto, T)> {
        let id = SessionId::from_str(session_id)
            .map_err(|e| CoreError::invalid(format!("bad session id: {e}")))?;
        // Fork also restores this workspace. Keep the same exclusive scope
        // across checkpoint publication and history commit as rewind.
        let store = EventStore::new(&self.db);
        let control = store.begin_control(id)?;
        // Archive shares this exact control gate; recheck after acquiring it
        // before checkpoint restoration or durable child publication.
        ArchiveService::new(self.db.clone()).require_active(&id.to_string())?;
        let at_seq = store.resolve_branch_sequence(id, at_seq)?;
        let prepared = prepare()?;
        self.restore_checkpoints_after(session_id, at_seq, |restored_paths| {
            let new_id = SessionId::new();
            control.fork_session(new_id, at_seq, SystemClock.now())?;
            Ok((
                ForkResultDto {
                    new_session_id: new_id.to_string(),
                    source_session_id: session_id.to_string(),
                    forked_at: at_seq,
                    restored_paths,
                },
                prepared,
            ))
        })
    }

    /// **Rewind** a session in place to sequence `to_seq`: discard every event
    /// after `to_seq`. Destructive and user-initiated; the session is reopened
    /// so new turns append from the kept tail. Returns how many events were
    /// removed.
    pub fn rewind_session(&self, session_id: &str, to_seq: u64) -> Result<RewindResultDto> {
        let id = SessionId::from_str(session_id)
            .map_err(|e| CoreError::invalid(format!("bad session id: {e}")))?;
        let control = EventStore::new(&self.db).begin_control(id)?;
        RunStore::new(&self.db).require_session_open(session_id)?;
        let to_seq = EventStore::new(&self.db).resolve_branch_sequence(id, to_seq)?;
        // The resolver has validated the kept logical prefix before touching
        // files. A malformed discarded tail must not block an earlier rewind.
        self.restore_checkpoints_after(session_id, to_seq, |restored_paths| {
            let removed = control.truncate_after(to_seq)?;
            Ok(RewindResultDto {
                session_id: session_id.to_string(),
                kept_through: to_seq,
                events_removed: removed,
                restored_paths,
            })
        })
    }

    fn restore_checkpoints_after<T>(
        &self,
        session_id: &str,
        sequence: u64,
        finalize: impl FnOnce(Vec<String>) -> Result<T>,
    ) -> Result<T> {
        let sequence_i64 = i64::try_from(sequence).map_err(|_| {
            CoreError::invalid(format!(
                "checkpoint sequence {sequence} exceeds the SQLite signed range"
            ))
        })?;
        let checkpoints = CheckpointStore::new(&self.db)
            .list_for_session_after_sequence(session_id, sequence_i64)?;
        let ids = checkpoints
            .into_iter()
            .map(|checkpoint| checkpoint.id)
            .collect::<Vec<_>>();
        CheckpointManager::restore_many_with(&self.db, &ids, |paths| {
            let mut restored_paths = Vec::new();
            for path in paths {
                let rendered = path.to_string_lossy().to_string();
                if !restored_paths.contains(&rendered) {
                    restored_paths.push(rendered);
                }
            }
            finalize(restored_paths)
        })
    }

    /// Export a session's transcript in `format` ("markdown"/"md" or "json").
    pub fn export_transcript(&self, session_id: &str, format: &str) -> Result<TranscriptDto> {
        let id = SessionId::from_str(session_id)
            .map_err(|e| CoreError::invalid(format!("bad session id: {e}")))?;
        let fmt = TranscriptFormat::parse(format)
            .ok_or_else(|| CoreError::invalid(format!("unknown transcript format: {format}")))?;
        let store = EventStore::new(&self.db);
        let record = store
            .get_session(id)?
            .ok_or_else(|| CoreError::not_found(format!("session {session_id}")))?;
        let events = store.load_session(id)?;
        if events.is_empty() {
            return Err(CoreError::not_found(format!("session {session_id}")));
        }
        let content = export_transcript(record.title.as_deref(), &events, fmt)
            .map_err(|e| CoreError::invalid(format!("transcript render failed: {e}")))?;
        Ok(TranscriptDto {
            session_id: session_id.to_string(),
            format: format.trim().to_ascii_lowercase(),
            extension: fmt.extension().to_string(),
            content,
        })
    }

    /// Compute a line-based diff between `old` and `new` for the Diff view.
    pub fn diff(&self, old: &str, new: &str) -> DiffResult {
        diff_lines(old, new)
    }
}

/// Map a stored project path to its display name (last folder component).
fn session_summary_dto(
    record: SessionRecord,
    project: Option<String>,
    pinned: bool,
) -> SessionSummaryDto {
    SessionSummaryDto {
        id: record.id.to_string(),
        project,
        title: record.title,
        mode: record.mode.label().to_string(),
        created_at: record.created_at.as_millis(),
        updated_at: record.updated_at.as_millis(),
        ended: record.ended_at.is_some(),
        pinned,
    }
}

fn project_display_name(path: &str) -> String {
    crate::project_service::folder_name(path)
}

fn summarize_output_for_tool(tool_name: &str, output: &serde_json::Value) -> String {
    if tool_name == "web_search" {
        return summarize_web_search_output(output);
    }
    summarize_output(output)
}

fn summarize_web_search_output(output: &serde_json::Value) -> String {
    if let Some(e) = output.get("error").and_then(|v| v.as_str()) {
        return e.to_string();
    }
    let evidence = output
        .get("evidence")
        .and_then(serde_json::Value::as_object);
    let raw_attempts = evidence
        .and_then(|value| value.get("attempts"))
        .or_else(|| output.get("attempts"))
        .and_then(serde_json::Value::as_array);
    let provider = if evidence.is_some() {
        let contributing = raw_attempts
            .into_iter()
            .flatten()
            .filter_map(|attempt| {
                (attempt.get("ok").and_then(serde_json::Value::as_bool) == Some(true)
                    && attempt
                        .get("result_count")
                        .and_then(serde_json::Value::as_u64)
                        .unwrap_or(0)
                        > 0)
                .then(|| attempt.get("engine").and_then(serde_json::Value::as_str))
                .flatten()
            })
            .collect::<Vec<_>>()
            .join(" + ");
        if contributing.is_empty() {
            "configured engines".to_string()
        } else {
            contributing
        }
    } else {
        output
            .get("provider")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("unknown")
            .to_string()
    };
    let count = output
        .get("count")
        .and_then(|v| v.as_u64())
        .or_else(|| {
            output
                .get("results")
                .and_then(|v| v.as_array())
                .map(|a| a.len() as u64)
        })
        .unwrap_or(0);
    let attempts = raw_attempts
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let provider = item
                        .get(if evidence.is_some() {
                            "engine"
                        } else {
                            "provider"
                        })
                        .and_then(|v| v.as_str())?;
                    let ok = item.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
                    Some(format!("{provider}:{}", if ok { "ok" } else { "failed" }))
                })
                .collect::<Vec<_>>()
                .join(", ")
        })
        .filter(|s| !s.is_empty());

    let summary = match attempts {
        Some(attempts) => {
            format!("web_search: {provider} returned {count} result(s); attempts: {attempts}")
        }
        None => format!("web_search: {provider} returned {count} result(s)"),
    };
    if evidence
        .and_then(|value| value.get("incomplete"))
        .and_then(serde_json::Value::as_bool)
        == Some(true)
    {
        format!("{summary}; coverage incomplete")
    } else {
        summary
    }
}

/// Summarize a tool's JSON output into a short one-line detail string for the
/// replayed tool card (mirrors the frontend's live `summarize`).
fn summarize_output(output: &serde_json::Value) -> String {
    const MAX: usize = 200;
    let raw = if let Some(s) = output.as_str() {
        s.to_string()
    } else if let Some(e) = output.get("error").and_then(|v| v.as_str()) {
        e.to_string()
    } else if let Some(arr) = output.get("results").and_then(|v| v.as_array()) {
        format!("{} result(s)", arr.len())
    } else if let Some(n) = output.get("count").and_then(|v| v.as_u64()) {
        format!("{n} result(s)")
    } else if let Some(p) = output.get("path").and_then(|v| v.as_str()) {
        p.to_string()
    } else {
        output.to_string()
    };
    let one_line = raw.replace('\n', " ");
    if one_line.chars().count() <= MAX {
        one_line
    } else {
        let truncated: String = one_line.chars().take(MAX).collect();
        format!("{truncated}…")
    }
}

/// A projection-local index, discarded after hydration. Matching both run and
/// call identity preserves rewind/fork isolation without an N-by-N card scan.
fn hydrate_file_change_receipts(
    messages: &mut [ConversationMessageDto],
    completions: Vec<deepagent_persistence::run_store::StoredRunEvent>,
) {
    let mut cards = std::collections::HashMap::<(String, String), Vec<(usize, usize)>>::new();
    for (message_index, message) in messages.iter().enumerate() {
        let Some(turn) = &message.turn else {
            continue;
        };
        for (part_index, part) in message.parts.iter().enumerate() {
            if let ConversationPartDto::Tool {
                call_id, status, ..
            } = part
            {
                if status == "ok" {
                    cards
                        .entry((turn.id.clone(), call_id.clone()))
                        .or_default()
                        .push((message_index, part_index));
                }
            }
        }
    }
    for event in completions {
        if event.data.get("ok").and_then(serde_json::Value::as_bool) != Some(true) {
            continue;
        }
        let Some(call_id) = event
            .data
            .get("call_id")
            .and_then(serde_json::Value::as_str)
        else {
            continue;
        };
        let Some(change) = event.data.pointer("/meta/client_metadata/file_change") else {
            continue;
        };
        let Some(positions) = cards.get(&(event.run_id, call_id.to_string())) else {
            continue;
        };
        for &(message_index, part_index) in positions {
            if let ConversationPartDto::Tool { meta, .. } =
                &mut messages[message_index].parts[part_index]
            {
                let metadata = meta.get_or_insert_with(|| serde_json::json!({}));
                metadata["client_metadata"]["file_change"] = change.clone();
            }
        }
    }
}

fn conversation_attachments(
    message: &deepagent_core::message::Message,
    session_id: &str,
) -> Vec<AttachmentDto> {
    // Images travel separately from the prompt. Replay references only, without
    // reading files or putting the image bytes into the history window.
    let mut attachments = parse_conversation_attachments(&message.content, session_id);
    for image in message.attachments.iter().filter(|a| a.kind == "image") {
        let Some(path) = image.path.as_deref().filter(|p| !p.trim().is_empty()) else {
            continue;
        };
        if attachments.iter().any(|a| {
            a.kind == "image" && (a.id == image.id || a.original_path.as_deref() == Some(path))
        }) {
            continue;
        }
        let (dir, name) = path.rsplit_once(['/', '\\']).unwrap_or(("", path));
        attachments.push(AttachmentDto {
            id: image.id.clone(),
            session_id: Some(session_id.into()),
            kind: image.kind.clone(),
            name: name.into(),
            mime: image.media_type.clone().unwrap_or_else(|| "image/*".into()),
            size_bytes: 0,
            source: "paste".into(),
            storage_dir: dir.into(),
            original_path: Some(path.into()),
            extracted_text: None,
            preview: None,
            sha256: image.sha256.clone(),
            status: "ready".into(),
            message: None,
        });
    }
    attachments
}

fn parse_conversation_attachments(content: &str, session_id: &str) -> Vec<AttachmentDto> {
    let Some((_, after_open)) = content.split_once("<attachments>") else {
        return Vec::new();
    };
    let Some((attachments_block, _)) = after_open.split_once("</attachments>") else {
        return Vec::new();
    };

    let mut attachments = Vec::new();
    let mut rest = attachments_block;
    while let Some(start) = rest.find("<attachment") {
        rest = &rest[start + "<attachment".len()..];
        let Some(tag_end) = rest.find('>') else {
            break;
        };
        let attrs = parse_attachment_attrs(&rest[..tag_end]);
        let body_start = tag_end + 1;
        let Some(body_end) = rest[body_start..].find("</attachment>") else {
            break;
        };
        let body = &rest[body_start..body_start + body_end];
        rest = &rest[body_start + body_end + "</attachment>".len()..];

        let name = attrs
            .get("name")
            .cloned()
            .unwrap_or_else(|| "attachment".to_string());
        let mime = attrs
            .get("type")
            .cloned()
            .unwrap_or_else(|| "application/octet-stream".to_string());
        let kind = attrs
            .get("kind")
            .cloned()
            .unwrap_or_else(|| infer_attachment_kind(&mime).to_string());
        let original_path = attachment_body_value(body, "path:");
        let storage_dir = original_path
            .as_deref()
            .and_then(|path| std::path::Path::new(path).parent())
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_default();
        let size_bytes = attachment_body_value(body, "size:")
            .and_then(|value| {
                value
                    .strip_suffix("bytes")
                    .map(str::trim)
                    .map(str::to_string)
            })
            .and_then(|value| value.parse::<u64>().ok())
            .unwrap_or_default();
        let source = attachment_body_value(body, "source:").unwrap_or_else(|| "paste".to_string());
        let sha256 = attachment_body_value(body, "sha256:");
        let extracted_text = attachment_body_extracted_text(body);
        let id = attrs
            .get("index")
            .map(|index| format!("history-{index}-{name}"))
            .unwrap_or_else(|| format!("history-{}-{name}", attachments.len() + 1));

        attachments.push(AttachmentDto {
            id,
            session_id: Some(session_id.to_string()),
            kind,
            name,
            mime,
            size_bytes,
            source,
            storage_dir,
            original_path,
            extracted_text,
            preview: None,
            sha256,
            status: "ready".to_string(),
            message: None,
        });
    }
    attachments
}

fn parse_attachment_attrs(raw: &str) -> std::collections::HashMap<String, String> {
    let mut attrs = std::collections::HashMap::new();
    let mut rest = raw.trim();
    while let Some(eq) = rest.find('=') {
        let key = rest[..eq].trim();
        rest = rest[eq + 1..].trim_start();
        if key.is_empty() || !rest.starts_with('"') {
            break;
        }
        rest = &rest[1..];
        let Some(end_quote) = rest.find('"') else {
            break;
        };
        attrs.insert(key.to_string(), rest[..end_quote].to_string());
        rest = rest[end_quote + 1..].trim_start();
    }
    attrs
}

fn attachment_body_value(body: &str, prefix: &str) -> Option<String> {
    body.lines()
        .find_map(|line| line.trim().strip_prefix(prefix).map(str::trim))
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn attachment_body_extracted_text(body: &str) -> Option<String> {
    let mut content = Vec::new();
    let mut in_content = false;
    for line in body.lines() {
        let trimmed = line.trim();
        if !in_content
            && (trimmed.is_empty()
                || trimmed.starts_with("source:")
                || trimmed.starts_with("size:")
                || trimmed.starts_with("path:")
                || trimmed.starts_with("sha256:"))
        {
            if trimmed.is_empty() {
                in_content = true;
            }
            continue;
        }
        in_content = true;
        content.push(line);
    }
    let text = content.join("\n").trim().to_string();
    if text.is_empty()
        || text.starts_with("This image is attached but could not be recognized")
        || text.starts_with("Binary or unsupported file content was not read")
    {
        None
    } else {
        Some(text)
    }
}

fn infer_attachment_kind(mime: &str) -> &str {
    if mime.starts_with("image/") {
        "image"
    } else if mime.starts_with("text/") {
        "text"
    } else {
        "file"
    }
}

fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(i64::MAX as u128) as i64
}

#[cfg(test)]
mod tests {
    use super::*;
    use deepagent_core::clock::FixedClock;
    use deepagent_session::Session;

    #[test]
    fn restore_commit_seam_compensates_files_when_history_rewrite_fails_after_publication() {
        let db = std::sync::Arc::new(Database::open_in_memory().unwrap());
        let clock = FixedClock::new(1_000);
        let workspace = tempfile::tempdir().unwrap();
        let storage = tempfile::tempdir().unwrap();
        let target = workspace.path().join("file");
        std::fs::write(&target, "before").unwrap();
        let mut session = Session::create(&db, &clock, Some("restore commit seam")).unwrap();
        let id = session.id();
        session
            .append(deepagent_core::event::EventPayload::MessageAppended {
                message: deepagent_core::message::Message::user("edit"),
            })
            .unwrap();
        let sequence = EventStore::new(&db)
            .load_session(id)
            .unwrap()
            .last()
            .unwrap()
            .sequence;
        RunStore::new(&db)
            .create("restore-seam", &id.to_string(), None, 1_000)
            .unwrap();
        let checkpoint = CheckpointManager::new(
            db.clone(),
            "restore-seam",
            sequence as i64,
            workspace.path(),
            storage.path(),
        )
        .unwrap();
        checkpoint.capture_before(&target).unwrap();
        checkpoint.commit().unwrap();
        std::fs::write(&target, "current").unwrap();
        let before = serde_json::to_value(EventStore::new(&db).load_session(id).unwrap()).unwrap();
        let blocked = db
            .session_transcript_dir(id)
            .join("session.g000002.v1.jsonl.zst");
        let service = AppService::from_shared(db.clone());
        // The private shared commit seam is used by BOTH public operations.
        // Introduce the real filesystem fault only after workspace publication,
        // so this cannot accidentally prove just the public preflight rejection.
        let result = service.restore_checkpoints_after(&id.to_string(), 0, |paths| {
            assert_eq!(std::fs::read_to_string(&target).unwrap(), "before");
            assert_eq!(paths, vec![target.to_string_lossy().to_string()]);
            std::fs::create_dir(&blocked).unwrap();
            EventStore::new(&db).truncate_after(id, 0).map(|_| ())
        });
        let error = result.unwrap_err().to_string();
        assert!(error.contains("session file"), "{error}");
        std::fs::remove_dir(&blocked).unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "current");
        assert_eq!(
            serde_json::to_value(EventStore::new(&db).load_session(id).unwrap()).unwrap(),
            before
        );
        service.rewind_session(&id.to_string(), 0).unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "before");
    }

    #[test]
    fn restore_checkpoint_sequence_rejects_values_outside_sqlite_range() {
        let db = std::sync::Arc::new(Database::open_in_memory().unwrap());
        let service = AppService::from_shared(db);
        let result = service.restore_checkpoints_after("missing", u64::MAX, |_| Ok(()));
        assert!(matches!(
            result,
            Err(CoreError::Invalid(message))
                if message.contains("exceeds the SQLite signed range")
        ));
    }

    fn seeded_service() -> (AppService, String) {
        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1_000);
        let sid;
        {
            let mut s = Session::create(&db, &clock, Some("demo")).unwrap();
            sid = s.id().to_string();
            let task = s.create_task("do the thing").unwrap();
            s.transition_task(task, deepagent_core::task::TaskState::Running)
                .unwrap();
            s.append(deepagent_core::event::EventPayload::ToolCallCompleted {
                content: Vec::new(),
                call_id: "c1".into(),
                ok: true,
                output: serde_json::json!({"ok": true}),
                duration_ms: 25,
            })
            .unwrap();
        }
        (AppService::new(db), sid)
    }

    #[test]
    fn session_conversation_separates_last_request_and_turn_total_usage() {
        use deepagent_core::event::EventPayload;
        use deepagent_core::message::Message;

        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1_000);
        let mut session = Session::create(&db, &clock, Some("usage projection")).unwrap();
        let sid = session.id().to_string();
        session
            .append(EventPayload::MessageAppended {
                message: Message::user("question"),
            })
            .unwrap();
        session
            .append(EventPayload::MessageAppended {
                message: Message::assistant("answer"),
            })
            .unwrap();
        session
            .append(EventPayload::UsageRecorded {
                prompt_tokens: 300,
                completion_tokens: 50,
                reasoning_tokens: 37,
                total_tokens: 330,
                prompt_cache_hit_tokens: 250,
                prompt_cache_miss_tokens: 50,
                duration_ms: 12,
                raw_responses_usage: None,
                last_request_completion_tokens: Some(30),
                last_request_reasoning_tokens: Some(25),
                turn_total_prompt_tokens: Some(500),
                turn_total_prompt_cache_hit_tokens: Some(300),
                turn_total_prompt_cache_miss_tokens: Some(200),
            })
            .unwrap();

        let conversation = AppService::new(db).session_conversation(&sid).unwrap();
        let usage = conversation
            .iter()
            .find_map(|message| message.usage.as_ref())
            .expect("assistant usage projection");
        assert_eq!(usage.last_request.as_ref().unwrap().completion_tokens, 30);
        assert_eq!(usage.last_request.as_ref().unwrap().reasoning_tokens, 25);
        assert_eq!(usage.turn_total.as_ref().unwrap().prompt_tokens, 500);
        assert_eq!(usage.turn_total.as_ref().unwrap().completion_tokens, 50);
        assert_eq!(usage.turn_total.as_ref().unwrap().total_tokens, 550);
    }

    #[test]
    fn session_conversation_projects_all_terminals_with_stable_run_identity() {
        use deepagent_core::event::EventPayload;
        use deepagent_core::message::Message;

        for kind in [
            "succeeded",
            "failed",
            "cancelled",
            "blocked",
            "max_turns",
            "budget_exceeded",
            "context_exhausted",
        ] {
            let db = Database::open_in_memory().unwrap();
            let clock = FixedClock::new(1_000);
            let mut session = Session::create(&db, &clock, Some("turn replay")).unwrap();
            let sid = session.id().to_string();
            session
                .append(EventPayload::MessageAppended {
                    message: Message::user("question"),
                })
                .unwrap();
            let task = session.create_task("question").unwrap();
            RunStore::new(&db)
                .create("run-turn", &sid, Some(&task.to_string()), 1_000)
                .unwrap();
            session
                .append(EventPayload::ResponseItemAppended {
                    origin: None,
                    item: deepagent_core::response_item::ResponseItem::Reasoning {
                        id: Some("r1".into()),
                        content: "inspect".into(),
                        signature: None,
                        responses_replay: None,
                    },
                })
                .unwrap();
            // A system marker must not steal the terminal or final-answer owner.
            session
                .append(EventPayload::MemoriesInjected {
                    ids: vec!["memory".into()],
                    count: 1,
                    latency_ms: 2,
                    trigger: "prefetch".into(),
                })
                .unwrap();
            session
                .append(EventPayload::MessageAppended {
                    message: Message::assistant("final answer"),
                })
                .unwrap();
            session
                .append(EventPayload::RunTerminal {
                    run_id: None,
                    task_id: None,
                    kind: kind.into(),
                    reason: Some("terminal detail".into()),
                })
                .unwrap();
            let service = AppService::new(db);
            let first = service.session_conversation(&sid).unwrap();
            let again = service.session_conversation(&sid).unwrap();
            assert_eq!(first, again);
            for message in first.iter().filter(|message| message.role != "system") {
                let turn = message.turn.as_ref().unwrap();
                assert_eq!(turn.version, 1);
                assert_eq!(turn.id, "run-turn");
                assert_eq!(turn.terminal_kind.as_deref(), Some(kind));
                assert_eq!(turn.final_answer.as_deref(), Some("final answer"));
                assert!(message.id.is_some());
            }
            assert!(first
                .iter()
                .filter(|message| message.role == "system")
                .all(|message| message.turn.is_none()));
        }
    }

    #[test]
    fn session_conversation_keeps_legacy_unknown_and_separates_adjacent_runs() {
        use deepagent_core::event::EventPayload;
        use deepagent_core::message::Message;

        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1_000);
        let mut session = Session::create(&db, &clock, Some("legacy turns")).unwrap();
        let sid = session.id().to_string();
        for text in ["old question", "new question"] {
            session
                .append(EventPayload::MessageAppended {
                    message: Message::user(text),
                })
                .unwrap();
            session
                .append(EventPayload::MessageAppended {
                    message: Message::assistant(text),
                })
                .unwrap();
        }
        session
            .append(EventPayload::RunTerminal {
                run_id: None,
                task_id: None,
                kind: "cancelled".into(),
                reason: None,
            })
            .unwrap();
        let conversation = AppService::new(db).session_conversation(&sid).unwrap();
        assert_ne!(
            conversation[0].turn.as_ref().unwrap().id,
            conversation[2].turn.as_ref().unwrap().id
        );
        assert!(conversation[0]
            .turn
            .as_ref()
            .unwrap()
            .terminal_kind
            .is_none());
        assert_eq!(
            conversation[2]
                .turn
                .as_ref()
                .unwrap()
                .terminal_kind
                .as_deref(),
            Some("cancelled")
        );
        // Old DTOs still deserialize without the optional projection.
        let old: ConversationMessageDto = serde_json::from_value(
            serde_json::json!({ "role":"assistant", "content":"answer", "parts":[] }),
        )
        .unwrap();
        assert!(old.turn.is_none());
        assert!(old.id.is_none());
    }

    #[test]
    fn file_change_receipts_replay_only_on_their_own_successful_cards() {
        use deepagent_core::event::EventPayload;
        use deepagent_core::message::{Message, ToolCall};
        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1_000);
        let mut session = Session::create(&db, &clock, Some("file receipts")).unwrap();
        let sid = session.id().to_string();
        for (run, ok) in [("first-run", true), ("second-run", false)] {
            session
                .append(EventPayload::MessageAppended {
                    message: Message::user(run),
                })
                .unwrap();
            let task = session.create_task(run).unwrap();
            RunStore::new(&db)
                .create(run, &sid, Some(&task.to_string()), 1_000)
                .unwrap();
            session
                .append(EventPayload::ToolCallRequested {
                    call: ToolCall {
                        id: "reused-call-id".into(),
                        name: "edit_file".into(),
                        arguments: serde_json::json!({"path":"a.ts", "old":"a", "new":"b"}),
                    },
                })
                .unwrap();
            session
                .append(EventPayload::ToolCallCompleted {
                    content: Vec::new(),
                    call_id: "reused-call-id".into(),
                    ok,
                    output: serde_json::json!({"path":"a.ts"}),
                    duration_ms: 1,
                })
                .unwrap();
            RunStore::new(&db).append_event(run, 1_001, "executing_tools", "completed", "tool_completed",
                &serde_json::json!({"ok":true, "call_id":"reused-call-id", "meta":{"client_metadata":{"file_change":{
                    "version":1, "before":run, "after":"applied", "start_line":42
                }}}})).unwrap();
        }
        let service = AppService::new(db);
        let conversation = service.session_conversation(&sid).unwrap();
        assert_eq!(conversation, service.session_conversation(&sid).unwrap());
        let cards: Vec<_> = conversation
            .iter()
            .flat_map(|message| &message.parts)
            .filter_map(|part| {
                if let ConversationPartDto::Tool { meta, .. } = part {
                    Some(meta)
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(cards.len(), 2);
        assert_eq!(
            cards[0].as_ref().unwrap()["client_metadata"]["file_change"]["before"],
            "first-run"
        );
        assert!(cards[1]
            .as_ref()
            .and_then(|meta| meta.get("client_metadata"))
            .is_none());
    }

    #[test]
    fn audit_failed_stream_delta_is_not_replayed_as_an_assistant_answer() {
        use deepagent_core::event::EventPayload;
        use deepagent_core::message::Message;

        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1_000);
        let mut session = Session::create(&db, &clock, Some("partial stream replay")).unwrap();
        let session_id = session.id().to_string();
        session
            .append(EventPayload::MessageAppended {
                message: Message::user("question"),
            })
            .unwrap();
        session
            .append(EventPayload::RunTerminal {
                run_id: None,
                task_id: None,
                kind: "failed".into(),
                reason: Some("provider stream deadline exceeded".into()),
            })
            .unwrap();

        let runs = RunStore::new(&db);
        runs.create("run-partial-replay", &session_id, None, 1_000)
            .unwrap();
        runs.append_event(
            "run-partial-replay",
            1_001,
            "running_turn",
            "progress",
            "content_delta_batch",
            &serde_json::json!({ "text": "partial provider output", "chunks": 3 }),
        )
        .unwrap();
        runs.append_event(
            "run-partial-replay",
            1_002,
            "finalizing",
            "completed",
            "run_failed",
            &serde_json::json!({ "reason": "provider stream deadline exceeded" }),
        )
        .unwrap();

        let durable_run_events = runs.events_after("run-partial-replay", None).unwrap();
        assert!(durable_run_events.iter().any(|event| {
            event.event_type == "content_delta_batch"
                && event.data["text"] == "partial provider output"
        }));

        let conversation = AppService::new(db)
            .session_conversation(&session_id)
            .unwrap();
        assert_eq!(conversation.len(), 1);
        assert_eq!(conversation[0].role, "user");
        assert_eq!(
            conversation[0]
                .turn
                .as_ref()
                .and_then(|turn| turn.terminal_kind.as_deref()),
            Some("failed")
        );
        assert!(conversation
            .iter()
            .flat_map(|message| message.parts.iter())
            .all(|part| !matches!(part, ConversationPartDto::Text { text } if text.contains("partial provider output"))));
    }

    #[test]
    fn lists_sessions() {
        let (svc, sid) = seeded_service();
        let sessions = svc.list_sessions().unwrap();
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].id, sid);
        assert_eq!(sessions[0].title.as_deref(), Some("demo"));
    }

    #[test]
    fn list_active_runs_reloads_only_unfinished_backend_work() {
        let db = std::sync::Arc::new(Database::open_in_memory().unwrap());
        let clock = FixedClock::new(1_000);
        let session_id;
        {
            let session = Session::create(&db, &clock, Some("active run")).unwrap();
            session_id = session.id().to_string();
        }
        let runs = RunStore::new(&db);
        runs.create("run-live", &session_id, Some("task-live"), 1_001)
            .unwrap();
        let service = AppService::from_shared(db.clone());

        let active = service.list_active_runs().unwrap();
        assert_eq!(active.len(), 1);
        assert_eq!(active[0].run_id, "run-live");
        assert_eq!(active[0].session_id, session_id);
        assert_eq!(active[0].task_id.as_deref(), Some("task-live"));

        assert!(runs.finish("run-live", "succeeded", None, 1_002).unwrap());
        assert!(service.list_active_runs().unwrap().is_empty());
    }

    #[test]
    fn searches_conversation_body_and_excludes_archived_sessions() {
        let db = std::sync::Arc::new(Database::open_in_memory().unwrap());
        let clock = FixedClock::new(1_000);
        let mut session = Session::create(&db, &clock, Some("searchable")).unwrap();
        session
            .append(deepagent_core::event::EventPayload::MessageAppended {
                message: deepagent_core::message::Message::user("中文缓存命中率检查"),
            })
            .unwrap();
        let session_id = session.id().to_string();
        let service = AppService::from_shared(db.clone());

        let hits = service.search_sessions("缓存", None, 10).unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].session.id, session_id);
        assert!(hits[0].snippet.contains("缓存"));

        ArchiveService::new(db)
            .archive_session(&session_id)
            .unwrap();
        assert!(service
            .search_sessions("缓存", None, 10)
            .unwrap()
            .is_empty());
    }

    #[test]
    fn list_sessions_hides_removed_project_sessions() {
        let db = std::sync::Arc::new(Database::open_in_memory().unwrap());
        let clock = FixedClock::new(1_000);
        let projects = ProjectService::new(db.clone());
        projects.add_project("/work/a").unwrap();
        projects.add_project("/work/b").unwrap();
        Session::create_in_project(&db, &clock, Some("a"), Default::default(), Some("/work/a"))
            .unwrap();
        Session::create_in_project(&db, &clock, Some("b"), Default::default(), Some("/work/b"))
            .unwrap();
        let svc = AppService::from_shared(db);

        assert_eq!(svc.list_sessions().unwrap().len(), 2);
        projects.remove_project("/work/b").unwrap();
        let sessions = svc.list_sessions().unwrap();
        assert_eq!(sessions.len(), 1);
        assert_eq!(sessions[0].project.as_deref(), Some("a"));
    }

    #[test]
    fn list_sessions_hides_rows_without_file_backed_events() {
        let db = Database::open_in_memory().unwrap();
        EventStore::new(&db)
            .create_session(
                SessionId::new(),
                Some("metadata only"),
                deepagent_core::clock::Timestamp::from_millis(1),
            )
            .unwrap();
        assert!(AppService::new(db).list_sessions().unwrap().is_empty());
    }

    #[test]
    fn fileless_legacy_row_cannot_be_opened_exported_or_forked() {
        let db = std::sync::Arc::new(Database::open_in_memory().unwrap());
        let id = SessionId::new();
        db.with_conn(|connection| {
            connection
                .execute(
                    "INSERT INTO sessions
                     (id, title, mode, project, created_at, updated_at, ended_at)
                     VALUES (?1, 'legacy', 'normal', NULL, 1, 1, NULL)",
                    [id.to_string()],
                )
                .map_err(|error| CoreError::Persistence(error.to_string()))?;
            Ok(())
        })
        .unwrap();
        let service = AppService::from_shared(db.clone());
        let id = id.to_string();

        assert!(matches!(
            service.session_detail(&id),
            Err(CoreError::NotFound(_))
        ));
        assert!(matches!(
            service.session_conversation(&id),
            Err(CoreError::NotFound(_))
        ));
        assert!(matches!(
            service.export_transcript(&id, "json"),
            Err(CoreError::NotFound(_))
        ));
        assert!(matches!(
            service.fork_session(&id, 0),
            Err(CoreError::NotFound(_))
        ));
        let count = db
            .with_conn(|connection| {
                connection
                    .query_row("SELECT COUNT(*) FROM sessions", [], |row| {
                        row.get::<_, i64>(0)
                    })
                    .map_err(|error| CoreError::Persistence(error.to_string()))
            })
            .unwrap();
        assert_eq!(count, 1, "failed fork must not create an orphan session");
        assert!(service.list_sessions().unwrap().is_empty());
    }

    #[test]
    fn session_detail_has_timeline_and_stats() {
        let (svc, sid) = seeded_service();
        let detail = svc.session_detail(&sid).unwrap();
        assert_eq!(detail.summary.id, sid);
        assert_eq!(detail.version, 1);
        assert!(detail.project_path.is_none());
        assert!(!detail.timeline.is_empty());
        assert_eq!(detail.stats.tool_successes, 1);
        assert_eq!(detail.stats.tool_success_rate, Some(1.0));
        // Timeline is ordered by sequence.
        for w in detail.timeline.windows(2) {
            assert!(w[0].sequence < w[1].sequence);
        }
    }

    #[test]
    fn session_detail_restores_the_durable_context_projection() {
        let (svc, sid) = seeded_service();
        let policy = deepagent_context::ContextPolicy::for_capability(
            &deepagent_models::ModelCapabilityResolver::new().resolve_model_id("deepseek-flash"),
            deepagent_models::ReasoningEffort::High,
        );
        let mut snapshot = deepagent_context::ContextUsageSnapshot::from_pack(
            &policy,
            &deepagent_context::ContextPack::default(),
            false,
        );
        snapshot.record_projection(
            deepagent_context::SurfaceTokenBreakdown {
                messages: 1_000,
                ..Default::default()
            },
            1_200,
        );
        let runs = deepagent_persistence::run_store::RunStore::new(&svc.db);
        runs.create("context-restore", &sid, None, 1).unwrap();
        runs.append_event(
            "context-restore",
            1,
            "running_turn",
            "progress",
            "context_usage",
            &serde_json::json!({"snapshot": snapshot}),
        )
        .unwrap();
        let detail = svc.session_detail(&sid).unwrap();
        assert_eq!(
            detail.context_usage.unwrap().projected_request_tokens,
            Some(1_200)
        );
        let mut legacy = serde_json::to_value(svc.session_detail(&sid).unwrap()).unwrap();
        legacy.as_object_mut().unwrap().remove("context_usage");
        assert!(serde_json::from_value::<SessionDetailDto>(legacy)
            .unwrap()
            .context_usage
            .is_none());
    }

    #[test]
    fn session_detail_preserves_project_identity_and_legacy_payloads() {
        let db = std::sync::Arc::new(Database::open_in_memory().unwrap());
        let clock = FixedClock::new(1_000);
        let projects = ProjectService::new(db.clone());
        for path in ["/work/first/app", "/work/second/app"] {
            projects.add_project(path).unwrap();
        }
        projects.set_active("/work/second/app").unwrap();
        let session = Session::create_in_project(
            &db,
            &clock,
            Some("first project"),
            Default::default(),
            Some("/work/first/app"),
        )
        .unwrap();
        let detail = AppService::from_shared(db.clone())
            .session_detail(&session.id().to_string())
            .unwrap();
        assert_eq!(detail.summary.project.as_deref(), Some("app"));
        assert_eq!(detail.project_path.as_deref(), Some("/work/first/app"));
        let mut legacy = serde_json::to_value(&detail).unwrap();
        legacy.as_object_mut().unwrap().remove("version");
        legacy.as_object_mut().unwrap().remove("project_path");
        let decoded: SessionDetailDto = serde_json::from_value(legacy).unwrap();
        assert_eq!(decoded.version, 0);
        assert!(decoded.project_path.is_none());
    }

    #[test]
    fn unified_web_search_summary_reads_evidence_and_preserves_partial_coverage() {
        let value = serde_json::json!({"count":2,"results":[{},{}],"evidence":{
            "incomplete":true,"attempts":[
                {"engine":"deepseek","ok":false,"result_count":0},
                {"engine":"anysearch","ok":true,"result_count":2},
                {"engine":"searxng","ok":true,"result_count":0}
            ]
        }});
        assert_eq!(summarize_web_search_output(&value), "web_search: anysearch returned 2 result(s); attempts: deepseek:failed, anysearch:ok, searxng:ok; coverage incomplete");
    }

    #[test]
    fn session_conversation_preserves_web_search_output_metadata() {
        use deepagent_core::event::EventPayload;
        use deepagent_core::message::ToolCall;

        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1_000);
        let sid;
        {
            let mut s = Session::create(&db, &clock, Some("search")).unwrap();
            sid = s.id().to_string();
            s.append(EventPayload::ToolCallRequested {
                call: ToolCall {
                    id: "search-1".into(),
                    name: "web_search".into(),
                    arguments: serde_json::json!({"query": "deepseek web search", "limit": 2}),
                },
            })
            .unwrap();
            s.append(EventPayload::ToolCallCompleted {
                content: Vec::new(),
                call_id: "search-1".into(),
                ok: true,
                output: serde_json::json!({
                    "query": "deepseek web search",
                    "provider": "searxng",
                    "count": 1,
                    "results": [{
                        "title": "DeepSeek",
                        "url": "https://deepseek.com",
                        "snippet": "result"
                    }],
                    "attempts": [
                        {"provider": "deepseek", "ok": false, "error": "not enabled"},
                        {"provider": "searxng", "ok": true, "count": 1}
                    ]
                }),
                duration_ms: 42,
            })
            .unwrap();
        }

        let svc = AppService::new(db);
        let conversation = svc.session_conversation(&sid).unwrap();
        let tool = conversation
            .iter()
            .flat_map(|message| message.parts.iter())
            .find_map(|part| match part {
                ConversationPartDto::Tool {
                    name,
                    detail,
                    output,
                    ..
                } if name == "web_search" => Some((detail, output)),
                _ => None,
            })
            .expect("web_search tool card");

        let detail = tool.0.as_deref().unwrap_or_default();
        assert!(detail.contains("searxng returned 1 result"));
        assert!(detail.contains("deepseek:failed"));
        let output = tool.1.as_ref().expect("raw output");
        assert_eq!(output["provider"], "searxng");
        assert_eq!(output["attempts"][0]["provider"], "deepseek");
        assert_eq!(output["attempts"][1]["ok"], true);
    }

    #[test]
    fn session_conversation_replays_native_reasoning_without_duplicating_provider_items() {
        use deepagent_core::event::EventPayload;
        use deepagent_core::message::Message;
        use deepagent_core::response_item::ResponseItem;

        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1_000);
        let mut session = Session::create(&db, &clock, Some("reasoning replay")).unwrap();
        let sid = session.id().to_string();

        session
            .append(EventPayload::MessageAppended {
                message: Message::user("first"),
            })
            .unwrap();
        for _ in 0..2 {
            // A retried request can leave the same provider item in the file
            // twice, as observed in an affected real session.
            session
                .append_response_item(ResponseItem::Reasoning {
                    id: Some("rs_1".into()),
                    content: "inspect available skills".into(),
                    signature: None,
                    responses_replay: None,
                })
                .unwrap();
            session
                .append_response_item(ResponseItem::Message {
                    role: "assistant".into(),
                    content: "first answer".into(),
                })
                .unwrap();
        }
        session
            .append_without_response_projection(EventPayload::MessageAppended {
                message: Message::assistant("first answer"),
            })
            .unwrap();

        session
            .append(EventPayload::MessageAppended {
                message: Message::user("second"),
            })
            .unwrap();
        session
            .append_response_item(ResponseItem::Reasoning {
                id: Some("rs_1".into()),
                content: "check the correction".into(),
                signature: None,
                responses_replay: None,
            })
            .unwrap();
        session
            .append_without_response_projection(EventPayload::MessageAppended {
                message: Message::assistant("second answer"),
            })
            .unwrap();

        let conversation = AppService::new(db).session_conversation(&sid).unwrap();
        let assistant_parts: Vec<_> = conversation
            .iter()
            .filter(|message| message.role == "assistant")
            .map(|message| &message.parts)
            .collect();
        assert_eq!(assistant_parts.len(), 2);
        assert_eq!(
            assistant_parts[0],
            &vec![
                ConversationPartDto::Reasoning {
                    text: "inspect available skills".into(),
                },
                ConversationPartDto::Text {
                    text: "first answer".into(),
                },
            ]
        );
        assert_eq!(
            assistant_parts[1],
            &vec![
                ConversationPartDto::Reasoning {
                    text: "check the correction".into(),
                },
                ConversationPartDto::Text {
                    text: "second answer".into(),
                },
            ]
        );
    }

    #[test]
    fn session_conversation_does_not_repeat_synthetic_reasoning_projection() {
        use deepagent_core::event::EventPayload;
        use deepagent_core::message::Message;

        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1_000);
        let mut session = Session::create(&db, &clock, Some("legacy reasoning")).unwrap();
        let sid = session.id().to_string();
        session
            .append(EventPayload::MessageAppended {
                message: Message::user("question"),
            })
            .unwrap();
        session
            .append(EventPayload::MessageAppended {
                message: Message::assistant("answer").with_reasoning("legacy thought"),
            })
            .unwrap();

        let conversation = AppService::new(db).session_conversation(&sid).unwrap();
        assert_eq!(
            conversation[1].parts,
            vec![
                ConversationPartDto::Reasoning {
                    text: "legacy thought".into(),
                },
                ConversationPartDto::Text {
                    text: "answer".into(),
                },
            ]
        );
    }

    #[test]
    fn session_conversation_keeps_native_reasoning_before_tool_and_final_text() {
        use deepagent_core::event::EventPayload;
        use deepagent_core::message::{Message, ToolCall};
        use deepagent_core::response_item::ResponseItem;

        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1_000);
        let mut session = Session::create(&db, &clock, Some("ordered process")).unwrap();
        let sid = session.id().to_string();
        session
            .append(EventPayload::MessageAppended {
                message: Message::user("inspect"),
            })
            .unwrap();
        session
            .append_response_item(ResponseItem::Reasoning {
                id: Some("rs_tool".into()),
                content: "read the file first".into(),
                signature: None,
                responses_replay: None,
            })
            .unwrap();
        session
            .append_without_response_projection(EventPayload::ToolCallRequested {
                call: ToolCall {
                    id: "call_1".into(),
                    name: "read_file".into(),
                    arguments: serde_json::json!({"path": "fixture.txt"}),
                },
            })
            .unwrap();
        session
            .append(EventPayload::ToolCallCompleted {
                content: Vec::new(),
                call_id: "call_1".into(),
                ok: true,
                output: serde_json::json!({"content": "fixture"}),
                duration_ms: 12,
            })
            .unwrap();
        session
            .append_without_response_projection(EventPayload::MessageAppended {
                message: Message::assistant("done"),
            })
            .unwrap();

        let conversation = AppService::new(db).session_conversation(&sid).unwrap();
        let parts = &conversation[1].parts;
        assert!(matches!(
            &parts[..],
            [
                ConversationPartDto::Reasoning { text },
                ConversationPartDto::Tool {
                    call_id,
                    status,
                    ..
                },
                ConversationPartDto::Text { text: answer }
            ] if text == "read the file first"
                && call_id == "call_1"
                && status == "ok"
                && answer == "done"
        ));
    }

    #[test]
    fn durable_compaction_boundary_is_replayed_as_its_own_row() {
        use crate::dto::ConversationPartDto;
        use deepagent_core::event::EventPayload;
        use deepagent_core::message::Message;

        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1_000);
        let mut session = Session::create(&db, &clock, Some("boundary")).unwrap();
        let sid = session.id().to_string();
        session
            .append(EventPayload::MessageAppended {
                message: Message::user("first question"),
            })
            .unwrap();
        session
            .append(EventPayload::MessageAppended {
                message: Message::assistant("first answer"),
            })
            .unwrap();
        // The durable boundary written by auto-compaction or /compact.
        session
            .append(EventPayload::ContextCompacted {
                tokens_before: 9_000,
                tokens_after: 2_000,
                strategy: "session_memory".to_string(),
                summary: Some("- decided: one vault".to_string()),
                first_kept_sequence: Some(2),
            })
            .unwrap();
        session
            .append(EventPayload::MessageAppended {
                message: Message::user("second question"),
            })
            .unwrap();

        let conversation = AppService::new(db).session_conversation(&sid).unwrap();
        let positions: Vec<(usize, &str)> = conversation
            .iter()
            .enumerate()
            .map(|(index, message)| (index, message.role.as_str()))
            .collect();
        let boundary_at = positions
            .iter()
            .position(|(_, role)| *role == "system")
            .unwrap_or_else(|| panic!("the boundary must replay as a row: {positions:?}"));
        assert_eq!(
            boundary_at, 2,
            "the row sits where it happened, between the two turns: {positions:?}"
        );
        assert!(
            matches!(
                conversation[boundary_at].parts.first(),
                Some(ConversationPartDto::CompactBoundary {
                    tokens_before: 9_000,
                    tokens_after: 2_000,
                    strategy,
                    summary,
                    first_kept_sequence: Some(2),
                }) if strategy == "session_memory"
                    && summary == "- decided: one vault"
            ),
            "{:?}",
            conversation[boundary_at].parts
        );
    }

    /// Every route that writes a durable boundary must reach the transcript row,
    /// including the mid-run ones: the projection keys on `summary: Some`, never on
    /// which compactor produced the boundary.
    #[test]
    fn every_boundary_route_replays_as_its_own_row() {
        use deepagent_core::compaction_strategy;
        use deepagent_core::event::EventPayload;
        use deepagent_core::message::Message;

        for strategy in [
            compaction_strategy::SESSION_MEMORY,
            compaction_strategy::MODEL,
            compaction_strategy::PROACTIVE_THRESHOLD,
            compaction_strategy::REACTIVE_MODEL,
            compaction_strategy::PREFIRE_PASS2,
        ] {
            let db = Database::open_in_memory().unwrap();
            let clock = FixedClock::new(1_000);
            let mut session = Session::create(&db, &clock, Some("route")).unwrap();
            let sid = session.id().to_string();
            session
                .append(EventPayload::MessageAppended {
                    message: Message::user("q"),
                })
                .unwrap();
            session
                .append(EventPayload::ContextCompacted {
                    tokens_before: 3_000,
                    tokens_after: 1_200,
                    strategy: strategy.to_string(),
                    summary: Some("- kept thread".to_string()),
                    first_kept_sequence: Some(1),
                })
                .unwrap();

            let conversation = AppService::new(db).session_conversation(&sid).unwrap();
            assert!(
                conversation.iter().any(|message| matches!(
                    message.parts.first(),
                    Some(ConversationPartDto::CompactBoundary { strategy: label, .. })
                        if label == strategy
                )),
                "a {strategy} boundary never reached the transcript: {conversation:?}"
            );
        }
    }

    #[test]
    fn metrics_only_compaction_records_render_no_row() {
        use deepagent_core::event::EventPayload;
        use deepagent_core::message::Message;

        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1_000);
        let mut session = Session::create(&db, &clock, Some("micro")).unwrap();
        let sid = session.id().to_string();
        session
            .append(EventPayload::MessageAppended {
                message: Message::user("q"),
            })
            .unwrap();
        // Micro-compaction / stats records: `summary: None`.
        session
            .append(EventPayload::ContextCompacted {
                tokens_before: 500,
                tokens_after: 400,
                strategy: "micro_compact".to_string(),
                summary: None,
                first_kept_sequence: None,
            })
            .unwrap();

        let conversation = AppService::new(db).session_conversation(&sid).unwrap();
        assert!(
            !conversation.iter().any(|message| message.role == "system"),
            "internal accounting must not clutter the transcript: {conversation:?}"
        );
    }

    #[test]
    fn injected_memories_replay_as_their_own_row() {
        use crate::dto::ConversationPartDto;
        use deepagent_core::event::EventPayload;
        use deepagent_core::message::Message;

        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1_000);
        let mut session = Session::create(&db, &clock, Some("memories")).unwrap();
        let sid = session.id().to_string();
        session
            .append(EventPayload::MessageAppended {
                message: Message::user("q"),
            })
            .unwrap();
        session
            .append(EventPayload::MemoriesInjected {
                ids: vec!["mem_1".to_string(), "mem_2".to_string()],
                count: 2,
                latency_ms: 37,
                trigger: "prefetch".to_string(),
            })
            .unwrap();

        let conversation = AppService::new(db).session_conversation(&sid).unwrap();
        let row = conversation
            .iter()
            .find(|message| message.role == "system")
            .expect("the injection must replay");
        assert!(
            matches!(
                row.parts.first(),
                Some(ConversationPartDto::Memories {
                    count: 2,
                    latency_ms: 37,
                    ..
                })
            ),
            "{:?}",
            row.parts
        );
        assert_eq!(
            row.parts.first().and_then(|part| match part {
                ConversationPartDto::Memories { ids, .. } => Some(ids.as_slice()),
                _ => None,
            }),
            Some(["mem_1".to_string(), "mem_2".to_string()].as_slice())
        );
    }

    #[test]
    fn session_conversation_projects_assistant_narration_between_tool_calls() {
        use deepagent_core::event::EventPayload;
        use deepagent_core::message::{Message, ToolCall};
        use deepagent_core::response_item::ResponseItem;

        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1_000);
        let mut session = Session::create(&db, &clock, Some("narration")).unwrap();
        let sid = session.id().to_string();
        // `Session::append` also projects this into a provider message item;
        // that mirror must never open an assistant turn.
        session
            .append(EventPayload::MessageAppended {
                message: Message::user("weather?"),
            })
            .unwrap();
        // Narration before a tool call: persisted ONLY as a provider item.
        session
            .append_response_item(ResponseItem::Message {
                role: "assistant".into(),
                content: "which city? checking beijing".into(),
            })
            .unwrap();
        session
            .append_without_response_projection(EventPayload::ToolCallRequested {
                call: ToolCall {
                    id: "call_1".into(),
                    name: "web_search".into(),
                    arguments: serde_json::json!({"query": "北京 天气"}),
                },
            })
            .unwrap();
        session
            .append(EventPayload::ToolCallCompleted {
                content: Vec::new(),
                call_id: "call_1".into(),
                ok: true,
                output: serde_json::json!({"count": 5}),
                duration_ms: 9,
            })
            .unwrap();
        session
            .append_response_item(ResponseItem::Message {
                role: "assistant".into(),
                content: "one moment".into(),
            })
            .unwrap();
        // The final answer exists as an item AND as the authoritative message.
        session
            .append_response_item(ResponseItem::Message {
                role: "assistant".into(),
                content: "cloudy today".into(),
            })
            .unwrap();
        session
            .append_without_response_projection(EventPayload::MessageAppended {
                message: Message::assistant("cloudy today"),
            })
            .unwrap();

        let conversation = AppService::new(db).session_conversation(&sid).unwrap();
        assert_eq!(conversation.len(), 2, "user turn + one assistant turn");
        let parts = &conversation[1].parts;
        assert!(
            matches!(
                &parts[..],
                [
                    ConversationPartDto::Text { text: before_tool },
                    ConversationPartDto::Tool { call_id, .. },
                    ConversationPartDto::Text { text: after_tool },
                    ConversationPartDto::Text { text: answer },
                ] if before_tool == "which city? checking beijing"
                    && call_id == "call_1"
                    && after_tool == "one moment"
                    && answer == "cloudy today"
            ),
            "parts: {parts:?}"
        );
        assert_eq!(conversation[1].content, "cloudy today");
    }

    #[test]
    fn session_conversation_projects_assistant_narration_after_a_projected_message() {
        use deepagent_core::event::EventPayload;
        use deepagent_core::message::Message;

        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1_000);
        let mut session = Session::create(&db, &clock, Some("legacy order")).unwrap();
        let sid = session.id().to_string();
        session
            .append(EventPayload::MessageAppended {
                message: Message::user("hi"),
            })
            .unwrap();
        // The other write order: `Session::append` projects the message into an
        // item, so here the item FOLLOWS the message.
        session
            .append(EventPayload::MessageAppended {
                message: Message::assistant("final only"),
            })
            .unwrap();

        let conversation = AppService::new(db).session_conversation(&sid).unwrap();
        let parts = &conversation[1].parts;
        assert!(
            matches!(&parts[..], [ConversationPartDto::Text { text }] if text == "final only"),
            "parts: {parts:?}"
        );
    }

    #[test]
    fn session_conversation_restores_structured_screenshots() {
        use deepagent_core::message::{Message, MessageAttachment};

        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1_000);
        let mut session = Session::create(&db, &clock, Some("screenshots")).unwrap();
        let sid = session.id().to_string();
        for (id, text) in [("crop", "check this"), ("only", "")] {
            let image = MessageAttachment {
                id: id.into(),
                kind: "image".into(),
                media_type: Some("image/png".into()),
                path: Some(format!("attachments/{id}/annotation.png")),
                sha256: Some("ab".repeat(32)),
            };
            session
                .append(deepagent_core::event::EventPayload::MessageAppended {
                    message: Message::user(text).with_attachments(vec![image]),
                })
                .unwrap();
        }
        drop(session);
        let svc = AppService::new(db);
        for messages in [
            svc.session_conversation(&sid).unwrap(),
            svc.session_history_page(&sid, None).unwrap().conversation,
        ] {
            let mut users = messages.iter().filter(|m| m.role == "user");
            for id in ["crop", "only"] {
                let user = users.next().expect("missing screenshot message");
                assert_eq!(user.attachments.len(), 1);
                let image = &user.attachments[0];
                assert_eq!(image.id, id);
                assert_eq!(image.kind, "image");
                assert_eq!(image.mime, "image/png");
                assert_eq!(image.name, "annotation.png");
                assert_eq!(
                    image.original_path,
                    Some(format!("attachments/{id}/annotation.png"))
                );
                assert_eq!(image.sha256, Some("ab".repeat(32)));
            }
        }
    }

    #[test]
    fn session_conversation_parses_user_attachments() {
        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1_000);
        let sid;
        {
            let mut s = Session::create(&db, &clock, Some("image")).unwrap();
            sid = s.id().to_string();
            s.append(deepagent_core::event::EventPayload::MessageAppended {
                message: deepagent_core::message::Message::user(
                    "check this\n\n<attachments>\n<attachment index=\"1\" name=\"shot.png\" type=\"image/png\" kind=\"image\">\nsource: paste\nsize: 42 bytes\npath: G:\\Temp\\shot.png\nsha256: abc123\n\nvisual text\n</attachment>\n</attachments>",
                ),
            })
            .unwrap();
        }

        let svc = AppService::new(db);
        let conversation = svc.session_conversation(&sid).unwrap();
        let user = conversation
            .iter()
            .find(|message| message.role == "user")
            .expect("user message with attachment");

        assert_eq!(user.attachments.len(), 1);
        let attachment = &user.attachments[0];
        assert_eq!(attachment.kind, "image");
        assert_eq!(attachment.name, "shot.png");
        assert_eq!(attachment.mime, "image/png");
        assert_eq!(attachment.size_bytes, 42);
        assert_eq!(
            attachment.original_path.as_deref(),
            Some("G:\\Temp\\shot.png")
        );
        assert_eq!(attachment.sha256.as_deref(), Some("abc123"));
    }

    #[test]
    fn unknown_session_errors() {
        let (svc, _) = seeded_service();
        let err = svc.session_detail("ses_00000000000000000000000000000000");
        assert!(err.is_err());
    }

    #[test]
    fn bad_id_errors() {
        let (svc, _) = seeded_service();
        assert!(svc.session_detail("not-a-valid-id-!!!").is_err());
    }

    #[test]
    fn commands_filterable() {
        let (svc, _) = seeded_service();
        assert!(!svc.commands("").is_empty());
        let hits = svc.commands("mcp");
        assert!(hits.iter().any(|c| c.id == "mcp.list"));
    }

    #[test]
    fn diff_reports_changes() {
        let (svc, _) = seeded_service();
        let d = svc.diff("a\nb\nc", "a\nB\nc");
        assert_eq!(d.added, 1);
        assert_eq!(d.removed, 1);
    }

    #[test]
    fn fork_creates_independent_branch() {
        let (svc, sid) = seeded_service();
        let before = svc.session_detail(&sid).unwrap();
        let last_seq = before.timeline.last().unwrap().sequence;

        let fork = svc.fork_session(&sid, last_seq).unwrap();
        assert_ne!(fork.new_session_id, sid);
        assert_eq!(fork.source_session_id, sid);

        // Both sessions now exist and the branch has the full prefix.
        let sessions = svc.list_sessions().unwrap();
        assert_eq!(sessions.len(), 2);
        let branch = svc.session_detail(&fork.new_session_id).unwrap();
        assert_eq!(branch.timeline.len(), before.timeline.len());
    }

    #[test]
    fn rewind_truncates_timeline() {
        let (svc, sid) = seeded_service();
        let before = svc.session_detail(&sid).unwrap();
        assert!(before.timeline.len() > 1);

        let res = svc.rewind_session(&sid, 0).unwrap();
        assert_eq!(res.kept_through, 0);
        assert!(res.events_removed > 0);

        let after = svc.session_detail(&sid).unwrap();
        assert_eq!(after.timeline.len(), 1);
    }

    #[test]
    fn audit_rewind_rejects_session_note_from_discarded_branch() {
        use crate::session_memory::{compaction_from_note, SessionMemoryState, SessionMemoryStore};
        use deepagent_core::{event::EventPayload, message::Message};

        let db = std::sync::Arc::new(Database::open_in_memory().unwrap());
        let clock = FixedClock::new(1_000);
        let mut session = Session::create(&db, &clock, Some("audit rewind notes")).unwrap();
        let id = session.id();
        for message in [
            Message::user("Stable task"),
            Message::assistant("Stable answer"),
        ] {
            session
                .append(EventPayload::MessageAppended { message })
                .unwrap();
        }
        let keep = EventStore::new(&db)
            .load_session(id)
            .unwrap()
            .last()
            .unwrap()
            .sequence;
        for message in [
            Message::user("Discarded decision: use RED"),
            Message::assistant("Old branch confirmed RED"),
        ] {
            session
                .append(EventPayload::MessageAppended { message })
                .unwrap();
        }
        let old_covered = EventStore::new(&db)
            .load_session(id)
            .unwrap()
            .last()
            .unwrap()
            .sequence;
        let notes = SessionMemoryStore::new(db.clone());
        // Seed a valid persisted note snapshot; this test concerns branch lineage,
        // not whether a model can produce a semantically correct summary.
        notes
            .save(
                id,
                &SessionMemoryState {
                    summary: "Discarded decision: use RED".into(),
                    last_summarized_sequence: Some(old_covered),
                    tool_cursor_sequence: Some(old_covered),
                    tokens_at_last_extraction: 20_000,
                    initialized: true,
                    updated_at: 1_000,
                },
                &EventStore::new(&db).load_session(id).unwrap(),
            )
            .unwrap();
        drop(session);
        let service = AppService::from_shared(db.clone());
        service.rewind_session(&id.to_string(), keep).unwrap();
        let mut resumed = Session::recover(&db, &clock, id).unwrap();
        for message in [
            Message::user("Replacement decision: use BLUE"),
            Message::assistant("New branch confirmed BLUE"),
            Message::user("Continue only the BLUE branch"),
            Message::assistant("Ready to continue BLUE"),
        ] {
            resumed
                .append(EventPayload::MessageAppended { message })
                .unwrap();
        }
        let events = EventStore::new(&db).load_session(id).unwrap();
        let history = crate::input_runtime::model_history_from_events(&events);
        assert!(
            history.iter().all(|m| !m.content.contains("RED")),
            "rewind itself must have removed the discarded branch"
        );
        let choice = compaction_from_note(&notes, id, &events, &history);
        let dropped_new_content = choice
            .as_ref()
            .is_some_and(|(split, _)| history[..*split].iter().any(|m| m.content.contains("BLUE")));
        eprintln!("audit rewind note: keep={keep}, old_covered={old_covered}, current_tail={}, replacement={choice:?}, drops_new_branch={dropped_new_content}",
            events.last().unwrap().sequence);
        assert!(
            choice.is_none(),
            "stale note from the discarded branch was reused as current branch coverage"
        );
    }

    #[test]
    fn rewind_restores_files_from_checkpoints() {
        let db = std::sync::Arc::new(Database::open_in_memory().unwrap());
        let clock = FixedClock::new(1_000);
        let workspace = tempfile::tempdir().unwrap();
        let checkpoint_root = tempfile::tempdir().unwrap();
        let target = workspace.path().join("file.txt");
        std::fs::write(&target, "before").unwrap();

        let sid;
        let checkpoint_id;
        {
            let mut session =
                Session::create_in_project(&db, &clock, Some("restore"), Default::default(), None)
                    .unwrap();
            sid = session.id().to_string();
            session
                .append(deepagent_core::event::EventPayload::MessageAppended {
                    message: deepagent_core::message::Message::user("change file"),
                })
                .unwrap();
            let task = session.create_task("change file").unwrap();
            let sequence = deepagent_persistence::event_store::EventStore::new(&db)
                .load_session(session.id())
                .unwrap()
                .last()
                .unwrap()
                .sequence as i64;
            deepagent_persistence::run_store::RunStore::new(&db)
                .create("run_restore", &sid, Some(&task.to_string()), 1_000)
                .unwrap();
            let checkpoint = CheckpointManager::new(
                db.clone(),
                "run_restore",
                sequence,
                workspace.path(),
                checkpoint_root.path(),
            )
            .unwrap();
            checkpoint.capture_before(&target).unwrap();
            std::fs::write(&target, "after").unwrap();
            checkpoint_id = checkpoint.commit().unwrap();
        }

        let svc = AppService::from_shared(db);
        let result = svc.rewind_session(&sid, 0).unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "before");
        let target_display = target.to_string_lossy().to_string();
        assert!(result
            .restored_paths
            .iter()
            .any(|path| path == &target_display));
        assert!(!checkpoint_id.is_empty());
    }

    #[test]
    fn fork_restores_files_from_checkpoints() {
        let db = std::sync::Arc::new(Database::open_in_memory().unwrap());
        let clock = FixedClock::new(1_000);
        let workspace = tempfile::tempdir().unwrap();
        let checkpoint_root = tempfile::tempdir().unwrap();
        let target = workspace.path().join("forked.txt");
        std::fs::write(&target, "before fork point").unwrap();

        let sid;
        {
            let mut session =
                Session::create_in_project(&db, &clock, Some("fork"), Default::default(), None)
                    .unwrap();
            sid = session.id().to_string();
            session
                .append(deepagent_core::event::EventPayload::MessageAppended {
                    message: deepagent_core::message::Message::user("change file"),
                })
                .unwrap();
            let task = session.create_task("change file").unwrap();
            let sequence = deepagent_persistence::event_store::EventStore::new(&db)
                .load_session(session.id())
                .unwrap()
                .last()
                .unwrap()
                .sequence as i64;
            deepagent_persistence::run_store::RunStore::new(&db)
                .create("run_fork_restore", &sid, Some(&task.to_string()), 1_000)
                .unwrap();
            let checkpoint = CheckpointManager::new(
                db.clone(),
                "run_fork_restore",
                sequence,
                workspace.path(),
                checkpoint_root.path(),
            )
            .unwrap();
            checkpoint.capture_before(&target).unwrap();
            std::fs::write(&target, "after fork point").unwrap();
            checkpoint.commit().unwrap();
        }

        let svc = AppService::from_shared(db);
        let result = svc.fork_session(&sid, 0).unwrap();
        assert_ne!(result.new_session_id, sid);
        assert_eq!(
            std::fs::read_to_string(&target).unwrap(),
            "before fork point"
        );
        let target_display = target.to_string_lossy().to_string();
        assert!(result
            .restored_paths
            .iter()
            .any(|path| path == &target_display));

        let forked = svc.session_detail(&result.new_session_id).unwrap();
        assert_eq!(forked.timeline.len(), 1);
    }

    #[test]
    fn startup_recovery_finalizes_unfinished_runs_and_active_tasks() {
        let db = std::sync::Arc::new(Database::open_in_memory().unwrap());
        let clock = FixedClock::new(1_000);
        let sid;
        let task;
        {
            let mut session =
                Session::create_in_project(&db, &clock, Some("crash"), Default::default(), None)
                    .unwrap();
            sid = session.id().to_string();
            task = session.create_task("unfinished").unwrap();
            session.transition_task(task, TaskState::Running).unwrap();
        }
        let runs = RunStore::new(&db);
        runs.create("run_crashed", &sid, Some(&task.to_string()), 1_100)
            .unwrap();
        runs.transition("run_crashed", "running_turn", 1_200)
            .unwrap();

        // Seed control-plane rows that represent work interrupted by the
        // previous process. Startup recovery must reconcile these projections
        // in the same pass as the lifecycle run.
        let control = deepagent_persistence::run_control::RunControlStore::new(&db);
        control
            .create_action(&deepagent_persistence::run_control::NewRunAction {
                run_id: "run_crashed",
                turn_id: "turn_crashed",
                call_id: "call_running",
                sequence: 0,
                tool_name: "shell",
                arguments_hash: "hash-running",
                risk: "high",
                parent_action_id: None,
                now: 1_300,
            })
            .unwrap();
        control
            .transition_action(
                "run_crashed",
                "call_running",
                deepagent_persistence::run_control::RunActionState::Prepared,
                1_301,
                None,
                None,
            )
            .unwrap();
        control
            .transition_action(
                "run_crashed",
                "call_running",
                deepagent_persistence::run_control::RunActionState::Running,
                1_302,
                None,
                None,
            )
            .unwrap();
        control
            .create_action(&deepagent_persistence::run_control::NewRunAction {
                run_id: "run_crashed",
                turn_id: "turn_crashed",
                call_id: "call_approval",
                sequence: 1,
                tool_name: "filesystem.write",
                arguments_hash: "hash-approval",
                risk: "high",
                parent_action_id: None,
                now: 1_303,
            })
            .unwrap();
        control
            .transition_action(
                "run_crashed",
                "call_approval",
                deepagent_persistence::run_control::RunActionState::Prepared,
                1_304,
                None,
                None,
            )
            .unwrap();
        control
            .request_approval(&deepagent_persistence::run_control::NewRunApproval {
                approval_id: "approval_expired",
                run_id: "run_crashed",
                call_id: "call_approval",
                scope: "workspace",
                risk: "high",
                reason: Some("needs review"),
                policy_snapshot: None,
                expires_at: Some(1),
                now: 1_300,
            })
            .unwrap();
        control
            .acquire_lease(&deepagent_persistence::run_control::NewExecutionLease {
                lease_id: "lease_expired",
                resource_kind: "run",
                resource_id: "run_crashed",
                owner: "old-process",
                fencing_token_hash: "fence",
                expires_at: 1,
                now: 0,
            })
            .unwrap();

        let svc = AppService::from_shared(db.clone());
        let recovered = svc.recover_unfinished_runs().unwrap();
        assert_eq!(recovered.len(), 1);
        assert_eq!(recovered[0].run_id, "run_crashed");
        assert_eq!(recovered[0].terminal_kind, "failed");

        let actions = control.list_actions("run_crashed").unwrap();
        assert_eq!(
            actions[0].state,
            deepagent_persistence::run_control::RunActionState::Failed
        );
        let approvals = control.list_approvals("run_crashed").unwrap();
        assert_eq!(
            approvals[0].state,
            deepagent_persistence::run_control::ApprovalState::Expired
        );
        assert!(control
            .active_lease("run", "run_crashed", now_millis())
            .unwrap()
            .is_none());

        let record = RunStore::new(&db).get("run_crashed").unwrap().unwrap();
        assert_eq!(record.state, "terminal");
        assert_eq!(record.terminal_kind.as_deref(), Some("failed"));
        let events = RunStore::new(&db)
            .events_after("run_crashed", None)
            .unwrap();
        assert!(events
            .iter()
            .any(|event| event.event_type == "run_recovered_after_startup"));

        let session = Session::recover(&db, &clock, SessionId::from_str(&sid).unwrap()).unwrap();
        assert_eq!(session.state().task(task).unwrap().state, TaskState::Failed);
    }

    #[test]
    fn export_markdown_and_json() {
        let (svc, sid) = seeded_service();
        let md = svc.export_transcript(&sid, "markdown").unwrap();
        assert_eq!(md.extension, "md");
        assert!(md.content.starts_with("# demo"));

        let json = svc.export_transcript(&sid, "json").unwrap();
        assert_eq!(json.extension, "json");
        let parsed: serde_json::Value = serde_json::from_str(&json.content).unwrap();
        assert!(parsed.is_array());

        // Unknown format errors.
        assert!(svc.export_transcript(&sid, "pdf").is_err());
    }

    #[test]
    fn classify_interruption_detects_prompt_midturn_and_clean() {
        use deepagent_core::event::{Event, EventPayload};
        use deepagent_core::id::EventId;
        use deepagent_core::message::Message;
        let sid = SessionId::nil();
        let ev = |seq: u64, payload: EventPayload| Event {
            id: EventId::new(),
            session_id: sid,
            sequence: seq,
            timestamp: deepagent_core::clock::Timestamp::from_millis(seq as i64),
            payload,
        };

        // User message last → the prompt never got a reply.
        let events = vec![ev(
            0,
            EventPayload::MessageAppended {
                message: Message::user("hi"),
            },
        )];
        assert_eq!(
            run_interruption::classify_tail(&events),
            Some("interrupted_prompt")
        );

        // Tool completion last → died mid-turn.
        let events = vec![
            ev(
                0,
                EventPayload::MessageAppended {
                    message: Message::assistant("calling a tool"),
                },
            ),
            ev(
                1,
                EventPayload::ToolCallCompleted {
                    content: Vec::new(),
                    call_id: "c1".into(),
                    ok: true,
                    output: serde_json::json!({ "ok": true }),
                    duration_ms: 1,
                },
            ),
        ];
        assert_eq!(
            run_interruption::classify_tail(&events),
            Some("interrupted_turn")
        );

        // Assistant message last → ended cleanly between turns.
        let events = vec![ev(
            0,
            EventPayload::MessageAppended {
                message: Message::assistant("done"),
            },
        )];
        assert_eq!(run_interruption::classify_tail(&events), None);

        // Empty log → unknown.
        assert_eq!(run_interruption::classify_tail(&[]), None);
    }
}
