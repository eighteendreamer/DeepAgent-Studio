//! Content-free projections shared by the transcript, run ledger and local log.
use super::*;
use crate::dto::{ConversationMessageDto, ConversationPartDto};
pub(super) use deepagent_models::sdk::diagnostic_identifier as name;

#[derive(Default)]
pub(super) struct Calls(HashMap<String, usize>);
impl Calls {
    pub(super) fn number(&mut self, id: &str) -> usize {
        let next = self.0.len() + 1;
        *self.0.entry(id.to_owned()).or_insert(next)
    }
}

// Tool values can contain complete files, credentials and replies. Only known
// argument/result names and structural measurements are safe to export.
fn shape(v: &Value) -> Value {
    let mut fields = vec![];
    if let Some(map) = v.as_object() {
        for (key, value) in map {
            let field = match key.as_str() {
                "id" | "name" | "args" | "arguments" | "command" | "cmd" | "script" | "path"
                | "file_path" | "workdir" | "cwd" | "pattern" | "query" | "url" | "input"
                | "output" | "content" | "patch" | "old_string" | "new_string" | "text"
                | "body" | "timeout" | "timeout_ms" | "stdout" | "stderr" | "exit_code"
                | "exitCode" | "status" | "code" | "error" | "message" | "result" | "results"
                | "data" | "files" | "matches" | "success" | "ok" | "count" | "duration_ms"
                | "lines" | "offset" | "limit" | "tool" | "server" | "resources" | "items"
                | "truncated" | "timed_out" => key,
                _ => "other",
            };
            fields.push(json!({"field":field,"kind":kind(value),"size":size(value)}));
        }
    }
    json!({"kind":kind(v),"size":size(v),"fields":fields})
}
fn kind(v: &Value) -> &'static str {
    match v {
        Value::Null => "null",
        Value::String(_) => "string",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::Array(_) => "array",
        Value::Object(_) => "object",
    }
}
fn size(v: &Value) -> usize {
    match v {
        Value::String(s) => s.len(),
        Value::Array(a) => a.len(),
        Value::Object(m) => m.len(),
        _ => 0,
    }
}

pub(super) fn cause(reason: &str) -> &'static str {
    let lower = reason.to_ascii_lowercase();
    for (needle, label) in [
        ("permission denied", "permission_denied"),
        ("access is denied", "permission_denied"),
        ("not found", "not_found"),
        ("no such file", "not_found"),
        ("connection refused", "connection_refused"),
        ("connection reset", "connection_reset"),
        ("timed out", "timeout"),
        ("deadline", "deadline"),
        ("certificate", "tls_certificate"),
        ("dns", "dns"),
        ("invalid json", "invalid_json"),
        ("decode", "decode"),
        ("sandbox", "sandbox"),
        ("approval", "approval"),
        ("denied", "denied"),
        ("blocked", "blocked"),
        ("cancel", "cancelled"),
        ("invalid", "invalid_input"),
    ] {
        if lower.contains(needle) {
            return label;
        }
    }
    "unclassified"
}

pub(super) fn project(calls: &mut Calls, event: &str, d: &Value) -> Value {
    let mut e = json!({"event":name(event)});
    measurements(&mut e, event, d);
    metrics(
        &mut e,
        d,
        &[
            "sequence_number",
            "sequence_gap",
            "delta_chars",
            "bytes",
            "chunks",
            "chars",
            "argument_chars",
            "exit_code",
            "prompt_len",
            "raw_prompt_len",
            "effective_prompt_len",
            "history_messages",
            "omitted_native_items",
            "prior_events",
            "toolCount",
            "registered_tools",
            "visible_tools",
            "deferred_tools",
            "tokens_before",
            "tokens_after",
            "latency_ms",
            "count",
            "startup_attempt",
            "model_bind_us",
            "preflight_tool_count",
        ],
    );
    for key in [
        "ok",
        "complete",
        "needs_approval",
        "modified",
        "continued",
        "preflight_abort",
        "initial_plan_mode",
        "project_permissions_trusted",
        "has_hooks",
        "has_permissions",
    ] {
        if let Some(flag) = d[key].as_bool() {
            e[key] = json!(flag);
        }
    }
    for key in [
        "model",
        "model_id",
        "provider_model",
        "event_type",
        "item_type",
        "tool_kind",
        "environment",
        "sandbox_mode",
        "sandbox_backend",
        "approval_policy",
        "fs_access",
        "local_execution_mode",
        "effective_env_mode",
        "session_mode",
        "input_kind",
        "env_mode",
        "purpose",
        "outcome",
        "component",
        "origin",
        "degradation_code",
    ] {
        if let Some(s) = d[key].as_str() {
            e[key] = json!(name(s));
        }
    }
    if let Some(s) = d["phase"].as_str() {
        e["operation"] = json!(name(s));
    }
    if let Some(index) = d["index"].as_u64() {
        e["item_index"] = json!(index);
    }
    if event == "mcp_lifecycle" {
        for key in ["server_id", "status", "transport"] {
            if let Some(s) = d[key].as_str() {
                e[key] = json!(name(s));
            }
        }
    }
    if event == "responses_sampling_resolved" || event == "model_sampling_resolved" {
        let sampling = &d["sampling"];
        for key in [
            "wire_top_p",
            "effective_top_p",
            "configured_top_p",
            "temperature",
            "top_logprobs",
        ] {
            if let Some(n) = sampling[key].as_number() {
                e[key] = json!(n.to_string());
            }
        }
        for key in ["thinking_enabled", "tools_enabled"] {
            if let Some(b) = sampling[key].as_bool() {
                e[key] = json!(b);
            }
        }
    }
    if matches!(event, "hook_started" | "hook_completed") {
        if let Some(hook) = d["event"].as_str() {
            e["hook"] = json!(name(hook));
        }
        if let Some(id) = d["id"].as_str() {
            e["call"] = json!(calls.number(id));
        }
    }
    for (key, field) in [("stdout", "stdout_bytes"), ("stderr", "stderr_bytes")] {
        if let Some(s) = d["output"][key].as_str().or_else(|| d[key].as_str()) {
            e[field] = json!(s.len());
        }
    }
    if let Some(s) = d["call_id"].as_str() {
        e["call"] = json!(calls.number(s));
    }
    if let Some(s) = d["response_id"].as_str() {
        e["response_ref"] = json!(calls.number(s));
    }
    if let Some(s) = d["item_id"].as_str() {
        e["item_ref"] = json!(calls.number(s));
    }
    if let Some(s) = d["text"].as_str() {
        e["bytes"] = json!(s.len());
    }
    if let Some(n) = d["exit_code"].as_i64() {
        e["exit_code"] = json!(n);
    }
    if let Some(map) = d["phases_us"].as_object() {
        e["phases_us"] = json!(map
            .iter()
            .filter_map(|(k, v)| Some(json!({"phase":name(k),"us":v.as_u64()?})))
            .collect::<Vec<_>>());
    }
    if event == "capability.snapshot" {
        let c = &d["context"];
        for key in [
            "sandboxMode",
            "sandboxBackend",
            "permissionProfile",
            "toolSearchMode",
        ] {
            if let Some(s) = c[key].as_str() {
                e[key] = json!(name(s));
            }
        }
        e["capabilities"]=json!(d["tools"].as_array().into_iter().flatten().map(|tool|json!({
            "name":name(tool["name"].as_str().unwrap_or_default()),"risk":tool["risk"].as_str().map(name),
            "visible":tool["initiallyVisible"].as_bool(),"granted":tool["grantedByRegistry"].as_bool()
        })).collect::<Vec<_>>());
    }
    if event.starts_with("tool_")
        || matches!(
            event,
            "model_tool_progress" | "mcp_lifecycle" | "transcript_tool"
        )
    {
        if let Some(tool) = d["name"].as_str() {
            e["tool"] = json!(name(tool));
        }
        let args = &d["arguments"];
        let out = &d["output"];
        if !args.is_null() {
            e["arguments"] = shape(args);
        }
        if !out.is_null() {
            e["result"] = shape(out);
            for key in ["exit_code", "exitCode", "code"] {
                if let Some(code) = out[key].as_i64() {
                    e["exit_code"] = json!(code);
                    break;
                }
            }
            for key in ["timed_out", "truncated", "success"] {
                if let Some(b) = out[key].as_bool() {
                    e[key] = json!(b);
                }
            }
            metrics(&mut e, out, &["count", "lines", "duration_ms"]);
        }
        if d["name"] == "skill" {
            if let Some(id) = args["id"].as_str().or_else(|| out["id"].as_str()) {
                e["skill"] = json!(name(id));
            }
        }
        if d["ok"] == false {
            e["error"] = json!("tool_failed");
        }
        if event == "tool_blocked" {
            e["error"] = json!(if d["needs_approval"] == true {
                "approval_required"
            } else {
                "tool_blocked"
            });
        }
    }
    if matches!(event, "responses_attempt_receipt" | "model_attempt_receipt")
        && e["request"].is_null()
    {
        e["partial"] = json!(true);
    }
    if let Some(reason) = d["reason"]
        .as_str()
        .or_else(|| d["output"]["error"].as_str())
        .or_else(|| d["output"]["stderr"].as_str())
        .or_else(|| (d["ok"] == false).then(|| d["output"].as_str()).flatten())
    {
        if !reason.is_empty() {
            e["causes"] = json!(reason
                .split("Caused by:")
                .take(16)
                .map(cause)
                .collect::<Vec<_>>());
        }
    }
    e
}

pub(super) fn messages(all: &[ConversationMessageDto], run: &str, calls: &mut Calls) -> Vec<Value> {
    use ConversationPartDto::*;
    all.iter().filter(|m|m.turn.as_ref().is_some_and(|t|t.id==run)).map(|m|{
        let mut parts=Vec::new();
        for part in &m.parts {
            parts.push(match part {
                Text{text}=>json!({"kind":"text","bytes":text.len()}),
                Reasoning{text}=>json!({"kind":"reasoning","bytes":text.len()}),
                CompactBoundary{tokens_before,tokens_after,..}=>json!({"kind":"compaction","tokens_before":tokens_before,"tokens_after":tokens_after}),
                Memories{count,latency_ms,..}=>json!({"kind":"memories","count":count,"latency_ms":latency_ms}),
                Tool{call_id,name:tool,args,status,duration_ms,output,images,..}=>{
                    let mut card=project(calls,"transcript_tool",&json!({"name":tool,"call_id":call_id,"arguments":serde_json::from_str::<Value>(args).ok(),"output":output,"duration_ms":duration_ms}));
                    card["kind"]=json!("tool");
                    card["state"]=json!(name(status));
                    card["images"]=json!(images.len());
                    card
                }
            });
        }
        if parts.is_empty() && !m.content.is_empty(){parts.push(json!({"kind":"text","bytes":m.content.len()}));}
        json!({"role":name(&m.role),"bytes":m.content.len(),"parts":parts,
            "attachments":m.attachments.iter().map(|a|json!({"kind":name(&a.kind),"bytes":a.size_bytes})).collect::<Vec<_>>()})
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn skill_and_command_results_share_call_references_without_payloads() {
        let mut calls = Calls::default();
        let start = project(
            &mut calls,
            "tool_started",
            &json!({"call_id":"private","name":"skill","arguments":{"id":"planning","args":"private"}}),
        );
        let end = project(
            &mut calls,
            "tool_completed",
            &json!({"call_id":"private","name":"skill","ok":true,"output":{"id":"planning","body":"private"}}),
        );
        assert_eq!(start["skill"], "planning");
        assert_eq!(start["call"], end["call"]);
        let failed = project(
            &mut calls,
            "tool_completed",
            &json!({"name":"shell","ok":false,"output":{"exit_code":5,"stderr":"Permission denied: private"}}),
        );
        assert_eq!(failed["exit_code"], 5);
        assert_eq!(failed["stderr_bytes"], 26);
        assert_eq!(failed["causes"][0], "permission_denied");
        assert!(!json!([start, end, failed]).to_string().contains("private"));
    }
}
