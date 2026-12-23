//! Cost ledger over the `costs` table (gap-closure spec, Phase 1B).
//!
//! Records one row per completed model call so the UI can show per-session and
//! cumulative spend, and the runtime can enforce optional budget limits. This
//! layer owns the SQL; `deepagent-app-core`'s `CostService` calls it without
//! touching `rusqlite` directly (keeping the dependency direction clean:
//! app-core -> persistence).

use deepagent_core::error::Result;
use rusqlite::params;

use crate::{map_sqlite, Database};

mod run_calls;
mod usage;
pub use run_calls::{RecordedCallCost, RunCallReceipt, RunCallUsage};
pub use usage::{UsageAggregate, UsageLedgerRow, UsageWindow};

/// A single cost ledger row to insert.
#[derive(Debug, Clone, PartialEq)]
pub struct CostEntry<'a> {
    /// Session this cost belongs to.
    pub session_id: &'a str,
    /// Unix-millis timestamp of the call.
    pub timestamp: i64,
    /// Model identifier (e.g. `deepseek-v4-flash`).
    pub model: &'a str,
    /// Prompt tokens.
    pub input_tokens: u32,
    /// Completion tokens.
    pub output_tokens: u32,
    /// Cache-hit tokens reported by the provider.
    pub cache_hit_tokens: u32,
    /// Cache-miss tokens reported by the provider.
    pub cache_miss_tokens: u32,
    /// Total tokens reported by the provider.
    pub total_tokens: u32,
    /// Computed cost in USD. None when pricing unavailable.
    pub cost_usd: Option<f64>,
    /// Pricing snapshot: input cache-hit price per million tokens (USD).
    pub input_cache_hit_price: Option<f64>,
    /// Pricing snapshot: input cache-miss price per million tokens (USD).
    pub input_cache_miss_price: Option<f64>,
    /// Pricing snapshot: output price per million tokens (USD).
    pub output_price: Option<f64>,
    pub cache_write_price: Option<f64>,
    pub cache_write_long_price: Option<f64>,
    /// Pricing source URL (audit trail).
    pub pricing_source: Option<&'a str>,
}

/// A historical cost record retrieved from the database.
#[derive(Debug, Clone, PartialEq)]
pub struct HistoricalCost {
    /// Stable identity in the existing ledger.
    pub id: i64,
    /// Computed cost in USD. None when pricing unavailable.
    pub cost_usd: Option<f64>,
    /// Pricing snapshot: input cache-hit price per million tokens (USD).
    pub input_cache_hit_price: Option<f64>,
    /// Pricing snapshot: input cache-miss price per million tokens (USD).
    pub input_cache_miss_price: Option<f64>,
    /// Pricing snapshot: output price per million tokens (USD).
    pub output_price: Option<f64>,
    pub cache_write_price: Option<f64>,
    pub cache_write_long_price: Option<f64>,
    /// Pricing source URL (audit trail).
    pub pricing_source: Option<String>,
}

/// Repository over the `costs` table.
pub struct CostStore<'db> {
    db: &'db Database,
}

impl<'db> CostStore<'db> {
    /// Wrap a database handle.
    pub fn new(db: &'db Database) -> Self {
        Self { db }
    }

    /// Insert one cost record.
    pub fn insert(&self, entry: &CostEntry<'_>) -> Result<()> {
        self.insert_with_id(entry).map(|_| ())
    }

    /// Same insert boundary, returning the identity for a run receipt.
    pub fn insert_with_id(&self, entry: &CostEntry<'_>) -> Result<i64> {
        self.db.with_conn(|c| insert_entry(c, entry))
    }

    /// Sum of `cost_usd` for a single session.
    pub fn session_total(&self, session_id: &str) -> Result<f64> {
        self.db.with_conn(|c| {
            c.query_row(
                "SELECT COALESCE(SUM(cost_usd), 0.0) FROM costs WHERE session_id = ?1",
                params![session_id],
                |row| row.get(0),
            )
            .map_err(map_sqlite)
        })
    }

    /// Individual costs for a session, in insertion order.
    pub fn session_costs(&self, session_id: &str) -> Result<Vec<f64>> {
        self.db.with_conn(|c| {
            let mut stmt = c
                .prepare("SELECT cost_usd FROM costs WHERE session_id = ?1 ORDER BY id ASC")
                .map_err(map_sqlite)?;
            let rows = stmt
                .query_map(params![session_id], |row| row.get::<_, Option<f64>>(0))
                .map_err(map_sqlite)?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row.map_err(map_sqlite)?.unwrap_or(0.0));
            }
            Ok(out)
        })
    }

    /// Individual costs with pricing snapshots for a session, in insertion order.
    pub fn session_costs_detailed(&self, session_id: &str) -> Result<Vec<HistoricalCost>> {
        self.db.with_conn(|c| {
            let mut stmt = c
                .prepare(
                    "SELECT cost_usd, input_cache_hit_price, input_cache_miss_price, \
                     output_price, cache_write_price, cache_write_long_price, pricing_source, id \
                     FROM costs WHERE session_id = ?1 ORDER BY id ASC",
                )
                .map_err(map_sqlite)?;
            let rows = stmt
                .query_map(params![session_id], |row| {
                    Ok(HistoricalCost {
                        id: row.get(7)?,
                        cost_usd: row.get(0)?,
                        input_cache_hit_price: row.get(1)?,
                        input_cache_miss_price: row.get(2)?,
                        output_price: row.get(3)?,
                        cache_write_price: row.get(4)?,
                        cache_write_long_price: row.get(5)?,
                        pricing_source: row.get(6)?,
                    })
                })
                .map_err(map_sqlite)?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row.map_err(map_sqlite)?);
            }
            Ok(out)
        })
    }
    /// Sum of `cost_usd` for all records at or after `since` (unix millis).
    pub fn total_since(&self, since: i64) -> Result<f64> {
        self.db.with_conn(|c| {
            c.query_row(
                "SELECT COALESCE(SUM(cost_usd), 0.0) FROM costs WHERE timestamp >= ?1",
                params![since],
                |row| row.get(0),
            )
            .map_err(map_sqlite)
        })
    }

    /// All-time sum of `cost_usd`.
    pub fn total(&self) -> Result<f64> {
        self.db.with_conn(|c| {
            c.query_row(
                "SELECT COALESCE(SUM(cost_usd), 0.0) FROM costs",
                [],
                |row| row.get(0),
            )
            .map_err(map_sqlite)
        })
    }

    /// Cumulative token totals for a single session, summed across every
    /// recorded model call. Returns all-zero when the session has no cost
    /// rows yet (new session, or every call so far failed before accounting).
    pub fn session_usage(&self, session_id: &str) -> Result<SessionUsageTotals> {
        self.db.with_conn(|c| {
            c.query_row(
                "SELECT COALESCE(SUM(input_tokens), 0), COALESCE(SUM(output_tokens), 0), \
                 COALESCE(SUM(cache_hit_tokens), 0), COALESCE(SUM(cache_miss_tokens), 0) \
                 FROM costs WHERE session_id = ?1",
                params![session_id],
                |row| {
                    Ok(SessionUsageTotals {
                        input_tokens: row.get(0)?,
                        output_tokens: row.get(1)?,
                        cache_hit_tokens: row.get(2)?,
                        cache_miss_tokens: row.get(3)?,
                    })
                },
            )
            .map_err(map_sqlite)
        })
    }
}

/// Cumulative token totals for one session, aggregated over its `costs` rows.
/// Shares the same ledger as the cost totals, so these numbers and
/// `session_total` always agree on which calls they cover.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SessionUsageTotals {
    /// Sum of `input_tokens` (prompt tokens, cache hit + miss) across the session.
    pub input_tokens: u64,
    /// Sum of `output_tokens` (completion tokens) across the session.
    pub output_tokens: u64,
    /// Sum of `cache_hit_tokens` across the session.
    pub cache_hit_tokens: u64,
    /// Sum of `cache_miss_tokens` across the session.
    pub cache_miss_tokens: u64,
}

// One ledger insert for both aggregate callers and transaction-owned requests.
fn insert_entry(c: &rusqlite::Connection, entry: &CostEntry<'_>) -> Result<i64> {
    c.execute(
        "INSERT INTO costs (session_id, timestamp, model, input_tokens, output_tokens, \
         cache_hit_tokens, cache_miss_tokens, total_tokens, cost_usd, \
         input_cache_hit_price, input_cache_miss_price, output_price, cache_write_price, cache_write_long_price, pricing_source) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
        params![
            entry.session_id,
            entry.timestamp,
            entry.model,
            entry.input_tokens,
            entry.output_tokens,
            entry.cache_hit_tokens,
            entry.cache_miss_tokens,
            entry.total_tokens,
            entry.cost_usd,
            entry.input_cache_hit_price,
            entry.input_cache_miss_price,
            entry.output_price,
            entry.cache_write_price,
            entry.cache_write_long_price,
            entry.pricing_source,
        ],
    )
    .map_err(map_sqlite)?;
    Ok(c.last_insert_rowid())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry<'a>(session: &'a str, ts: i64, cost: f64) -> CostEntry<'a> {
        CostEntry {
            session_id: session,
            timestamp: ts,
            model: "deepseek-v4-flash",
            input_tokens: 100,
            output_tokens: 50,
            cache_hit_tokens: 0,
            cache_miss_tokens: 100,
            total_tokens: 150,
            cost_usd: Some(cost),
            input_cache_hit_price: Some(0.02),
            input_cache_miss_price: Some(1.0),
            output_price: Some(4.0),
            cache_write_price: None,
            cache_write_long_price: None,
            pricing_source: Some("https://api-docs.deepseek.com/zh-cn/quick_start/pricing"),
        }
    }

    #[test]
    fn insert_and_session_total() {
        let db = Database::open_in_memory().unwrap();
        // Need a session row for the FK.
        db.with_conn(|c| {
            c.execute(
                "INSERT INTO sessions (id, title, mode, created_at, updated_at) \
                 VALUES ('ses_1', 't', 'normal', 0, 0)",
                [],
            )
            .map_err(map_sqlite)?;
            Ok(())
        })
        .unwrap();

        let store = CostStore::new(&db);
        store.insert(&entry("ses_1", 1_000, 0.01)).unwrap();
        store.insert(&entry("ses_1", 2_000, 0.02)).unwrap();

        let total = store.session_total("ses_1").unwrap();
        assert!((total - 0.03).abs() < 1e-9);
    }

    #[test]
    fn total_since_filters_by_timestamp() {
        let db = Database::open_in_memory().unwrap();
        db.with_conn(|c| {
            c.execute(
                "INSERT INTO sessions (id, title, mode, created_at, updated_at) \
                 VALUES ('ses_1', 't', 'normal', 0, 0)",
                [],
            )
            .map_err(map_sqlite)?;
            Ok(())
        })
        .unwrap();

        let store = CostStore::new(&db);
        store.insert(&entry("ses_1", 1_000, 0.01)).unwrap();
        store.insert(&entry("ses_1", 5_000, 0.05)).unwrap();

        assert!((store.total_since(3_000).unwrap() - 0.05).abs() < 1e-9);
        assert!((store.total().unwrap() - 0.06).abs() < 1e-9);
    }

    #[test]
    fn session_usage_sums_tokens_across_calls() {
        let db = Database::open_in_memory().unwrap();
        db.with_conn(|c| {
            c.execute(
                "INSERT INTO sessions (id, title, mode, created_at, updated_at) \
                 VALUES ('ses_1', 't', 'normal', 0, 0)",
                [],
            )
            .map_err(map_sqlite)?;
            Ok(())
        })
        .unwrap();

        let store = CostStore::new(&db);
        // entry() fixture: input_tokens=100, output_tokens=50,
        // cache_hit_tokens=0, cache_miss_tokens=100.
        store.insert(&entry("ses_1", 1_000, 0.01)).unwrap();
        store.insert(&entry("ses_1", 2_000, 0.02)).unwrap();

        let usage = store.session_usage("ses_1").unwrap();
        assert_eq!(usage.input_tokens, 200);
        assert_eq!(usage.output_tokens, 100);
        assert_eq!(usage.cache_hit_tokens, 0);
        assert_eq!(usage.cache_miss_tokens, 200);
    }

    #[test]
    fn session_usage_is_zero_for_unknown_session() {
        let db = Database::open_in_memory().unwrap();
        let store = CostStore::new(&db);
        let usage = store.session_usage("ses_missing").unwrap();
        assert_eq!(usage, SessionUsageTotals::default());
    }
}
