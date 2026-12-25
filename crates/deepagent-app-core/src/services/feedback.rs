//! Feedback has separate local selection metadata and an export-only, allowlisted snapshot.
use crate::{AppService, RuntimeLogStore};
use deepagent_core::error::{CoreError, Result};
use deepagent_models::{classify_model_error, ModelFailureKind};
use deepagent_persistence::{run_store::RunStore, Database};
use deepagent_runtime::model_agent::diagnostics::Exchange;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
#[path = "feedback/records.rs"]
mod records;
use records::{project, Calls};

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
    SelectSkill,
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

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Interaction {
    pub view: View,
    pub action: Action,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<Target>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frames: Option<Vec<[u32; 2]>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skill: Option<String>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Target {
    NewChat,
    SendMessage,
    StopRun,
    SelectTurn,
    ApplyScope,
    PreviewReport,
    SubmitFeedback,
    OpenSession,
    OpenSettings,
    OpenSkills,
    SelectModel,
    Approve,
    Reject,
}

pub fn record_interaction(
    logs: &RuntimeLogStore,
    mut interaction: Interaction,
    db: &Database,
    run_id: Option<&str>,
) -> Result<()> {
    if let Some(ref mut frames) = interaction.frames {
        frames.truncate(32);
    }
    interaction.skill = interaction
        .skill
        .as_deref()
        .map(|s| records::name(s).to_owned());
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
            "skill_catalog_tokens",
            "mcp_instruction_tokens",
            "tool_catalog_tokens",
            "mcp_schema_tokens",
            "skill_schema_tokens",
            "mcp_interaction_tokens",
            "skill_interaction_tokens",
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
        if let Some(code) = exchange.provider_code.as_deref() {
            event["provider_code"] = json!(records::name(code));
        }
        metrics(
            event,
            &details,
            &["http_status", "duration_ms", "retry_after_ms"],
        );
        for key in ["stage", "request", "response", "wire"] {
            if details[key].is_null() {
                continue;
            }
            event[key] = details[key].clone();
        }
        event["partial"] = json!(
            exchange.request.input_count != exchange.request.input.len()
                || exchange.response.output_count != exchange.response.output.len()
        );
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

fn measurements(event: &mut Value, kind: &str, data: &Value) {
    metrics(
        event,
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
    if let Some(tool @ ("command_execution" | "file_read" | "file_change" | "search" | "tool")) =
        data["tool_kind"].as_str()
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
            if let Ok(ui) = Interaction::deserialize(data) {
                event
                    .as_object_mut()
                    .unwrap()
                    .extend(json!(ui).as_object().unwrap().clone());
            }
        }
        "responses_attempt_receipt" | "model_attempt_receipt" => attempt(event, &data["receipt"]),
        "run_cancelled" => event["error"] = json!("cancelled"),
        "run_failed" | "model_attempt_reset" => {
            if let Some(reason) = data["reason"].as_str() {
                let failure = classify_model_error(&CoreError::other(reason));
                if failure != ModelFailureKind::Unknown {
                    event["error"] = json!(error_code(json!(failure).as_str().unwrap_or_default()));
                }
            }
        }
        _ => {}
    }
}

const MAX_REPORT: usize = 12 * 1024 * 1024;

pub fn preview(
    db: &Database,
    logs: &RuntimeLogStore,
    session: &str,
    ids: &[String],
    version: &str,
    conversation: &[crate::dto::ConversationMessageDto],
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
        let mut calls = Calls::default();
        let mut events = Vec::new();
        let mut before = None;
        loop {
            let rows = logs.diagnostic_events(session, id, before, 32)?;
            if rows.is_empty() {
                break;
            }
            before = rows.last().map(|r| r.id);
            for row in rows {
                let mut e = project(&mut calls, &row.event, &row.data);
                e["at_ms"] = json!(row.ts_ms);
                e["source"] = json!("runtime");
                e["level"] = json!(records::name(&row.level));
                e["category"] = json!(records::name(&row.category));
                if let Some(ref key) = row.correlation_id {
                    e["correlation"] = json!(calls.number(key));
                }
                events.push(e);
            }
            if events.len() > 100_000 {
                return Err(CoreError::invalid("diagnostic_too_large"));
            }
        }
        events.reverse();
        let log_count = events.len();
        let mut cursor = None;
        loop {
            use deepagent_persistence::bounded_read::{HistoryReadBudget, MAX_HISTORY_BYTES};
            let page = store.events_page(
                id,
                None,
                cursor.as_ref(),
                HistoryReadBudget {
                    max_rows: 128,
                    max_bytes: MAX_HISTORY_BYTES,
                    snapshot: None,
                },
            )?;
            for row in page.rows {
                cursor = Some(row.cursor);
                let r = row.value;
                let mut e = project(&mut calls, &r.event_type, &r.data);
                e["source"] = json!("ledger");
                e["sequence"] = json!(r.sequence);
                e["at_ms"] = json!(r.timestamp);
                e["phase"] = json!(records::name(&r.phase));
                e["state"] = json!(records::name(&r.status));
                events.push(e);
            }
            if !page.has_more {
                break;
            }
            if events.len() > 100_000 {
                return Err(CoreError::invalid("diagnostic_too_large"));
            }
        }
        let ledger_count = events.len() - log_count;
        let control = deepagent_persistence::run_control::RunControlStore::new(db);
        for a in control.list_actions(id)? {
            let mut e = json!({"source":"action","event":"tool_action","at_ms":a.created_at,
                "call":calls.number(&a.call_id),"tool":records::name(&a.tool_name),"state":a.state.label(),
                "risk":records::name(&a.risk),"attempt":a.attempt,"sequence":a.sequence,
                "started_at":a.started_at,"finished_at":a.finished_at,"has_result":a.result_ref.is_some()});
            if let Some(reason) = a.blocked_reason {
                e["causes"] = json!([records::cause(&reason)]);
            }
            if let Some(approval) = a.approval_id {
                e["approval"] = json!(calls.number(&approval));
            }
            events.push(e);
        }
        for a in control.list_approvals(id)? {
            events.push(json!({"source":"approval","event":"approval","at_ms":a.created_at,
                "approval":calls.number(&a.approval_id),"causes":a.reason.as_deref().map(records::cause).into_iter().collect::<Vec<_>>(),
                "call":calls.number(&a.call_id),"state":a.state.label(),"scope":records::name(&a.scope),
                "risk":records::name(&a.risk),"decided_at":a.decided_at,"expires_at":a.expires_at}));
        }
        if events.len() > 100_000 {
            return Err(CoreError::invalid("diagnostic_too_large"));
        }
        events.sort_by_key(|e| e["at_ms"].as_i64());
        let start = events
            .first()
            .and_then(|e| e["at_ms"].as_i64())
            .unwrap_or(run.created_at);
        for (i, e) in events.iter_mut().enumerate() {
            e["index"] = json!(i + 1);
            e["ms"] = json!(e["at_ms"]
                .as_i64()
                .unwrap_or(start)
                .saturating_sub(start)
                .max(0));
        }
        let messages = records::messages(conversation, id, &mut calls);
        let number = conversation
            .iter()
            .filter(|m| m.role == "user" && m.turn.is_some())
            .position(|m| m.turn.as_ref().is_some_and(|t| t.id == *id))
            .map(|i| i + 1);
        let missing = events.iter().any(|e| e["partial"] == true);
        let mut gaps = Vec::new();
        if log_count == 0 {
            gaps.push("runtime_logs");
        }
        if ledger_count == 0 {
            gaps.push("run_events");
        }
        if messages.is_empty() {
            gaps.push("conversation");
        }
        if events.iter().any(|e| {
            matches!(
                e["event"].as_str(),
                Some("model_request_started" | "responses_request_started")
            )
        }) && !events.iter().any(|e| e["wire"].is_object())
        {
            gaps.push("wire_request");
        }
        if missing {
            gaps.push("exchange_items");
        }
        let mut turn = json!({"number":number,"run":selected.len()+1,"started_at":run.created_at,"finished_at":run.finished_at,
            "log_count":log_count,"ledger_count":ledger_count,"messages":messages,"events":events,"truncated":missing,"missing":gaps});
        let status = run.terminal_kind.as_deref().filter(|status| {
            matches!(
                *status,
                "succeeded"
                    | "failed"
                    | "cancelled"
                    | "interrupted"
                    | "budget_exceeded"
                    | "max_turns"
                    | "blocked"
                    | "context_exhausted"
            )
        });
        turn["status"] = json!(status.unwrap_or("unknown"));
        selected.push(turn);
    }
    let report = json!({"schema_version":3,"app_version":version,"os":std::env::consts::OS,"arch":std::env::consts::ARCH,"turns":selected});
    let text = serde_json::to_string(&report).map_err(|_| CoreError::invalid("invalid report"))?;
    if text.len() > MAX_REPORT {
        return Err(CoreError::invalid("diagnostic_too_large"));
    }
    Ok(text)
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
            target: None,
            frames: None,
            skill: None,
        };
        record_interaction(&logs, ui.clone(), &db, None).unwrap();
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
        let report = preview(&db, &logs, "s", &["r".into()], "0.0.8", &[]).unwrap();
        let turn = serde_json::from_str::<Value>(&report).unwrap()["turns"][0].clone();
        let events: Vec<_> = turn["events"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["source"] == "runtime")
            .collect();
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
            for n in 0..270 {
                let kind = if n == 269 {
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
        let report = preview(&db, &logs, "s", &ids, "0.0.8", &[]).unwrap();
        assert!(report.len() > 256 * 1024);
        let data: Value = serde_json::from_str(&report).unwrap();
        assert_eq!(data["turns"].as_array().unwrap().len(), 5);
        let mut retained = 0;
        for turn in data["turns"].as_array().unwrap() {
            assert_eq!(turn["truncated"], true);
            let events = turn["events"].as_array().unwrap();
            assert_eq!(turn["log_count"], 270);
            retained += turn["log_count"].as_u64().unwrap();
            assert_eq!(events.last().unwrap()["event"], "run_failed");
        }
        assert_eq!(retained, 5 * 270);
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
        let report = preview(&db, &logs, "session-a", &ids, "0.0.8", &[]).unwrap();
        for text in ["private", "session-a", "run-a", "prompt", "authorization"] {
            assert!(!report.contains(text));
        }
        let value: Value = serde_json::from_str(&report).unwrap();
        let events: Vec<_> = value["turns"][0]["events"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["source"] == "runtime")
            .collect();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0]["retry"], 2);
        assert_eq!(events[0]["error"], "other");
        assert!(preview(&db, &logs, "session-b", &ids, "1", &[]).is_err());
        for n in [0, 2, 6] {
            assert!(preview(
                &db,
                &logs,
                "session-a",
                &vec!["run-a".to_owned(); n],
                "1",
                &[]
            )
            .is_err());
        }
        assert!(preview(&db, &logs, "session-a", &["missing".into()], "1", &[]).is_err());
    }
}
