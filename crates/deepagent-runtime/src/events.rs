//! Live runtime events for streaming a run to a UI (P1-C event stream).
//!
//! The runtime loop persists everything to the append-only event store for
//! replay; **this** is the complementary *push* path: a [`RuntimeEventSink`]
//! receives [`RuntimeEvent`]s as they happen so a desktop/web frontend can
//! render tokens, tool status, and thinking progress live — without polling the
//! database.
//!
//! Design notes:
//! - Events are a projection, not the source of truth. Dropping or missing an
//!   event never corrupts state (the event log remains authoritative).
//! - The sink is cheap and non-blocking. The default no-op sink means a run
//!   without a UI pays nothing.
//! - Channel-based sinks ([`ChannelSink`]) bridge to Tauri events / SSE / WS at
//!   the app layer without the runtime depending on any transport.

use serde::{Deserialize, Serialize};

/// Content-free local preparation timing shared by the kernel, loop and model.
/// `None` marks a boundary; `Some` reports elapsed milliseconds for a phase.
pub type PreparationObserver = std::sync::Arc<dyn Fn(&'static str, Option<u64>) + Send + Sync>;

/// Bounded, live-only code tails. Not a write receipt or executable arguments.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ModelFileDraft {
    pub path: Option<String>,
    pub before: String,
    pub after: String,
    pub before_start_line: usize,
    pub after_start_line: usize,
    pub edit_index: usize,
    pub truncated: bool,
}

/// Which spend a ledger row came from. The sampling loop's own calls and the
/// calls made on the run's behalf (compaction summaries, session-note passes)
/// are separate rows on purpose; a consumer that has to decide whether the
/// number it is holding is settled can only do that with this distinction.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CostOrigin {
    /// The run's own sampling loop.
    #[default]
    Run,
    /// A call the run loop did not make itself.
    SideCall,
}

/// A file that was edited during a run (for UI display and git operations).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditedFile {
    /// Absolute or workspace-relative file path.
    pub path: String,
    /// Lines added (+ count from git diff, or tool-reported).
    #[serde(default)]
    pub lines_added: usize,
    /// Lines removed (- count from git diff, or tool-reported).
    #[serde(default)]
    pub lines_removed: usize,
}

/// Safe measurements for one physical provider request attempt. Bodies,
/// credentials, and complete tool output are intentionally excluded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelAttemptReceipt {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exchange: Option<Box<crate::model_agent::diagnostics::Exchange>>,
    pub request_bytes: usize,
    pub response_bytes: usize,
    pub prompt_tokens: Option<u32>,
    pub estimated_prompt_tokens: usize,
    pub first_byte_ms: Option<u64>,
    pub first_visible_token_ms: Option<u64>,
    pub stream_gap_max_ms: Option<u64>,
    pub attempt: usize,
    pub cache_hit_tokens: u32,
    pub cache_miss_tokens: u32,
    pub tool_schema_tokens: usize,
    #[serde(default)]
    pub skill_catalog_tokens: usize,
    #[serde(default)]
    pub mcp_instruction_tokens: usize,
    #[serde(default)]
    pub tool_catalog_tokens: usize,
    #[serde(default)]
    pub mcp_schema_tokens: usize,
    #[serde(default)]
    pub skill_schema_tokens: usize,
    #[serde(default)]
    pub mcp_interaction_tokens: usize,
    #[serde(default)]
    pub skill_interaction_tokens: usize,
    pub tool_result_tokens: usize,
    pub context_fingerprint: u64,
    pub retryable: bool,
    pub compacted: bool,
    pub pruned_chars: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_kind: Option<String>,
    /// P4 local prefix evidence. Absent in historical P1 receipts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cache_diagnostics: Option<deepagent_models::cache_diagnostics::CachePrefixDiagnostics>,
}

/// UI-oriented metadata for rendering a tool call as a lightweight timeline
/// row. This is a derived projection: the persisted event log remains the
/// source of truth, while live/replayed UI surfaces can use these fields
/// instead of re-parsing arbitrary JSON in the frontend.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ToolUiMetadata {
    /// Coarse presentation category, e.g. `file_read`, `file_change`,
    /// `search`, `command_execution`, or `tool`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool_kind: Option<String>,
    /// Primary path/URL/command target when one exists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
    /// Compact one-line row text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// Small structured hints for the frontend. Raw args/output are still
    /// carried separately; this is intentionally lightweight.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub meta: Option<serde_json::Value>,
}

impl ToolUiMetadata {
    /// Explicit host projection, never part of a model Observation/Session body.
    pub(crate) fn with_client_metadata(mut self, client: Option<&serde_json::Value>) -> Self {
        if let Some(client) = client {
            let meta = self.meta.get_or_insert_with(|| serde_json::json!({}));
            meta["client_metadata"] = client.clone();
        }
        self
    }
}

/// A live event emitted during a run, mirroring the loop's phases.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RuntimeEvent {
    /// The run started for a task.
    RunStarted {
        /// The task being run.
        task_id: String,
    },
    /// The session backing this run is known (emitted early, before the model
    /// loop starts) so a UI can register and navigate to the session while it
    /// is still running — not only after it completes.
    SessionRegistered {
        /// The session id this run is recorded under.
        session_id: String,
        /// The session title (the originating prompt), if any.
        title: Option<String>,
    },
    /// A new model turn began (step index).
    TurnStarted {
        /// 0-based step index.
        step: usize,
    },
    /// A provider request is about to be sent. This is intentionally emitted
    /// immediately before the streaming call so UI/debug logs can separate
    /// local prompt assembly from provider first-token latency.
    ModelRequestStarted {
        /// 0-based turn/step index.
        step: usize,
        /// Target model id.
        model: String,
        /// Canonical reasoning label, or `default` when no effort is specified.
        reasoning_effort: String,
        /// Number of messages in the request payload.
        message_count: usize,
        /// Number of tool schemas advertised in this request.
        tool_count: usize,
    },
    /// Local, content-free sampling evidence for this specific attempt. This
    /// does not claim that dispatch or provider execution succeeded.
    ModelSamplingResolved {
        step: usize,
        attempt: usize,
        model: String,
        sampling: deepagent_models::EffectiveSamplingConfig,
    },
    /// The first streamed model fragment arrived. `kind` is either
    /// `reasoning` or `content`, matching the first visible stream channel.
    ModelFirstToken {
        /// 0-based turn/step index.
        step: usize,
        /// `reasoning` or `content`.
        kind: String,
        /// Milliseconds from `ModelRequestStarted` to this first fragment.
        elapsed_ms: u64,
    },
    /// The provider stream finished for this model turn.
    ModelRequestCompleted {
        /// 0-based turn/step index.
        step: usize,
        /// Total milliseconds spent inside the provider streaming request.
        elapsed_ms: u64,
    },
    /// Content-free measurements for one physical provider request attempt.
    ModelAttemptReceipt {
        step: usize,
        receipt: ModelAttemptReceipt,
    },
    /// Progress while the model assembles a tool invocation.
    /// This is not an executable or approved tool call.
    ModelToolProgress {
        step: usize,
        index: usize,
        call_id: Option<String>,
        name: String,
        argument_chars: usize,
        complete: bool,
        /// Display only; omitted from durable progress and diagnostic bodies.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        file_draft: Option<ModelFileDraft>,
    },
    /// A blocking host verification phase has begun.
    VerificationStarted {
        kind: String,
    },
    /// A streaming attempt failed after publishing visible deltas. Consumers
    /// must discard those deltas before rendering the retry, otherwise users
    /// see duplicated/contradictory partial answers.
    ModelAttemptReset {
        /// 0-based turn/step index.
        step: usize,
        /// Failed provider attempt, starting at 1.
        attempt: usize,
        /// Maximum attempts admitted for this model turn.
        #[serde(default)]
        max_attempts: usize,
        /// Whether the runtime will issue another physical request.
        #[serde(default)]
        retrying: bool,
        /// Sanitized provider error used to explain the retry in logs.
        reason: String,
    },
    /// A reasoning fragment projected by the active protocol adapter.
    ReasoningDelta {
        /// Incremental reasoning text.
        text: String,
    },
    /// A visible assistant content fragment (token stream).
    ContentDelta {
        /// Incremental visible text.
        text: String,
    },
    /// Sanitized metadata for one Responses SSE event.
    ResponsesStreamEvent {
        event_type: String,
        /// Optional observed provider identity, not a durable run cursor.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        response_id: Option<String>,
        /// Optional server snapshot; does not change requested/billed model.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider_model: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sequence_number: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sequence_gap: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        item_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        item_type: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        delta_chars: Option<usize>,
    },
    /// Provider-owned native web-search lifecycle, projected separately from
    /// local tools so it cannot accidentally enter approval/execution.
    ResponsesWebSearchCall {
        call_id: String,
        status: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        action_type: Option<String>,
        #[serde(default)]
        queries_count: usize,
    },
    /// MCP server resolution/start lifecycle. Failures are explicit
    /// degradations so clients can distinguish unavailable remote tools from
    /// an empty registry.
    McpLifecycle {
        server_id: String,
        status: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        transport: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        config_hash: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool_schema_hash: Option<String>,
        #[serde(default = "default_startup_attempt")]
        startup_attempt: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        degradation_code: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
        #[serde(default)]
        tool_count: usize,
    },
    /// A tool call is about to run (after the BeforeToolUse gate allowed it).
    ToolStarted {
        /// Tool name.
        name: String,
        /// Correlation id for matching the completion.
        call_id: String,
        /// JSON arguments.
        arguments: serde_json::Value,
        /// Coarse UI category for row-based rendering.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool_kind: Option<String>,
        /// Primary file path / URL / target, when known.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        file_path: Option<String>,
        /// Compact one-line row summary.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        summary: Option<String>,
        /// Lightweight structured UI hints.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        meta: Option<serde_json::Value>,
    },
    /// A tool finished (success or failure).
    ToolCompleted {
        /// Tool name.
        name: String,
        /// Correlation id.
        call_id: String,
        /// Whether it succeeded.
        ok: bool,
        /// JSON output (or error detail).
        output: serde_json::Value,
        /// Durable ordered content, never inline image payloads. The original
        /// run-event stream and its Harness projection carry the same refs.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        content: Vec<deepagent_core::tool_content::ToolResultPart>,
        /// Wall-clock duration in milliseconds.
        duration_ms: u64,
        /// Coarse UI category for row-based rendering.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tool_kind: Option<String>,
        /// Primary file path / URL / target, when known.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        file_path: Option<String>,
        /// Compact one-line row summary.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        summary: Option<String>,
        /// Lightweight structured UI hints.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        meta: Option<serde_json::Value>,
    },
    /// A tool call was blocked by a hook (deny) or needs approval (ask).
    ToolBlocked {
        /// Tool name.
        name: String,
        /// Why it was blocked.
        reason: String,
        /// Whether this is an approval request (`true`) vs a hard deny.
        needs_approval: bool,
    },
    /// An external hook command is about to run.
    HookStarted {
        /// Correlation id for matching the completion.
        id: String,
        /// Claude-Code-style hook event name.
        event: String,
        /// Shell used to execute this hook command.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        shell: Option<String>,
        /// Command line being executed.
        command: String,
    },
    /// An external hook command finished.
    HookCompleted {
        /// Correlation id.
        id: String,
        /// Claude-Code-style hook event name.
        event: String,
        /// Shell used to execute this hook command.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        shell: Option<String>,
        /// Command line that ran.
        command: String,
        /// Process exit code.
        exit_code: i32,
        /// Captured stdout.
        stdout: String,
        /// Captured stderr.
        stderr: String,
        /// Lightweight interpreted outcome (`continued`, `blocked`, or `error`).
        outcome: String,
        /// Wall-clock duration in milliseconds.
        duration_ms: u64,
    },
    /// A child agent was accepted and began running.
    SubagentStarted {
        /// Durable child run id.
        id: String,
        /// Parent kernel run id.
        parent_run_id: String,
        /// Selected agent profile, or `general`.
        agent_type: String,
        /// Short task description supplied by the parent.
        description: String,
        /// Whether the parent returned immediately after launching the child.
        background: bool,
    },
    /// A child agent reached a non-cancelled terminal state.
    SubagentCompleted {
        /// Durable child run id.
        id: String,
        /// Parent kernel run id.
        parent_run_id: String,
        /// `succeeded` or `failed`.
        state: String,
        /// Bounded final summary persisted for the parent.
        summary: String,
        /// Child wall-clock duration.
        duration_ms: u64,
        /// Whether this was a detached background child.
        background: bool,
    },
    /// A child agent stopped because its cancellation flag was raised.
    SubagentCancelled {
        /// Durable child run id.
        id: String,
        /// Parent kernel run id.
        parent_run_id: String,
        /// Child wall-clock duration.
        duration_ms: u64,
        /// Whether this was a detached background child.
        background: bool,
    },
    /// Durable notification that a background result is ready for its parent.
    SubagentNotification {
        /// Durable child run id.
        id: String,
        /// Parent kernel run id.
        parent_run_id: String,
        /// Child terminal state.
        state: String,
        /// Bounded result or failure summary.
        summary: String,
    },
    WorktreeCreated {
        subagent_id: String,
        path: String,
    },
    WorktreeRemoved {
        subagent_id: String,
        path: String,
    },
    /// A post-completion verification step result.
    Verification {
        /// Whether verification passed.
        passed: bool,
        /// Short diagnosis / detail.
        detail: String,
    },
    /// Final on-disk comparison for every path captured by the run checkpoint.
    /// This is emitted before completion is accepted.
    CompletionEvidence {
        mutations: Vec<crate::checkpoint::MutationEvidence>,
    },
    /// Estimated context usage for the next model call. Emitted before the
    /// request so the UI can show capacity even before provider usage arrives.
    ContextUsage {
        snapshot: deepagent_context::ContextUsageSnapshot,
    },
    /// A proactive or reactive compaction replaced older conversation turns
    /// with a bounded structured summary.
    ContextCompacted {
        tokens_before: u64,
        tokens_after: u64,
        strategy: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        summary: Option<String>,
    },
    /// Background-prefetched relevant memories were injected into the context
    /// (§3.2, Claude Code `relevant_memories`). Non-blocking: the prefetch ran
    /// off the critical path; this fires only when fresh entries surfaced.
    RelevantMemoriesInjected {
        /// Number of distinct memory entries injected this round.
        count: usize,
        /// Milliseconds from prefetch start to injection.
        latency_ms: u64,
        /// Ids of the injected entries. Carried so the loop can persist a
        /// replayable `MemoriesInjected` telemetry event. Current Surface
        /// attachments, not this cumulative telemetry, own model de-dup.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        ids: Vec<String>,
    },
    /// The stall/laziness detector (§2.3, Grok laziness classifier) flagged a
    /// final answer as stalled and injected one advisory nudge before
    /// re-entering the model turn. Advisory: capped per run and never blocks.
    StallNudgeInjected {
        /// Loop step at which the nudge fired.
        step: usize,
        /// Stalled category label (snake_case, Grok category set).
        category: String,
        /// Classifier confidence in `[0.0, 1.0]`.
        confidence: f32,
        /// Classifier evidence sentence.
        evidence: String,
    },
    /// Token accounting for one model call (accumulates across a multi-turn run
    /// on the UI side). Carries the cache hit/miss breakdown when present.
    Usage {
        /// Prompt (input) tokens for this call.
        prompt_tokens: u32,
        /// Completion (output) tokens for this call.
        completion_tokens: u32,
        /// Reasoning tokens already included in `completion_tokens`.
        reasoning_tokens: u32,
        /// Total tokens for this call.
        total_tokens: u32,
        /// Prompt tokens served from the context cache (a "hit").
        prompt_cache_hit_tokens: u32,
        /// Prompt tokens NOT served from cache (a "miss").
        prompt_cache_miss_tokens: u32,
        /// Backend-computed USD cost for the completed run, when available.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cost_usd: Option<f64>,
        /// Provider usage fields retained for accounting after sanitization.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        raw_responses_usage: Option<serde_json::Value>,
    },
    /// The run's cost was persisted to the cost ledger. Carries only the cost so
    /// consumers attach it to the turn without re-counting any token fields
    /// already delivered through [`RuntimeEvent::Usage`]. `cost_usd` is `None`
    /// when no official pricing exists for the model (usage is still recorded).
    CostRecorded {
        /// Model id the cost was billed against; `workflow` for an aggregate
        /// multi-model run receipt. Ledger rows retain the exact model ids.
        model: String,
        /// USD cost from the database price table and persisted ledger.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cost_usd: Option<f64>,
        /// Which spend landed, so a consumer can tell "the run I am watching is
        /// now in the ledger" from "some other call booked a row". Guessing that
        /// from arrival order made the usage bar drop its in-flight totals
        /// mid-run whenever a compaction or note pass paid for a call.
        #[serde(default)]
        origin: CostOrigin,
    },
    /// A workflow node changed execution status (pending → running → completed/failed/etc.).
    WorkflowNode {
        event: crate::workflow::NodeExecutionEvent,
    },
    /// The run finished.
    RunCompleted {
        /// Final assistant message.
        message: String,
        /// Files edited during this run (for UI display and git operations).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        edited_files: Vec<EditedFile>,
    },
    /// The run is waiting for human approval and yielded.
    RunAwaitingApproval {
        /// What needs approval.
        message: String,
    },
    /// The run failed / hit the step limit.
    RunFailed {
        /// Failure reason.
        reason: String,
    },
    /// The run was cancelled by the user (manual stop).
    RunCancelled {
        edited_files: Vec<EditedFile>,
    },
}

const fn default_startup_attempt() -> u32 {
    1
}

/// Derive row-rendering metadata from a tool name, arguments and optional
/// output. Keep this helper deterministic and side-effect free so both live
/// events and historical session replay can share it.
pub fn tool_ui_metadata(
    name: &str,
    arguments: &serde_json::Value,
    output: Option<&serde_json::Value>,
) -> ToolUiMetadata {
    let lower = name.to_ascii_lowercase();
    let tool_kind = if lower == "artifact_task" {
        if arguments["output_root"].is_string() {
            "file_change"
        } else {
            "file_read"
        }
    } else {
        classify_tool(&lower)
    }
    .to_string();
    let path = first_string(
        arguments,
        &[
            "path",
            "file_path",
            "file",
            "target_path",
            "source_path",
            "source",
            "destination",
            "remote_path",
            "local_path",
            "url",
        ],
    )
    .or_else(|| {
        if lower == "artifact_task" {
            first_string(arguments, &["output_root", "input_root"])
        } else {
            None
        }
    })
    .or_else(|| output.and_then(|o| first_string(o, &["path", "file_path", "url"])));
    let pattern = first_string(arguments, &["pattern", "glob", "regex"]);
    let query = first_string(arguments, &["query", "text", "q"]);
    let command = first_string(arguments, &["command", "cmd", "script"]);
    let prompt = first_string(arguments, &["prompt", "description", "task"]);

    let matches_count = output.and_then(|o| {
        array_len(o, "matches")
            .or_else(|| array_len(o, "results"))
            .or_else(|| number_value(o, "count"))
    });
    let provider = output.and_then(|o| first_string(o, &["provider"]));
    let exit_code = output.and_then(|o| number_value(o, "exit_code"));
    let error = output.and_then(|o| first_string(o, &["error"]));

    let primary = match lower.as_str() {
        "bash" | "shell" => command.clone(),
        "glob" | "grep" => pattern.clone().or_else(|| path.clone()),
        "web_search" | "knowledge_search" | "tool_search" | "skill_search" | "code_map_search" => {
            query.clone()
        }
        "web_fetch" => path.clone(),
        "task" => prompt.clone(),
        _ => path
            .clone()
            .or_else(|| command.clone())
            .or_else(|| query.clone())
            .or_else(|| pattern.clone())
            .or_else(|| prompt.clone()),
    };

    let summary = if let Some(err) = error.as_deref() {
        Some(compact(err, 140))
    } else if lower == "web_search" {
        match (provider.as_deref(), matches_count) {
            (Some(provider), Some(count)) => {
                Some(format!("web_search: {provider} returned {count} result(s)"))
            }
            (_, Some(count)) => Some(format!("web_search returned {count} result(s)")),
            _ => query
                .as_deref()
                .map(|q| format!("web_search {}", compact(q, 96))),
        }
    } else if matches!(lower.as_str(), "glob" | "grep") {
        match matches_count {
            Some(count) => Some(format!("{name} {count} match(es)")),
            None => primary
                .as_deref()
                .map(|p| format!("{name} {}", compact(p, 96))),
        }
    } else if lower == "bash" || lower == "shell" {
        primary.as_deref().map(|p| compact(p, 140))
    } else if let Some(primary) = primary.as_deref() {
        Some(format!("{name} {}", compact(primary, 120)))
    } else {
        Some(name.to_string())
    };

    let mut meta = serde_json::Map::new();
    if let Some(path) = path.as_deref() {
        meta.insert("path".into(), serde_json::Value::String(path.to_string()));
    }
    if let Some(pattern) = pattern.as_deref() {
        meta.insert(
            "pattern".into(),
            serde_json::Value::String(pattern.to_string()),
        );
    }
    if let Some(query) = query.as_deref() {
        meta.insert("query".into(), serde_json::Value::String(query.to_string()));
    }
    if let Some(command) = command.as_deref() {
        meta.insert(
            "command".into(),
            serde_json::Value::String(compact(command, 240)),
        );
    }
    if let Some(count) = matches_count {
        meta.insert("matches_count".into(), serde_json::json!(count));
    }
    if let Some(provider) = provider {
        meta.insert("provider".into(), serde_json::Value::String(provider));
    }
    if let Some(code) = exit_code {
        meta.insert("exit_code".into(), serde_json::json!(code));
    }

    ToolUiMetadata {
        tool_kind: Some(tool_kind),
        file_path: path,
        summary,
        meta: if meta.is_empty() {
            None
        } else {
            Some(serde_json::Value::Object(meta))
        },
    }
}

fn classify_tool(name: &str) -> &'static str {
    match name {
        "read_file" | "list_dir" | "web_fetch" | "office_read" => "file_read",
        "write_file" | "edit_file" | "multi_edit" | "apply_patch" | "delete_path" | "move_path"
        | "git_commit" | "remote_push_file" | "remote_push_bundle" | "office_docx_create"
        | "office_xlsx_create" => "file_change",
        "glob" | "grep" | "web_search" | "knowledge_search" | "tool_search" | "skill_search"
        | "code_map_search" | "codegraph_locate" | "codegraph_search" => "search",
        "bash" | "shell" | "remote_install" | "remote_require" | "remote_probe" => {
            "command_execution"
        }
        "git_status" | "git_diff" | "git_log" => "git",
        "todo_write" | "task_list" | "enter_plan_mode" | "exit_plan_mode" => "planning",
        "task" => "agent",
        _ => "tool",
    }
}

fn first_string(value: &serde_json::Value, keys: &[&str]) -> Option<String> {
    keys.iter().find_map(|key| {
        value
            .get(*key)
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
    })
}

fn array_len(value: &serde_json::Value, key: &str) -> Option<u64> {
    value
        .get(key)
        .and_then(|v| v.as_array())
        .map(|items| items.len() as u64)
}

fn number_value(value: &serde_json::Value, key: &str) -> Option<u64> {
    value.get(key).and_then(|v| v.as_u64())
}

fn compact(value: &str, max: usize) -> String {
    let one_line = value.split_whitespace().collect::<Vec<_>>().join(" ");
    if one_line.chars().count() <= max {
        return one_line;
    }
    let mut truncated = one_line
        .chars()
        .take(max.saturating_sub(1))
        .collect::<String>();
    truncated.push('…');
    truncated
}

impl RuntimeEvent {
    /// A stable label for tracing / filtering.
    pub fn label(&self) -> &'static str {
        match self {
            RuntimeEvent::RunStarted { .. } => "run_started",
            RuntimeEvent::SessionRegistered { .. } => "session_registered",
            RuntimeEvent::TurnStarted { .. } => "turn_started",
            RuntimeEvent::ModelRequestStarted { .. } => "model_request_started",
            RuntimeEvent::ModelSamplingResolved { .. } => "model_sampling_resolved",
            RuntimeEvent::ModelFirstToken { .. } => "model_first_token",
            RuntimeEvent::ModelRequestCompleted { .. } => "model_request_completed",
            RuntimeEvent::ModelAttemptReceipt { .. } => "model_attempt_receipt",
            RuntimeEvent::ModelToolProgress { .. } => "model_tool_progress",
            RuntimeEvent::VerificationStarted { .. } => "verification_started",
            RuntimeEvent::ModelAttemptReset { .. } => "model_attempt_reset",
            RuntimeEvent::ReasoningDelta { .. } => "reasoning_delta",
            RuntimeEvent::ContentDelta { .. } => "content_delta",
            RuntimeEvent::ResponsesStreamEvent { .. } => "responses_stream_event",
            RuntimeEvent::ResponsesWebSearchCall { .. } => "responses_web_search_call",
            RuntimeEvent::McpLifecycle { .. } => "mcp_lifecycle",
            RuntimeEvent::ToolStarted { .. } => "tool_started",
            RuntimeEvent::ToolCompleted { .. } => "tool_completed",
            RuntimeEvent::ToolBlocked { .. } => "tool_blocked",
            RuntimeEvent::HookStarted { .. } => "hook_started",
            RuntimeEvent::HookCompleted { .. } => "hook_completed",
            RuntimeEvent::SubagentStarted { .. } => "subagent_started",
            RuntimeEvent::SubagentCompleted { .. } => "subagent_completed",
            RuntimeEvent::SubagentCancelled { .. } => "subagent_cancelled",
            RuntimeEvent::SubagentNotification { .. } => "subagent_notification",
            RuntimeEvent::WorktreeCreated { .. } => "worktree_created",
            RuntimeEvent::WorktreeRemoved { .. } => "worktree_removed",
            RuntimeEvent::Verification { .. } => "verification",
            RuntimeEvent::CompletionEvidence { .. } => "completion_evidence",
            RuntimeEvent::ContextUsage { .. } => "context_usage",
            RuntimeEvent::ContextCompacted { .. } => "context_compacted",
            RuntimeEvent::RelevantMemoriesInjected { .. } => "relevant_memories_injected",
            RuntimeEvent::StallNudgeInjected { .. } => "stall_nudge_injected",
            RuntimeEvent::Usage { .. } => "usage",
            RuntimeEvent::CostRecorded { .. } => "cost_recorded",
            RuntimeEvent::WorkflowNode { .. } => "workflow_node",
            RuntimeEvent::RunCompleted { .. } => "run_completed",
            RuntimeEvent::RunAwaitingApproval { .. } => "run_awaiting_approval",
            RuntimeEvent::RunFailed { .. } => "run_failed",
            RuntimeEvent::RunCancelled { .. } => "run_cancelled",
        }
    }

    /// Whether this event is terminal (the run will emit no more events).
    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            RuntimeEvent::RunCompleted { .. }
                | RuntimeEvent::RunAwaitingApproval { .. }
                | RuntimeEvent::RunFailed { .. }
                | RuntimeEvent::RunCancelled { .. }
        )
    }
}

/// Receives [`RuntimeEvent`]s as a run progresses.
///
/// Implementations must be cheap and non-blocking (e.g. push onto a channel).
/// `emit` takes `&self` so the sink can be shared behind an `Arc` across the
/// async loop without `&mut` plumbing.
pub trait RuntimeEventSink: Send + Sync {
    /// Handle one event. Must not block.
    fn emit(&self, event: RuntimeEvent);

    /// Commit buffered progress before another model/tool/hook action and
    /// observe any prior delivery failure. Live token deltas are provisional
    /// until this barrier succeeds; they are never durable replay cursors.
    /// Non-persistent observers keep the source-compatible no-op default.
    fn checkpoint(&self) -> deepagent_core::error::Result<()> {
        Ok(())
    }
}

/// A sink that discards events (the default when no UI is attached).
#[derive(Debug, Clone, Copy, Default)]
pub struct NullEventSink;

impl RuntimeEventSink for NullEventSink {
    fn emit(&self, _event: RuntimeEvent) {}
}

/// A sink that forwards events onto an unbounded channel. Pair the returned
/// receiver with a Tauri-event / SSE / WS bridge at the app layer.
pub struct ChannelSink {
    tx: tokio::sync::mpsc::UnboundedSender<RuntimeEvent>,
}

impl ChannelSink {
    /// Create a sink + its receiver.
    pub fn new() -> (Self, tokio::sync::mpsc::UnboundedReceiver<RuntimeEvent>) {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        (Self { tx }, rx)
    }
}

impl RuntimeEventSink for ChannelSink {
    fn emit(&self, event: RuntimeEvent) {
        // A closed receiver just means the UI went away; dropping is fine since
        // the event log remains the source of truth.
        let _ = self.tx.send(event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn artifact_task_metadata_distinguishes_reports_from_writes() {
        let mut args = serde_json::json!({"input_root":"input","operation":"inventory"});
        let read = tool_ui_metadata("artifact_task", &args, None);
        assert_eq!(read.tool_kind.as_deref(), Some("file_read"));
        assert_eq!(read.file_path.as_deref(), Some("input"));
        args["output_root"] = "output".into();
        let write = tool_ui_metadata("artifact_task", &args, None);
        assert_eq!(write.tool_kind.as_deref(), Some("file_change"));
        assert_eq!(write.file_path.as_deref(), Some("output"));
    }

    #[test]
    fn labels_and_terminality() {
        assert_eq!(
            RuntimeEvent::ContentDelta { text: "x".into() }.label(),
            "content_delta"
        );
        assert!(RuntimeEvent::RunCompleted {
            message: "m".into(),
            edited_files: vec![],
        }
        .is_terminal());
        assert!(!RuntimeEvent::TurnStarted { step: 0 }.is_terminal());
    }

    #[test]
    fn model_attempt_receipt_roundtrips_without_content_fields() {
        let event = RuntimeEvent::ModelAttemptReceipt {
            step: 2,
            receipt: ModelAttemptReceipt {
                exchange: None,
                request_bytes: 128,
                response_bytes: 64,
                prompt_tokens: Some(32),
                estimated_prompt_tokens: 40,
                first_byte_ms: Some(12),
                first_visible_token_ms: Some(18),
                stream_gap_max_ms: Some(7),
                attempt: 1,
                cache_hit_tokens: 24,
                cache_miss_tokens: 8,
                tool_schema_tokens: 5,
                skill_catalog_tokens: 2,
                mcp_instruction_tokens: 3,
                tool_catalog_tokens: 1,
                mcp_schema_tokens: 2,
                skill_schema_tokens: 1,
                mcp_interaction_tokens: 3,
                skill_interaction_tokens: 4,
                tool_result_tokens: 3,
                context_fingerprint: 99,
                retryable: false,
                compacted: false,
                pruned_chars: 0,
                error_kind: Some("provider_error".into()),
                cache_diagnostics: None,
            },
        };
        let json = serde_json::to_value(&event).unwrap();
        assert!(!json.to_string().contains("secret"));
        assert!(!json.to_string().contains("payload"));
        assert_eq!(serde_json::from_value::<RuntimeEvent>(json).unwrap(), event);
    }

    #[test]
    fn null_sink_is_noop() {
        let sink = NullEventSink;
        sink.emit(RuntimeEvent::TurnStarted { step: 0 }); // must not panic
    }

    #[tokio::test]
    async fn channel_sink_forwards_events() {
        let (sink, mut rx) = ChannelSink::new();
        sink.emit(RuntimeEvent::RunStarted {
            task_id: "t1".into(),
        });
        sink.emit(RuntimeEvent::ContentDelta { text: "Hi".into() });
        sink.emit(RuntimeEvent::RunCompleted {
            message: "done".into(),
            edited_files: vec![],
        });
        drop(sink);

        let mut got = Vec::new();
        while let Some(ev) = rx.recv().await {
            got.push(ev.label().to_string());
        }
        assert_eq!(got, vec!["run_started", "content_delta", "run_completed"]);
    }

    #[test]
    fn serde_roundtrip_tagged() {
        let ev = RuntimeEvent::ToolStarted {
            name: "read_file".into(),
            call_id: "c1".into(),
            arguments: serde_json::json!({"path": "a.rs"}),
            tool_kind: Some("file_read".into()),
            file_path: Some("a.rs".into()),
            summary: Some("read_file a.rs".into()),
            meta: Some(serde_json::json!({"path": "a.rs"})),
        };
        let json = serde_json::to_value(&ev).unwrap();
        assert_eq!(json["type"], "tool_started");
        assert_eq!(json["name"], "read_file");
        let back: RuntimeEvent = serde_json::from_value(json).unwrap();
        assert_eq!(back, ev);
    }

    #[test]
    fn responses_sequence_diagnostics_are_additive_and_roundtrip_exactly() {
        let old = serde_json::json!({"type":"responses_stream_event",
            "event_type":"response.output_text.delta"});
        let old: RuntimeEvent = serde_json::from_value(old).unwrap();
        assert!(matches!(
            old,
            RuntimeEvent::ResponsesStreamEvent {
                sequence_number: None,
                sequence_gap: None,
                response_id: None,
                provider_model: None,
                ..
            }
        ));
        let event = RuntimeEvent::ResponsesStreamEvent {
            event_type: "response.future_event".into(),
            response_id: Some("response-1".into()),
            provider_model: Some("server-model".into()),
            sequence_number: Some(u64::MAX),
            sequence_gap: Some(2),
            item_id: None,
            item_type: None,
            delta_chars: None,
        };
        let value = serde_json::to_value(&event).unwrap();
        assert_eq!(value["sequence_number"].as_u64(), Some(u64::MAX));
        assert_eq!(
            serde_json::from_value::<RuntimeEvent>(value).unwrap(),
            event
        );
    }
}
