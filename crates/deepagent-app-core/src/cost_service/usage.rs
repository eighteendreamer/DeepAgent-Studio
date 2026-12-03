//! Project persisted USD snapshots. Token-only history stays unpriced.
use std::collections::{BTreeMap, HashMap};

use deepagent_core::error::{CoreError, Result};
use deepagent_persistence::{
    cost_store::{CostStore, UsageLedgerRow, UsageWindow},
    Database,
};
use jiff::{tz::TimeZone, Timestamp};
use serde::Serialize;

use super::CostService;

#[derive(Debug, Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UsageTotals {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
    pub cache_miss: u64,
    pub cache_write: u64,
    /// Sum of priced rows only; null means no persisted USD amount.
    pub cost_usd: Option<f64>,
    pub unpriced_requests: u64,
}

impl UsageTotals {
    fn add(&mut self, row: &UsageLedgerRow, bucket: UsageBuckets) {
        self.input += row.input;
        self.output += row.output;
        self.cache_read += bucket.read;
        self.cache_miss += row.input - bucket.read;
        self.cache_write += bucket.write;
        if let Some(cost) = row.cost_usd {
            self.cost_usd = Some(self.cost_usd.unwrap_or(0.0) + cost);
        } else {
            self.unpriced_requests += 1;
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyUsage {
    pub date: String,
    pub models: BTreeMap<String, UsageTotals>,
}

struct UsageBuckets {
    read: u64,
    write: u64,
}
impl UsageBuckets {
    fn new(row: &UsageLedgerRow) -> Self {
        let read = row.cache_read.min(row.input);
        let write = row.cache_write.min(row.input - read);
        Self { read, write }
    }
}

pub(crate) struct SessionUsageCosts {
    costs: HashMap<i64, Option<f64>>,
    pub(crate) totals: UsageTotals,
}

impl SessionUsageCosts {
    pub(crate) fn load(db: &Database, session: &str) -> Result<Self> {
        Self::load_rows(CostStore::new(db).usage_rows(Some(session), i64::MIN, i64::MAX, None)?)
    }

    #[cfg(test)]
    pub(crate) fn load_turn(db: &Database, session: &str, ids: &[i64]) -> Result<Self> {
        Self::load_rows(CostStore::new(db).usage_rows(
            Some(session),
            i64::MIN,
            i64::MAX,
            Some(ids),
        )?)
    }

    fn load_rows(rows: Vec<UsageLedgerRow>) -> Result<Self> {
        let mut costs = HashMap::new();
        let mut totals = UsageTotals::default();
        for row in rows {
            let bucket = UsageBuckets::new(&row);
            costs.insert(row.id, row.cost_usd);
            totals.add(&row, bucket);
        }
        Ok(Self { costs, totals })
    }

    pub(crate) fn turn(&self, ids: &[i64]) -> Option<f64> {
        if ids.is_empty() {
            return None;
        }
        ids.iter()
            .try_fold(0.0, |sum, id| self.costs.get(id)?.map(|cost| sum + cost))
    }
}

impl CostService {
    pub fn session_usage_totals(&self, session: &str) -> Result<UsageTotals> {
        Ok(SessionUsageCosts::load(&self.db, session)?.totals)
    }

    pub fn daily_usage(&self, start: i64, end: i64, timezone: &str) -> Result<Vec<DailyUsage>> {
        if start >= end || end.saturating_sub(start) > 800 * 86_400_000 {
            return Err(CoreError::invalid("invalid usage date range"));
        }
        let zone = TimeZone::get(timezone)
            .map_err(|e| CoreError::invalid(format!("usage timezone: {e}")))?;
        let timestamp = |value| {
            Timestamp::from_millisecond(value)
                .map_err(|error| CoreError::invalid(format!("usage timestamp: {error}")))
        };
        let mut date = timestamp(start)?.to_zoned(zone.clone()).date();
        let mut windows = Vec::new();
        loop {
            let next = date
                .tomorrow()
                .map_err(|error| CoreError::invalid(format!("usage date: {error}")))?;
            let boundary = next
                .to_zoned(zone.clone())
                .map_err(|error| CoreError::invalid(format!("usage day boundary: {error}")))?
                .timestamp()
                .as_millisecond();
            let began = date
                .to_zoned(zone.clone())
                .map_err(|error| CoreError::invalid(format!("usage day boundary: {error}")))?
                .timestamp()
                .as_millisecond()
                .max(start);
            if began < boundary.min(end) {
                windows.push(UsageWindow {
                    date: date.to_string(),
                    start: began,
                    end: boundary.min(end),
                });
            }
            if boundary >= end {
                break;
            }
            date = next;
        }
        let mut days: BTreeMap<String, BTreeMap<String, UsageTotals>> = BTreeMap::new();
        for row in CostStore::new(&self.db).usage_summaries(&windows)? {
            days.entry(row.date).or_default().insert(
                row.model,
                UsageTotals {
                    input: row.input,
                    output: row.output,
                    cache_read: row.cache_read,
                    cache_miss: row.cache_miss,
                    cache_write: row.cache_write,
                    cost_usd: row.cost_usd,
                    unpriced_requests: row.unpriced_requests,
                },
            );
        }
        Ok(days
            .into_iter()
            .map(|(date, models)| DailyUsage { date, models })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn calendar_windows_match_per_request_projection_across_dst_and_skipped_dates() {
        let db = std::sync::Arc::new(Database::open_in_memory().unwrap());
        db.with_conn(|connection| {
            connection
                .execute(
                    "INSERT INTO sessions(id,created_at,updated_at) VALUES('calendar',1,1)",
                    [],
                )
                .unwrap();
            Ok(())
        })
        .unwrap();
        for (zone, start, end) in [
            (
                "America/New_York",
                "2026-03-07T12:00:00Z",
                "2026-03-10T12:00:00Z",
            ),
            (
                "America/New_York",
                "2026-10-31T12:00:00Z",
                "2026-11-03T12:00:00Z",
            ),
            (
                "Pacific/Apia",
                "2011-12-29T01:00:00Z",
                "2012-01-01T23:00:00Z",
            ),
        ] {
            let start = start.parse::<Timestamp>().unwrap().as_millisecond();
            let end = end.parse::<Timestamp>().unwrap().as_millisecond();
            db.with_conn(|connection| {
                connection.execute("DELETE FROM costs",[]).unwrap();
                let mut statement=connection.prepare("INSERT INTO costs(session_id,timestamp,model,input_tokens,output_tokens,cache_hit_tokens,cache_miss_tokens,total_tokens,cost_usd) VALUES('calendar',?1,'m',100,10,20,80,110,NULL)").unwrap();
                for at in (start..end).step_by(3_600_000) { statement.execute([at]).unwrap(); }
                Ok(())
            }).unwrap();
            let timezone = TimeZone::get(zone).unwrap();
            let mut reference = BTreeMap::<String, UsageTotals>::new();
            for row in CostStore::new(&db)
                .usage_rows(None, start, end, None)
                .unwrap()
            {
                let date = Timestamp::from_millisecond(row.timestamp)
                    .unwrap()
                    .to_zoned(timezone.clone())
                    .date()
                    .to_string();
                reference
                    .entry(date)
                    .or_default()
                    .add(&row, UsageBuckets::new(&row));
            }
            let actual = CostService::new(db.clone())
                .daily_usage(start, end, zone)
                .unwrap();
            let actual = actual
                .into_iter()
                .map(|day| (day.date, serde_json::to_value(&day.models["m"]).unwrap()))
                .collect::<BTreeMap<_, _>>();
            let reference = reference
                .into_iter()
                .map(|(date, counts)| (date, serde_json::to_value(counts).unwrap()))
                .collect::<BTreeMap<_, _>>();
            assert_eq!(
                actual, reference,
                "calendar boundaries must retain request-level semantics in {zone}"
            );
        }
    }
    #[test]
    fn daily_projection_books_tool_continuations_on_the_turn_day_once() {
        use deepagent_core::{
            clock::{Clock, SystemClock},
            id::SessionId,
        };
        use deepagent_persistence::{
            cost_store::{CostEntry, RunCallUsage},
            event_store::EventStore,
            run_store::RunStore,
        };
        let db = std::sync::Arc::new(Database::open_in_memory().unwrap());
        let session = SessionId::new();
        EventStore::new(&db)
            .create_session(session, None, SystemClock.now())
            .unwrap();
        let session = session.to_string();
        let millis = |date: &str| date.parse::<Timestamp>().unwrap().as_millisecond();
        let began = millis("2026-11-20T15:59:00Z"); // 23:59 in Shanghai
        let followup = millis("2026-11-20T16:01:00Z");
        RunStore::new(&db)
            .create("turn", &session, None, began)
            .unwrap();
        let store = CostStore::new(&db);
        let mut ids = Vec::new();
        for (id, timestamp, input, output, hit, write) in [
            ("first", began, 100, 10, 50, 10),
            ("tool-continuation", followup, 200, 20, 160, 20),
        ] {
            let report = serde_json::json!({"raw_usage":{"cache_creation_input_tokens":write}});
            let entry = CostEntry {
                session_id: &session,
                timestamp,
                model: "claude-sonnet-5",
                input_tokens: input,
                output_tokens: output,
                cache_hit_tokens: hit,
                cache_miss_tokens: input - hit,
                total_tokens: input + output,
                cost_usd: Some(0.001),
                input_cache_hit_price: None,
                input_cache_miss_price: None,
                output_price: None,
                cache_write_price: None,
                cache_write_long_price: None,
                pricing_source: None,
            };
            let call = RunCallUsage {
                session_id: &session,
                run_id: "turn",
                call_id: id,
                timestamp,
                report: &report,
            };
            ids.push(
                store
                    .record_run_call(&call, Some(&entry))
                    .unwrap()
                    .ledger_id
                    .unwrap(),
            );
            assert!(!store.record_run_call(&call, Some(&entry)).unwrap().inserted);
        }
        let estimated = SessionUsageCosts::load_turn(&db, &session, &ids)
            .unwrap()
            .turn(&ids)
            .unwrap();
        let service = CostService::new(db);
        let days = service
            .daily_usage(began, followup + 1, "Asia/Shanghai")
            .unwrap();
        assert_eq!(days.len(), 1);
        assert_eq!(days[0].date, "2026-11-20");
        let model = &days[0].models["claude-sonnet-5"];
        assert_eq!(
            (
                model.input,
                model.output,
                model.cache_read,
                model.cache_miss,
                model.cache_write
            ),
            (300, 30, 210, 90, 30)
        );
        assert!((model.cost_usd.unwrap() - estimated).abs() < 1e-12);
        assert_eq!(service.session_usage_totals(&session).unwrap().input, 300);
    }

    #[test]
    fn snapshots_are_preserved_and_unpriced_is_not_zero() {
        let row = UsageLedgerRow {
            id: 1,
            cost_usd: Some(0.002275),
            timestamp: 0,
            model: "claude-sonnet-5".into(),
            input: 1000,
            output: 100,
            cache_read: 500,
            cache_write: 200,
            cache_write_hour: 50,
        };
        let mut totals = UsageTotals::default();
        totals.add(&row, UsageBuckets::new(&row));
        assert_eq!(
            (
                totals.input,
                totals.output,
                totals.cache_read,
                totals.cache_miss,
                totals.cache_write
            ),
            (1000, 100, 500, 500, 200)
        );
        assert!((totals.cost_usd.unwrap() - 0.002275).abs() < 1e-12);
        let unknown = UsageLedgerRow {
            model: "private-model".into(),
            cost_usd: None,
            ..row
        };
        totals.add(&unknown, UsageBuckets::new(&unknown));
        assert_eq!((totals.input, totals.unpriced_requests), (2000, 1));
        assert!((totals.cost_usd.unwrap() - 0.002275).abs() < 1e-12);
    }
}
