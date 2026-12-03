//! Discovery snapshots never write user preferences or contain CLI credentials.
use std::collections::BTreeMap;

use deepagent_core::error::Result;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::{map_sqlite, Database};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentCliInstallation {
    pub cli_id: String,
    pub path: String,
    pub version: Option<String>,
    pub source: String,
    pub probe_status: String,
    pub checked_at: i64,
}

#[derive(Debug, Default)]
pub struct AgentCliSnapshot {
    pub installations: Vec<AgentCliInstallation>,
    pub enabled: BTreeMap<String, bool>,
    pub checked_at: Option<i64>,
}

pub struct AgentCliStore<'a> {
    db: &'a Database,
}

impl<'a> AgentCliStore<'a> {
    pub fn new(db: &'a Database) -> Self {
        Self { db }
    }

    pub fn snapshot(&self) -> Result<AgentCliSnapshot> {
        self.db.with_conn(|conn| {
            let mut statement = conn.prepare("SELECT cli_id,path,version,source,probe_status,checked_at FROM agent_cli_installations ORDER BY cli_id,path").map_err(map_sqlite)?;
            let installations = statement.query_map([], |row| Ok(AgentCliInstallation {
                cli_id: row.get(0)?, path: row.get(1)?, version: row.get(2)?,
                source: row.get(3)?, probe_status: row.get(4)?, checked_at: row.get(5)?,
            })).map_err(map_sqlite)?.collect::<std::result::Result<Vec<_>, _>>().map_err(map_sqlite)?;
            let mut statement = conn.prepare("SELECT cli_id,enabled FROM agent_cli_preferences").map_err(map_sqlite)?;
            let enabled = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
                .map_err(map_sqlite)?.collect::<std::result::Result<BTreeMap<_, _>, _>>().map_err(map_sqlite)?;
            let checked_at = conn.query_row("SELECT checked_at FROM agent_cli_discovery WHERE singleton=1", [], |row| row.get(0))
                .optional().map_err(map_sqlite)?;
            Ok(AgentCliSnapshot { installations, enabled, checked_at })
        })
    }

    pub fn set_enabled(&self, cli_id: &str, enabled: bool) -> Result<()> {
        self.db.with_conn(|conn| {
            conn.execute("INSERT INTO agent_cli_preferences(cli_id,enabled) VALUES(?1,?2) ON CONFLICT(cli_id) DO UPDATE SET enabled=excluded.enabled", params![cli_id, enabled]).map_err(map_sqlite)?;
            Ok(())
        })
    }

    pub fn replace_discovery(&self, rows: &[AgentCliInstallation], checked_at: i64) -> Result<()> {
        self.db.with_conn(|conn| {
            let transaction = conn.unchecked_transaction().map_err(map_sqlite)?;
            transaction.execute("DELETE FROM agent_cli_installations", []).map_err(map_sqlite)?;
            for row in rows {
                transaction.execute("INSERT INTO agent_cli_installations(cli_id,path,version,source,probe_status,checked_at) VALUES(?1,?2,?3,?4,?5,?6)", params![row.cli_id,row.path,row.version,row.source,row.probe_status,row.checked_at]).map_err(map_sqlite)?;
            }
            transaction.execute("INSERT INTO agent_cli_discovery(singleton,checked_at) VALUES(1,?1) ON CONFLICT(singleton) DO UPDATE SET checked_at=excluded.checked_at", [checked_at]).map_err(map_sqlite)?;
            transaction.commit().map_err(map_sqlite)
        })
    }
}
