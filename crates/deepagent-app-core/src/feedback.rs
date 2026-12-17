//! Feedback has separate local selection metadata and an export-only, allowlisted snapshot.
use crate::{AppService, RuntimeLogStore};
use deepagent_core::error::{CoreError, Result};
use deepagent_models::{classify_model_error, ModelFailureKind};
use deepagent_persistence::{run_store::RunStore, Database};
use deepagent_runtime::model_agent::diagnostics::Exchange;
use serde::{Deserialize, Serialize};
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

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum View {
    Start,
    Chat,
    Skills,
    Knowledge,
    Plugins,
    Automation,
    Remote,
    Settings,
    Database,
    Operations,
    Plugin,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    OpenView,
    Send,
    Stop,
    FollowUp,
    Session,
    Project,
    Composer,
    Sidebar,
    Feedback,
    Scope,
    Preview,
    Consent,
    Submit,
    Menu,
    Button,
    Toggle,
    Tab,
    Dialog,
    Select,
    UiError,
    UnhandledRejection,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Interaction {
    pub view: View,
    pub action: Action,
}

pub fn record_interaction(
    logs: &RuntimeLogStore,
    interaction: Interaction,
    db: &Database,
    run_id: Option<&str>,
) -> Result<()> {
    let mut entry = crate::NewRuntimeLogEntry::info("ui", "ui_action")
        .with_source("deepagent-desktop")
        .with_data(json!(interaction));
    if let Some(id) = run_id {
        if let Some(run) = RunStore::new(db).get(id)? {
            entry = entry.with_session_id(run.session_id).with_run_id(id);
        }
    }
    logs.append(entry).map(|_| ())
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
        | "total_timeout"
        | "permission"
        | "overloaded"
        | "model_not_found"
        | "request_too_large"
        | "invalid_request"
        | "aborted"
        | "content_filter"
        | "provider_error"
        | "cancelled" => raw,
        "rate_limited" => "rate_limit",
        "context_overflow" => "context_length",
        "transport" | "transport_error" => "network",
        "server" => "server_error",
        "insufficient_system_resource" => "overloaded",
        _ => "other",
    }
}

fn metrics(event: &mut Value, data: &Value, keys: &[&str]) {
    for key in keys {
        if let Some(n) = data[key].as_u64().filter(|&n| n <= 9_007_199_254_740_991) {
            event[key] = json!(n);
        }
    }
}

fn attempt(event: &mut Value, receipt: &Value) {
    metrics(
        event,
        receipt,
        &[
            "attempt",
            "request_bytes",
            "response_bytes",
            "prompt_tokens",
            "estimated_prompt_tokens",
            "first_byte_ms",
            "first_visible_token_ms",
            "stream_gap_max_ms",
            "cache_hit_tokens",
            "cache_miss_tokens",
            "tool_schema_tokens",
            "tool_result_tokens",
            "pruned_chars",
        ],
    );
    if let Some(n) = event["attempt"].as_u64() {
        event["retry"] = json!(n.saturating_sub(1));
    }
    for key in ["retryable", "compacted"] {
        if let Some(flag) = receipt[key].as_bool() {
            event[key] = json!(flag);
        }
    }
    if let Some(err) = receipt["error_kind"].as_str() {
        event["error"] = json!(error_code(err));
    }
    // Never copy arbitrary fields out of stored JSON, including nested items.
    if let Ok(exchange) = Exchange::deserialize(&receipt["exchange"]) {
        let details = json!(exchange);
        metrics(
            event,
            &details,
            &["http_status", "duration_ms", "retry_after_ms"],
        );
        for key in ["stage", "request", "response"] {
            event[key] = details[key].clone();
        }
        if let Some(err) = details["failure"].as_str().filter(|s| *s != "unknown") {
            event["error"] = json!(error_code(err));
        }
        if let Some(reason @ ("content_filter" | "aborted" | "insufficient_system_resource")) =
            details["response"]["finish_reason"].as_str()
        {
            event["error"] = json!(error_code(reason));
        }
    }
}

fn timeline(logs: &RuntimeLogStore, session: &str, run: &str) -> Result<Value> {
    // Bound the export, keeping the last events of long executions. Never fall back to a session-wide log.
    let mut rows = logs.diagnostic_events(session, run, 121)?;
    let mut truncated = rows.len() > 120;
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
            | "model_first_token"
            | "model_attempt_reset"
            | "responses_usage_received"
            | "ui_action"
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
        truncated |= data["omitted"] == true;
        metrics(
            &mut event,
            data,
            &[
                "step",
                "message_count",
                "tool_count",
                "attempt",
                "max_attempts",
                "prompt_tokens",
                "completion_tokens",
                "reasoning_tokens",
                "total_tokens",
                "prompt_cache_hit_tokens",
                "prompt_cache_miss_tokens",
            ],
        );
        if let Some(retrying) = data["retrying"].as_bool() {
            event["retrying"] = json!(retrying);
        }
        if let Some(
            effort @ ("default" | "none" | "minimal" | "low" | "medium" | "high" | "xhigh" | "max"),
        ) = data["reasoning_effort"].as_str()
        {
            event["reasoning_effort"] = json!(effort);
        }
        if let Some(
            tool @ ("command_execution" | "file_read" | "file_change" | "search" | "tool"),
        ) = data["tool_kind"].as_str()
        {
            event["tool_kind"] = json!(tool);
        }
        if let Some(ms) = data["elapsed_ms"]
            .as_u64()
            .or_else(|| data["duration_ms"].as_u64())
        {
            event["duration_ms"] = json!(ms);
        }
        match kind {
            "ui_action" => {
                let Ok(ui) = Interaction::deserialize(data) else {
                    continue;
                };
                event["action"] = json!(ui.action);
                event["view"] = json!(ui.view);
            }
            "responses_attempt_receipt" => attempt(&mut event, &data["receipt"]),
            "run_cancelled" => event["error"] = json!("cancelled"),
            "run_failed" | "model_attempt_reset" => {
                if let Some(reason) = data["reason"].as_str() {
                    let failure = classify_model_error(&CoreError::other(reason));
                    if failure != ModelFailureKind::Unknown {
                        event["error"] =
                            json!(error_code(json!(failure).as_str().unwrap_or_default()));
                    }
                }
            }
            _ => {}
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
            Some(
                s @ ("succeeded" | "failed" | "cancelled" | "interrupted" | "budget_exceeded"
                | "max_turns" | "blocked" | "context_exhausted"),
            ) => s,
            _ => "unknown",
        });
        selected.push(turn);
    }
    let mut report = json!({"schema_version":2,"app_version":version,"os":std::env::consts::OS,"turns":selected});
    loop {
        let pretty = serde_json::to_string_pretty(&report)
            .map_err(|_| CoreError::invalid("invalid report"))?;
        if pretty.len() <= 256 * 1024 {
            return Ok(pretty);
        }
        // Keep a terminal tail for every selected run even on very large tool loops.
        let turns = report["turns"].as_array_mut().unwrap();
        let turn = turns
            .iter_mut()
            .filter(|turn| turn["events"].as_array().unwrap().len() > 1)
            .max_by_key(|turn| turn.to_string().len())
            .ok_or_else(|| CoreError::invalid("report too large"))?;
        let events = turn["events"].as_array_mut().unwrap();
        events.drain(..events.len().div_ceil(4));
        turn["truncated"] = json!(true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::NewRuntimeLogEntry;
    #[test]
    fn cancelled_attempt_keeps_measurements_and_only_its_own_ui_actions() {
        let db = Database::open_in_memory().unwrap();
        db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO sessions(id,created_at,updated_at) VALUES ('s',1,1)",
                [],
            )
            .unwrap();
            Ok(())
        })
        .unwrap();
        RunStore::new(&db).create("r", "s", None, 1).unwrap();
        let logs = RuntimeLogStore::open_in_memory().unwrap();
        let ui = Interaction {
            view: View::Chat,
            action: Action::Stop,
        };
        record_interaction(&logs, ui, &db, None).unwrap();
        record_interaction(&logs, ui, &db, Some("r")).unwrap();
        assert!(
            Interaction::deserialize(&json!({"view":"chat","action":"stop","text":"private"}))
                .is_err()
        );
        let append = |kind, data| {
            logs.append(
                NewRuntimeLogEntry::info("runtime", kind)
                    .with_source("deepagent-runtime")
                    .with_session_id("s")
                    .with_run_id("r")
                    .with_data(data),
            )
            .unwrap();
        };
        append(
            "responses_attempt_receipt",
            json!({"step":1, "receipt":{
                "attempt":1, "request_bytes":1234, "response_bytes":0,
                "cache_diagnostics":{"fingerprints":"private".repeat(5000)},
                "exchange":{"stage":"before_headers", "duration_ms":8704, "failure":"cancelled",
                  "request":{"protocol":"messages","stream":true,"instructions_bytes":8,"tool_count":3,
                    "input_count":1,"input":[{"kind":"message","role":"user","bytes":9,"attachments":0,"text":"private"}]},
                  "response":{"received":false,"output_count":0,"output":[]}
                }
            }}),
        );
        append("run_cancelled", json!({"edited_files":["private"]}));
        let turn = timeline(&logs, "s", "r").unwrap();
        let events = turn["events"].as_array().unwrap();
        assert_eq!(events.len(), 3);
        assert_eq!(events[0]["action"], "stop");
        assert_eq!(events[1]["stage"], "before_headers");
        assert_eq!(events[1]["error"], "cancelled");
        assert_eq!(events[1]["request"]["protocol"], "messages");
        assert_eq!(events[1]["response"]["received"], false);
        assert_eq!(events[1]["duration_ms"], 8704);
        assert_eq!(events[2]["event"], "run_cancelled");
        assert!(!turn.to_string().contains("private"));
    }

    #[test]
    fn large_report_preserves_all_five_terminals() {
        let db = Database::open_in_memory().unwrap();
        db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO sessions(id,created_at,updated_at) VALUES ('s',1,1)",
                [],
            )
            .unwrap();
            Ok(())
        })
        .unwrap();
        let logs = RuntimeLogStore::open_in_memory().unwrap();
        let mut ids = Vec::new();
        for i in 0..5 {
            let id = format!("r{i}");
            RunStore::new(&db).create(&id, "s", None, 1).unwrap();
            for n in 0..122 {
                let kind = if n == 121 {
                    "run_failed"
                } else {
                    "responses_attempt_receipt"
                };
                logs.append(NewRuntimeLogEntry::info("runtime", kind).with_source("deepagent-runtime")
                    .with_session_id("s").with_run_id(&id).with_data(json!({"receipt":{
                        "attempt":n,"request_bytes":256,"response_bytes":32,"prompt_tokens":23,
                        "estimated_prompt_tokens":99,"stream_gap_max_ms":23,"tool_result_tokens":42,
                        "cache_miss_tokens":31,"error_kind":"provider_error","first_byte_ms":300,
                        "tool_schema_tokens":35,"compacted":true,"retryable":false
                    }}))).unwrap();
            }
            ids.push(id);
        }
        let report = preview(&db, &logs, "s", &ids, "0.0.8").unwrap();
        assert!(report.len() <= 256 * 1024);
        let data: Value = serde_json::from_str(&report).unwrap();
        assert_eq!(data["turns"].as_array().unwrap().len(), 5);
        let mut retained = 0;
        for turn in data["turns"].as_array().unwrap() {
            assert_eq!(turn["truncated"], true);
            let events = turn["events"].as_array().unwrap();
            assert!(events.len() <= 120);
            retained += events.len();
            assert_eq!(events.last().unwrap()["event"], "run_failed");
        }
        assert!(retained < 5 * 120);
    }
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
