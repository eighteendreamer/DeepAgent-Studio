use deepagent_core::error::{CoreError, Result};
use rusqlite::params;

use super::CostStore;
use crate::map_sqlite;

/// Project the existing cost rows and their optional physical-request receipt.
/// Old rows remain readable, without inferring which legacy turn owned them.
pub struct UsageLedgerRow {
    pub id: i64,
    pub cost_usd: Option<f64>,
    pub timestamp: i64,
    pub model: String,
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_write: u64,
    pub cache_write_hour: u64,
}

#[derive(serde::Serialize)]
pub struct UsageWindow {
    pub date: String,
    pub start: i64,
    pub end: i64,
}

pub struct UsageAggregate {
    pub date: String,
    pub model: String,
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_miss: u64,
    pub cache_write: u64,
    pub cost_usd: Option<f64>,
    pub unpriced_requests: u64,
}

const USAGE_LEDGER: &str = r#"WITH receipts AS (
                     SELECT r.session_id, CAST(json_extract(e.data,'$.ledger_id') AS INTEGER) AS ledger_id,
                       MAX(r.created_at) AS turn_start,
                       MAX(COALESCE(json_extract(e.data,'$.report.raw_usage.cache_creation_input_tokens'),
                         CASE WHEN json_type(e.data,'$.report.raw_usage.cache_creation_input_tokens') IS NULL THEN
                           json_extract(e.data,'$.report.raw_usage.cache_creation.ephemeral_1h_input_tokens') +
                           json_extract(e.data,'$.report.raw_usage.cache_creation.ephemeral_5m_input_tokens')
                         END,0)) AS written,
                       MAX(COALESCE(json_extract(e.data,'$.report.raw_usage.cache_creation.ephemeral_1h_input_tokens'),0)) AS written_hour
                     FROM run_events e JOIN runs r ON r.id=e.run_id
                     WHERE e.event_type='model_call_usage' AND json_valid(e.data)
                       AND (?1 IS NULL OR r.session_id=?1)
                       AND json_extract(e.data,'$.ledger_id') IS NOT NULL
                       AND (?4 IS NULL OR json_extract(e.data,'$.ledger_id') IN (SELECT value FROM json_each(?4)))
                     GROUP BY r.session_id, ledger_id
                 ), ledger AS (
                 SELECT c.id, COALESCE(r.turn_start,c.timestamp) AS timestamp, c.model,
                   c.input_tokens, c.output_tokens, c.cache_hit_tokens,
                   COALESCE(r.written,0) AS written, COALESCE(r.written_hour,0) AS written_hour, c.cost_usd
                 FROM costs c LEFT JOIN receipts r ON r.ledger_id=c.id AND r.session_id=c.session_id
                 WHERE (?1 IS NULL OR c.session_id=?1)
                   AND (?4 IS NULL OR c.id IN (SELECT value FROM json_each(?4)))
                   AND COALESCE(r.turn_start,c.timestamp)>=?2 AND COALESCE(r.turn_start,c.timestamp)<?3
)"#;

impl CostStore<'_> {
    /// Fold the ledger once using host-supplied civil-day boundaries. Avoid
    /// request-count times day-count interval joins and a host request Vec.
    pub fn usage_summaries(&self, windows: &[UsageWindow]) -> Result<Vec<UsageAggregate>> {
        if windows.is_empty() {
            return Ok(Vec::new());
        }
        if windows.len() > 802
            || windows.iter().any(|window| window.start >= window.end)
            || windows.windows(2).any(|pair| pair[0].end > pair[1].start)
        {
            return Err(CoreError::invalid("invalid usage aggregation windows"));
        }
        let mut groups = std::collections::BTreeMap::<(usize, String), UsageAggregate>::new();
        self.visit_usage_rows(
            None,
            windows[0].start,
            windows.last().unwrap().end,
            None,
            |row| {
                let index = windows.partition_point(|window| window.end <= row.timestamp);
                let Some(window) = windows
                    .get(index)
                    .filter(|window| window.start <= row.timestamp)
                else {
                    return Ok(());
                };
                let read = row.cache_read.min(row.input);
                let write = row.cache_write.min(row.input - read);
                let total =
                    groups
                        .entry((index, row.model.clone()))
                        .or_insert_with(|| UsageAggregate {
                            date: window.date.clone(),
                            model: row.model.clone(),
                            input: 0,
                            output: 0,
                            cache_read: 0,
                            cache_miss: 0,
                            cache_write: 0,
                            cost_usd: None,
                            unpriced_requests: 0,
                        });
                total.input += row.input;
                total.output += row.output;
                total.cache_read += read;
                total.cache_miss += row.input - read;
                total.cache_write += write;
                if let Some(cost) = row.cost_usd {
                    total.cost_usd = Some(total.cost_usd.unwrap_or(0.0) + cost);
                } else {
                    total.unpriced_requests += 1;
                }
                Ok(())
            },
        )?;
        Ok(groups.into_values().collect())
    }

    pub fn usage_rows(
        &self,
        session: Option<&str>,
        start: i64,
        end: i64,
        ids: Option<&[i64]>,
    ) -> Result<Vec<UsageLedgerRow>> {
        let mut rows = Vec::new();
        self.visit_usage_rows(session, start, end, ids, |row| {
            rows.push(row);
            Ok(())
        })?;
        Ok(rows)
    }

    fn visit_usage_rows(
        &self,
        session: Option<&str>,
        start: i64,
        end: i64,
        ids: Option<&[i64]>,
        mut visit: impl FnMut(UsageLedgerRow) -> Result<()>,
    ) -> Result<()> {
        let ids = ids.map(|ids| serde_json::json!(ids).to_string());
        self.db.with_conn(|conn| {
            let mut stmt = conn.prepare(
                &format!("{USAGE_LEDGER} SELECT id,timestamp,model,input_tokens,output_tokens,cache_hit_tokens,written,written_hour,cost_usd FROM ledger")
            ).map_err(map_sqlite)?;
            let rows = stmt.query_map(params![session,start,end,ids], |row| Ok(UsageLedgerRow {
                id:row.get(0)?, cost_usd:row.get(8)?, timestamp:row.get(1)?, model:row.get(2)?, input:row.get(3)?,
                output:row.get(4)?, cache_read:row.get(5)?, cache_write:row.get(6)?, cache_write_hour:row.get(7)?,
            })).map_err(map_sqlite)?;
            for row in rows { visit(row.map_err(map_sqlite)?)?; }
            Ok(())
        })
    }
}

#[cfg(test)]
mod aggregate_tests {
    use super::*;
    #[test]
    fn aggregates_ten_thousand_receipts_by_window_without_returning_each_request() {
        let db = crate::Database::open_in_memory().unwrap();
        db.with_conn(|c| {
            c.execute_batch("INSERT INTO sessions(id,created_at,updated_at) VALUES('usage',1,1);
                INSERT INTO runs(id,session_id,state,created_at,updated_at) VALUES('run','usage','ready',50,50);
                WITH RECURSIVE n(x) AS(VALUES(1) UNION ALL SELECT x+1 FROM n WHERE x<10000)
                INSERT INTO costs(session_id,timestamp,model,input_tokens,output_tokens,cache_hit_tokens,cache_miss_tokens,total_tokens,cost_usd)
                SELECT 'usage',150,'m',100,10,200,0,110,CASE WHEN x%2=0 THEN 0.01 ELSE NULL END FROM n;
                INSERT INTO run_events(run_id,sequence,timestamp,phase,status,event_type,data)
                SELECT 'run',id,150,'running_turn','ready','model_call_usage',json_object('ledger_id',id,'report',json_object('raw_usage',json_object('cache_creation_input_tokens',20))) FROM costs;").unwrap();
            Ok(())
        }).unwrap();
        let store = CostStore::new(&db);
        let started = std::time::Instant::now();
        let rows = store
            .usage_summaries(&[
                UsageWindow {
                    date: "first".into(),
                    start: 0,
                    end: 100,
                },
                UsageWindow {
                    date: "second".into(),
                    start: 100,
                    end: 200,
                },
            ])
            .unwrap();
        println!(
            "usage_10k_aggregate_ms={:.3} returned_rows={}",
            started.elapsed().as_secs_f64() * 1000.0,
            rows.len()
        );
        assert_eq!(
            rows.len(),
            1,
            "continuations are booked on their parent turn's day"
        );
        let row = &rows[0];
        assert_eq!(row.date, "first");
        assert_eq!(
            (
                row.input,
                row.output,
                row.cache_read,
                row.cache_write,
                row.cache_miss
            ),
            (1_000_000, 100_000, 1_000_000, 0, 0)
        );
        assert_eq!(row.unpriced_requests, 5000);
        assert!((row.cost_usd.unwrap() - 50.0).abs() < 1e-8);
        let years = (0..730)
            .map(|index| UsageWindow {
                date: index.to_string(),
                start: index * 100,
                end: (index + 1) * 100,
            })
            .collect::<Vec<_>>();
        let started = std::time::Instant::now();
        let years = store.usage_summaries(&years).unwrap();
        println!(
            "usage_10k_730_windows_ms={:.3} returned_rows={}",
            started.elapsed().as_secs_f64() * 1000.0,
            years.len()
        );
        assert_eq!(years.len(), 1);
        assert_eq!(
            (years[0].input, years[0].unpriced_requests),
            (1_000_000, 5000)
        );
        assert!(store
            .usage_summaries(&[
                UsageWindow {
                    date: "x".into(),
                    start: 0,
                    end: 10
                },
                UsageWindow {
                    date: "y".into(),
                    start: 5,
                    end: 20
                }
            ])
            .is_err());
    }
}
