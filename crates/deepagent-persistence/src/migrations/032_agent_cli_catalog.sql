CREATE TABLE IF NOT EXISTS agent_cli_preferences (
    cli_id TEXT PRIMARY KEY NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 0 CHECK (enabled IN (0, 1))
);
CREATE TABLE IF NOT EXISTS agent_cli_installations (
    cli_id TEXT NOT NULL,
    path TEXT NOT NULL,
    version TEXT,
    source TEXT NOT NULL,
    probe_status TEXT NOT NULL CHECK (probe_status IN ('detected', 'probe_failed')),
    checked_at INTEGER NOT NULL,
    PRIMARY KEY (cli_id, path)
);
CREATE TABLE IF NOT EXISTS agent_cli_discovery (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    checked_at INTEGER NOT NULL
);
