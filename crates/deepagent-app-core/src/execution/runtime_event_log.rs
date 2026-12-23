use std::sync::Arc;

use deepagent_persistence::runtime_log_store::{NewRuntimeLogEntry, RuntimeLogStore};
use deepagent_runtime::RuntimeEvent;

pub(crate) fn append_runtime_log(
    logs: &Option<Arc<RuntimeLogStore>>,
    mut entry: NewRuntimeLogEntry,
) {
    let Some(logs) = logs else {
        return;
    };
    entry.data = redact_runtime_log_value(entry.data);
    entry.message = entry
        .message
        .take()
        .map(|message| redact_runtime_log_text(&message));
    if let Err(err) = logs.append(entry) {
        tracing::warn!(error = %err, "failed to append runtime diagnostic log");
    }
}

pub(crate) fn append_run_preparation_phase(
    logs: &Option<Arc<RuntimeLogStore>>,
    run_id: &str,
    session_id: &str,
    phase: &str,
    started_at: std::time::Instant,
) {
    let elapsed_ms = u64::try_from(started_at.elapsed().as_millis()).unwrap_or(u64::MAX);
    append_run_preparation_diagnostic(
        logs,
        run_id,
        session_id,
        "deepagent-app-core::run_assembler",
        phase,
        Some(elapsed_ms),
    );
}

pub(crate) fn append_run_preparation_diagnostic(
    logs: &Option<Arc<RuntimeLogStore>>,
    run_id: &str,
    session_id: &str,
    source: &str,
    phase: &str,
    elapsed_ms: Option<u64>,
) {
    let mut data = serde_json::json!({ "phase": phase });
    if let Some(elapsed_ms) = elapsed_ms {
        data["elapsed_ms"] = serde_json::json!(elapsed_ms);
    }
    append_runtime_log(
        logs,
        NewRuntimeLogEntry::info("performance", "run_preparation_phase")
            .with_run_id(run_id)
            .with_session_id(session_id)
            .with_source(source)
            .with_data(data),
    );
}

pub(crate) fn run_preparation_observer(
    logs: Option<Arc<RuntimeLogStore>>,
    run_id: String,
    session_id: String,
    source: &'static str,
) -> Arc<dyn Fn(&'static str, Option<u64>) + Send + Sync> {
    Arc::new(move |phase, elapsed_ms| {
        append_run_preparation_diagnostic(&logs, &run_id, &session_id, source, phase, elapsed_ms);
    })
}

pub(crate) fn spawn_runtime_event_pump<F>(
    mut rx: tokio::sync::mpsc::UnboundedReceiver<RuntimeEvent>,
    logs: Option<Arc<RuntimeLogStore>>,
    run_id: String,
    session_id: String,
    on_event: F,
) -> tokio::task::JoinHandle<()>
where
    F: Fn(RuntimeEvent) + Send + 'static,
{
    tokio::spawn(async move {
        let mut delta_buffer = RuntimeLogDeltaBuffer::default();
        while let Some(ev) = rx.recv().await {
            match &ev {
                RuntimeEvent::ContentDelta { text } => {
                    delta_buffer.push(&logs, &run_id, &session_id, "content_delta", text)
                }
                RuntimeEvent::ReasoningDelta { text } => {
                    delta_buffer.push(&logs, &run_id, &session_id, "reasoning_delta", text)
                }
                // ModelAgent emits this sanitized metadata immediately before
                // the matching semantic delta. Keep forwarding it live, but
                // do not duplicate one diagnostic row per token or use it to
                // force-flush the 16 KiB delta metrics buffer.
                RuntimeEvent::ResponsesStreamEvent {
                    delta_chars: Some(_),
                    sequence_gap: None,
                    ..
                } => {}
                _ => {
                    delta_buffer.flush(&logs, &run_id, &session_id);
                    append_runtime_log(&logs, runtime_event_log_entry(&run_id, &session_id, &ev));
                }
            }
            on_event(ev);
        }
        delta_buffer.flush(&logs, &run_id, &session_id);
    })
}

pub(crate) fn redact_runtime_log_value(value: serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::Object(map) => serde_json::Value::Object(
            map.into_iter()
                .map(|(key, value)| {
                    let redacted = if key == "client_metadata"
                        || key == "file_draft"
                        || is_secret_log_key(&key)
                    {
                        serde_json::Value::String("<redacted>".into())
                    } else if is_prompt_log_key(&key) {
                        redact_text_payload(value)
                    } else {
                        redact_runtime_log_value(value)
                    };
                    (key, redacted)
                })
                .collect(),
        ),
        serde_json::Value::Array(items) => {
            serde_json::Value::Array(items.into_iter().map(redact_runtime_log_value).collect())
        }
        serde_json::Value::String(text) => serde_json::Value::String(scrub_secret_literals(&text)),
        other => other,
    }
}

fn is_secret_log_key(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    key.contains("api_key")
        || key.contains("apikey")
        || key.contains("authorization")
        || key.contains("password")
        || key.contains("secret")
        || key == "token"
        || key.ends_with("_token")
}

fn is_prompt_log_key(key: &str) -> bool {
    matches!(
        key.to_ascii_lowercase().as_str(),
        "prompt"
            | "raw_prompt"
            | "effective_prompt"
            | "final_user_prompt"
            | "system_prompt"
            | "content"
            | "text"
            | "reasoning"
            | "reasoning_text"
    )
}

fn redact_text_payload(value: serde_json::Value) -> serde_json::Value {
    match value {
        serde_json::Value::String(text) => serde_json::json!({
            "redacted": true,
            "chars": text.chars().count(),
        }),
        other => redact_runtime_log_value(other),
    }
}

fn scrub_secret_literals(input: &str) -> String {
    let mut out = Vec::new();
    let mut redact_next = false;
    for token in input.split_whitespace() {
        if redact_next {
            out.push("<redacted>");
            redact_next = token.eq_ignore_ascii_case("bearer");
            continue;
        }
        let lower = token.to_ascii_lowercase();
        if lower == "bearer" || lower == "authorization:" {
            out.push(token);
            redact_next = true;
            continue;
        }
        if token.starts_with("sk-")
            || lower.contains("api_key=")
            || lower.contains("apikey=")
            || lower.contains("password=")
            || lower.contains("secret=")
        {
            out.push("<redacted>");
        } else {
            out.push(token);
        }
    }
    let scrubbed = out.join(" ");
    if scrubbed.chars().count() > 2_000 {
        format!(
            "{}...[truncated, chars={}]",
            scrubbed.chars().take(2_000).collect::<String>(),
            scrubbed.chars().count()
        )
    } else {
        scrubbed
    }
}

fn redact_runtime_log_text(input: &str) -> String {
    scrub_secret_literals(input)
}

fn runtime_event_log_entry(
    run_id: &str,
    session_id: &str,
    event: &RuntimeEvent,
) -> NewRuntimeLogEntry {
    let category = runtime_event_category(event);
    let level = runtime_event_level(event).to_string();
    let mut entry = NewRuntimeLogEntry::info(category, responses_diagnostic_event(event))
        .with_run_id(run_id)
        .with_session_id(session_id)
        .with_source("deepagent-runtime")
        .with_message(runtime_event_message(event))
        .with_data(serde_json::to_value(event).unwrap_or_else(|err| {
            serde_json::json!({
                "serialization_error": err.to_string(),
                "event": event.label(),
            })
        }));
    entry.level = level;
    if let Some(task_id) = runtime_event_task_id(event) {
        entry = entry.with_task_id(task_id);
    }
    if let Some(correlation_id) = runtime_event_correlation_id(event) {
        entry = entry.with_correlation_id(correlation_id);
    }
    entry
}

fn responses_diagnostic_event(event: &RuntimeEvent) -> &str {
    match event {
        RuntimeEvent::ModelRequestStarted { .. } => "responses_request_started",
        RuntimeEvent::ModelSamplingResolved { .. } => "responses_sampling_resolved",
        RuntimeEvent::ModelRequestCompleted { .. } => "responses_completed",
        RuntimeEvent::ModelAttemptReceipt { .. } => "responses_attempt_receipt",
        RuntimeEvent::Usage { .. } => "responses_usage_received",
        RuntimeEvent::ResponsesStreamEvent {
            event_type,
            item_type,
            ..
        } => match event_type.as_str() {
            "response.output_item.added" => "responses_output_item_added",
            "response.function_call_arguments.done" | "response.custom_tool_call_input.done" => {
                "responses_function_call_completed"
            }
            "response.output_item.done"
                if matches!(
                    item_type.as_deref(),
                    Some("function_call" | "custom_tool_call")
                ) =>
            {
                "responses_function_call_completed"
            }
            "response.completed" => "responses_completed",
            "response.incomplete" => "responses_incomplete",
            "response.failed" => "responses_failed",
            _ => "responses_stream_event",
        },
        _ => event.label(),
    }
}

#[derive(Default)]
struct RuntimeLogDeltaBuffer {
    event: Option<&'static str>,
    bytes: usize,
    chunks: usize,
}

const RUNTIME_LOG_DELTA_BATCH_BYTES: usize = 16 * 1024;

impl RuntimeLogDeltaBuffer {
    fn push(
        &mut self,
        logs: &Option<Arc<RuntimeLogStore>>,
        run_id: &str,
        session_id: &str,
        event: &'static str,
        text: &str,
    ) {
        if self.event.is_some_and(|current| current != event)
            || self.bytes >= RUNTIME_LOG_DELTA_BATCH_BYTES
        {
            self.flush(logs, run_id, session_id);
        }
        self.event = Some(event);
        self.bytes += text.len();
        self.chunks += 1;
    }

    fn flush(&mut self, logs: &Option<Arc<RuntimeLogStore>>, run_id: &str, session_id: &str) {
        if self.bytes == 0 {
            return;
        }
        let event = self.event.unwrap_or("content_delta");
        let bytes = std::mem::replace(&mut self.bytes, 0);
        let chunks = std::mem::replace(&mut self.chunks, 0);
        self.event = None;
        append_runtime_log(
            logs,
            NewRuntimeLogEntry::info("model", format!("{event}_batch"))
                .with_run_id(run_id)
                .with_session_id(session_id)
                .with_source("deepagent-runtime")
                .with_message(format!("batched {chunks} {event} chunk(s)"))
                .with_data(serde_json::json!({
                    "event": event,
                    "chunks": chunks,
                    "bytes": bytes,
                })),
        );
    }
}

fn runtime_event_category(event: &RuntimeEvent) -> &'static str {
    match event {
        RuntimeEvent::ModelRequestStarted { .. }
        | RuntimeEvent::ModelSamplingResolved { .. }
        | RuntimeEvent::ModelFirstToken { .. }
        | RuntimeEvent::ModelToolProgress { .. }
        | RuntimeEvent::ModelRequestCompleted { .. }
        | RuntimeEvent::ModelAttemptReceipt { .. }
        | RuntimeEvent::ModelAttemptReset { .. }
        | RuntimeEvent::ReasoningDelta { .. }
        | RuntimeEvent::ContentDelta { .. }
        | RuntimeEvent::ResponsesStreamEvent { .. }
        | RuntimeEvent::ResponsesWebSearchCall { .. }
        | RuntimeEvent::Usage { .. }
        | RuntimeEvent::CostRecorded { .. } => "model",
        RuntimeEvent::McpLifecycle { .. } => "mcp",
        RuntimeEvent::ToolStarted { .. }
        | RuntimeEvent::ToolCompleted { .. }
        | RuntimeEvent::ToolBlocked { .. } => "tool",
        RuntimeEvent::HookStarted { .. } | RuntimeEvent::HookCompleted { .. } => "hook",
        RuntimeEvent::SubagentStarted { .. }
        | RuntimeEvent::SubagentCompleted { .. }
        | RuntimeEvent::SubagentCancelled { .. }
        | RuntimeEvent::SubagentNotification { .. }
        | RuntimeEvent::WorktreeCreated { .. }
        | RuntimeEvent::WorktreeRemoved { .. } => "subagent",
        RuntimeEvent::RunCancelled { .. } => "cancel",
        RuntimeEvent::WorkflowNode { .. } => "workflow",
        RuntimeEvent::RunStarted { .. }
        | RuntimeEvent::SessionRegistered { .. }
        | RuntimeEvent::TurnStarted { .. }
        | RuntimeEvent::RunCompleted { .. }
        | RuntimeEvent::RunAwaitingApproval { .. }
        | RuntimeEvent::RunFailed { .. } => "runtime",
        RuntimeEvent::Verification { .. }
        | RuntimeEvent::VerificationStarted { .. }
        | RuntimeEvent::CompletionEvidence { .. } => "verification",
        RuntimeEvent::ContextUsage { .. }
        | RuntimeEvent::ContextCompacted { .. }
        | RuntimeEvent::RelevantMemoriesInjected { .. }
        | RuntimeEvent::StallNudgeInjected { .. } => "context",
    }
}

fn runtime_event_level(event: &RuntimeEvent) -> &'static str {
    match event {
        RuntimeEvent::ResponsesStreamEvent {
            sequence_gap: Some(_),
            ..
        } => "warn",
        RuntimeEvent::RunFailed { .. } => "error",
        RuntimeEvent::ToolCompleted { ok, .. } if !ok => "warn",
        RuntimeEvent::ToolBlocked { needs_approval, .. } => {
            if *needs_approval {
                "info"
            } else {
                "warn"
            }
        }
        RuntimeEvent::HookCompleted { outcome, .. }
            if outcome == "blocked" || outcome == "error" =>
        {
            "warn"
        }
        RuntimeEvent::RunAwaitingApproval { .. } => "info",
        RuntimeEvent::RunCancelled { .. } => "warn",
        RuntimeEvent::SubagentCompleted { state, .. } if state == "failed" => "error",
        RuntimeEvent::SubagentCancelled { .. } => "warn",
        RuntimeEvent::WorkflowNode { event } => match event.status {
            deepagent_runtime::workflow::NodeExecutionStatus::Failed => "error",
            deepagent_runtime::workflow::NodeExecutionStatus::Cancelled
            | deepagent_runtime::workflow::NodeExecutionStatus::Skipped => "warn",
            _ => "info",
        },
        _ => "info",
    }
}

fn runtime_event_task_id(event: &RuntimeEvent) -> Option<String> {
    match event {
        RuntimeEvent::RunStarted { task_id } => Some(task_id.clone()),
        _ => None,
    }
}

fn runtime_event_correlation_id(event: &RuntimeEvent) -> Option<String> {
    match event {
        RuntimeEvent::ResponsesStreamEvent { response_id, .. } => response_id.clone(),
        RuntimeEvent::ToolStarted { call_id, .. } | RuntimeEvent::ToolCompleted { call_id, .. } => {
            Some(call_id.clone())
        }
        RuntimeEvent::HookStarted { id, .. } | RuntimeEvent::HookCompleted { id, .. } => {
            Some(id.clone())
        }
        RuntimeEvent::SubagentStarted { id, .. }
        | RuntimeEvent::SubagentCompleted { id, .. }
        | RuntimeEvent::SubagentCancelled { id, .. }
        | RuntimeEvent::SubagentNotification { id, .. } => Some(id.clone()),
        RuntimeEvent::WorktreeCreated { subagent_id, .. }
        | RuntimeEvent::WorktreeRemoved { subagent_id, .. } => Some(subagent_id.clone()),
        RuntimeEvent::WorkflowNode { event } => Some(event.node_id.clone()),
        _ => None,
    }
}

fn runtime_event_message(event: &RuntimeEvent) -> String {
    match event {
        RuntimeEvent::RunStarted { task_id } => format!("run started for task {task_id}"),
        RuntimeEvent::SessionRegistered { session_id, .. } => {
            format!("session registered {session_id}")
        }
        RuntimeEvent::TurnStarted { step } => format!("turn {step} started"),
        RuntimeEvent::ModelRequestStarted {
            step,
            model,
            message_count,
            tool_count,
            ..
        } => format!(
            "model request started step={step} model={model} messages={message_count} tools={tool_count}"
        ),
        RuntimeEvent::ModelSamplingResolved { step, attempt, model, sampling } => format!(
            "sampling resolved step={step} attempt={attempt} model={model} protocol={:?} temperature={:?} top_p configured={:?} effective={:?} reason={:?}",
            sampling.protocol, sampling.temperature, sampling.configured_top_p, sampling.effective_top_p, sampling.reason,
        ),
        RuntimeEvent::ModelFirstToken {
            step,
            kind,
            elapsed_ms,
        } => format!("first {kind} token at step {step} after {elapsed_ms}ms"),
        RuntimeEvent::ModelRequestCompleted { step, elapsed_ms } => {
            format!("model request completed step={step} elapsed={elapsed_ms}ms")
        }
        RuntimeEvent::ModelAttemptReceipt { step, receipt } => format!(
            "model attempt receipt step={step} attempt={} request_bytes={} response_bytes={} first_byte_ms={} first_visible_token_ms={} stream_gap_max_ms={} error_kind={}",
            receipt.attempt,
            receipt.request_bytes,
            receipt.response_bytes,
            receipt.first_byte_ms.map_or_else(|| "none".into(), |v| v.to_string()),
            receipt
                .first_visible_token_ms
                .map_or_else(|| "none".into(), |v| v.to_string()),
            receipt
                .stream_gap_max_ms
                .map_or_else(|| "none".into(), |v| v.to_string()),
            receipt.error_kind.as_deref().unwrap_or("none"),
        ),
        RuntimeEvent::ModelToolProgress {step,index,name,argument_chars,complete,..} =>
            format!("tool arguments step={step} index={index} name={name} chars={argument_chars} complete={complete}"),
        RuntimeEvent::VerificationStarted {kind} => format!("verification started kind={kind}"),
        RuntimeEvent::ModelAttemptReset {
            step,
            attempt,
            retrying,
            max_attempts,
            reason,
        } => format!(
            "model stream reset step={step} attempt={attempt}/{max_attempts} retrying={retrying}: {reason}"
        ),
        RuntimeEvent::ReasoningDelta { text } => {
            format!("reasoning delta {} chars", text.chars().count())
        }
        RuntimeEvent::ContentDelta { text } => {
            format!("content delta {} chars", text.chars().count())
        }
        RuntimeEvent::ResponsesStreamEvent {
            event_type,
            response_id,
            provider_model,
            sequence_number,
            sequence_gap,
            item_id,
            item_type,
            delta_chars,
        } => format!(
            "responses stream event type={event_type} response_id={} provider_model={} item_id={} item_type={} delta_chars={} sequence_number={} sequence_gap={}",
            response_id.as_deref().unwrap_or("none"),
            provider_model.as_deref().unwrap_or("none"),
            item_id.as_deref().unwrap_or("none"),
            item_type.as_deref().unwrap_or("none"),
            delta_chars.map_or_else(|| "none".to_string(), |value| value.to_string()),
            sequence_number.map_or_else(|| "none".to_string(), |value| value.to_string()),
            sequence_gap.map_or_else(|| "none".to_string(), |value| value.to_string()),
        ),
        RuntimeEvent::ResponsesWebSearchCall {
            call_id,
            status,
            action_type,
            queries_count,
        } => format!(
            "native web search call={call_id} status={status} action_type={} queries_count={queries_count}",
            action_type.as_deref().unwrap_or("none"),
        ),
        RuntimeEvent::McpLifecycle {
            server_id,
            status,
            degradation_code,
            reason,
            tool_count,
            ..
        } => format!(
            "MCP server {server_id} status={status} tools={tool_count} code={} reason={}",
            degradation_code.as_deref().unwrap_or("none"),
            reason.as_deref().unwrap_or("none"),
        ),
        RuntimeEvent::ToolStarted { name, call_id, .. } => {
            format!("tool {name} started ({call_id})")
        }
        RuntimeEvent::ToolCompleted {
            name,
            call_id,
            ok,
            duration_ms,
            ..
        } => format!("tool {name} completed ok={ok} ({call_id}) in {duration_ms}ms"),
        RuntimeEvent::ToolBlocked {
            name,
            needs_approval,
            reason,
        } => format!("tool {name} blocked needs_approval={needs_approval}: {reason}"),
        RuntimeEvent::HookStarted {
            event, id, shell, ..
        } => {
            let shell = shell.as_deref().unwrap_or("auto");
            format!("hook {event} started shell={shell} ({id})")
        }
        RuntimeEvent::HookCompleted {
            event,
            id,
            shell,
            outcome,
            duration_ms,
            ..
        } => {
            let shell = shell.as_deref().unwrap_or("auto");
            format!("hook {event} completed shell={shell} outcome={outcome} ({id}) in {duration_ms}ms")
        }
        RuntimeEvent::SubagentStarted {
            id,
            agent_type,
            background,
            ..
        } => format!("sub-agent {id} started type={agent_type} background={background}"),
        RuntimeEvent::SubagentCompleted {
            id,
            state,
            duration_ms,
            ..
        } => format!("sub-agent {id} completed state={state} in {duration_ms}ms"),
        RuntimeEvent::SubagentCancelled {
            id, duration_ms, ..
        } => format!("sub-agent {id} cancelled in {duration_ms}ms"),
        RuntimeEvent::SubagentNotification { id, state, .. } => {
            format!("background sub-agent result ready id={id} state={state}")
        }
        RuntimeEvent::WorktreeCreated { subagent_id, path } => {
            format!("worktree created for {subagent_id}: {path}")
        }
        RuntimeEvent::WorktreeRemoved { subagent_id, path } => {
            format!("worktree removed for {subagent_id}: {path}")
        }
        RuntimeEvent::Verification { passed, detail } => {
            format!("verification passed={passed}: {detail}")
        }
        RuntimeEvent::CompletionEvidence { mutations } => {
            let changed = mutations
                .iter()
                .filter(|item| {
                    item.kind != deepagent_runtime::checkpoint::MutationKind::Unchanged
                })
                .count();
            format!(
                "completion evidence: {changed}/{} captured path(s) changed",
                mutations.len()
            )
        }
        RuntimeEvent::ContextUsage { .. } => "context usage snapshot".to_string(),
        RuntimeEvent::ContextCompacted {
            tokens_before,
            tokens_after,
            strategy,
            ..
        } => format!(
            "context compacted strategy={strategy} tokens={tokens_before}->{tokens_after}"
        ),
        RuntimeEvent::RelevantMemoriesInjected {
            count,
            latency_ms,
            ids,
        } => {
            let picked = if ids.is_empty() {
                String::from("-")
            } else {
                ids.join(",")
            };
            format!(
                "relevant memories injected count={count} latency_ms={latency_ms} ids={picked}"
            )
        }
        RuntimeEvent::StallNudgeInjected {
            step,
            category,
            confidence,
            ..
        } => format!("stall nudge injected step={step} category={category} confidence={confidence}"),
        RuntimeEvent::Usage { total_tokens, .. } => format!("usage total_tokens={total_tokens}"),
        RuntimeEvent::CostRecorded {
            model,
            cost_usd,
            origin,
            ..
        } => match cost_usd {
            Some(cost) => format!("cost recorded for {model} origin={origin:?}: US${cost:.6}"),
            None => format!("cost recorded for {model} origin={origin:?}: pricing unavailable"),
        },
        RuntimeEvent::WorkflowNode { event } => {
            let status = format!("{:?}", event.status).to_ascii_lowercase();
            let mut message = format!(
                "workflow node {} status={} attempt={} elapsed={}ms",
                event.node_id, status, event.attempt, event.elapsed_ms
            );
            if let Some(error) = &event.error {
                message.push_str(&format!(" error={error}"));
            }
            message
        }
        RuntimeEvent::RunCompleted { .. } => "run completed".to_string(),
        RuntimeEvent::RunAwaitingApproval { message } => {
            format!("run awaiting approval: {message}")
        }
        RuntimeEvent::RunFailed { reason } => format!("run failed: {reason}"),
        RuntimeEvent::RunCancelled { .. } => "run cancelled".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preparation_phase_logs_only_stage_and_monotonic_elapsed_time() {
        let logs = Arc::new(RuntimeLogStore::open_in_memory().unwrap());
        let started_at = std::time::Instant::now() - std::time::Duration::from_millis(5);

        append_run_preparation_phase(
            &Some(logs.clone()),
            "phase-run",
            "phase-session",
            "kernel_runtime_ready",
            started_at,
        );

        let entries = logs.recent(1).unwrap();
        let entry = &entries[0];
        assert_eq!(entry.category, "performance");
        assert_eq!(entry.event, "run_preparation_phase");
        assert_eq!(entry.run_id.as_deref(), Some("phase-run"));
        assert_eq!(entry.session_id.as_deref(), Some("phase-session"));
        assert_eq!(entry.data["phase"], "kernel_runtime_ready");
        assert!(entry.data["elapsed_ms"].as_u64().unwrap() >= 5);
        assert_eq!(entry.data.as_object().unwrap().len(), 2);
    }

    #[test]
    fn h138_client_metadata_is_not_duplicated_into_diagnostic_logs() {
        let logs = Arc::new(RuntimeLogStore::open_in_memory().unwrap());
        append_runtime_log(&Some(logs.clone()), NewRuntimeLogEntry::info("tool", "tool_completed")
            .with_data(serde_json::json!({"meta":{"path":"public-path", "client_metadata":{"mcp":{"_meta":{"detail":"h138-private-canary"}}}}})));
        let entries = logs.recent(1).unwrap();
        assert_eq!(entries[0].data["meta"]["path"], "public-path");
        assert_eq!(entries[0].data["meta"]["client_metadata"], "<redacted>");
        assert!(!entries[0].data.to_string().contains("h138-private-canary"));
    }

    #[tokio::test]
    async fn sequence_gap_delta_is_logged_without_changing_ordinary_delta_batching() {
        let logs = Arc::new(RuntimeLogStore::open_in_memory().unwrap());
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let forward = spawn_runtime_event_pump(
            rx,
            Some(logs.clone()),
            "sequence-run".into(),
            "sequence-session".into(),
            |_| {},
        );
        tx.send(RuntimeEvent::ResponsesStreamEvent {
            event_type: "response.output_text.delta".into(),
            sequence_number: Some(7),
            sequence_gap: Some(2),
            response_id: Some("synthetic-response".into()),
            provider_model: Some("synthetic-model".into()),
            item_id: None,
            item_type: None,
            delta_chars: Some(1),
        })
        .unwrap();
        tx.send(RuntimeEvent::ContentDelta { text: "x".into() })
            .unwrap();
        drop(tx);
        forward.await.unwrap();
        let entries = logs.recent(10).unwrap();
        let gap = entries
            .iter()
            .find(|entry| entry.event == "responses_stream_event")
            .unwrap();
        assert_eq!(gap.level, "warn");
        assert_eq!(gap.correlation_id.as_deref(), Some("synthetic-response"));
        assert_eq!(gap.data["response_id"], "synthetic-response");
        assert_eq!(gap.data["provider_model"], "synthetic-model");
        assert!(gap.message.as_deref().unwrap().contains("sequence_gap=2"));
    }

    #[test]
    fn redaction_removes_prompts_and_secrets() {
        let redacted = redact_runtime_log_value(serde_json::json!({
            "prompt": "delete secret",
            "nested": {
                "api_key": "sk-123",
                "message": "safe text",
                "token": "abc"
            },
            "array": ["password=abc", {"content": "model words"}]
        }));

        assert_eq!(redacted["prompt"]["redacted"], true);
        assert_eq!(redacted["nested"]["api_key"], "<redacted>");
        assert_eq!(redacted["nested"]["token"], "<redacted>");
        assert_eq!(redacted["nested"]["message"], "safe text");
        assert_eq!(redacted["array"][0], "<redacted>");
        assert_eq!(redacted["array"][1]["content"]["redacted"], true);
        let draft = redact_runtime_log_value(
            serde_json::json!({"file_draft":{"after":"draft-code-canary"}}),
        );
        assert_eq!(draft["file_draft"], "<redacted>");
        assert!(!draft.to_string().contains("draft-code-canary"));
    }

    #[test]
    fn append_redacts_message_text() {
        let logs = Arc::new(RuntimeLogStore::open_in_memory().unwrap());
        append_runtime_log(
            &Some(logs.clone()),
            NewRuntimeLogEntry::info("model", "provider_error")
                .with_message("request failed with sk-test123 and Authorization: Bearer abc123")
                .with_data(serde_json::json!({ "ok": true })),
        );

        let entries = logs.recent(1).unwrap();
        let message = entries[0].message.as_deref().unwrap_or_default();
        assert!(message.contains("<redacted>"));
        assert!(!message.contains("sk-test123"));
        assert!(!message.contains("abc123"));
    }

    #[tokio::test]
    async fn event_pump_batches_content_and_forwards_events() {
        let logs = Arc::new(RuntimeLogStore::open_in_memory().unwrap());
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen_for_pump = seen.clone();
        let pump = spawn_runtime_event_pump(
            rx,
            Some(logs.clone()),
            "run-test".to_string(),
            "session-test".to_string(),
            move |event| {
                seen_for_pump
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .push(event.label().to_string());
            },
        );

        tx.send(RuntimeEvent::ContentDelta { text: "he".into() })
            .unwrap();
        tx.send(RuntimeEvent::ContentDelta { text: "llo".into() })
            .unwrap();
        tx.send(RuntimeEvent::RunCompleted {
            message: "done".into(),
            edited_files: vec![],
        })
        .unwrap();
        drop(tx);
        pump.await.unwrap();

        assert_eq!(
            seen.lock().unwrap().as_slice(),
            &[
                "content_delta".to_string(),
                "content_delta".to_string(),
                "run_completed".to_string()
            ]
        );
        let entries = logs.recent(10).unwrap();
        assert!(entries
            .iter()
            .any(|entry| entry.category == "model" && entry.event == "content_delta_batch"));
        assert!(entries
            .iter()
            .any(|entry| entry.category == "runtime" && entry.event == "run_completed"));
        let delta = entries
            .iter()
            .find(|entry| entry.event == "content_delta_batch")
            .unwrap();
        assert_eq!(delta.data["bytes"], 5);
        assert_eq!(delta.data["chunks"], 2);
        assert!(delta.data.get("text").is_none());
    }

    #[tokio::test]
    async fn responses_delta_metadata_does_not_split_runtime_log_batches() {
        let logs = Arc::new(RuntimeLogStore::open_in_memory().unwrap());
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        let pump = spawn_runtime_event_pump(
            rx,
            Some(logs.clone()),
            "run-stream".into(),
            "ses-stream".into(),
            |_| {},
        );
        for _ in 0..100 {
            tx.send(RuntimeEvent::ResponsesStreamEvent {
                sequence_number: None,
                sequence_gap: None,
                response_id: Some("synthetic-response".into()),
                provider_model: Some("synthetic-model".into()),
                event_type: "response.output_text.delta".into(),
                item_id: Some("msg_1".into()),
                item_type: None,
                delta_chars: Some(8),
            })
            .unwrap();
            tx.send(RuntimeEvent::ContentDelta {
                text: "12345678".into(),
            })
            .unwrap();
        }
        tx.send(RuntimeEvent::RunCompleted {
            message: "done".into(),
            edited_files: vec![],
        })
        .unwrap();
        drop(tx);
        pump.await.unwrap();

        let entries = logs.recent_for_session("ses-stream", 1000).unwrap();
        let batches: Vec<_> = entries
            .iter()
            .filter(|entry| entry.event == "content_delta_batch")
            .collect();
        assert_eq!(batches.len(), 1);
        assert_eq!(batches[0].data["chunks"], 100);
        assert_eq!(batches[0].data["bytes"], 800);
        assert!(!entries.iter().any(|entry| {
            entry.event == "responses_stream_event"
                && entry
                    .data
                    .get("delta_chars")
                    .and_then(|value| value.as_u64())
                    == Some(8)
        }));
    }
}
