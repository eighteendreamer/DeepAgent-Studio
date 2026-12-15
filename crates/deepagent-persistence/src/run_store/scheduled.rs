//! Schedule origins are evidence in the existing admission transaction/ledger.
use super::*;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ScheduledRunOrigin {
    pub version: u32,
    pub occurrence_id: String,
    pub task_id: String,
    pub schedule_anchor_ms: i64,
    pub scheduled_for: String,
    pub accepted_at_ms: i64,
}

impl ScheduledRunOrigin {
    pub(super) fn validate(&self, run_id: &str) -> Result<()> {
        if self.version != 1
            || self.occurrence_id != run_id
            || self.task_id.is_empty()
            || self.scheduled_for.is_empty()
            || self.accepted_at_ms <= self.schedule_anchor_ms
        {
            return Err(CoreError::invalid("invalid scheduled run origin"));
        }
        Ok(())
    }
}

impl RunStore<'_> {
    /// Keyset pagination keeps older pages stable when a new occurrence starts.
    pub fn scheduled_history(
        &self,
        task_id: &str,
        before_run_id: Option<&str>,
        limit: usize,
    ) -> Result<Vec<(RunRecord, ScheduledRunOrigin)>> {
        self.db.with_conn(|conn| {
            let mut query = conn
                .prepare(
                    "SELECT r.id,r.session_id,r.task_id,r.state,r.terminal_kind,NULL,
                        r.created_at,r.updated_at,r.finished_at,e.data
                   FROM runs r JOIN run_events e ON r.id=e.run_id
                  WHERE e.event_type='schedule.accepted' AND json_extract(e.data,'$.taskId')=?1
                    AND (?2 IS NULL OR (r.created_at,r.rowid) < (
                        SELECT created_at,rowid FROM runs WHERE id=?2))
                  ORDER BY r.created_at DESC,r.rowid DESC LIMIT ?3",
                )
                .map_err(map_sqlite)?;
            let rows = query
                .query_map(
                    rusqlite::params![task_id, before_run_id, limit.min(51)],
                    |row| Ok((run_from_row(row)?, row.get::<_, String>(9)?)),
                )
                .map_err(map_sqlite)?;
            rows.map(|row| {
                let (run, data) = row.map_err(map_sqlite)?;
                let origin: ScheduledRunOrigin = serde_json::from_str(&data)?;
                origin.validate(&run.id)?;
                Ok((run, origin))
            })
            .collect()
        })
    }

    pub fn has_other_scheduled_run(&self, task_id: &str, run_id: &str) -> Result<bool> {
        self.db.with_conn(|conn| {
            conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM runs r JOIN run_events e ON e.run_id=r.id
              WHERE r.finished_at IS NULL AND r.id<>?1 AND e.event_type='schedule.accepted'
              AND json_extract(e.data,'$.taskId')=?2)",
                rusqlite::params![run_id, task_id],
                |row| row.get(0),
            )
            .map_err(map_sqlite)
        })
    }

    /// Project the latest admitted run per schedule from the existing ledger.
    pub fn latest_scheduled(&self) -> Result<std::collections::HashMap<String, RunRecord>> {
        self.db.with_conn(|conn| {
            let mut query = conn
                .prepare(
                    "WITH ranked AS (
                    SELECT json_extract(e.data, '$.taskId') AS owner, r.id,
                      ROW_NUMBER() OVER (PARTITION BY json_extract(e.data, '$.taskId')
                         ORDER BY r.finished_at IS NULL DESC, r.created_at DESC, r.rowid DESC) AS n
                    FROM run_events e JOIN runs r ON r.id=e.run_id
                    WHERE e.event_type='schedule.accepted'
                )
                SELECT r.id, r.session_id, r.task_id, r.state, r.terminal_kind, r.terminal_reason,
                       r.created_at, r.updated_at, r.finished_at, ranked.owner
                FROM ranked JOIN runs r ON r.id=ranked.id WHERE ranked.n=1",
                )
                .map_err(map_sqlite)?;
            let rows = query
                .query_map([], |row| Ok((row.get(9)?, run_from_row(row)?)))
                .map_err(map_sqlite)?;
            rows.collect::<rusqlite::Result<_>>().map_err(map_sqlite)
        })
    }

    /// Missing run means no admission. An existing run without matching,
    /// versioned evidence is an error, never permission to redispatch.
    pub fn scheduled_origin(&self, run_id: &str) -> Result<Option<ScheduledRunOrigin>> {
        self.db.with_conn(|conn| {
            let exists: bool = conn
                .query_row(
                    "SELECT EXISTS(SELECT 1 FROM runs WHERE id=?1)",
                    [run_id],
                    |row| row.get(0),
                )
                .map_err(map_sqlite)?;
            if !exists {
                return Ok(None);
            }
            let mut query = conn
                .prepare(
                    "SELECT data FROM run_events WHERE run_id=?1 AND event_type='schedule.accepted'
                 ORDER BY sequence LIMIT 2",
                )
                .map_err(map_sqlite)?;
            let records = query
                .query_map([run_id], |row| row.get::<_, String>(0))
                .map_err(map_sqlite)?
                .collect::<std::result::Result<Vec<_>, _>>()
                .map_err(map_sqlite)?;
            if records.len() != 1 {
                return Err(CoreError::Persistence(
                    "scheduled run admission evidence missing or ambiguous; do not redispatch"
                        .into(),
                ));
            }
            let origin: ScheduledRunOrigin =
                serde_json::from_str(&records[0]).map_err(|error| {
                    CoreError::Persistence(format!(
                        "invalid scheduled run admission evidence; do not redispatch: {error}"
                    ))
                })?;
            origin.validate(run_id)?;
            Ok(Some(origin))
        })
    }
}
