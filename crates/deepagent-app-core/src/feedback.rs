//! Feedback has separate local selection metadata and an export-only, allowlisted snapshot.
use crate::{AppService, RuntimeLogStore};
use deepagent_core::error::{CoreError, Result};
use deepagent_persistence::{run_store::RunStore, Database};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};

#[derive(Serialize)]
pub struct LocalTurn {
    id: String,
    number: usize,
    label: String,
    status: String,
    timestamp: Option<i64>,
}

pub fn turns(service: &AppService, session: &str) -> Result<Vec<LocalTurn>> {
    let runs: HashMap<_, _> = RunStore::new(service.database())
        .list_for_session(session)?
        .into_iter()
        .map(|r| (r.id.clone(), r))
        .collect();
    let mut result = Vec::new();
    for msg in service.session_conversation(session)? {
        if msg.role != "user" {
            continue;
        }
        let Some(turn) = msg.turn else { continue };
        let run = runs.get(&turn.id);
        result.push(LocalTurn {
            timestamp: run.map(|r| r.created_at),
            status: turn
                .terminal_kind
                .or_else(|| run.and_then(|r| r.terminal_kind.clone()))
                .unwrap_or_else(|| "unknown".into()),
            id: turn.id,
            number: result.len() + 1,
            label: msg.content.trim().chars().take(72).collect(),
        });
    }
    result.reverse();
    Ok(result)
}

fn error_code(raw: &str) -> &str {
    match raw {
        "first_byte_timeout"
        | "timeout"
        | "stream_idle_timeout"
        | "response_body_idle_timeout"
        | "rate_limit"
        | "network"
        | "authentication"
        | "context_length"
        | "server_error"
        | "cancelled" => raw,
        _ => "other",
    }
}

fn timeline(logs: &RuntimeLogStore, session: &str, run: &str) -> Result<Value> {
    // Bound the export, keeping the last events of long executions. Never fall back to a session-wide log.
    let mut rows = logs.diagnostic_events(session, run, 121)?;
    let truncated = rows.len() > 120;
    rows.truncate(120);
    rows.reverse();
    let start = rows
        .first()
        .ok_or_else(|| CoreError::not_found("diagnostic unavailable"))?
        .ts_ms;
    let mut events = Vec::new();
    for row in rows {
        let data = &row.data;
        let kind = match row.event.as_str() {
            "run_started"
            | "run_completed"
            | "run_failed"
            | "run_cancelled"
            | "responses_request_started"
            | "responses_attempt_receipt"
            | "responses_failed"
            | "responses_incomplete"
            | "tool_started"
            | "tool_blocked" => row.event.as_str(),
            "responses_completed" if data["type"] == "model_request_completed" => {
                "responses_completed"
            }
            "tool_completed" if data["ok"] == false => "tool_failed",
            "tool_completed" => "tool_completed",
            _ => continue,
        };
        let mut event = json!({"event":kind,"ms":row.ts_ms.saturating_sub(start).max(0)});
        if let Some(ms) = data["elapsed_ms"]
            .as_u64()
            .or_else(|| data["duration_ms"].as_u64())
        {
            event["duration_ms"] = json!(ms);
        }
        if kind == "responses_attempt_receipt" {
            let receipt = &data["receipt"];
            if let Some(n) = receipt["attempt"].as_u64() {
                event["retry"] = json!(n.saturating_sub(1));
            }
            if let Some(err) = receipt["error_kind"].as_str() {
                event["error"] = json!(error_code(err));
            }
        }
        events.push(event);
    }
    if events.is_empty() {
        return Err(CoreError::not_found("diagnostic unavailable"));
    }
    Ok(json!({"events":events,"truncated":truncated}))
}

pub fn preview(
    db: &Database,
    logs: &RuntimeLogStore,
    session: &str,
    ids: &[String],
    version: &str,
) -> Result<String> {
    if session.is_empty()
        || !(1..=5).contains(&ids.len())
        || ids.iter().collect::<HashSet<_>>().len() != ids.len()
    {
        return Err(CoreError::invalid("invalid feedback scope"));
    }
    let store = RunStore::new(db);
    let mut selected = Vec::new();
    for id in ids {
        let run = store
            .get(id)?
            .filter(|r| r.session_id == session)
            .ok_or_else(|| CoreError::not_found("run unavailable"))?;
        let mut turn = timeline(logs, session, id)?;
        turn["status"] = json!(match run.terminal_kind.as_deref() {
            Some(s @ ("succeeded" | "failed" | "cancelled" | "interrupted")) => s,
            _ => "unknown",
        });
        selected.push(turn);
    }
    let report = json!({"schema_version":1,"app_version":version,"os":std::env::consts::OS,"turns":selected});
    serde_json::to_string_pretty(&report).map_err(|_| CoreError::invalid("invalid report"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NewRuntimeLogEntry;
    #[test]
    fn report_excludes_content_other_sessions_and_unsigned_fields() {
        let db = Database::open_in_memory().unwrap();
        db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO sessions(id,created_at,updated_at) VALUES ('session-a',1,1)",
                [],
            )
            .unwrap();
            Ok(())
        })
        .unwrap();
        let store = RunStore::new(&db);
        store.create("run-a", "session-a", None, 1).unwrap();
        let logs = RuntimeLogStore::open_in_memory().unwrap();
        for (s, r) in [
            ("session-a", "run-a"),
            ("session-b", "run-a"),
            ("session-a", "run-b"),
        ] {
            logs.append(NewRuntimeLogEntry::info("model","responses_attempt_receipt").with_run_id(r).with_session_id(s).with_source("deepagent-runtime")
                .with_message("private message").with_data(json!({"prompt":"private", "receipt":{"attempt":3,"error_kind":"private path","authorization":"private"}}))).unwrap();
        }
        let ids = ["run-a".to_string()];
        let report = preview(&db, &logs, "session-a", &ids, "0.0.8").unwrap();
        for text in ["private", "session-a", "run-a", "prompt", "authorization"] {
            assert!(!report.contains(text));
        }
        let value: Value = serde_json::from_str(&report).unwrap();
        let events = value["turns"][0]["events"].as_array().unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["retry"], 2);
        assert_eq!(events[0]["error"], "other");
        assert!(preview(&db, &logs, "session-b", &ids, "1").is_err());
        for n in [0, 2, 6] {
            assert!(preview(&db, &logs, "session-a", &vec!["run-a".to_owned(); n], "1").is_err());
        }
        assert!(timeline(&logs, "session-a", "missing").is_err());
    }
}
