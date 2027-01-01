//! Versioned, idempotent schema migrations.
//!
//! Migrations are an ordered list of SQL scripts. The applied version is tracked
//! via SQLite's `user_version` pragma, which is cheap and avoids a bespoke
//! bookkeeping table. `run` applies every migration whose index is greater than
//! the stored version, inside a transaction.

use deepagent_core::error::Result;
use rusqlite::Connection;

use crate::map_sqlite;

/// Ordered migration scripts. Index `i` (0-based) corresponds to schema
/// version `i + 1`. **Never edit or reorder an existing entry** — only append.
const MIGRATIONS: &[&str] = &[
    // V1: sessions + append-only events.
    r#"
    CREATE TABLE sessions (
        id          TEXT PRIMARY KEY NOT NULL,
        title       TEXT,
        created_at  INTEGER NOT NULL,
        updated_at  INTEGER NOT NULL,
        ended_at    INTEGER
    );

    CREATE TABLE events (
        id          TEXT PRIMARY KEY NOT NULL,
        session_id  TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
        sequence    INTEGER NOT NULL,
        kind        TEXT NOT NULL,
        timestamp   INTEGER NOT NULL,
        payload     TEXT NOT NULL,            -- tagged JSON of EventPayload
        UNIQUE (session_id, sequence)
    );

    CREATE INDEX idx_events_session_seq ON events(session_id, sequence);
    CREATE INDEX idx_events_kind        ON events(kind);
    "#,
    // V2: tasks projection (rebuildable from the event stream, kept for queries).
    r#"
    CREATE TABLE tasks (
        id          TEXT PRIMARY KEY NOT NULL,
        session_id  TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
        goal        TEXT NOT NULL,
        state       TEXT NOT NULL,
        created_at  INTEGER NOT NULL,
        updated_at  INTEGER NOT NULL
    );

    CREATE INDEX idx_tasks_session ON tasks(session_id);
    CREATE INDEX idx_tasks_state   ON tasks(state);
    "#,
    // V3: a generic document store with optional embeddings. Used by
    // deepagent-memory for cross-session persistence + semantic retrieval, but
    // kept domain-agnostic here so persistence has no upward dependencies.
    r#"
    CREATE TABLE documents (
        id          TEXT NOT NULL,
        collection  TEXT NOT NULL,            -- namespace, e.g. "memory"
        body        TEXT NOT NULL,            -- JSON payload (opaque to this layer)
        embedding   BLOB,                     -- optional little-endian f32 vector
        created_at  INTEGER NOT NULL,
        updated_at  INTEGER NOT NULL,
        PRIMARY KEY (collection, id)
    );

    CREATE INDEX idx_documents_collection ON documents(collection);
    "#,
    // V4: session run mode (复刻规范 §5 "运行模式是一等公民"). Stored on the
    // session row so the sidebar can show it without loading the event stream.
    // Existing rows default to "normal".
    r#"
    ALTER TABLE sessions ADD COLUMN mode TEXT NOT NULL DEFAULT 'normal';
    "#,
    // V5: project association. A session belongs to a project (a folder, keyed
    // by its absolute root path) so the sidebar can group sessions by project
    // and the agent's file operations default to that folder. Nullable so
    // legacy/unscoped sessions remain valid.
    r#"
    ALTER TABLE sessions ADD COLUMN project TEXT;
    CREATE INDEX idx_sessions_project ON sessions(project);
    "#,
    // V6: cost tracking. Records per-request token cost so the UI can show
    // cumulative spend and enforce budget limits.
    r#"
    CREATE TABLE costs (
        id          INTEGER PRIMARY KEY AUTOINCREMENT,
        session_id  TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
        timestamp   INTEGER NOT NULL,
        model       TEXT NOT NULL,
        input_tokens    INTEGER NOT NULL DEFAULT 0,
        output_tokens   INTEGER NOT NULL DEFAULT 0,
        cache_hit_tokens INTEGER NOT NULL DEFAULT 0,
        total_tokens    INTEGER NOT NULL DEFAULT 0,
        cost_yuan       REAL NOT NULL DEFAULT 0.0
    );

    CREATE INDEX idx_costs_session ON costs(session_id);
    CREATE INDEX idx_costs_timestamp ON costs(timestamp);
    "#,
    // V7: reset the old USD ledger and switch `cost_yuan` to RMB semantics.
    // Cache-miss tokens are now stored from provider usage directly.
    r#"
    DELETE FROM costs;
    ALTER TABLE costs ADD COLUMN cache_miss_tokens INTEGER NOT NULL DEFAULT 0;
    "#,
    // V8: Agent Kernel v2 run ledger. These tables are append-only diagnostics
    // and recovery metadata; the existing session/event model remains intact.
    r#"
    CREATE TABLE runs (
        id              TEXT PRIMARY KEY NOT NULL,
        session_id      TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
        task_id         TEXT,
        state           TEXT NOT NULL,
        terminal_kind   TEXT,
        terminal_reason TEXT,
        created_at      INTEGER NOT NULL,
        updated_at      INTEGER NOT NULL,
        finished_at     INTEGER
    );

    CREATE INDEX idx_runs_session ON runs(session_id, created_at);
    CREATE INDEX idx_runs_state ON runs(state);

    CREATE TABLE run_events (
        id          INTEGER PRIMARY KEY AUTOINCREMENT,
        run_id      TEXT NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
        sequence    INTEGER NOT NULL,
        timestamp   INTEGER NOT NULL,
        phase       TEXT NOT NULL,
        status      TEXT NOT NULL,
        event_type  TEXT NOT NULL,
        data        TEXT NOT NULL,
        UNIQUE(run_id, sequence)
    );

    CREATE INDEX idx_run_events_run_seq ON run_events(run_id, sequence);

    CREATE TABLE checkpoints (
        id              TEXT PRIMARY KEY NOT NULL,
        run_id          TEXT NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
        session_sequence INTEGER NOT NULL,
        workspace_root  TEXT NOT NULL,
        manifest        TEXT NOT NULL,
        created_at      INTEGER NOT NULL
    );

    CREATE TABLE tool_artifacts (
        id          TEXT PRIMARY KEY NOT NULL,
        run_id      TEXT NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
        call_id     TEXT NOT NULL,
        path        TEXT NOT NULL,
        media_type  TEXT,
        byte_size   INTEGER NOT NULL,
        digest      TEXT,
        created_at  INTEGER NOT NULL
    );

    CREATE INDEX idx_tool_artifacts_run ON tool_artifacts(run_id, call_id);

    CREATE TABLE subagent_runs (
        id              TEXT PRIMARY KEY NOT NULL,
        parent_run_id   TEXT NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
        state           TEXT NOT NULL,
        agent_type      TEXT NOT NULL,
        transcript_path TEXT,
        worktree_path   TEXT,
        summary         TEXT,
        created_at      INTEGER NOT NULL,
        updated_at      INTEGER NOT NULL,
        finished_at     INTEGER
    );

    CREATE INDEX idx_subagent_runs_parent ON subagent_runs(parent_run_id, created_at);
    "#,
    // V9: preserve child lineage when the same sub-agent is resumed from a
    // later parent run in the same conversation.
    r#"
    ALTER TABLE subagent_runs ADD COLUMN origin_parent_run_id TEXT REFERENCES runs(id) ON DELETE CASCADE;
    ALTER TABLE subagent_runs ADD COLUMN resume_count INTEGER NOT NULL DEFAULT 0;
    UPDATE subagent_runs SET origin_parent_run_id=parent_run_id WHERE origin_parent_run_id IS NULL;
    CREATE INDEX idx_subagent_runs_origin_parent ON subagent_runs(origin_parent_run_id, created_at);
    "#,
    // V10: speed up the sidebar's newest-first session list. Without this,
    // SQLite scans `sessions` and builds a temporary B-tree for
    // `ORDER BY updated_at DESC` once the session count grows.
    r#"
    CREATE INDEX idx_sessions_updated_at_desc ON sessions(updated_at DESC);
    "#,
    // V11: Chat Completions -> Responses cutover. Old conversation payloads
    // cannot be replayed as Responses items without inventing lost item
    // metadata. Remove conversation/run history while retaining session rows
    // as cost-ledger foreign-key owners. Empty legacy sessions are hidden by
    // the application projection.
    r#"
    DELETE FROM events;
    DELETE FROM tasks;
    DELETE FROM runs;
    UPDATE sessions SET ended_at = COALESCE(ended_at, updated_at), title = NULL;
    "#,
    // V12: bridge the already-applied V11 reset into the separate runtime log
    // database exactly once. Keeping this as a new migration also covers dev
    // databases that reached V11 before the diagnostic event was introduced.
    r#"
    CREATE TABLE IF NOT EXISTS migration_notices (
        key TEXT PRIMARY KEY,
        created_at INTEGER NOT NULL DEFAULT (unixepoch('subsec') * 1000)
    );
    INSERT OR IGNORE INTO migration_notices(key) VALUES ('responses_history_reset_completed');
    "#,
    // V13: encrypted secret records. Ciphertext and the separately wrapped
    // master-key record live in SQLite; plaintext is never persisted.
    r#"
    CREATE TABLE secret_records (
        name        TEXT PRIMARY KEY NOT NULL,
        ciphertext  BLOB NOT NULL,
        nonce       BLOB NOT NULL,
        key_version INTEGER NOT NULL DEFAULT 1,
        updated_at  INTEGER NOT NULL
    );
    "#,
    // V14: metadata inventory for large files kept in managed directories.
    r#"
    CREATE TABLE managed_files (
        category     TEXT NOT NULL,
        relative_path TEXT NOT NULL,
        root_path    TEXT NOT NULL,
        byte_size    INTEGER NOT NULL DEFAULT 0,
        modified_at  INTEGER,
        digest       TEXT,
        status       TEXT NOT NULL DEFAULT 'present',
        updated_at   INTEGER NOT NULL,
        PRIMARY KEY (category, relative_path)
    );
    CREATE INDEX idx_managed_files_category_status
        ON managed_files(category, status, updated_at);
    "#,
    // V15: durable run control projections. These tables do not replace
    // runs/run_events; they make action, approval and execution-lease state
    // queryable and recoverable while run_events remains the ordered ledger.
    r#"
    CREATE TABLE run_actions (
        run_id            TEXT NOT NULL REFERENCES runs(id) ON DELETE CASCADE,
        turn_id           TEXT NOT NULL,
        call_id           TEXT NOT NULL,
        sequence          INTEGER NOT NULL,
        tool_name         TEXT NOT NULL,
        arguments_hash    TEXT NOT NULL,
        state             TEXT NOT NULL,
        risk              TEXT NOT NULL,
        approval_id       TEXT,
        attempt           INTEGER NOT NULL DEFAULT 0,
        lease_owner       TEXT,
        lease_expires_at  INTEGER,
        started_at        INTEGER,
        finished_at       INTEGER,
        result_ref        TEXT,
        blocked_reason    TEXT,
        parent_action_id  TEXT,
        created_at        INTEGER NOT NULL,
        updated_at        INTEGER NOT NULL,
        PRIMARY KEY (run_id, call_id),
        UNIQUE (run_id, sequence),
        CHECK (state IN ('received','prepared','queued','blocked','running','completed','failed','cancelled','expired','denied'))
    );
    CREATE INDEX idx_run_actions_state
        ON run_actions(run_id, state, sequence);

    CREATE TABLE run_approvals (
        approval_id       TEXT PRIMARY KEY NOT NULL,
        run_id            TEXT NOT NULL,
        call_id           TEXT NOT NULL,
        state             TEXT NOT NULL DEFAULT 'pending',
        scope             TEXT NOT NULL,
        risk              TEXT NOT NULL,
        reason            TEXT,
        policy_snapshot   TEXT,
        expires_at        INTEGER,
        decided_at        INTEGER,
        decided_by        TEXT,
        created_at        INTEGER NOT NULL,
        updated_at        INTEGER NOT NULL,
        UNIQUE (run_id, call_id, approval_id),
        FOREIGN KEY (run_id, call_id) REFERENCES run_actions(run_id, call_id) ON DELETE CASCADE,
        CHECK (state IN ('pending','approved','denied','expired','cancelled'))
    );
    CREATE INDEX idx_run_approvals_pending
        ON run_approvals(run_id, state, expires_at);

    CREATE TABLE execution_leases (
        lease_id          TEXT PRIMARY KEY NOT NULL,
        resource_kind     TEXT NOT NULL,
        resource_id       TEXT NOT NULL,
        owner             TEXT NOT NULL,
        epoch             INTEGER NOT NULL,
        fencing_token_hash TEXT NOT NULL,
        acquired_at       INTEGER NOT NULL,
        expires_at        INTEGER NOT NULL,
        renewed_at        INTEGER,
        revoked_at        INTEGER,
        revoke_reason     TEXT,
        UNIQUE (resource_kind, resource_id, epoch)
    );
    CREATE UNIQUE INDEX idx_execution_leases_active_resource
        ON execution_leases(resource_kind, resource_id)
        WHERE revoked_at IS NULL;
    CREATE INDEX idx_execution_leases_expiry
        ON execution_leases(expires_at, revoked_at);
    "#,
    // V16: durable terminal read cursors. PTY bytes remain backend-owned, but
    // reconnecting clients can resume from the last acknowledged offset.
    r#"
    CREATE TABLE terminal_session_cursors (
        session_id TEXT PRIMARY KEY NOT NULL,
        cursor     INTEGER NOT NULL DEFAULT 0,
        updated_at INTEGER NOT NULL
    );
    "#,
    // V17: `tool_artifacts` only ever described run-scoped tool output, so
    // canvas media (which has no owning run) could not be indexed. Generalize
    // it to one `artifacts` table instead of adding a second media index:
    // run/call ownership become optional and workspace + kind become explicit.
    r#"
    CREATE TABLE artifacts (
        id           TEXT PRIMARY KEY NOT NULL,
        kind         TEXT NOT NULL,
        run_id       TEXT REFERENCES runs(id) ON DELETE CASCADE,
        call_id      TEXT,
        workspace_id TEXT,
        path         TEXT NOT NULL,
        media_type   TEXT,
        byte_size    INTEGER NOT NULL,
        digest       TEXT,
        created_at   INTEGER NOT NULL
    );
    INSERT INTO artifacts (id, kind, run_id, call_id, workspace_id, path, media_type, byte_size, digest, created_at)
        SELECT id, 'tool_result', run_id, call_id, NULL, path, media_type, byte_size, digest, created_at
        FROM tool_artifacts;
    DROP TABLE tool_artifacts;
    CREATE INDEX idx_artifacts_run ON artifacts(run_id, call_id);
    CREATE INDEX idx_artifacts_workspace ON artifacts(workspace_id, kind, created_at);
    "#,
    // V18: move the authoritative conversation event stream out of SQLite.
    // `session_file_state` is only a rebuildable cursor/projection; the
    // per-session compressed JSONL generations are the source of truth. Old
    // event rows are intentionally not dual-read because their protocol era
    // cannot be replayed safely through the current Responses adapter.
    r#"
    CREATE TABLE session_file_state (
        session_id    TEXT PRIMARY KEY NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
        generation    INTEGER NOT NULL,
        last_sequence INTEGER,
        byte_size     INTEGER NOT NULL DEFAULT 0,
        updated_at    INTEGER NOT NULL
    );
    DELETE FROM events;
    INSERT OR IGNORE INTO migration_notices(key) VALUES ('session_files_v1_cutover_completed');
    INSERT OR IGNORE INTO migration_notices(key) VALUES ('session_files_v1_maintenance_pending');
    "#,
    // V19: rebuildable local full-text index for file-backed conversations.
    // The FTS table stores its own derived text so it can be deleted and
    // rebuilt independently of the authoritative session files.
    r#"
    CREATE TABLE session_search_docs (
        id           INTEGER PRIMARY KEY AUTOINCREMENT,
        session_id   TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
        sequence     INTEGER NOT NULL,
        role         TEXT,
        timestamp    INTEGER NOT NULL,
        content_hash TEXT NOT NULL,
        UNIQUE(session_id, sequence)
    );
    CREATE INDEX idx_session_search_docs_session_seq
        ON session_search_docs(session_id, sequence);

    CREATE VIRTUAL TABLE session_search_fts USING fts5(
        doc_id UNINDEXED,
        content,
        tokenize='trigram'
    );

    CREATE TABLE session_search_cjk_bigrams (
        doc_id INTEGER NOT NULL REFERENCES session_search_docs(id) ON DELETE CASCADE,
        gram   TEXT NOT NULL,
        PRIMARY KEY(doc_id, gram)
    );
    CREATE INDEX idx_session_search_cjk_gram
        ON session_search_cjk_bigrams(gram, doc_id);

    CREATE TABLE session_search_cursors (
        session_id    TEXT PRIMARY KEY NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
        generation    INTEGER NOT NULL,
        last_sequence INTEGER,
        dirty         INTEGER NOT NULL DEFAULT 0,
        updated_at    INTEGER NOT NULL
    );
    "#,
    // V20: tool-result previews changed. Mark the disposable search projection
    // dirty so Database::open rebuilds it from authoritative session files.
    r#"
    UPDATE session_search_cursors SET dirty = 1;
    "#,
    // V21: allow cost_yuan to be NULL when pricing is unavailable, and add
    // pricing snapshot fields so historical costs remain interpretable when
    // official rates change. SQLite doesn't support ALTER COLUMN, so recreate
    // the table. Old rows keep their original cost_yuan but have NULL pricing
    // fields (audit trail preserved, snapshot unavailable).
    r#"
    CREATE TABLE costs_new (
        id          INTEGER PRIMARY KEY AUTOINCREMENT,
        session_id  TEXT NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
        timestamp   INTEGER NOT NULL,
        model       TEXT NOT NULL,
        input_tokens    INTEGER NOT NULL DEFAULT 0,
        output_tokens   INTEGER NOT NULL DEFAULT 0,
        cache_hit_tokens INTEGER NOT NULL DEFAULT 0,
        total_tokens    INTEGER NOT NULL DEFAULT 0,
        cache_miss_tokens INTEGER NOT NULL DEFAULT 0,
        cost_yuan       REAL,
        input_cache_hit_price REAL,
        input_cache_miss_price REAL,
        output_price REAL,
        pricing_source TEXT
    );
    INSERT INTO costs_new (id, session_id, timestamp, model, input_tokens, output_tokens,
                           cache_hit_tokens, total_tokens, cache_miss_tokens, cost_yuan)
        SELECT id, session_id, timestamp, model, input_tokens, output_tokens,
               cache_hit_tokens, total_tokens, cache_miss_tokens, cost_yuan
        FROM costs;
    DROP TABLE costs;
    ALTER TABLE costs_new RENAME TO costs;
    CREATE INDEX idx_costs_session ON costs(session_id);
    CREATE INDEX idx_costs_timestamp ON costs(timestamp);
    "#,
    // V22: item-level memories moved out of the `memory_items` document
    // collection into the knowledge vault (a memory must be retrievable by the
    // same track that surfaces knowledge, or writing it is invisible to the
    // model). This table is the one-release audit ledger: one row per legacy
    // item, keeping the original JSON body so the move is reversible even after
    // the source row is deleted. `vault_path IS NULL` marks an item the move
    // could not write, and its source row is deliberately left in place.
    // Declared with IF NOT EXISTS because lowering `user_version` (the V19/V20
    // search-projection tests do exactly that) replays this script over a schema
    // that already has the table. Same convention as V19's rebuildable tables.
    r#"
    CREATE TABLE IF NOT EXISTS memory_items_migration_ledger (
        item_id      TEXT PRIMARY KEY NOT NULL,
        vault_path   TEXT,
        migrated_at  INTEGER NOT NULL,
        source_body  TEXT NOT NULL
    );
    "#,
    // V23: one metadata epoch in the existing SQLite database. Cursors store
    // coordinates, never a duplicate session catalog or persisted page list.
    r#"
    CREATE TABLE IF NOT EXISTS session_catalog_state (
        singleton INTEGER PRIMARY KEY CHECK(singleton=1),
        identity TEXT NOT NULL,
        revision INTEGER NOT NULL CHECK(typeof(revision)='integer' AND revision>=0)
    );
    INSERT OR IGNORE INTO session_catalog_state (singleton, identity, revision)
    VALUES (1, lower(hex(randomblob(16))), 0);
    CREATE INDEX IF NOT EXISTS idx_sessions_catalog_updated ON sessions(updated_at DESC,id DESC);
    CREATE INDEX IF NOT EXISTS idx_sessions_catalog_created ON sessions(created_at DESC,id DESC);
    CREATE INDEX IF NOT EXISTS idx_sessions_catalog_project ON sessions(project,updated_at DESC,id DESC);
    CREATE TRIGGER IF NOT EXISTS session_catalog_session_insert AFTER INSERT ON sessions BEGIN
        UPDATE session_catalog_state SET revision=revision+1 WHERE singleton=1;
    END;
    CREATE TRIGGER IF NOT EXISTS session_catalog_session_delete AFTER DELETE ON sessions BEGIN
        UPDATE session_catalog_state SET revision=revision+1 WHERE singleton=1;
    END;
    CREATE TRIGGER IF NOT EXISTS session_catalog_session_update AFTER UPDATE ON sessions
    WHEN OLD.id IS NOT NEW.id OR OLD.title IS NOT NEW.title OR OLD.project IS NOT NEW.project
      OR OLD.created_at IS NOT NEW.created_at OR OLD.updated_at IS NOT NEW.updated_at
      OR OLD.ended_at IS NOT NEW.ended_at BEGIN
        UPDATE session_catalog_state SET revision=revision+1 WHERE singleton=1;
    END;
    CREATE TRIGGER IF NOT EXISTS session_catalog_file_insert AFTER INSERT ON session_file_state BEGIN
        UPDATE session_catalog_state SET revision=revision+1 WHERE singleton=1;
    END;
    CREATE TRIGGER IF NOT EXISTS session_catalog_file_delete AFTER DELETE ON session_file_state BEGIN
        UPDATE session_catalog_state SET revision=revision+1 WHERE singleton=1;
    END;
    CREATE TRIGGER IF NOT EXISTS session_catalog_file_update AFTER UPDATE ON session_file_state
    WHEN OLD.generation IS NOT NEW.generation OR OLD.last_sequence IS NOT NEW.last_sequence
      OR OLD.byte_size IS NOT NEW.byte_size BEGIN
        UPDATE session_catalog_state SET revision=revision+1 WHERE singleton=1;
    END;
    CREATE TRIGGER IF NOT EXISTS session_catalog_archive_insert AFTER INSERT ON documents
    WHEN NEW.collection='archived_conversations' BEGIN
        UPDATE session_catalog_state SET revision=revision+1 WHERE singleton=1;
    END;
    CREATE TRIGGER IF NOT EXISTS session_catalog_archive_delete AFTER DELETE ON documents
    WHEN OLD.collection='archived_conversations' BEGIN
        UPDATE session_catalog_state SET revision=revision+1 WHERE singleton=1;
    END;
    CREATE TRIGGER IF NOT EXISTS session_catalog_archive_update AFTER UPDATE ON documents
    WHEN (OLD.collection='archived_conversations' OR NEW.collection='archived_conversations')
     AND (OLD.collection IS NOT NEW.collection OR OLD.id IS NOT NEW.id OR OLD.body IS NOT NEW.body) BEGIN
        UPDATE session_catalog_state SET revision=revision+1 WHERE singleton=1;
    END;
    "#,
    // V24: harness model registry (docs/2026-11-17_harness-multi-protocol-plan.md §3).
    // Independent of the canvas provider registry. `status` is the activation
    // flag: 1 means the model appears in the chat model list. Credentials are
    // referenced through `api_key_ref`, never stored here. Declared with
    // IF NOT EXISTS because replay tests lower `user_version` and re-apply
    // later migrations (see the V23 note).
    r#"
    CREATE TABLE IF NOT EXISTS harness_providers (
        id            TEXT PRIMARY KEY NOT NULL,
        channel       TEXT NOT NULL,
        logo          TEXT NOT NULL DEFAULT '',
        model_url     TEXT NOT NULL,
        protocol      TEXT NOT NULL,
        api_key_ref   TEXT NOT NULL,
        balance_kind  TEXT NOT NULL DEFAULT 'auto',
        status        INTEGER NOT NULL DEFAULT 1,
        revision      INTEGER NOT NULL DEFAULT 1,
        created_at    INTEGER NOT NULL,
        updated_at    INTEGER NOT NULL
    );

    CREATE TABLE IF NOT EXISTS harness_models (
        id              TEXT PRIMARY KEY NOT NULL,
        provider_id     TEXT NOT NULL REFERENCES harness_providers(id) ON DELETE CASCADE,
        model_name      TEXT NOT NULL,
        display_name    TEXT NOT NULL,
        protocol        TEXT,
        context_window  INTEGER NOT NULL DEFAULT 1000000,
        output_limit    INTEGER NOT NULL DEFAULT 131072,
        capabilities    TEXT NOT NULL DEFAULT '{}',
        status          INTEGER NOT NULL DEFAULT 1,
        updated_at      INTEGER NOT NULL,
        UNIQUE (provider_id, model_name)
    );

    CREATE INDEX IF NOT EXISTS idx_harness_models_provider ON harness_models(provider_id, status);
    "#,
    // V25: provider website belongs to the persisted provider, alongside its logo.
    r#"
    ALTER TABLE harness_providers ADD COLUMN website_url TEXT NOT NULL DEFAULT '';
    "#,
    // V26: the harness registry is the only model configuration authority.
    // Keep unrelated settings and existing registry rows; never import a model.
    r#"
    UPDATE documents SET body = json_remove(body, '$.catalog', '$.discovered_at',
        '$.thinking_depth', '$.reasoning_effort', '$.reasoning_effort_explicit'),
        updated_at = CAST(strftime('%s', 'now') AS INTEGER) * 1000
    WHERE collection = 'settings' AND id = 'app' AND json_valid(body)
      AND (json_type(body, '$.catalog') IS NOT NULL
           OR json_type(body, '$.discovered_at') IS NOT NULL
           OR json_type(body, '$.thinking_depth') IS NOT NULL
           OR json_type(body, '$.reasoning_effort') IS NOT NULL
           OR json_type(body, '$.reasoning_effort_explicit') IS NOT NULL);
    DELETE FROM documents WHERE collection = 'settings' AND id = 'credential_lifecycle';
    DELETE FROM documents WHERE collection = 'migrations' AND id = 'harness_registry_seed_v1';
    "#,
    // V27: missing audit timestamps are installed by the shared helper below.
    // It is also used when disposable search projections are rebuilt.
    "",
    // V28: USD-only accounting and a database-owned, officially sourced price catalog.
    include_str!("028_usd_pricing.sql"),
    // V29: verified official USD initialization data; never a runtime fallback.
    include_str!("029_official_usd_prices.sql"),
    // V30: bounded typed projections from the canonical run event ledger.
    "CREATE INDEX IF NOT EXISTS idx_run_events_run_type_seq ON run_events(run_id,event_type,sequence DESC);",
    // V31: skip streamed model deltas when joining the existing usage receipts.
    "CREATE INDEX IF NOT EXISTS idx_run_events_usage_receipts ON run_events(run_id) WHERE event_type='model_call_usage';",
    // V32: discovered CLI instances and explicit user preferences are independent.
    include_str!("032_agent_cli_catalog.sql"),
    // V33: shared provider/model capability directory, independent of routing.
    r#"
    CREATE TABLE IF NOT EXISTS model_catalog_models (
        vendor_id       TEXT NOT NULL,
        vendor_name     TEXT NOT NULL,
        model_id        TEXT NOT NULL,
        model_name      TEXT NOT NULL,
        context_window  INTEGER,
        output_limit    INTEGER,
        input_modalities TEXT NOT NULL,
        reasoning       INTEGER NOT NULL,
        reasoning_options TEXT NOT NULL,
        PRIMARY KEY (vendor_id, model_id)
    );
    CREATE INDEX IF NOT EXISTS idx_model_catalog_model_id ON model_catalog_models(model_id, vendor_id);
    CREATE INDEX IF NOT EXISTS idx_model_catalog_vendor_name ON model_catalog_models(vendor_id, model_name);

    CREATE TABLE IF NOT EXISTS model_catalog_meta (
        singleton       INTEGER PRIMARY KEY CHECK (singleton = 1),
        source          TEXT NOT NULL,
        source_version  TEXT NOT NULL,
        source_fetched_at TEXT NOT NULL,
        source_sha256   TEXT NOT NULL,
        model_count     INTEGER NOT NULL
    );
    "#,
    // V34: persisted meeting minutes generated from local recordings.
    r#"
    CREATE TABLE IF NOT EXISTS meeting_minutes (
        recording_path TEXT PRIMARY KEY NOT NULL,
        transcript     TEXT NOT NULL,
        markdown       TEXT NOT NULL,
        created_at     INTEGER NOT NULL,
        updated_at     INTEGER NOT NULL
    );
    CREATE INDEX IF NOT EXISTS idx_meeting_minutes_updated_at
        ON meeting_minutes(updated_at DESC);
    "#,
    // V35: only a seek hint. The authoritative checkpoint stays in JSONL.
    "CREATE TABLE IF NOT EXISTS session_model_cursors (
        session_id TEXT PRIMARY KEY REFERENCES sessions(id) ON DELETE CASCADE,
        generation INTEGER NOT NULL, frame_offset INTEGER NOT NULL,
        sequence INTEGER NOT NULL, event_id TEXT NOT NULL,
        created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
    );",
];

#[path = "timestamps.rs"]
mod timestamps;

#[cfg(test)]
#[path = "cutover_tests.rs"]
mod cutover_tests;

/// The highest schema version defined by this build.
pub const LATEST_VERSION: i64 = MIGRATIONS.len() as i64;

/// Read the current schema version from `PRAGMA user_version`.
pub fn current_version(conn: &Connection) -> Result<i64> {
    let v: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(map_sqlite)?;
    Ok(v)
}

/// Apply all pending migrations. Idempotent: re-running on an up-to-date
/// database is a no-op.
pub fn run(conn: &Connection) -> Result<()> {
    let mut version = current_version(conn)?;
    if version >= LATEST_VERSION {
        return ensure_session_search_projection(conn);
    }

    while (version as usize) < MIGRATIONS.len() {
        let script = MIGRATIONS[version as usize];
        let next = version + 1;
        tracing::info!(from = version, to = next, "applying migration");

        // Each migration + version bump runs atomically.
        conn.execute_batch("BEGIN;").map_err(map_sqlite)?;
        let result = (|| -> Result<()> {
            // Projection recovery can replay later migrations over an existing schema.
            let website_exists = next == 25
                && conn.query_row(
                    "SELECT EXISTS(SELECT 1 FROM pragma_table_info('harness_providers') WHERE name = 'website_url')",
                    [], |row| row.get::<_, bool>(0),
                ).map_err(map_sqlite)?;
            // Projection recovery can lower user_version. Never erase an
            // already-migrated USD ledger or its new budgets on such a replay.
            let usd_exists = matches!(next, 21 | 28)
                && conn.query_row(
                    "SELECT EXISTS(SELECT 1 FROM pragma_table_info('costs') WHERE name = 'cost_usd')",
                    [], |row| row.get::<_, bool>(0),
                ).map_err(map_sqlite)?;
            if !website_exists && !usd_exists {
                conn.execute_batch(script).map_err(map_sqlite)?;
            }
            if matches!(next, 27 | 28) {
                timestamps::install(conn)?;
            }
            if next == 32 {
                timestamps::install_agent_clis(conn)?;
            }
            if next == 33 {
                timestamps::install_model_catalog(conn)?;
            }
            if next == 28 {
                timestamps::install_usd_prices(conn)?;
            }
            // user_version does not accept bound params; format is safe (i64).
            conn.execute_batch(&format!("PRAGMA user_version = {next};"))
                .map_err(map_sqlite)?;
            Ok(())
        })();

        match result {
            Ok(()) => {
                conn.execute_batch("COMMIT;").map_err(map_sqlite)?;
                version = next;
            }
            Err(e) => {
                let _ = conn.execute_batch("ROLLBACK;");
                return Err(e);
            }
        }
    }

    ensure_session_search_projection(conn)
}

/// The session search schema is a disposable projection. Recreate the entire
/// group when any one of its tables has been removed, so stale cursors cannot
/// falsely report a complete index after a manual reset or interrupted repair.
fn ensure_session_search_projection(conn: &Connection) -> Result<()> {
    if current_version(conn)? != LATEST_VERSION {
        return Ok(());
    }
    let present: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type IN ('table', 'view')
             AND name IN ('session_search_docs', 'session_search_fts',
                          'session_search_cjk_bigrams', 'session_search_cursors')",
            [],
            |row| row.get(0),
        )
        .map_err(map_sqlite)?;
    if present == 4 {
        return Ok(());
    }
    conn.execute_batch(
        "BEGIN;
         DROP TABLE IF EXISTS session_search_fts;
         DROP TABLE IF EXISTS session_search_cjk_bigrams;
         DROP TABLE IF EXISTS session_search_cursors;
         DROP TABLE IF EXISTS session_search_docs;",
    )
    .map_err(map_sqlite)?;
    let result = conn
        .execute_batch(MIGRATIONS[18])
        .map_err(map_sqlite)
        .and_then(|()| timestamps::install(conn));
    match result {
        Ok(()) => conn.execute_batch("COMMIT;").map_err(map_sqlite),
        Err(error) => {
            let _ = conn.execute_batch("ROLLBACK;");
            Err(error)
        }
    }
}

#[cfg(test)]
#[path = "../tests/usd_migration_tests.rs"]
mod usd_migration_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v25_upgrades_existing_provider_metadata_without_changing_routes_or_secrets() {
        let conn = Connection::open_in_memory().unwrap();
        for script in &MIGRATIONS[..24] {
            conn.execute_batch(script).unwrap();
        }
        conn.execute_batch(
            "PRAGMA user_version = 24;
            INSERT INTO harness_providers (id, channel, logo, model_url, protocol,
                api_key_ref, status, revision, created_at, updated_at)
            VALUES ('deepseek', 'My route', 'custom', 'https://custom.test', 'messages',
                'custom-secret-ref', 0, 8, 1, 2);",
        )
        .unwrap();
        run(&conn).unwrap();
        crate::harness_registry::seed_builtin_harness_providers(&conn).unwrap();
        let row: (String, String, String, String, i64, i64, String) = conn
            .query_row(
                "SELECT logo, model_url, protocol, api_key_ref, status, revision, website_url
             FROM harness_providers WHERE id = 'deepseek'",
                [],
                |row| {
                    Ok((
                        row.get(0)?,
                        row.get(1)?,
                        row.get(2)?,
                        row.get(3)?,
                        row.get(4)?,
                        row.get(5)?,
                        row.get(6)?,
                    ))
                },
            )
            .unwrap();
        assert_eq!(
            row,
            (
                "custom".into(),
                "https://custom.test".into(),
                "messages".into(),
                "custom-secret-ref".into(),
                0,
                8,
                String::new()
            )
        );
        conn.execute_batch("PRAGMA user_version = 24;").unwrap();
        run(&conn).expect("schema replay must keep existing website column");
    }

    #[test]
    fn fresh_db_reaches_latest() {
        let conn = Connection::open_in_memory().unwrap();
        run(&conn).unwrap();
        assert_eq!(current_version(&conn).unwrap(), LATEST_VERSION);
    }

    #[test]
    fn run_is_idempotent() {
        let conn = Connection::open_in_memory().unwrap();
        run(&conn).unwrap();
        run(&conn).unwrap();
        assert_eq!(current_version(&conn).unwrap(), LATEST_VERSION);
    }

    #[test]
    fn expected_tables_exist() {
        let conn = Connection::open_in_memory().unwrap();
        run(&conn).unwrap();
        for table in [
            "sessions",
            "events",
            "tasks",
            "documents",
            "runs",
            "run_events",
            "checkpoints",
            "artifacts",
            "subagent_runs",
            "run_actions",
            "run_approvals",
            "execution_leases",
            "secret_records",
            "managed_files",
            "session_file_state",
            "session_search_docs",
            "session_search_cjk_bigrams",
            "session_search_cursors",
        ] {
            let count: i64 = conn
                .query_row(
                    "SELECT count(*) FROM sqlite_master WHERE type='table' AND name=?1",
                    [table],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(count, 1, "table {table} should exist");
        }
        let fts: i64 = conn
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='session_search_fts'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(fts, 1);
    }

    /// Upgrading an installed database must keep its tool-output index rather
    /// than stranding it in the dropped table.
    #[test]
    fn v17_moves_existing_tool_artifact_rows() {
        let conn = Connection::open_in_memory().unwrap();
        for script in &MIGRATIONS[..16] {
            conn.execute_batch(script).unwrap();
        }
        conn.execute_batch("PRAGMA user_version = 16;").unwrap();
        // No owning run row exists in this fixture, so the foreign key is
        // checked only by the real application path.
        conn.execute_batch("PRAGMA foreign_keys = OFF;").unwrap();
        conn.execute(
            "INSERT INTO tool_artifacts (id, run_id, call_id, path, media_type, byte_size, digest, created_at) \
             VALUES ('a1', 'r1', 'c1', '/tmp/r1.txt', NULL, 10, NULL, 5)",
            [],
        )
        .unwrap();
        conn.execute_batch(MIGRATIONS[16]).unwrap();

        let (kind, run_id, path): (String, String, String) = conn
            .query_row(
                "SELECT kind, run_id, path FROM artifacts WHERE id='a1'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(kind, "tool_result");
        assert_eq!(run_id, "r1");
        assert_eq!(path, "/tmp/r1.txt");
        let legacy: i64 = conn
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE type='table' AND name='tool_artifacts'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(legacy, 0);
    }

    #[test]
    fn v18_direct_cut_clears_legacy_event_bodies() {
        let conn = Connection::open_in_memory().unwrap();
        for script in &MIGRATIONS[..17] {
            conn.execute_batch(script).unwrap();
        }
        conn.execute(
            "INSERT INTO sessions
                (id, title, created_at, updated_at, ended_at, mode, project)
             VALUES ('ses_legacy', 'legacy', 1, 1, NULL, 'normal', NULL)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO events (id, session_id, sequence, kind, timestamp, payload)
             VALUES ('evt_legacy', 'ses_legacy', 0, 'note', 1, '{}')",
            [],
        )
        .unwrap();

        conn.execute_batch(MIGRATIONS[17]).unwrap();

        let events: i64 = conn
            .query_row("SELECT count(*) FROM events", [], |row| row.get(0))
            .unwrap();
        assert_eq!(events, 0);
        let state_table: i64 = conn
            .query_row(
                "SELECT count(*) FROM sqlite_master
                 WHERE type='table' AND name='session_file_state'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(state_table, 1);
    }

    /// V22 is the memory-ledger table. It must exist after a full upgrade and
    /// must survive a replay, because lowering `user_version` re-applies every
    /// later script over a schema that already contains it.
    #[test]
    fn v22_creates_the_memory_ledger_and_is_reentrant() {
        let conn = Connection::open_in_memory().unwrap();
        for script in MIGRATIONS.iter() {
            conn.execute_batch(script).unwrap();
        }
        conn.execute(
            "INSERT INTO memory_items_migration_ledger \
             (item_id, vault_path, migrated_at, source_body) VALUES ('m1', 'global:m1', 7, '{\"x\":1}')",
            [],
        )
        .unwrap();

        // Re-apply the final script the way a version rollback would.
        conn.execute_batch(MIGRATIONS[21])
            .expect("V22 must be replayable without `already exists`");

        let kept: String = conn
            .query_row(
                "SELECT vault_path FROM memory_items_migration_ledger WHERE item_id='m1'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(kept, "global:m1", "replay must not drop recorded rows");
        assert_eq!(LATEST_VERSION, MIGRATIONS.len() as i64);
    }

    #[test]
    fn v23_catalog_epoch_upgrade_replay_and_changes_are_transactional() {
        let conn = Connection::open_in_memory().unwrap();
        for script in &MIGRATIONS[..22] {
            conn.execute_batch(script).unwrap();
        }
        conn.execute_batch("PRAGMA user_version=22; INSERT INTO sessions(id,created_at,updated_at) VALUES('synthetic',1,1);").unwrap();
        run(&conn).unwrap();
        let snapshot = || {
            conn.query_row(
                "SELECT identity,revision FROM session_catalog_state",
                [],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)),
            )
            .unwrap()
        };
        let initial = snapshot();
        conn.execute_batch("PRAGMA user_version=22;").unwrap();
        run(&conn).unwrap();
        assert_eq!(
            snapshot(),
            initial,
            "migration replay must not reset cursors"
        );
        conn.execute_batch("UPDATE sessions SET updated_at=updated_at; INSERT INTO documents VALUES('other','other','{}',NULL,1,1);").unwrap();
        assert_eq!(
            snapshot(),
            initial,
            "no-op and unrelated docs are not catalog mutations"
        );
        conn.execute_batch("BEGIN; UPDATE sessions SET title='changed'; ROLLBACK;")
            .unwrap();
        assert_eq!(
            snapshot(),
            initial,
            "rolled back mutation must not invalidate cursors"
        );
        conn.execute_batch("UPDATE sessions SET title='changed';")
            .unwrap();
        assert_eq!(snapshot().1, initial.1 + 1);
        conn.execute_batch("INSERT INTO documents VALUES('synthetic','archived_conversations','malformed display body',NULL,1,1);").unwrap();
        assert_eq!(
            snapshot().1,
            initial.1 + 2,
            "archive identity is independent of display body parsing"
        );
        conn.execute_batch("DELETE FROM documents WHERE collection='archived_conversations';")
            .unwrap();
        assert_eq!(snapshot().1, initial.1 + 3);
        let kept: i64 = conn
            .query_row("SELECT COUNT(*) FROM sessions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(kept, 1, "upgrade never rewrites session history");
    }
}
