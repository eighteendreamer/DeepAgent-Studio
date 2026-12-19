//! # deepagent-persistence
//!
//! The persistence layer for DeepAgent Studio (开发计划.md Phase 1 §4–§5).
//!
//! Responsibilities:
//! - Open/configure a SQLite database (WAL mode, foreign keys, busy timeout).
//! - Run idempotent, versioned [`migrations`].
//! - Provide the append-only [`event_store::EventStore`] facade. Session event
//!   bodies live in per-session Zstd JSONL files; SQLite retains metadata,
//!   run-control ledgers, and rebuildable search projections.
//!
//! Concurrency model: a single [`Connection`] guarded by a `Mutex`. SQLite in
//! WAL mode permits concurrent readers. A connection mutex coordinates SQLite
//! projections, while a separate session-I/O mutex plus OS file locks preserve
//! gapless event sequences. A connection pool can be layered in later without
//! changing the repository API.

pub mod agent_cli_store;
pub mod artifact_store;
pub mod bounded_read;
pub mod checkpoint_store;
pub mod cost_store;
pub mod document_store;
pub mod event_store;
pub mod fs_commit;
pub mod harness_registry;
#[cfg(test)]
#[path = "tests/harness_registry_store_tests.rs"]
mod harness_registry_store_tests;
#[cfg(test)]
#[path = "tests/harness_registry_tests.rs"]
mod harness_registry_tests;
pub mod history_cursor;
pub mod managed_file_store;
pub mod migrations;
pub mod model_catalog;
pub mod model_pricing;
pub mod run_control;
pub mod run_store;
pub mod runtime_log_store;
pub mod subagent_store;

mod event_projection;
mod session_files;
mod tool_result_retention;

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use deepagent_core::error::{CoreError, Result};
use deepagent_core::id::SessionId;
use rusqlite::Connection;

/// Convert a [`rusqlite::Error`] into a [`CoreError::Persistence`].
pub(crate) fn map_sqlite(e: rusqlite::Error) -> CoreError {
    CoreError::Persistence(e.to_string())
}

/// A handle to the SQLite database.
///
/// Cheap to pass by reference; not `Clone` (wrap in `Arc` if shared ownership
/// is needed).
pub struct Database {
    conn: Mutex<Connection>,
    data_root: PathBuf,
    _temporary_root: Option<tempfile::TempDir>,
    session_io: Mutex<()>,
    call_index: Mutex<Option<event_store::CallIndex>>,
    turn_history: Mutex<Option<session_files::turn_page::TurnIndex>>,
}

impl Database {
    /// Open (creating if necessary) a database at `path`, applying pragmas and
    /// running all pending migrations.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let data_root = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."))
            .to_path_buf();
        std::fs::create_dir_all(data_root.join("files").join("sessions"))
            .map_err(|error| CoreError::Persistence(error.to_string()))?;
        let conn = Connection::open(path).map_err(map_sqlite)?;
        let db = Self::from_connection(conn, data_root, None)?;
        db.run_session_file_cutover_maintenance()?;
        event_store::EventStore::new(&db).recover_orphaned_session_files()?;
        event_store::EventStore::new(&db).repair_metadata_on_open()?;
        // Opening a connection is not evidence that any runtime owner died.
        // Lifecycle recovery is explicitly guarded by session dispatch ownership.
        Ok(db)
    }

    /// Open an in-memory database (used in tests). Each call is isolated.
    pub fn open_in_memory() -> Result<Self> {
        let temporary_root =
            tempfile::tempdir().map_err(|error| CoreError::Persistence(error.to_string()))?;
        let data_root = temporary_root.path().to_path_buf();
        std::fs::create_dir_all(data_root.join("files").join("sessions"))
            .map_err(|error| CoreError::Persistence(error.to_string()))?;
        let conn = Connection::open_in_memory().map_err(map_sqlite)?;
        Self::from_connection(conn, data_root, Some(temporary_root))
    }

    fn from_connection(
        conn: Connection,
        data_root: PathBuf,
        temporary_root: Option<tempfile::TempDir>,
    ) -> Result<Self> {
        configure_pragmas(&conn)?;
        migrations::run(&conn)?;
        harness_registry::seed_builtin_harness_providers(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
            data_root,
            _temporary_root: temporary_root,
            session_io: Mutex::new(()),
            call_index: Mutex::new(None),
            turn_history: Mutex::new(None),
        })
    }

    /// Root directory holding this database and its side-car files. Two host
    /// processes that resolve to the same root share one data set.
    pub fn data_root(&self) -> &Path {
        &self.data_root
    }

    pub(crate) fn session_files_root(&self) -> PathBuf {
        self.data_root.join("files").join("sessions")
    }

    /// Path of a session's rolling summary file (`session-memory.md`), kept
    /// beside the authoritative event log so one session's durable state lives in
    /// one place. The layout stays owned here: callers must not rebuild it from
    /// the session-file root.
    pub fn session_memory_path(&self, session_id: SessionId) -> PathBuf {
        session_files::session_dir(&self.session_files_root(), session_id).join("session-memory.md")
    }

    /// The directory holding a session's authoritative event log
    /// (`session.gNNNNNN.v1.jsonl.zst` generations).
    ///
    /// Reached through `Session::transcript_dir()`; public only because the
    /// session crate is a different crate. The layout belongs to this crate —
    /// nothing else may rebuild it from the session-file root.
    pub fn session_transcript_dir(&self, session_id: SessionId) -> PathBuf {
        session_files::session_dir(&self.session_files_root(), session_id)
    }

    /// Coordinate fork publication with result reachability snapshots across
    /// database handles/processes. This is not a new store or run owner.
    pub(crate) fn lock_tool_result_retention(&self) -> Result<fs_commit::PathOperationGuard> {
        fs_commit::lock_path_operation(&self.data_root.join("files").join("tool-result-retention"))
            .map_err(|error| CoreError::Persistence(format!("tool result retention lock: {error}")))
    }

    pub(crate) fn lock_session_io(&self) -> Result<std::sync::MutexGuard<'_, ()>> {
        self.session_io
            .lock()
            .map_err(|_| CoreError::Persistence("session file mutex poisoned".into()))
    }

    /// Optional maintenance never waits behind an authority writer. Poisoning
    /// remains a global coordination failure, not a per-session file fault.
    pub(crate) fn try_lock_session_io(&self) -> Result<Option<std::sync::MutexGuard<'_, ()>>> {
        match self.session_io.try_lock() {
            Ok(guard) => Ok(Some(guard)),
            Err(std::sync::TryLockError::WouldBlock) => Ok(None),
            Err(std::sync::TryLockError::Poisoned(_)) => {
                Err(CoreError::Persistence("session file mutex poisoned".into()))
            }
        }
    }

    /// Acquire the session-file gate without allowing a read request to wait
    /// forever behind a long-running writer. Writes keep the historical
    /// blocking lock; UI-facing reads use this bounded variant.
    pub(crate) fn lock_session_io_for(
        &self,
        timeout: std::time::Duration,
    ) -> Result<std::sync::MutexGuard<'_, ()>> {
        let deadline = std::time::Instant::now() + timeout;
        loop {
            match self.session_io.try_lock() {
                Ok(guard) => return Ok(guard),
                Err(std::sync::TryLockError::Poisoned(_)) => {
                    return Err(CoreError::Persistence("session file mutex poisoned".into()));
                }
                Err(std::sync::TryLockError::WouldBlock)
                    if std::time::Instant::now() < deadline =>
                {
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                Err(std::sync::TryLockError::WouldBlock) => {
                    return Err(CoreError::Persistence(format!(
                        "timed out waiting for session file I/O lock after {}ms",
                        timeout.as_millis()
                    )));
                }
            }
        }
    }

    /// Run a closure with exclusive access to the underlying connection.
    pub fn with_conn<T>(&self, f: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        let guard = self
            .conn
            .lock()
            .map_err(|_| CoreError::Persistence("connection mutex poisoned".into()))?;
        f(&guard)
    }

    /// Optional search maintenance must not park behind an in-process owner
    /// or another SQLite writer. It uses this same connection/store, fails
    /// globally on contention, and restores the exact configured busy timeout.
    pub(crate) fn with_maintenance_conn<T>(
        &self,
        f: impl FnOnce(&Connection) -> Result<T>,
    ) -> Result<T> {
        let guard = match self.conn.try_lock() {
            Ok(guard) => guard,
            Err(std::sync::TryLockError::WouldBlock) => {
                return Err(CoreError::Persistence(
                    "session_search_busy: database connection has another owner".into(),
                ));
            }
            Err(std::sync::TryLockError::Poisoned(_)) => {
                return Err(CoreError::Persistence("connection mutex poisoned".into()));
            }
        };
        let timeout: u64 = guard
            .query_row("PRAGMA busy_timeout", [], |row| row.get(0))
            .map_err(map_sqlite)?;
        let mut policy = MaintenanceBusyPolicy {
            connection: &guard,
            timeout: std::time::Duration::from_millis(timeout),
            restored: false,
        };
        guard
            .busy_timeout(std::time::Duration::ZERO)
            .map_err(map_sqlite)?;
        let result = f(&guard);
        match (result, policy.restore()) {
            (Ok(value), Ok(())) => Ok(value),
            (Err(error), Ok(())) | (Ok(_), Err(error)) => Err(error),
            (Err(error), Err(restore)) => Err(CoreError::Persistence(format!(
                "optional search operation failed: {error}; restoring busy policy also failed: {restore}"
            ))),
        }
    }

    /// The current schema version (number of applied migrations).
    pub fn schema_version(&self) -> Result<i64> {
        self.with_conn(migrations::current_version)
    }

    /// Atomically consume a one-shot migration notice. The desktop uses this
    /// to bridge a main-database migration into the separate diagnostic log.
    pub fn take_migration_notice(&self, key: &str) -> Result<bool> {
        self.with_conn(|conn| {
            let changed = conn
                .execute("DELETE FROM migration_notices WHERE key = ?1", [key])
                .map_err(map_sqlite)?;
            Ok(changed > 0)
        })
    }

    fn run_session_file_cutover_maintenance(&self) -> Result<()> {
        self.with_conn(|conn| {
            let pending: bool = conn
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM migration_notices WHERE key = ?1)",
                    ["session_files_v1_maintenance_pending"],
                    |row| row.get(0),
                )
                .map_err(map_sqlite)?;
            if !pending {
                return Ok(());
            }
            conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); VACUUM;")
                .map_err(map_sqlite)?;
            conn.execute(
                "DELETE FROM migration_notices WHERE key = ?1",
                ["session_files_v1_maintenance_pending"],
            )
            .map_err(map_sqlite)?;
            Ok(())
        })
    }
}

struct MaintenanceBusyPolicy<'a> {
    connection: &'a Connection,
    timeout: std::time::Duration,
    restored: bool,
}

impl MaintenanceBusyPolicy<'_> {
    fn restore(&mut self) -> Result<()> {
        self.connection
            .busy_timeout(self.timeout)
            .map_err(map_sqlite)?;
        self.restored = true;
        Ok(())
    }
}

impl Drop for MaintenanceBusyPolicy<'_> {
    fn drop(&mut self) {
        if !self.restored {
            if let Err(error) = self.restore() {
                tracing::error!(%error, "could not restore SQLite busy timeout after optional maintenance");
            }
        }
    }
}

fn configure_pragmas(conn: &Connection) -> Result<()> {
    // WAL for concurrent reads; NORMAL sync is the standard WAL pairing.
    // foreign_keys ON to enforce referential integrity between sessions/events.
    conn.execute_batch(
        "PRAGMA journal_mode = WAL;
         PRAGMA synchronous = NORMAL;
         PRAGMA foreign_keys = ON;
         PRAGMA busy_timeout = 5000;",
    )
    .map_err(map_sqlite)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_in_memory_and_migrates() {
        let db = Database::open_in_memory().unwrap();
        assert_eq!(db.schema_version().unwrap(), migrations::LATEST_VERSION);
    }

    #[test]
    fn opens_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("test.db");
        let db = Database::open(&path).unwrap();
        assert_eq!(db.schema_version().unwrap(), migrations::LATEST_VERSION);
        // Reopening should not re-run migrations destructively.
        drop(db);
        let db2 = Database::open(&path).unwrap();
        assert_eq!(db2.schema_version().unwrap(), migrations::LATEST_VERSION);
    }

    #[test]
    fn reopening_preserves_children_until_explicit_owned_recovery() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("restart.db");
        {
            let db = Database::open(&path).unwrap();
            db.with_conn(|connection| {
                connection
                    .execute(
                        "INSERT INTO sessions (id, created_at, updated_at) VALUES (?1, 1, 1)",
                        [SessionId::nil().to_string()],
                    )
                    .map_err(map_sqlite)?;
                Ok(())
            })
            .unwrap();
            run_store::RunStore::new(&db)
                .create("parent", &SessionId::nil().to_string(), None, 1)
                .unwrap();
            subagent_store::SubagentRunStore::new(&db)
                .create(&subagent_store::SubagentRunRecord {
                    id: "child".into(),
                    parent_run_id: "parent".into(),
                    origin_parent_run_id: "parent".into(),
                    state: "running".into(),
                    agent_type: "general".into(),
                    transcript_path: None,
                    worktree_path: None,
                    summary: None,
                    created_at: 2,
                    updated_at: 2,
                    finished_at: None,
                    resume_count: 0,
                })
                .unwrap();
        }

        let reopened = Database::open(&path).unwrap();
        assert_eq!(
            subagent_store::SubagentRunStore::new(&reopened)
                .get("child")
                .unwrap()
                .unwrap()
                .state,
            "running"
        );
        let scope = event_store::EventStore::new(&reopened)
            .try_begin_recovery(SessionId::nil())
            .unwrap()
            .unwrap();
        assert_eq!(scope.cancel_orphaned_children(10).unwrap(), 1);
        assert_eq!(scope.cancel_orphaned_children(11).unwrap(), 0);
        let child = subagent_store::SubagentRunStore::new(&reopened)
            .get("child")
            .unwrap()
            .unwrap();
        assert_eq!(child.state, "cancelled");
        assert!(child.finished_at.is_some());
        assert!(child.summary.unwrap().contains("restarted"));
    }

    #[test]
    fn reopening_preserves_actions_until_explicit_owned_recovery_without_replay() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("control-restart.db");
        {
            let db = Database::open(&path).unwrap();
            db.with_conn(|connection| {
                connection
                    .execute(
                        "INSERT INTO sessions (id,created_at,updated_at) VALUES (?1,1,1)",
                        [SessionId::nil().to_string()],
                    )
                    .map_err(map_sqlite)?;
                Ok(())
            })
            .unwrap();
            run_store::RunStore::new(&db)
                .create("run-1", &SessionId::nil().to_string(), Some("turn-1"), 1)
                .unwrap();
            let controls = run_control::RunControlStore::new(&db);
            controls
                .create_action(&run_control::NewRunAction {
                    run_id: "run-1",
                    turn_id: "turn-1",
                    call_id: "call-1",
                    sequence: 0,
                    tool_name: "bash",
                    arguments_hash: "sha256:test",
                    risk: "high",
                    parent_action_id: None,
                    now: 2,
                })
                .unwrap();
            controls
                .transition_action(
                    "run-1",
                    "call-1",
                    run_control::RunActionState::Prepared,
                    3,
                    None,
                    None,
                )
                .unwrap();
            controls
                .transition_action(
                    "run-1",
                    "call-1",
                    run_control::RunActionState::Running,
                    4,
                    None,
                    None,
                )
                .unwrap();
        }

        let reopened = Database::open(&path).unwrap();
        assert_eq!(
            run_control::RunControlStore::new(&reopened)
                .get_action("run-1", "call-1")
                .unwrap()
                .unwrap()
                .state,
            run_control::RunActionState::Running
        );
        let scope = event_store::EventStore::new(&reopened)
            .try_begin_recovery(SessionId::nil())
            .unwrap()
            .unwrap();
        assert_eq!(
            scope.recover_controls(10).unwrap().failed_running_actions,
            1
        );
        assert_eq!(
            scope.recover_controls(11).unwrap().failed_running_actions,
            0
        );
        let action = run_control::RunControlStore::new(&reopened)
            .get_action("run-1", "call-1")
            .unwrap()
            .unwrap();
        assert_eq!(action.state, run_control::RunActionState::Failed);
        assert_eq!(
            action.blocked_reason.as_deref(),
            Some("process_restarted_while_running")
        );
        let events = run_store::RunStore::new(&reopened)
            .events_after("run-1", None)
            .unwrap();
        assert_eq!(
            events
                .iter()
                .filter(|event| event.event_type == "action.failed")
                .count(),
            1
        );
    }
}
