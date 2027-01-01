//! The append-only event model.
//!
//! Per 开发提示词.md §3 ("Append-Only Event Store") and §22 ("SAVE EVENTS"),
//! every meaningful action in the runtime is recorded as an immutable [`Event`].
//! The event stream is the source of truth: sessions are *replayed* from it,
//! which is what gives the runtime its **Replayability** and crash-recovery
//! properties.
//!
//! An [`Event`] is an envelope (id, session, monotonically increasing sequence
//! number, timestamp) wrapping a typed [`EventPayload`].

use serde::{Deserialize, Serialize};

use crate::clock::Timestamp;
use crate::id::{EventId, SessionId, TaskId};
use crate::message::{Message, ToolCall};
use crate::response_item::ResponseItem;
use crate::session_mode::SessionMode;
use crate::task::TaskState;

/// Monotonic per-session sequence number. The first event in a session has
/// sequence `0`; the store enforces no gaps and no duplicates.
pub type Sequence = u64;

/// A durable change to a model-visible tool output; the original event remains intact.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolResultReplacement {
    pub source_sequence: Sequence,
    pub call_id: String,
    pub replacement_output: String,
}

/// A model-facing history checkpoint written after a successful compaction.
/// The raw event log remains append-only, while this record lets a resumed
/// session load the exact replacement history and append only newer events.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CompactionCheckpoint {
    #[serde(default)]
    pub checkpoint_id: String,
    #[serde(default = "SessionId::nil")]
    pub session_id: SessionId,
    #[serde(default)]
    pub generation_before: u64,
    #[serde(default)]
    pub generation_after: u64,
    #[serde(default)]
    pub source_last_sequence: Option<Sequence>,
    #[serde(default)]
    pub source_event_count: u64,
    #[serde(default)]
    pub source_history_digest: String,
    /// Stable user numbering and ownership travel with the installed window.
    #[serde(default)]
    pub user_tag_high_water: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<ModelOrigin>,
    pub summary: String,
    pub replacement_history: Vec<ResponseItem>,
    pub first_kept_sequence: Sequence,
    pub retained_context: RetainedContext,
    pub window_number: u64,
    pub window_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compaction_response_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_token_usage: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resume_metadata: Option<serde_json::Value>,
}

impl CompactionCheckpoint {
    pub fn is_complete(&self) -> bool {
        !self.replacement_history.is_empty()
            && !self.window_id.trim().is_empty()
            && !self.summary.trim().is_empty()
    }
}

/// Retention rules that produced a checkpoint. Persisting the policy alongside
/// the replacement history makes a resumed window auditable and prevents a
/// later reader from guessing why an item survived.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetainedContext {
    pub retain_across_windows: bool,
    pub retain_in_children: bool,
    pub max_tokens: usize,
    pub keep_tool_pair: bool,
}

/// Immutable attribution of a model-produced item. Contains no endpoint or secret.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelOrigin {
    pub provider_id: String,
    pub model_name: String,
    pub protocol: String,
    /// Digest of the deployment and credential slot, independent of settings revisions.
    /// Older events remain readable but cannot prove ownership of private replay state.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deployment_fingerprint: Option<String>,
}

/// An immutable, append-only event.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Event {
    /// Globally unique id.
    pub id: EventId,
    /// The session this event belongs to.
    pub session_id: SessionId,
    /// Position within the session's stream (0-based, gapless).
    pub sequence: Sequence,
    /// When the event was recorded.
    pub timestamp: Timestamp,
    /// The typed payload.
    pub payload: EventPayload,
}

impl Event {
    /// A short, stable discriminant string for the payload (used for
    /// indexing / filtering without deserializing the whole payload).
    pub fn kind(&self) -> &'static str {
        self.payload.kind()
    }
}

/// Host-controlled status; only an active goal continues automatically.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GoalStatus {
    Active,
    Paused,
    Blocked,
    Complete,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionGoal {
    /// Changes on every mutation; stale controls cannot affect newer state.
    pub revision: EventId,
    pub objective: String,
    pub status: GoalStatus,
    pub elapsed_ms: i64,
    pub resumed_at: Option<Timestamp>,
    pub detail: Option<String>,
}

/// The typed content of an [`Event`].
///
/// New variants may be added over time; persisted events are forward-compatible
/// because they are stored as tagged JSON.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
#[non_exhaustive]
pub enum EventPayload {
    /// A committed collaboration-mode selection, independent of tool permissions.
    PlanModeChanged { version: u32, active: bool },
    /// The latest durable objective, or removal of the previous objective.
    GoalChanged {
        version: u32,
        owner: SessionId,
        /// The only run allowed to drive this active revision.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        run_id: Option<String>,
        goal: Option<SessionGoal>,
    },
    /// A goal settlement candidate accepted by the verification and Stop gates.
    /// The projection applies it only when the owning run commits success.
    GoalSettlementProposed {
        version: u32,
        owner: SessionId,
        revision: EventId,
        status: GoalStatus,
        detail: String,
    },
    /// A new session was created.
    SessionStarted {
        /// Optional human-friendly title.
        title: Option<String>,
        /// The run mode of the session (defaults to Normal for old events).
        #[serde(default)]
        mode: SessionMode,
    },

    /// A session was closed (graceful end).
    SessionEnded {
        /// Optional reason / summary.
        reason: Option<String>,
    },

    /// A task was created within the session.
    TaskCreated {
        /// The new task.
        task_id: TaskId,
        /// The user-provided goal for the task.
        goal: String,
    },

    /// A task changed state.
    TaskStateChanged {
        /// Which task.
        task_id: TaskId,
        /// Previous state.
        from: TaskState,
        /// New state.
        to: TaskState,
    },

    /// A conversation message was appended.
    MessageAppended {
        /// The message.
        message: Message,
    },

    /// Provider-neutral Responses item persisted for exact model-context
    /// recovery. UI projections continue to use `MessageAppended`.
    ResponseItemAppended {
        item: ResponseItem,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        origin: Option<ModelOrigin>,
    },

    /// The model requested a tool invocation.
    ToolCallRequested {
        /// The requested call.
        call: ToolCall,
    },

    /// A tool finished executing.
    ToolCallCompleted {
        /// Correlates to [`ToolCall::id`].
        call_id: String,
        /// Whether the tool succeeded.
        ok: bool,
        /// JSON-encoded output or error detail.
        output: serde_json::Value,
        /// Ordered content admitted by the tool boundary. Reference-only;
        /// omitted on legacy/text-only results.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        content: Vec<crate::tool_content::ToolResultPart>,
        /// Wall-clock duration in milliseconds.
        duration_ms: u64,
    },

    /// The context pipeline performed a compaction step (开发提示词.md §4).
    ///
    /// Two meanings share this variant, distinguished by `summary`:
    /// - `summary: None` — a metrics-only record (what older builds wrote, and
    ///   what micro-compaction still writes). Replay is unaffected.
    /// - `summary: Some` — a **durable boundary**: the model-facing view starts
    ///   here, with `summary` standing in for everything before
    ///   `first_kept_sequence`. Raw events are never rewritten or deleted, so
    ///   the full transcript stays replayable and exportable; only the view the
    ///   model sees is cut. This is how Claude Code does it
    ///   (`compact_boundary` record + `getMessagesAfterCompactBoundary`).
    ContextCompacted {
        /// Tokens before compaction.
        tokens_before: u64,
        /// Tokens after compaction.
        tokens_after: u64,
        /// What produced the summary. One of
        /// [`crate::compaction_strategy`]'s labels; consumers label them for the
        /// UI, so a value invented at a call site shows up raw.
        strategy: String,
        /// Replacement text for the compacted prefix; `Some` marks a boundary.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        summary: Option<String>,
        /// First session-event sequence still visible to the model. Absent on a
        /// boundary means "keep nothing before the summary".
        #[serde(default, skip_serializing_if = "Option::is_none")]
        first_kept_sequence: Option<Sequence>,
    },

    /// Complete replacement history for a durable model-context checkpoint.
    /// This is separate from the UI-oriented compaction metric above so older
    /// readers can continue to consume `ContextCompacted` unchanged.
    CompactionCheckpoint { checkpoint: CompactionCheckpoint },

    /// Session-local user choice. An empty group releases the pin.
    ContextPinChanged {
        /// Original message or tool request in this session.
        source_sequence: Sequence,
        /// Portable items preserved together, without private provider state.
        items: Vec<ResponseItem>,
    },

    /// Earlier conversation segments were snipped (model-invoked history-snip).
    /// Records the `[id:uN]` tags of the removed segments so history rebuild
    /// after a restart re-applies the snip (Claude Code `removedUuids` parity).
    ContextSnipped {
        /// The snipped segment tags (e.g. `["u3", "u5"]`).
        #[serde(default)]
        tags: Vec<String>,
    },

    /// Replayable Surface mutations. Version 1 only replaces tool output bodies.
    ContextSurfacePatched {
        version: u32,
        strategy: String,
        replacements: Vec<ToolResultReplacement>,
    },

    /// The kernel run reached a terminal state. Projected into the session
    /// stream so replaying the session log alone reconstructs the run terminal
    /// (the `runs`/`run_events` tables remain the run-local authority; this
    /// closes the two-log gap).
    RunTerminal {
        /// Stable run identity. Absent only on legacy session events.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        run_id: Option<String>,
        /// The task bound to the run, if preparation reached task admission.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        task_id: Option<TaskId>,
        /// Terminal kind label (e.g. `succeeded` / `cancelled` / `max_turns`).
        kind: String,
        /// Optional reason / message.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },

    /// A free-form note / diagnostic recorded into the stream.
    Note {
        /// The note text.
        text: String,
    },

    /// Token usage + wall-clock duration for a completed run, persisted so the
    /// UI can show per-turn metrics when a session is reopened.
    UsageRecorded {
        /// Prompt (input) tokens.
        prompt_tokens: u32,
        /// Completion (output) tokens.
        completion_tokens: u32,
        /// Reasoning output tokens (already included in completion tokens).
        #[serde(default)]
        reasoning_tokens: u32,
        /// Total tokens.
        total_tokens: u32,
        /// Prompt tokens served from the context cache (a "hit").
        prompt_cache_hit_tokens: u32,
        /// Prompt tokens NOT served from cache (a "miss").
        prompt_cache_miss_tokens: u32,
        /// Wall-clock duration of the run in milliseconds.
        duration_ms: u64,
        /// Raw provider Responses usage object(s), one per model call that
        /// returned usage. Persisted for diagnostics/future billing without
        /// exposing prompt text or credentials.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        raw_responses_usage: Option<serde_json::Value>,
        /// Completion tokens from the last provider request. The legacy
        /// `completion_tokens` field is the exact turn aggregate.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        last_request_completion_tokens: Option<u32>,
        /// Reasoning tokens from the last provider request. The legacy
        /// `reasoning_tokens` field is the exact turn aggregate.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        last_request_reasoning_tokens: Option<u32>,
        /// Billed prompt buckets summed across every provider request in the
        /// turn. The legacy `prompt_tokens` fields remain the latest-request
        /// gauges for old readers.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        turn_total_prompt_tokens: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        turn_total_prompt_cache_hit_tokens: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        turn_total_prompt_cache_miss_tokens: Option<u32>,
    },

    /// A run's cost receipt over existing ledger rows, not a second ledger.
    /// Task identity survives fork/replay; row ownership prevents a multi-model
    /// row from being mistaken for the next run's entire cost.
    RunCostRecorded {
        version: u32,
        run_id: String,
        task_id: Option<TaskId>,
        ledger_session_id: String,
        ledger_ids: Vec<i64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cost_usd: Option<f64>,
    },

    /// One or more deferred tools were discovered via the `tool_search`
    /// built-in (tool-search spec, Phase 3C). Persisted append-only so a
    /// session that's resumed can rebuild its active tool set without the
    /// model re-issuing `tool_search` for tools it already has access to.
    ///
    /// The payload carries only the **delta** (names newly added in this
    /// turn), not the full set; the resume path accumulates across all
    /// `ToolsDiscovered` events to reconstruct the cumulative state.
    ToolsDiscovered {
        /// Tool names added to the active set in this turn.
        names: Vec<String>,
    },

    /// MCP server `instructions` were (re)announced to the model. Persisted
    /// as a delta so a resumed session rebuilds which servers have already had
    /// their instructions surfaced — the MCP-instructions counterpart to
    /// `mcpInstructionsDelta.ts` in Claude Code, which announces each server's
    /// instructions once and only once per session instead of re-sending all
    /// of them every turn.
    ///
    /// The payload carries only the **delta**: `added` names whose instructions
    /// were newly surfaced this turn, plus `removed` names that were previously
    /// announced but are no longer connected. The resume path replays both to
    /// reconstruct the cumulative announced set.
    McpInstructionsDelta {
        /// Server names whose instructions were newly surfaced this turn.
        #[serde(default)]
        added: Vec<String>,
        /// Server names previously announced that are no longer connected.
        #[serde(default)]
        removed: Vec<String>,
    },

    /// Long-term memory entries were injected into the model context. The
    /// Telemetry-only delta for UI/audit. These historical IDs do not establish
    /// current model visibility: intact memory attachments in the retained
    /// `ResponseItemAppended` Surface own de-duplication and its budget.
    MemoriesInjected {
        /// Ids of the entries newly surfaced (empty when only counts are known).
        #[serde(default)]
        ids: Vec<String>,
        /// How many distinct entries this injection added.
        count: usize,
        /// Prefetch-to-injection wall-clock latency in milliseconds.
        #[serde(default)]
        latency_ms: u64,
        /// What caused the injection (e.g. `prefetch`, `model_request`).
        #[serde(default)]
        trigger: String,
    },

    /// Durable pacing state for the periodic todo reminder. This is internal
    /// session replay data and is not projected into the model-visible Surface.
    TodoReminderProgress {
        version: u32,
        turns_since_todo_write: u64,
        turns_since_todo_reminder: u64,
    },

    /// A cross-session memory entry was written to the knowledge vault.
    MemoryEntryWritten {
        /// Vault entry id (also the tool's returned handle).
        id: String,
        /// Memory tier label (`semantic` / `episodic` / ...).
        tier: String,
        /// Vault scope label (`global` / `project`).
        scope: String,
        /// Importance weight when the writer supplied one.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        importance: Option<f32>,
    },
}

impl EventPayload {
    /// Fold only the explicit persistent-session lifecycle. Forks may preserve
    /// an ended ancestor's history and append their own SessionStarted.
    pub fn session_lifecycle_ended(&self) -> Option<bool> {
        match self {
            Self::SessionStarted { .. } => Some(false),
            Self::SessionEnded { .. } => Some(true),
            _ => None,
        }
    }

    /// Stable discriminant string. Keep these in sync with the variant names;
    /// they are used for DB indexing and analytics.
    pub fn kind(&self) -> &'static str {
        match self {
            EventPayload::PlanModeChanged { .. } => "plan_mode_changed",
            EventPayload::GoalChanged { .. } => "goal_changed",
            EventPayload::GoalSettlementProposed { .. } => "goal_settlement_proposed",
            EventPayload::SessionStarted { .. } => "session_started",
            EventPayload::SessionEnded { .. } => "session_ended",
            EventPayload::TaskCreated { .. } => "task_created",
            EventPayload::TaskStateChanged { .. } => "task_state_changed",
            EventPayload::MessageAppended { .. } => "message_appended",
            EventPayload::ResponseItemAppended { .. } => "response_item_appended",
            EventPayload::ToolCallRequested { .. } => "tool_call_requested",
            EventPayload::ToolCallCompleted { .. } => "tool_call_completed",
            EventPayload::ContextCompacted { .. } => "context_compacted",
            EventPayload::CompactionCheckpoint { .. } => "compaction_checkpoint",
            EventPayload::ContextPinChanged { .. } => "context_pin_changed",
            EventPayload::ContextSnipped { .. } => "context_snipped",
            EventPayload::ContextSurfacePatched { .. } => "context_surface_patched",
            EventPayload::RunTerminal { .. } => "run_terminal",
            EventPayload::Note { .. } => "note",
            EventPayload::UsageRecorded { .. } => "usage_recorded",
            EventPayload::RunCostRecorded { .. } => "run_cost_recorded",
            EventPayload::ToolsDiscovered { .. } => "tools_discovered",
            EventPayload::McpInstructionsDelta { .. } => "mcp_instructions_delta",
            EventPayload::MemoriesInjected { .. } => "memories_injected",
            EventPayload::TodoReminderProgress { .. } => "todo_reminder_progress",
            EventPayload::MemoryEntryWritten { .. } => "memory_entry_written",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::Message;

    #[test]
    fn versioned_run_cost_receipt_roundtrips_unknown_without_a_measured_zero() {
        let receipt = EventPayload::RunCostRecorded {
            version: 2,
            run_id: "synthetic-run".into(),
            task_id: Some(TaskId::new()),
            ledger_session_id: "synthetic-session".into(),
            ledger_ids: vec![11, 12],
            cost_usd: None,
        };
        assert_eq!(receipt.kind(), "run_cost_recorded");
        let json = serde_json::to_value(&receipt).unwrap();
        assert!(json["cost_usd"].is_null());
        assert_eq!(
            serde_json::from_value::<EventPayload>(json).unwrap(),
            receipt
        );
    }

    #[test]
    fn legacy_cny_receipt_retains_attribution_without_relabeling_money() {
        let legacy = serde_json::json!({
            "type":"run_cost_recorded", "version":1, "run_id":"legacy-run",
            "task_id":null, "ledger_session_id":"legacy-session", "ledger_ids":[42],
            "cost_yuan":12.5
        });
        let receipt: EventPayload = serde_json::from_value(legacy).unwrap();
        assert!(
            matches!(&receipt, EventPayload::RunCostRecorded { cost_usd: None, ledger_ids, .. } if ledger_ids == &[42])
        );
        let encoded = serde_json::to_value(receipt).unwrap();
        assert!(encoded.get("cost_yuan").is_none());
        assert!(encoded.get("cost_usd").is_none());
    }

    #[test]
    fn terminal_identity_is_optional_for_legacy_json_and_roundtrips() {
        let legacy: EventPayload = serde_json::from_value(serde_json::json!({
            "type":"run_terminal", "kind":"failed", "reason":"interrupted"
        }))
        .unwrap();
        assert!(matches!(
            legacy,
            EventPayload::RunTerminal {
                run_id: None,
                task_id: None,
                ..
            }
        ));
        let value = serde_json::to_value(&legacy).unwrap();
        assert!(value.get("run_id").is_none());
        assert!(value.get("task_id").is_none());
        let keyed = EventPayload::RunTerminal {
            run_id: Some("run-1".into()),
            task_id: Some(TaskId::new()),
            kind: "succeeded".into(),
            reason: None,
        };
        assert_eq!(
            serde_json::from_value::<EventPayload>(serde_json::to_value(&keyed).unwrap()).unwrap(),
            keyed
        );
    }

    #[test]
    fn memories_injected_round_trips_and_reports_its_kind() {
        let payload = EventPayload::MemoriesInjected {
            ids: vec![
                "project:build-fix".to_string(),
                "global:cargo-j1".to_string(),
            ],
            count: 2,
            latency_ms: 41,
            trigger: "prefetch".to_string(),
        };
        assert_eq!(payload.kind(), "memories_injected");
        let json = serde_json::to_value(&payload).unwrap();
        assert_eq!(json["type"], "memories_injected");
        assert_eq!(json["count"], 2);
        let back: EventPayload = serde_json::from_value(json).unwrap();
        assert_eq!(back, payload);
    }

    #[test]
    fn todo_reminder_progress_is_versioned_and_round_trips() {
        let payload = EventPayload::TodoReminderProgress {
            version: 1,
            turns_since_todo_write: 8,
            turns_since_todo_reminder: 3,
        };
        assert_eq!(payload.kind(), "todo_reminder_progress");
        let json = serde_json::to_value(&payload).unwrap();
        assert_eq!(json["version"], 1);
        assert_eq!(
            serde_json::from_value::<EventPayload>(json).unwrap(),
            payload
        );
    }

    #[test]
    fn memory_entry_written_round_trips_and_omits_absent_importance() {
        let payload = EventPayload::MemoryEntryWritten {
            id: "m-1".to_string(),
            tier: "failure".to_string(),
            scope: "global".to_string(),
            importance: None,
        };
        assert_eq!(payload.kind(), "memory_entry_written");
        let json = serde_json::to_value(&payload).unwrap();
        assert!(
            json.get("importance").is_none(),
            "absent importance must not be serialized"
        );
        let back: EventPayload = serde_json::from_value(json).unwrap();
        assert_eq!(back, payload);
    }

    #[test]
    fn memories_injected_deserializes_without_the_new_defaults() {
        // Forward compatibility: a payload written before `ids`/`trigger`
        // existed must still parse.
        let legacy = serde_json::json!({
            "type": "memories_injected",
            "count": 1,
            "latency_ms": 7,
        });
        let parsed: EventPayload = serde_json::from_value(legacy).unwrap();
        match parsed {
            EventPayload::MemoriesInjected {
                ids,
                count,
                latency_ms,
                trigger,
            } => {
                assert!(ids.is_empty());
                assert_eq!(count, 1);
                assert_eq!(latency_ms, 7);
                assert_eq!(trigger, "");
            }
            other => panic!("unexpected payload: {other:?}"),
        }
    }

    #[test]
    fn compaction_checkpoint_round_trips_replacement_history_and_retention() {
        let payload = EventPayload::CompactionCheckpoint {
            checkpoint: CompactionCheckpoint {
                user_tag_high_water: 0,
                origin: None,
                checkpoint_id: "checkpoint-2".into(),
                session_id: SessionId::nil(),
                generation_before: 3,
                generation_after: 3,
                source_last_sequence: Some(41),
                source_event_count: 42,
                source_history_digest: "sha256:fixture".into(),
                summary: "summary".into(),
                replacement_history: vec![ResponseItem::Message {
                    role: "user".into(),
                    content: "summary".into(),
                }],
                first_kept_sequence: 42,
                retained_context: RetainedContext {
                    retain_across_windows: true,
                    retain_in_children: true,
                    max_tokens: 40_000,
                    keep_tool_pair: true,
                },
                window_number: 2,
                window_id: "window-2".into(),
                compaction_response_id: Some("resp-2".into()),
                latest_token_usage: Some(serde_json::json!({"input_tokens": 123})),
                resume_metadata: Some(serde_json::json!({"schema": 1})),
            },
        };
        let json = serde_json::to_value(&payload).unwrap();
        assert_eq!(payload.kind(), "compaction_checkpoint");
        assert_eq!(
            serde_json::from_value::<EventPayload>(json).unwrap(),
            payload
        );
    }

    #[test]
    fn compaction_checkpoint_accepts_events_written_before_source_cas_metadata() {
        let checkpoint = serde_json::json!({
            "generation_before": 1,
            "generation_after": 1,
            "source_last_sequence": 4,
            "summary": "legacy summary",
            "replacement_history": [],
            "first_kept_sequence": 5,
            "retained_context": {
                "retain_across_windows": true,
                "retain_in_children": true,
                "max_tokens": 128,
                "keep_tool_pair": true
            },
            "window_number": 1,
            "window_id": "legacy-window",
            "compaction_response_id": null,
            "latest_token_usage": null,
            "resume_metadata": null
        });
        let decoded: CompactionCheckpoint = serde_json::from_value(checkpoint).unwrap();
        assert_eq!(decoded.checkpoint_id, "");
        assert_eq!(decoded.session_id, SessionId::nil());
        assert_eq!(decoded.source_event_count, 0);
        assert_eq!(decoded.source_history_digest, "");
    }

    fn sample_event(seq: Sequence) -> Event {
        Event {
            id: EventId::new(),
            session_id: SessionId::nil(),
            sequence: seq,
            timestamp: Timestamp::from_millis(1_748_492_921_000),
            payload: EventPayload::MessageAppended {
                message: Message::user("hello"),
            },
        }
    }

    #[test]
    fn kind_matches_variant() {
        let e = sample_event(0);
        assert_eq!(e.kind(), "message_appended");
    }

    #[test]
    fn payload_is_tagged_json() {
        let p = EventPayload::Note { text: "hi".into() };
        let json = serde_json::to_string(&p).unwrap();
        assert!(json.contains("\"type\":\"note\""));
        let back: EventPayload = serde_json::from_str(&json).unwrap();
        assert_eq!(p, back);
    }

    #[test]
    fn event_roundtrips() {
        let e = sample_event(3);
        let json = serde_json::to_string(&e).unwrap();
        let back: Event = serde_json::from_str(&json).unwrap();
        assert_eq!(e, back);
    }

    #[test]
    fn surface_patch_roundtrips_with_source_identity() {
        let payload = EventPayload::ContextSurfacePatched {
            version: 1,
            strategy: "tool_result_prune".into(),
            replacements: vec![ToolResultReplacement {
                source_sequence: 42,
                call_id: "c1".into(),
                replacement_output: "cleared".into(),
            }],
        };
        let json = serde_json::to_string(&payload).unwrap();
        assert_eq!(
            serde_json::from_str::<EventPayload>(&json).unwrap(),
            payload
        );
        assert_eq!(payload.kind(), "context_surface_patched");
    }

    #[test]
    fn tool_completed_carries_duration() {
        let p = EventPayload::ToolCallCompleted {
            content: Vec::new(),
            call_id: "c1".into(),
            ok: true,
            output: serde_json::json!({"bytes": 10}),
            duration_ms: 42,
        };
        assert_eq!(p.kind(), "tool_call_completed");
    }
}
