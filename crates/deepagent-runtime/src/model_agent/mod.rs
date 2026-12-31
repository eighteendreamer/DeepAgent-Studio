//! A model-driven [`Agent`] implementation.
//!
//! [`ModelAgent`] turns the scripted demo brain into a real one backed by a
//! [`ModelClient`]. It maintains the running conversation, advertises the
//! available tools, and translates the model's streamed [`Response`] into
//! the runtime's [`AgentDecision`] vocabulary.
//!
//! Thinking Mode persistence (开发计划.md Phase 2 §5): when the model returns a
//! turn includes `reasoning_content`, the assistant message preserves it so the
//! session event log can replay the same thinking trace after refresh.

use std::sync::atomic::AtomicBool;
use std::sync::Arc;
pub mod diagnostics;
mod file_draft;
mod recovery;
mod tool_progress;

#[cfg(test)]
use crate::test_http::protocol as protocol_fixture;
#[cfg(test)]
use deepagent_models::WireMode;

use async_trait::async_trait;

use deepagent_context::policy::RequestContextBudget;
use deepagent_core::error::{CoreError, Result};
use deepagent_core::id::SessionId;
use deepagent_core::message::{Message, Role};
use deepagent_core::response_item::{ResponseInputItem, ResponseOutputItem};
use deepagent_models::chat::{FinishReason, ReasoningEffort};
use deepagent_models::{
    classify_model_error, DeltaObserver, ModelClient, ModelFailureKind, ModelStreamEvent, Response,
    ResponseRequest, ToolSchema,
};
use deepagent_tools::ToolInvocation;

use crate::agent::{Agent, AgentDecision, Observation, ToolAttemptController};
use crate::events::{PreparationObserver, RuntimeEvent, RuntimeEventSink};
use crate::stall_detector::{
    build_stall_nudge, evaluate_stall, render_stall_transcript_from_response_items,
    StallClassifier, StallDecision, MAX_STALL_NUDGES_PER_RUN,
};
use crate::tool_budget::retire_tool_result_text;
use crate::usage::{
    CallUsageObserver, CallUsageReport, CallUsageSink, ModelUsage, RunUsageTracker,
};

/// A host-owned schema projection with a fallible durability/validation barrier.
/// Failure stops the request before any provider or tool dispatch.
pub type ToolSchemaSource = Arc<dyn Fn() -> Result<Vec<ToolSchema>> + Send + Sync>;

/// Runs before every physical attempt, including transient-failure retries.
/// It receives only tool schemas, never the conversation or credentials.
pub type ToolSchemaObserver =
    Arc<dyn Fn(&[ToolSchema], &deepagent_models::ProviderToolSchemas) -> Result<()> + Send + Sync>;

#[derive(Debug, Clone)]
pub struct ReactiveCompaction {
    pub messages: Vec<Message>,
    /// Provider-native replacement history. `None` is allowed only for legacy
    /// compactors; production Responses compaction fills this so the next
    /// provider request does not have to re-derive item semantics from
    /// Chat-style message projections.
    pub response_items: Option<Vec<ResponseInputItem>>,
    pub tokens_before: u64,
    pub tokens_after: u64,
    pub summary: String,
    /// What producing this summary cost the provider. A summary call is real
    /// spend that happens outside the sampling loop, so it has to travel with
    /// the result; the run folds it into its ledger entry.
    pub usage: deepagent_models::Usage,
}

/// Outcome of a compaction attempt on the provider-native surface.
///
/// A provider call can complete successfully even when its replacement is
/// rejected (for example, the summary is not smaller or a post-compaction hook
/// declines it).  `compaction` describes only the replacement that may be
/// adopted; `observed_usage` carries spend that is not already attached to an
/// adopted [`ReactiveCompaction`].  Keeping the two values separate prevents a
/// paid-but-discarded response from being represented by the same `None` as a
/// compactor that never made a provider request.
#[derive(Debug)]
pub struct CompactionOutcome {
    pub compaction: Option<ReactiveCompaction>,
    pub observed_usage: deepagent_models::Usage,
}

impl CompactionOutcome {
    pub fn none() -> Self {
        Self {
            compaction: None,
            observed_usage: deepagent_models::Usage::default(),
        }
    }

    pub fn adopted(compaction: ReactiveCompaction) -> Self {
        Self {
            compaction: Some(compaction),
            observed_usage: deepagent_models::Usage::default(),
        }
    }

    pub fn observed(usage: deepagent_models::Usage) -> Self {
        Self {
            compaction: None,
            observed_usage: usage,
        }
    }
}

/// A compaction failure can still carry provider usage when cancellation
/// arrives after a summary response has completed but before the summary is
/// durably adopted. The run bills that spend while preserving its prior
/// conversation surface.
#[derive(Debug)]
pub struct CompactionFailure {
    pub error: CoreError,
    pub usage: deepagent_models::Usage,
}

impl CompactionFailure {
    pub fn new(error: CoreError, usage: deepagent_models::Usage) -> Self {
        Self { error, usage }
    }
}

/// Cached result of a background prefire pass-1 (Grok two-pass compaction).
/// Produced by [`ReactiveContextCompactor::prefire_pass1`] against a stable
/// conversation prefix and later applied by
/// [`ReactiveContextCompactor::apply_prefire`] against the (possibly grown)
/// live conversation. Mirrors Grok `AsyncCompactionCache`
/// (`grok-build/.../session/compaction_config.rs` L38-55).
#[derive(Debug, Clone)]
pub struct PrefireNote {
    /// Pass-1 summary text of the summarized prefix (the NOTE₁).
    pub note: String,
    /// Number of leading live-conversation messages the summary covers (the
    /// prefix boundary as of pass-1; the pass-2 tail is `messages[prefix_end..]`).
    pub prefix_end: usize,
    /// Fingerprint of `messages[..prefix_end]` at pass-1 time. Apply only when
    /// the current conversation still starts with this exact prefix
    /// (edit/rewind/branch changes it → discard).
    pub fingerprint: u64,
    /// What pass-1 spent to produce this note. It is spend whether pass-2 uses
    /// the note or discards it, so the run must bill it either way.
    pub usage: deepagent_models::Usage,
}

/// Why a context compaction was requested. Mirrors Claude Code's split
/// between the proactive per-turn threshold check (`autoCompact.ts::
/// shouldAutoCompact`, fired before every API request) and the reactive
/// prompt-too-long recovery path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompactionTrigger {
    /// Proactive: the estimated context crossed the auto-compact threshold
    /// before a model request.
    AutoCompactThreshold,
    /// Reactive: the provider rejected the request as over the context limit.
    ContextOverflow,
}

impl CompactionTrigger {
    /// Stable snake_case label for hooks/events/logs.
    pub fn as_str(&self) -> &'static str {
        match self {
            CompactionTrigger::AutoCompactThreshold => "auto_compact_threshold",
            CompactionTrigger::ContextOverflow => "context_overflow",
        }
    }
}

#[async_trait]
pub trait ReactiveContextCompactor: Send + Sync {
    async fn compact(
        &self,
        messages: &[Message],
        trigger: CompactionTrigger,
    ) -> Result<Option<ReactiveCompaction>>;

    /// Production Responses entry point. The default bridge keeps older
    /// compactors/tests compatible; provider-native implementations override
    /// this and return `ReactiveCompaction::response_items`.
    async fn compact_response_items(
        &self,
        instructions: Option<&str>,
        items: &[ResponseInputItem],
        trigger: CompactionTrigger,
    ) -> Result<Option<ReactiveCompaction>> {
        let messages = deepagent_models::messages_from_response_items(instructions, items);
        self.compact(&messages, trigger).await
    }

    /// Cancellation-aware native-surface compaction. The compatibility
    /// default drops the legacy compactor future when the run is cancelled;
    /// production compactors should override this and forward the flag into
    /// any model request or other cancellable work they start.
    async fn compact_response_items_cancelled(
        &self,
        instructions: Option<&str>,
        items: &[ResponseInputItem],
        trigger: CompactionTrigger,
        cancel: Option<Arc<AtomicBool>>,
    ) -> std::result::Result<Option<ReactiveCompaction>, CompactionFailure> {
        crate::cancellation::await_cancelled(
            self.compact_response_items(instructions, items, trigger),
            cancel,
        )
        .await
        .map_err(|error| CompactionFailure::new(error, deepagent_models::Usage::default()))
    }

    /// Accounted native-surface compaction.  The compatibility default keeps
    /// existing compactors source-compatible; provider-native implementations
    /// that can observe usage after declining a replacement should override it.
    async fn compact_response_items_accounted(
        &self,
        instructions: Option<&str>,
        items: &[ResponseInputItem],
        trigger: CompactionTrigger,
        cancel: Option<Arc<AtomicBool>>,
    ) -> std::result::Result<CompactionOutcome, CompactionFailure> {
        let compaction = self
            .compact_response_items_cancelled(instructions, items, trigger, cancel)
            .await?;
        Ok(match compaction {
            Some(compaction) => CompactionOutcome::adopted(compaction),
            None => CompactionOutcome::none(),
        })
    }

    /// Review the replacement against the actual request before committing it.
    /// Durable compactors must invoke `approve` before writing a history boundary.
    async fn compact_response_items_with_budget(
        &self,
        instructions: Option<&str>,
        items: &[ResponseInputItem],
        trigger: CompactionTrigger,
        cancel: Option<Arc<AtomicBool>>,
        approve: &(dyn for<'candidate> Fn(&'candidate ReactiveCompaction) -> bool + Sync),
    ) -> std::result::Result<CompactionOutcome, CompactionFailure> {
        let mut outcome = self
            .compact_response_items_accounted(instructions, items, trigger, cancel)
            .await?;
        if let Some(candidate) = outcome.compaction.as_ref() {
            if !approve(candidate) {
                outcome.observed_usage.absorb(candidate.usage);
                outcome.compaction = None;
            }
        }
        Ok(outcome)
    }

    /// Prefire pass-1 (Grok two-pass): summarize the stable prefix of
    /// `messages` into a cacheable [`PrefireNote`], run off the critical path.
    /// Default: no prefire support (`None`) — keeps non-model compactors and
    /// tests unaffected.
    async fn prefire_pass1(&self, _messages: &[Message]) -> Result<Option<PrefireNote>> {
        Ok(None)
    }

    /// Production Responses prefire pass-1. Default bridges through the
    /// compatibility projection.
    async fn prefire_pass1_response_items(
        &self,
        instructions: Option<&str>,
        items: &[ResponseInputItem],
    ) -> Result<Option<PrefireNote>> {
        let messages = deepagent_models::messages_from_response_items(instructions, items);
        self.prefire_pass1(&messages).await
    }

    /// Cancellation-aware background prefire. A run-owned prefire must not
    /// keep waiting for its summary request after the owning run is stopped.
    async fn prefire_pass1_response_items_cancelled(
        &self,
        instructions: Option<&str>,
        items: &[ResponseInputItem],
        cancel: Option<Arc<AtomicBool>>,
    ) -> std::result::Result<Option<PrefireNote>, CompactionFailure> {
        crate::cancellation::await_cancelled(
            self.prefire_pass1_response_items(instructions, items),
            cancel,
        )
        .await
        .map_err(|error| CompactionFailure::new(error, deepagent_models::Usage::default()))
    }

    /// Prefire pass-2 apply: if `note` still matches the current conversation
    /// prefix (fingerprint check), combine it with the live tail into a full
    /// compaction without a blocking summary call. Default: `None` (caller
    /// falls back to the synchronous [`Self::compact`]).
    async fn apply_prefire(
        &self,
        _note: &PrefireNote,
        _messages: &[Message],
    ) -> Result<Option<ReactiveCompaction>> {
        Ok(None)
    }

    /// Production Responses prefire pass-2. Default bridges through the
    /// compatibility projection.
    async fn apply_prefire_response_items(
        &self,
        note: &PrefireNote,
        instructions: Option<&str>,
        items: &[ResponseInputItem],
    ) -> Result<Option<ReactiveCompaction>> {
        let messages = deepagent_models::messages_from_response_items(instructions, items);
        self.apply_prefire(note, &messages).await
    }

    /// Cancellation-aware native prefire adoption. An implementation may run
    /// hooks, regenerate a summary and persist the compaction boundary.
    async fn apply_prefire_response_items_cancelled(
        &self,
        note: &PrefireNote,
        instructions: Option<&str>,
        items: &[ResponseInputItem],
        cancel: Option<Arc<AtomicBool>>,
    ) -> std::result::Result<Option<ReactiveCompaction>, CompactionFailure> {
        crate::cancellation::await_cancelled(
            self.apply_prefire_response_items(note, instructions, items),
            cancel,
        )
        .await
        .map_err(|error| CompactionFailure::new(error, note.usage))
    }

    /// A pre-adoption hook can require regeneration after speculative spend.
    /// Preserve paid-but-not-adopted work through the same CompactionOutcome
    /// boundary used by synchronous compaction. Old implementations keep their
    /// cancellation entry point and original note accounting by default.
    async fn apply_prefire_response_items_accounted(
        &self,
        note: &PrefireNote,
        instructions: Option<&str>,
        items: &[ResponseInputItem],
        cancel: Option<Arc<AtomicBool>>,
    ) -> std::result::Result<CompactionOutcome, CompactionFailure> {
        Ok(
            match self
                .apply_prefire_response_items_cancelled(note, instructions, items, cancel)
                .await?
            {
                Some(compaction) => CompactionOutcome::adopted(compaction),
                None => CompactionOutcome::observed(note.usage),
            },
        )
    }
}

/// Resolves an attachment reference to a base64 data URL for provider wire
/// encoding. Implemented by the app layer, which owns attachment storage, so the
/// runtime crate stays free of any filesystem/attachment dependency (parity with
/// [`RelevantMemoryProvider`] / [`ReactiveContextCompactor`]).
///
/// Return a `data:<mime>;base64,<...>` URL for the protocol adapter.
/// If the attachment cannot be materialized, return `None` to keep only text.
pub trait AttachmentDataResolver: Send + Sync {
    fn data_url(&self, attachment: &deepagent_core::message::MessageAttachment) -> Option<String>;
    /// Checked materialization used by the sampling boundary. Integrity errors
    /// must abort the request rather than silently projecting text-only input.
    /// The default preserves existing non-file resolver implementations.
    fn try_data_url(
        &self,
        attachment: &deepagent_core::message::MessageAttachment,
    ) -> Result<Option<String>> {
        Ok(self.data_url(attachment))
    }
    /// Eligibility for request pricing. File-backed implementations can avoid
    /// loading and base64-encoding image bytes on every meter refresh.
    fn is_resolvable(&self, attachment: &deepagent_core::message::MessageAttachment) -> bool {
        self.data_url(attachment).is_some()
    }
}

/// Writes model Surface changes to the existing session log before adoption.
pub trait ContextSurfacePersistence: Send + Sync {
    /// Restore content-free cache evidence from the existing run ledger.
    fn load_cache_diagnostics(
        &self,
        _cache_scope_fingerprint: &str,
    ) -> Result<Option<deepagent_models::cache_diagnostics::CachePrefixDiagnostics>> {
        Ok(None)
    }
    fn replace_tool_results(&self, strategy: &str, replacements: &[(String, String)])
        -> Result<()>;
    fn record_snip(&self, tags: &[String]) -> Result<()>;
    /// Persist the periodic todo-reminder pacing counters in the existing
    /// session event stream. Hosts without durable session replay may keep the
    /// default no-op and retain in-run pacing only.
    fn record_todo_reminder_progress(
        &self,
        _turns_since_todo_write: u64,
        _turns_since_todo_reminder: u64,
    ) -> Result<()> {
        Ok(())
    }
    /// Commit the complete identity/body before it becomes model-visible.
    /// Hosts must support durable context attachments before enabling this
    /// writer; an unsupported writer must not silently lose model-visible content.
    fn record_context_attachment(&self, _item: &ResponseInputItem) -> Result<()> {
        Err(CoreError::invalid(
            "Surface persistence does not support context attachments",
        ))
    }
}

/// One background-prefetched memory ready for injection (§3.2, Claude Code
/// `relevant_memories` attachment). `id` is a stable entry id used for
/// per-session de-duplication; `block` is the already-rendered content
/// (without the surrounding `<system-reminder>` wrapper).
pub use deepagent_context::memory_attachment::RelevantMemory;

/// Retrieves memories relevant to the evolving conversation, off the critical
/// path (Claude Code `startRelevantMemoryPrefetch`). The runtime calls this in
/// a background task at the start of a turn; when it settles, fresh entries are
/// injected as a `<system-reminder>` for the *next* request. Injected via a
/// trait so the runtime crate stays free of any knowledge/app-core dependency
/// (parity with [`ReactiveContextCompactor`]).
#[async_trait]
pub trait RelevantMemoryProvider: Send + Sync {
    /// Retrieve memories relevant to `query`, excluding ids in
    /// `already_surfaced`. Best-first, already length/score filtered by the
    /// implementation. An empty result means nothing relevant (not an error).
    ///
    /// `recent_tools` are the tool names the run has been calling lately. The
    /// implementation uses them to suppress *usage reference* material the model
    /// is already demonstrating in the transcript, while still returning the
    /// pitfalls and warnings about those same tools — the distinction Claude Code
    /// spells out in its memory-selection prompt, and the reason a keyword match
    /// alone produces false positives.
    async fn fetch_relevant(
        &self,
        query: &str,
        already_surfaced: &[String],
        recent_tools: &[String],
    ) -> Result<Vec<RelevantMemory>>;
}

/// Cap on distinct memories currently visible on the retained Surface.
/// Bounds cumulative injection (Claude Code caps by
/// `RELEVANT_MEMORIES_CONFIG.MAX_SESSION_BYTES`; we cap by entry count since
/// our entries are short knowledge excerpts). Removal releases this budget.
const MAX_SURFACED_MEMORIES_PER_RUN: usize = 12;

/// Current todo state for the periodic reminder (§3.1 attachment breadth).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TodoReminderSnapshot {
    /// Whether the list currently has any items.
    pub has_items: bool,
    /// Rendered list (embeddable in the reminder body).
    pub rendered: String,
}

/// Supplies the current todo list for the periodic on-plan reminder. Injected
/// via a trait so the runtime crate stays free of the `TodoStore` concept
/// (parity with [`RelevantMemoryProvider`] / [`ReactiveContextCompactor`]).
pub trait TodoReminderSource: Send + Sync {
    /// Snapshot the current todo list for a reminder.
    fn todo_snapshot(&self) -> TodoReminderSnapshot;
}

/// Assistant turns of todo inactivity before a periodic todo reminder fires
/// (both "turns since last todo_write" and "turns since last reminder" must
/// cross it). Aligned with Claude Code `attachments.ts::TODO_REMINDER_CONFIG`
/// (TURNS_SINCE_WRITE = TURNS_BETWEEN_REMINDERS = 10).
const TODO_REMINDER_TURN_THRESHOLD: usize = 10;

/// Sliding-window size for wall-banging detection across tool observations.
const FAILURE_WINDOW: usize = 12;
/// Same-tool failures inside the window that force a strategy-change hint.
const STRATEGY_SHIFT_THRESHOLD: usize = 4;
/// Stop proactive auto-compact after this many consecutive failures for the
/// rest of the run. Aligned with Claude Code
/// `autoCompact.ts::MAX_CONSECUTIVE_AUTOCOMPACT_FAILURES` (3).
const MAX_CONSECUTIVE_AUTOCOMPACT_FAILURES: u32 = 3;
/// Multi-turn "continue" recoveries after a max-tokens truncation (post
/// escalation). Aligned with Claude Code
/// `query.ts::MAX_OUTPUT_TOKENS_RECOVERY_LIMIT` (3).
const MAX_OUTPUT_TOKENS_RECOVERY_LIMIT: usize = 3;
/// Injected user message that resumes a max-tokens-truncated turn. Wording
/// mirrors Claude Code's recovery message (query.ts L1225).
const MAX_OUTPUT_RECOVERY_PROMPT: &str = "Output token limit hit. Resume directly — no apology, \
    no recap of what you were doing. Pick up mid-thought if that is where the cut happened. \
    Break remaining work into smaller pieces.";
/// Cap on 429 rate-limit attempts, lower than the general retry budget.
/// Aligned with Grok `retry.rs::RATE_LIMIT_RETRY_THRESHOLD` (2): rate-limit
/// waits can be long, so escalate to the caller instead of burning backoff.
const RATE_LIMIT_RETRY_THRESHOLD: usize = 2;
/// Inject a context-efficiency snip nudge after roughly this much token
/// growth without a snip. Aligned with Claude Code
/// `attachments.ts::getContextEfficiencyAttachment` (“every N tokens of
/// growth without a snip”, ~10k pacing).
const SNIP_NUDGE_INTERVAL_TOKENS: u64 = 10_000;
/// Consecutive identical tool calls (same name + arguments) that trip the
/// client-side doom-loop detector. Grok's doom-loop is a SERVER signal
/// (`x-grok-doom-loop-check`); DeepSeek has no such header, so this is the
/// pure-client heuristic the upgrade doc specifies (repeated identical tool
/// calls / outputs), grounded in Grok's `progress_signature` stall idea.
const DOOM_LOOP_REPEAT_THRESHOLD: usize = 3;

/// Provider-native Responses conversation state.
///
/// `ModelAgent` still keeps `messages` as a UI/compaction/stall transcript
/// projection, but every provider request is built from this structure. This
/// mirrors Codex's item-native Responses history model and prevents new tool
/// turns from being re-derived through the old chat `Message.tool_calls`
/// projection.
#[derive(Debug, Clone, Default)]
struct ResponseHistory {
    instructions: Option<String>,
    items: Vec<ResponseInputItem>,
}

impl ResponseHistory {
    fn from_messages(messages: &[Message]) -> Self {
        let (instructions, items) = deepagent_models::response_items_from_messages(messages);
        Self {
            instructions,
            items,
        }
    }

    fn request(&self, model: impl Into<String>) -> ResponseRequest {
        ResponseRequest::from_response_items(model, self.instructions.clone(), self.items.clone())
    }

    fn replace_from_messages(&mut self, messages: &[Message]) {
        let (instructions, items) =
            deepagent_models::response_items_from_messages_with_native_calls(messages, &self.items);
        *self = Self {
            instructions,
            items,
        };
    }

    fn replace_items(&mut self, items: Vec<ResponseInputItem>) {
        self.items = items;
    }

    fn push_message_projection(&mut self, message: &Message) {
        match message.role {
            Role::System
                if self.items.is_empty()
                    && !deepagent_core::runtime_snapshot::RuntimeSnapshot::has_envelope_marker(
                        &ResponseInputItem::from_message_content(message),
                    ) =>
            {
                self.instructions = Some(match self.instructions.take() {
                    Some(existing) if !existing.is_empty() => {
                        format!("{existing}\n\n{}", message.content)
                    }
                    _ => message.content.clone(),
                });
            }
            Role::Tool => {
                let call_id = message.tool_call_id.clone().unwrap_or_default();
                self.push_tool_output(
                    call_id,
                    deepagent_core::tool_content::ToolResultBody::from_message(message),
                );
            }
            _ => {
                if message.should_persist_reasoning() {
                    let reasoning = message.reasoning_content.as_deref().unwrap();
                    self.items.push(ResponseInputItem::Reasoning {
                        id: None,
                        content: reasoning.to_string(),
                        signature: None,
                        responses_replay: None,
                    });
                }
                self.items.extend(
                    message
                        .tool_calls
                        .iter()
                        .map(ResponseInputItem::from_function_call),
                );
                if !message.content.is_empty() || message.tool_calls.is_empty() {
                    self.items
                        .push(ResponseInputItem::from_message_content(message));
                }
            }
        }
    }

    fn push_tool_output(
        &mut self,
        call_id: String,
        output: deepagent_core::tool_content::ToolResultBody,
    ) {
        if self.is_custom_call(&call_id) {
            self.items
                .push(ResponseInputItem::CustomToolCallOutput { call_id, output });
        } else {
            self.items
                .push(ResponseInputItem::FunctionCallOutput { call_id, output });
        }
    }

    fn is_custom_call(&self, call_id: &str) -> bool {
        self.items.iter().any(|item| {
            matches!(
                item,
                ResponseInputItem::CustomToolCall {
                    call_id: existing,
                    ..
                } if existing == call_id
            )
        })
    }

    fn extend_output_items(&mut self, items: &[ResponseOutputItem]) {
        self.items.extend(items.iter().cloned());
    }
}

/// One local projection for this agent's immutable provider route. Keep exact
/// request equality rather than a lossy header hash; history replacements and
/// in-run tool discovery must refresh pricing too. Never retain image bytes.
struct RequestMeasurement {
    request: ResponseRequest,
    pricing: RequestPricing,
    fingerprint: u64,
    surface: deepagent_context::SurfaceTokenBreakdown,
    preflight: PreflightCount,
}

#[derive(Clone, Copy, Default)]
enum PreflightCount {
    #[default]
    Pending,
    Unavailable,
    Counted(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RequestPricing {
    route: u64,
    budgeted: bool,
    attachment_tokens: usize,
}

/// An [`Agent`] that delegates decision-making to a model.
pub struct ModelAgent {
    client: Arc<ModelClient>,
    model: String,
    /// Running conversation, seeded with system + user messages.
    messages: Vec<Message>,
    /// Provider-native Responses history used for every model request.
    response_history: ResponseHistory,
    cache_session: Option<SessionId>,
    cache_diagnostics: Option<deepagent_models::cache_diagnostics::CachePrefixDiagnostics>,
    pruned_chars_since_request: usize,
    /// Tool schemas advertised to the model each turn.
    tools: Vec<ToolSchema>,
    /// Host-owned visibility policy, refreshed before each model turn so a
    /// discovery call can expose schemas within the same run.
    tool_schema_source: Option<ToolSchemaSource>,
    tool_schema_observer: Option<ToolSchemaObserver>,
    preparation_observer: Option<PreparationObserver>,
    /// Most recent tool call id, used to correlate the next tool result.
    pending_tool_call_id: Option<String>,
    /// Optional live event sink: when set, token/reasoning deltas are forwarded
    /// as [`RuntimeEvent`]s for streaming to a UI.
    events: Option<Arc<dyn RuntimeEventSink>>,
    /// Cumulative token usage summed across every model call this run.
    usage: Arc<RunUsageTracker>,
    /// Optional host accounting owner. Forward each physical attempt without
    /// sharing this agent's private context gauge or replay history.
    call_usage_sink: Option<Arc<dyn CallUsageSink>>,
    /// The run's context occupancy snapshot, as assembled before the first
    /// request. Each answered request updates it from the provider's own
    /// numbers and re-emits it, so the occupancy surface has one source.
    context_snapshot: Option<deepagent_context::ContextUsageSnapshot>,
    surface_persistence: Option<Arc<dyn ContextSurfacePersistence>>,
    tool_context_reset: Option<deepagent_tools::ToolContextReset>,
    /// Provider-native Responses output items from the latest completed model
    /// turn, drained by the runtime loop into the append-only session log.
    pending_response_items: Vec<ResponseOutputItem>,
    /// Reasoning effort resolved for the current model connection.
    reasoning_effort: ReasoningEffort,
    /// Explicit selection, distinct from this attempt's resolved effort above.
    /// None keeps model-default provenance across retries.
    requested_reasoning_effort: Option<ReasoningEffort>,
    /// Provider attempts per turn for transient/empty-stream failures.
    max_model_attempts: usize,
    reactive_compactor: Option<Arc<dyn ReactiveContextCompactor>>,
    /// Proactive auto-compact threshold in tokens (Claude Code
    /// `getAutoCompactThreshold`). `None` disables the per-turn check.
    proactive_compaction_threshold: Option<u64>,
    /// Consecutive proactive auto-compact failures (circuit breaker input).
    autocompact_consecutive_failures: u32,
    /// Prompt tokens reported by the most recent model call. The next-request
    /// estimate adds the signed native-Surface delta after this anchor.
    context_meter: deepagent_context::ContextMeter,
    request_measurement: std::sync::Mutex<Option<RequestMeasurement>>,
    context_policy: Option<deepagent_context::ContextPolicy>,
    request_max_output_override: Option<u32>,
    /// Diagnostic tokens freed by snips since the last provider report.
    /// Pressure decisions use the meter's signed native-Surface delta.
    snip_tokens_freed_unreflected: u64,
    /// Name of the registered history-snip tool, when available to this run.
    snip_tool: Option<String>,
    /// Estimated context size at the last snip nudge (or last snip/compact).
    snip_nudge_baseline_tokens: Option<u64>,
    /// Tags (`uN`) of conversation segments actually snipped this run. The app
    /// layer persists these as `ContextSnipped` so a history rebuild after a
    /// restart re-applies the snip (Claude Code `removedUuids` parity).
    snipped_tags: std::collections::BTreeSet<String>,
    snipped_tags_persisted: std::collections::BTreeSet<String>,
    /// Provider usage of the model calls the run loop did not make itself:
    /// compaction summaries (including background prefire pass-1 notes that were
    /// later discarded). Kept apart from `usage` so the per-turn numbers the UI
    /// shows stay the sampling loop's, while the run's cost entry is complete.
    side_usage: crate::agent::RunUsage,
    /// Prefire (Grok two-pass) start line in tokens: below the real
    /// `proactive_compaction_threshold` by the lead margin. When the estimate
    /// crosses this, a background pass-1 is scheduled. `None` disables prefire.
    prefire_start_threshold: Option<u64>,
    /// Cached pass-1 note ready for a fast pass-2 apply at the real threshold.
    prefire_cache: Option<PrefireNote>,
    /// In-flight background pass-1 task; awaited if compaction fires first.
    prefire_handle: Option<
        tokio::task::JoinHandle<std::result::Result<Option<PrefireNote>, CompactionFailure>>,
    >,
    /// Sliding window of recent tool outcomes `(tool, ok)`, used to detect a
    /// wall-banging loop: many failures of the same tool in a short span even
    /// with unrelated successes interleaved. Drives the escalated recovery
    /// hint that forces a strategy change instead of endless retry variants.
    recent_tool_results: std::collections::VecDeque<(String, bool)>,
    /// Sliding window of recent tool-call signatures (name + arguments), for
    /// the client-side doom-loop detector (repeated identical calls = stall).
    recent_call_signatures: std::collections::VecDeque<String>,
    /// Signature already nudged for the current stall, so the doom-loop nudge
    /// fires once per stall (not every turn once the threshold is crossed).
    doom_loop_nudged_signature: Option<String>,
    /// Background relevant-memory prefetch provider (§3.2). `None` disables it.
    memory_provider: Option<Arc<dyn RelevantMemoryProvider>>,
    /// Resolves image attachment references to data URLs at request build time.
    attachment_resolver: Option<Arc<dyn AttachmentDataResolver>>,
    /// In-flight background prefetch task; polled non-blocking each turn.
    memory_prefetch_handle: Option<tokio::task::JoinHandle<Result<Vec<RelevantMemory>>>>,
    /// When the in-flight prefetch started (for injection-latency telemetry).
    memory_prefetch_started_at: Option<std::time::Instant>,
    /// The user query the last prefetch was fired for — a new query (new user
    /// turn) triggers a fresh prefetch; identical queries do not re-fire.
    last_prefetch_query: Option<String>,
    /// Derived cache of intact memory identities on the CURRENT native Surface.
    /// Never extended from historical telemetry IDs.
    surfaced_memory_ids: std::collections::HashSet<String>,
    /// Injections produced this run, waiting to be persisted as durable
    /// `MemoriesInjected` events by the loop: `(ids, latency_ms)`.
    pending_memory_injections: Vec<(Vec<String>, u64)>,
    /// Periodic todo-reminder source (§3.1). `None` disables it.
    todo_source: Option<Arc<dyn TodoReminderSource>>,
    /// Assistant turns since the model last called `todo_write`.
    turns_since_todo_write: usize,
    /// Assistant turns since the last periodic todo reminder was injected.
    turns_since_todo_reminder: usize,
    /// Stall/laziness classifier for final answers (§2.3, Grok
    /// `laziness_classifier.rs`). `None` disables the check entirely.
    stall_classifier: Option<Arc<dyn StallClassifier>>,
    stall_run_constraint: Option<Arc<AtomicBool>>,
    /// Advisory stall nudges already injected this run (cap:
    /// [`MAX_STALL_NUDGES_PER_RUN`]).
    stall_nudges_used: u32,
    /// Total tool calls actually issued this run — the tamper-proof
    /// `tool_calls_made` fact in the stall transcript's `[runtime_state]`.
    tool_calls_made: usize,
    /// Run start instant for the `turn_elapsed_seconds` runtime-state fact.
    run_started_at: std::time::Instant,
}

impl ModelAgent {
    /// Build a model agent.
    ///
    /// `system` is the system prompt; `goal` is the user's task. `tools` are the
    /// schemas the model may call (typically derived from the
    /// `ToolRegistry`'s visible set for the agent's permissions).
    pub fn new(
        client: Arc<ModelClient>,
        model: impl Into<String>,
        system: impl Into<String>,
        goal: impl Into<String>,
        tools: Vec<ToolSchema>,
    ) -> Self {
        Self::new_with_attachments(client, model, system, goal, Vec::new(), tools)
    }

    /// Build a live turn with the same admitted references as the session log.
    /// The text-only constructor remains source-compatible.
    pub fn new_with_attachments(
        client: Arc<ModelClient>,
        model: impl Into<String>,
        system: impl Into<String>,
        goal: impl Into<String>,
        attachments: Vec<deepagent_core::message::MessageAttachment>,
        tools: Vec<ToolSchema>,
    ) -> Self {
        let messages = vec![
            Message::system(system),
            Message::user(goal).with_attachments(attachments),
        ];
        let response_history = ResponseHistory::from_messages(&messages);
        let requested_reasoning_effort = if client.prefers_model_reasoning_default() {
            None
        } else {
            Some(ReasoningEffort::default())
        };
        Self {
            client,
            model: model.into(),
            messages,
            response_history,
            cache_session: None,
            cache_diagnostics: None,
            pruned_chars_since_request: 0,
            tools,
            tool_schema_source: None,
            tool_schema_observer: None,
            preparation_observer: None,
            pending_tool_call_id: None,
            events: None,
            usage: Arc::new(RunUsageTracker::default()),
            call_usage_sink: None,
            context_snapshot: None,
            surface_persistence: None,
            tool_context_reset: None,
            pending_response_items: Vec::new(),
            reasoning_effort: ReasoningEffort::default(),
            requested_reasoning_effort,
            max_model_attempts: 3,
            reactive_compactor: None,
            proactive_compaction_threshold: None,
            autocompact_consecutive_failures: 0,
            context_meter: deepagent_context::ContextMeter::default(),
            request_measurement: std::sync::Mutex::new(None),
            context_policy: None,
            request_max_output_override: None,

            snip_tokens_freed_unreflected: 0,
            snip_tool: None,
            snip_nudge_baseline_tokens: None,
            snipped_tags: std::collections::BTreeSet::new(),
            snipped_tags_persisted: std::collections::BTreeSet::new(),
            side_usage: crate::agent::RunUsage::default(),
            prefire_start_threshold: None,
            prefire_cache: None,
            prefire_handle: None,
            recent_tool_results: std::collections::VecDeque::new(),
            recent_call_signatures: std::collections::VecDeque::new(),
            doom_loop_nudged_signature: None,
            memory_provider: None,
            attachment_resolver: None,
            memory_prefetch_handle: None,
            memory_prefetch_started_at: None,
            last_prefetch_query: None,
            surfaced_memory_ids: std::collections::HashSet::new(),
            pending_memory_injections: Vec::new(),
            todo_source: None,
            turns_since_todo_write: 0,
            // Start eligible on the reminder axis so the write-inactivity axis
            // is the effective gate for the first reminder.
            turns_since_todo_reminder: TODO_REMINDER_TURN_THRESHOLD,
            stall_classifier: None,
            stall_run_constraint: None,
            stall_nudges_used: 0,
            tool_calls_made: 0,
            run_started_at: std::time::Instant::now(),
        }
    }

    fn push_message(&mut self, message: Message) {
        self.response_history.push_message_projection(&message);
        // Runtime feedback/reminders are not durable user turns. They must not
        // consume tag numbers that recovery derives from the session log.
        self.sync_message_projection();
    }

    /// Rebuild the compatibility transcript from the provider-native Surface.
    /// Runtime mutations must update the native items first; this projection is
    /// never used as the source for a live provider request. Meter complete
    /// request surfaces separately, after pending tool calls have results.
    fn sync_message_projection(&mut self) {
        let visible =
            deepagent_context::memory_attachment::surfaced_memory_ids(&self.response_history.items)
                .into_iter()
                .collect();
        if !self.surfaced_memory_ids.is_subset(&visible) {
            self.invalidate_memory_prefetch();
        }
        self.surfaced_memory_ids = visible;
        self.messages = deepagent_models::messages_from_response_items(
            self.response_history.instructions.as_deref(),
            &self.response_history.items,
        );
        for message in &mut self.messages {
            if message.role == Role::Assistant && message.tool_calls.is_empty() {
                message.reasoning_content = None;
            }
        }
    }

    pub fn with_surface_persistence(
        mut self,
        persistence: Arc<dyn ContextSurfacePersistence>,
    ) -> Self {
        self.surface_persistence = Some(persistence);
        self
    }

    /// Supply schemas from the host's existing registry and visibility policy.
    /// This only changes model disclosure; invocation authorization stays in
    /// the runtime tool pipeline.
    pub fn with_tool_schema_source(
        self,
        source: Arc<dyn Fn() -> Vec<ToolSchema> + Send + Sync>,
    ) -> Self {
        self.with_fallible_tool_schema_source(Arc::new(move || Ok(source())))
    }

    /// Project schemas only after the host has committed their capability
    /// generation. The existing infallible builder remains source-compatible.
    pub fn with_fallible_tool_schema_source(self, source: ToolSchemaSource) -> Self {
        self.with_ordered_tool_schema_source(Arc::new(move || {
            let mut tools = source()?;
            Self::sort_tool_schemas(&mut tools);
            Ok(tools)
        }))
    }

    fn sort_tool_schemas(tools: &mut [ToolSchema]) {
        tools.sort_by(|a, b| (&a.function.name, &a.kind).cmp(&(&b.function.name, &b.kind)));
    }

    /// Preserve a host's deterministic order, including the already committed
    /// resident prefix and the ordered, permission-filtered discovery suffix.
    pub fn with_ordered_tool_schema_source(mut self, source: ToolSchemaSource) -> Self {
        self.tool_schema_source = Some(source);
        self
    }

    pub fn with_tool_schema_observer(mut self, observer: ToolSchemaObserver) -> Self {
        self.tool_schema_observer = Some(observer);
        self
    }

    /// Observe local phases between entering a model turn and dispatching its
    /// provider request. Hosts use this for content-free performance logs.
    pub fn with_preparation_observer(mut self, observer: PreparationObserver) -> Self {
        self.preparation_observer = Some(observer);
        self
    }

    fn start_preparation_timer(&self) -> Option<std::time::Instant> {
        self.preparation_observer
            .as_ref()
            .map(|_| std::time::Instant::now())
    }

    fn report_preparation(&self, phase: &'static str, started_at: Option<std::time::Instant>) {
        if let (Some(observer), Some(started_at)) = (&self.preparation_observer, started_at) {
            let elapsed_ms = u64::try_from(started_at.elapsed().as_millis()).unwrap_or(u64::MAX);
            observer(phase, Some(elapsed_ms));
        }
    }

    fn mark_preparation(&self, phase: &'static str) {
        if let Some(observer) = &self.preparation_observer {
            observer(phase, None);
        }
    }

    fn push_tool_observation(
        &mut self,
        call_id: String,
        content: deepagent_core::tool_content::ToolResultBody,
    ) {
        self.response_history.push_tool_output(call_id, content);
        // Keep the provider input item-native while maintaining the
        // compatibility projection used by UI rendering, compaction, and stall
        // transcripts. Do not route this through `push_message`, or it would
        // re-derive a second Responses output item from the tool-role message.
        self.sync_message_projection();
    }

    /// Legacy compatibility bridge for compactors that have not yet returned
    /// native response items. Live context operations must use `replace_items`.
    #[cfg(test)]
    fn replace_messages_legacy(&mut self, messages: Vec<Message>) {
        let latest =
            deepagent_core::runtime_snapshot::latest_snapshot(&self.response_history.items)
                .map(|(item, _)| vec![item.clone()])
                .unwrap_or_default();
        self.messages = messages;
        self.response_history.replace_from_messages(&self.messages);
        deepagent_core::runtime_snapshot::retain_latest_snapshot(
            &latest,
            &mut self.response_history.items,
        );
        self.sync_message_projection();
    }

    fn reset_tool_context(&self, strategy: &str) {
        if let Some(reset) = &self.tool_context_reset {
            reset();
            tracing::debug!(
                strategy,
                "revoked tool observations for replaced model context"
            );
        }
    }

    fn push_native_tool_search_observation(
        &mut self,
        call_id: String,
        output: &serde_json::Value,
        succeeded: bool,
    ) {
        let item =
            ResponseInputItem::native_tool_search_output(call_id, succeeded, output, |name| {
                self.tools
                    .iter()
                    .find(|schema| schema.function.name == name)
                    .map(|schema| {
                        serde_json::json!({
                            "type": "function",
                            "name": schema.function.name,
                            "description": schema.function.description,
                            "parameters": schema.function.parameters,
                        })
                    })
            });
        self.response_history.items.push(item);
        self.sync_message_projection();
    }

    fn compaction_history(&self, compacted: &ReactiveCompaction) -> ResponseHistory {
        let mut history = self.response_history.clone();
        if let Some(items) = &compacted.response_items {
            history.replace_items(items.clone());
        } else {
            history.replace_from_messages(&compacted.messages);
        }
        deepagent_core::runtime_snapshot::retain_latest_snapshot(
            &self.response_history.items,
            &mut history.items,
        );
        history
    }

    fn adopt_compacted_history(&mut self, compacted: &ReactiveCompaction) {
        let history = self.compaction_history(compacted);
        self.reset_tool_context("compaction");
        self.invalidate_memory_prefetch();
        self.side_usage.record_call(&compacted.usage);
        self.response_history = history;
        self.sync_message_projection();
    }

    /// Tags of conversation segments snipped during this run (sorted, empty
    /// when none). The app layer persists these so a restart re-applies the
    /// snip.
    pub fn snipped_tags(&self) -> Vec<String> {
        self.snipped_tags
            .difference(&self.snipped_tags_persisted)
            .cloned()
            .collect()
    }

    fn retire_stale_tool_results(
        &mut self,
        min_tokens: usize,
        strategy: &str,
        commands_only: bool,
    ) -> Result<usize> {
        let protected_start = self
            .response_history
            .items
            .len()
            .saturating_sub(crate::snip::SNIP_PROTECTED_RECENT_MESSAGES);
        let replacements: Vec<_> = self
            .response_history
            .items
            .iter()
            .take(protected_start)
            .filter_map(|item| match item {
                ResponseInputItem::FunctionCallOutput { call_id, output }
                | ResponseInputItem::CustomToolCallOutput { call_id, output }
                    if (!output.text().is_empty() || output.attachments().next().is_some())
                        && deepagent_context::TokenCounter::count(
                            &deepagent_context::HeuristicTokenizer::new(),
                            &output.text(),
                        ) > min_tokens =>
                {
                    let tool_name = self
                        .response_history
                        .items
                        .iter()
                        .find_map(|item| match item {
                            ResponseInputItem::FunctionCall {
                                call_id: id, name, ..
                            }
                            | ResponseInputItem::CustomToolCall {
                                call_id: id, name, ..
                            } if id == call_id => Some(name.as_str()),
                            _ => None,
                        })
                        .unwrap_or("unknown");
                    if commands_only && !matches!(tool_name, "bash" | "shell" | "exec_command") {
                        return None;
                    }
                    let ok = serde_json::from_str::<serde_json::Value>(&output.text())
                        .ok()
                        .and_then(|value| value.get("ok").and_then(serde_json::Value::as_bool))
                        .unwrap_or(true);
                    retire_tool_result_text(tool_name, call_id, ok, &output.text())
                        .map(|text| (call_id.clone(), text))
                }
                _ => None,
            })
            .collect();
        if let Some(persistence) = &self.surface_persistence {
            persistence.replace_tool_results(strategy, &replacements)?;
        }
        if !replacements.is_empty() {
            self.reset_tool_context(strategy);
        }
        for item in self.response_history.items.iter_mut().take(protected_start) {
            match item {
                ResponseInputItem::FunctionCallOutput { call_id, output }
                | ResponseInputItem::CustomToolCallOutput { call_id, output } => {
                    if let Some((_, replacement)) =
                        replacements.iter().find(|(id, _)| id == call_id)
                    {
                        self.pruned_chars_since_request += output
                            .text()
                            .chars()
                            .count()
                            .saturating_sub(replacement.chars().count());
                        output.replace_text(replacement.clone());
                    }
                }
                _ => {}
            }
        }
        self.sync_message_projection();
        Ok(replacements.len())
    }

    fn request_for_current_history(&self) -> Result<ResponseRequest> {
        self.request_for_history(&self.response_history)
    }

    fn request_for_history(&self, history: &ResponseHistory) -> Result<ResponseRequest> {
        let mut request = history.request(self.model.clone());
        if let Some(session) = self.cache_session {
            request = request.with_cache_session(session);
        }
        request.reasoning_effort = self.requested_reasoning_effort;
        self.client.validate_response_image_contract(&request)?;
        if let Some(resolver) = self.attachment_resolver.as_ref() {
            let mut urls = std::collections::BTreeMap::new();
            let mut references = std::collections::BTreeMap::new();
            for item in &request.input {
                for attachment in item.image_attachments() {
                    if attachment.kind == "image" {
                        // Both provider adapters index materialized URLs by
                        // id. Reject ambiguous history, never let a later
                        // reference overwrite an earlier content identity.
                        if let Some(previous) = references.insert(&attachment.id, attachment) {
                            if previous != attachment {
                                return Err(CoreError::invalid(
                                        "attachment_integrity: conflicting image references; reattach with a new id",
                                    ));
                            }
                        }
                        if let Some(url) = resolver.try_data_url(attachment)? {
                            if let Some(previous) = urls.get(&attachment.id) {
                                if previous != &url {
                                    return Err(CoreError::invalid(
                                        "attachment_integrity: inconsistent image materialization",
                                    ));
                                }
                            }
                            urls.insert(attachment.id.clone(), url);
                        }
                    }
                }
            }
            if !urls.is_empty() {
                request.attachment_data_urls = urls;
            }
        }
        Ok(request)
    }

    fn push_provider_output_items(&mut self, items: &[ResponseOutputItem]) {
        self.response_history.extend_output_items(items);
        self.sync_message_projection();
    }

    /// Carry the durable conversation identity across user turns for provider caching.
    pub fn with_cache_session(mut self, session: SessionId) -> Self {
        self.cache_session = Some(session);
        self
    }

    /// Attach a live event sink so token/reasoning deltas stream out as
    /// [`RuntimeEvent`]s (builder style).
    pub fn with_events(mut self, events: Arc<dyn RuntimeEventSink>) -> Self {
        self.events = Some(events);
        self
    }

    /// Attach the user's requested reasoning effort.
    pub fn with_reasoning_effort(mut self, effort: ReasoningEffort) -> Self {
        self.reasoning_effort = effort;
        self.requested_reasoning_effort = Some(effort);
        self
    }

    /// Set provenance after seeding the initial effective effort for context UI.
    /// A default selection is resolved again for every actual model attempt.
    pub fn with_reasoning_effort_selection(mut self, effort: Option<ReasoningEffort>) -> Self {
        self.requested_reasoning_effort = effort;
        if let Some(effort) = effort {
            self.reasoning_effort = effort;
        }
        self
    }

    /// Bound transient-failure attempts per think step.
    /// Zero is clamped to one; Length/context recovery keep their own bounds.
    pub fn with_max_model_attempts(mut self, attempts: usize) -> Self {
        self.max_model_attempts = attempts.max(1);
        self
    }

    /// Observe the same per-attempt receipt used by this agent's accounting,
    /// including measured failures/cancellation and retries. Do not also book
    /// these receipts from an aggregate finalizer.
    pub fn with_call_usage_sink(mut self, sink: Arc<dyn CallUsageSink>) -> Self {
        self.call_usage_sink = Some(sink);
        self
    }

    pub fn with_reactive_compactor(mut self, compactor: Arc<dyn ReactiveContextCompactor>) -> Self {
        self.reactive_compactor = Some(compactor);
        self
    }

    /// Enable the proactive per-turn auto-compact check with the given token
    /// threshold (builder style). Requires a reactive compactor to act.
    pub fn with_proactive_compaction(mut self, threshold_tokens: u64) -> Self {
        self.proactive_compaction_threshold = Some(threshold_tokens);
        self
    }

    pub fn with_context_policy(mut self, policy: deepagent_context::ContextPolicy) -> Self {
        self.context_policy = Some(policy);
        self
    }

    fn request_budget(&self, model: &str, output: Option<u32>) -> Option<RequestContextBudget> {
        self.context_policy.as_ref()?;
        Some(RequestContextBudget::for_client(
            &self.client,
            model,
            output,
        ))
    }

    fn current_context_policy(&self) -> Option<deepagent_context::ContextPolicy> {
        let budget = self.request_budget(&self.model, self.request_max_output_override)?;
        let capability = self.client.capability(&self.model);
        let mut policy = deepagent_context::ContextPolicy::for_capability_with_output(
            &capability,
            self.reasoning_effort,
            Some(budget.output_tokens),
        );
        // The request estimate already includes the tool definitions.
        policy.prompt_budget = budget.input_tokens;
        policy.reserved_tool_tokens = 0;
        policy.auto_compact_at = policy
            .autocompact_threshold_tokens(None, None)
            .min(budget.input_tokens);
        Some(policy)
    }

    fn pressure_threshold(&self) -> Option<u64> {
        self.current_context_policy()
            .map(|policy| policy.auto_compact_at as u64)
            .or(self.proactive_compaction_threshold)
    }

    /// Attach the context occupancy snapshot the runtime assembled for this run.
    /// Each answered request re-publishes it with the provider's measured
    /// request size and cache split (`ContextUsage` after `Usage`).
    pub fn with_context_snapshot(
        mut self,
        snapshot: deepagent_context::ContextUsageSnapshot,
    ) -> Self {
        self.context_snapshot = Some(snapshot);
        self
    }

    /// Enable prefire (Grok two-pass) background pass-1 with the given start
    /// line in tokens (below the proactive threshold by the lead margin).
    /// Requires a reactive compactor that implements `prefire_pass1`/
    /// `apply_prefire`; otherwise it is a harmless no-op.
    pub fn with_prefire(mut self, start_threshold_tokens: u64) -> Self {
        self.prefire_start_threshold = Some(start_threshold_tokens);
        self
    }

    /// Attach a background relevant-memory prefetch provider (§3.2, Claude Code
    /// `startRelevantMemoryPrefetch`). When set, each new user turn fires an
    /// off-critical-path retrieval; settled results inject as a
    /// `<system-reminder>` before the next request. No-op when `None`.
    pub fn with_relevant_memory_provider(
        mut self,
        provider: Arc<dyn RelevantMemoryProvider>,
    ) -> Self {
        self.memory_provider = Some(provider);
        self
    }

    /// Attach an attachment resolver so image attachment references are
    /// materialized into provider image parts at request build time.
    pub fn with_attachment_resolver(mut self, resolver: Arc<dyn AttachmentDataResolver>) -> Self {
        self.attachment_resolver = Some(resolver);
        self
    }

    /// Attach a periodic todo-reminder source (§3.1, Claude Code
    /// `getTodoReminderAttachments`). When set, after
    /// [`TODO_REMINDER_TURN_THRESHOLD`] turns without a `todo_write` (and since
    /// the last reminder), a gentle on-plan `<system-reminder>` is injected.
    /// No-op when `None`.
    pub fn with_todo_reminder_source(mut self, source: Arc<dyn TodoReminderSource>) -> Self {
        self.todo_source = Some(source);
        self
    }

    /// Restore reminder pacing from the latest durable session checkpoint.
    pub fn with_todo_reminder_progress(
        mut self,
        turns_since_todo_write: u64,
        turns_since_todo_reminder: u64,
    ) -> Self {
        self.turns_since_todo_write = usize::try_from(turns_since_todo_write).unwrap_or(usize::MAX);
        self.turns_since_todo_reminder =
            usize::try_from(turns_since_todo_reminder).unwrap_or(usize::MAX);
        self
    }

    /// Attach a stall/laziness classifier (§2.3, Grok `laziness_classifier.rs`).
    /// When set, a final answer (no tool calls) is classified against the
    /// conversation tail; a confident stalled verdict injects one advisory
    /// nudge (cap [`MAX_STALL_NUDGES_PER_RUN`]) and re-enters the model turn.
    /// Advisory only — the classifier can never fail or block a run (fail-open,
    /// and after the cap every verdict passes the answer through). No-op when
    /// `None`.
    pub fn with_stall_classifier(mut self, classifier: Arc<dyn StallClassifier>) -> Self {
        self.stall_classifier = Some(classifier);
        self
    }

    /// Desktop runs audit executed work, not ordinary no-tool conversation.
    /// Shares the explicit per-run verification opt-out with the host.
    pub fn with_stall_run_constraint(mut self, disabled: Arc<AtomicBool>) -> Self {
        self.stall_run_constraint = Some(disabled);
        self
    }

    /// Register the history-snip tool name so snip results mutate the live
    /// conversation and periodic context-efficiency nudges are injected.
    /// Also tags every seeded non-meta user message with a stable `[id:uN]`
    /// marker the model can reference (Claude Code messages.ts L2345-2364
    /// appends id tags to user messages when HISTORY_SNIP is enabled).
    /// Call after `with_history` so seeded turns are tagged too.
    pub fn with_snip_tool(mut self, name: impl Into<String>) -> Self {
        self.snip_tool = Some(name.into());
        crate::snip::tag_response_user_items(&mut self.response_history.items);
        self.sync_message_projection();
        self
    }

    /// Seed prior conversation turns (builder style) for **session
    /// continuation**: the `history` messages are inserted between the system
    /// prompt and the current user goal, so the model sees the earlier dialog
    /// when resuming an existing session. Pass plain user/assistant turns;
    /// the agent appends the live turn's messages on top as usual.
    pub fn with_history(mut self, history: Vec<Message>) -> Self {
        if !history.is_empty() {
            self.reset_tool_context("history_replacement");
            self.invalidate_memory_prefetch();
            // messages == [system, goal]; reinsert as [system, history.., goal].
            let goal = self.messages.pop().expect("seeded with system + goal");
            self.messages.extend(history);
            self.messages.push(goal);
            self.response_history.replace_from_messages(&self.messages);
            self.sync_message_projection();
        }
        self
    }

    /// Seed provider-native Responses items for **session continuation**.
    ///
    /// This keeps resumed model input item-native (`function_call_output`,
    /// `custom_tool_call_output`, `web_search_call`, reasoning, etc.) instead
    /// of forcing the event log through the legacy chat `Message` projection.
    /// The current live user goal remains sourced from the seeded native Surface so
    /// per-run prompt decorations and history-snip tags stay visible.
    pub fn with_response_history(mut self, history: Vec<ResponseInputItem>) -> Self {
        if history.is_empty() {
            return self;
        }
        self.reset_tool_context("history_replacement");
        self.invalidate_memory_prefetch();
        let instructions = self.response_history.instructions.clone();
        let live_goal = self.response_history.items.last().filter(|item| matches!(item,
            ResponseInputItem::Message { role, .. } | ResponseInputItem::InputMessage { role, .. } if role == "user")).cloned();
        self.response_history = ResponseHistory {
            instructions,
            items: history,
        };
        if let Some(goal) = live_goal {
            self.response_history.items.push(goal);
        }
        self.sync_message_projection();
        self
    }

    /// Adopt context already committed with this input, in the same source then
    /// context order as durable replay. Existing Surface metering handles it.
    pub fn with_admitted_input_context(mut self, context: Option<ResponseInputItem>) -> Self {
        if let Some(item) = context {
            self.response_history.items.push(item);
            self.sync_message_projection();
        }
        self
    }

    /// The current conversation (for inspection / persistence).
    pub fn conversation(&self) -> &[Message] {
        &self.messages
    }

    /// Per-request route attribution of the same cumulative main-loop usage.
    /// Side calls retain their separately configured model and ledger origin.
    pub fn model_usage(&self) -> Vec<ModelUsage> {
        self.usage.models()
    }

    /// Record a tool observation as a `tool` role message correlated to its
    /// originating tool-call id.
    ///
    /// The result is wrapped in an explicit envelope (`{"status": "ok" |
    /// "error", "result"|"error": ...}`) so the model can reliably tell success
    /// from failure. On failure a short recovery hint is appended, nudging the
    /// model to retry with corrected arguments or try a different tool rather
    /// than giving up — the behaviour that makes tool use feel "smooth".
    fn record_observation(&mut self, obs: &Observation) -> Result<()> {
        // Correlate by the observation's own call id (set by the loop engine).
        // Fall back to the single most-recent pending id, then a synthetic one,
        // so older single-call paths keep working.
        let call_id = if let Some(call_id) = obs.call_id.clone() {
            if self.pending_tool_call_id.as_deref() == Some(call_id.as_str()) {
                self.pending_tool_call_id = None;
            }
            Some(call_id)
        } else {
            self.pending_tool_call_id.take()
        };
        // Track the outcome in the sliding window (kernel feedback without a
        // tool call id is not a real tool execution — skip it).
        if call_id.is_some() {
            self.recent_tool_results
                .push_back((obs.tool.clone(), obs.ok));
            if self.recent_tool_results.len() > FAILURE_WINDOW {
                self.recent_tool_results.pop_front();
            }
        }
        let same_tool_failures = self
            .recent_tool_results
            .iter()
            .filter(|(tool, ok)| !ok && tool.eq_ignore_ascii_case(&obs.tool))
            .count();
        let repeated = same_tool_failures >= STRATEGY_SHIFT_THRESHOLD;
        let recovery_hint = if let Some(hint) = self.recovery_advice(obs, repeated) {
            std::borrow::Cow::Borrowed(hint)
        } else if !obs.ok && repeated {
            // Wall-banging detected: the same tool keeps failing even after
            // several attempts (possibly with unrelated successes between
            // them). A stronger nudge than "retry with corrected arguments"
            // is required — Claude-grade behaviour is to STOP the failing
            // approach and pick a structurally different one.
            std::borrow::Cow::Owned(format!(
                "APPROACH CHANGE REQUIRED: `{}` has now failed {} times recently. STOP retrying \
                 variants of the same approach — it is not working in this environment. Step back \
                 and (1) restate what the errors actually say, (2) list at least two fundamentally \
                 different ways to reach the user's goal (a different tool, a built-in capability, \
                 a different dependency-free route), then (3) pick the one with the fewest external \
                 dependencies. Prefer the platform's built-in tools over installing packages. If \
                 guidance from a skill or earlier plan keeps failing here, abandon that guidance \
                 and choose another route. Do NOT run another minor variation of the failing call.",
                obs.tool, same_tool_failures
            ))
        } else if obs.tool.eq_ignore_ascii_case("bash") || obs.tool.eq_ignore_ascii_case("shell") {
            std::borrow::Cow::Borrowed(
                "This shell tool call FAILED. Do not repeat the same command or try random shell dialects. \
             Check the error and the current OS. On Windows, prefer shell:\"powershell\" with native \
             commands such as Remove-Item -LiteralPath \"<path>\" -Force (-Recurse for directories), \
             or use dedicated file tools when available. Only report inability after a corrected retry.",
            )
        } else {
            std::borrow::Cow::Borrowed(
                "This tool call FAILED. Do not give up. Read the error, then either retry with corrected \
             arguments or use a different tool/approach to achieve the same goal. Only report inability \
             after genuinely trying.",
            )
        };
        let envelope = if obs.ok {
            serde_json::json!({ "status": "ok", "result": obs.output })
        } else {
            serde_json::json!({
                "status": "error",
                "tool": obs.tool,
                "error": obs.output,
                "recovery_hint": recovery_hint,
            })
        };
        let content = serde_json::to_string(&envelope).unwrap_or_else(|_| obs.output.to_string());
        if let Some(call_id) = call_id {
            let native_discovery = self.response_history.items.iter().any(|item| {
                matches!(
                    item,
                    ResponseInputItem::ToolSearchCall {
                        execution: deepagent_core::response_item::ToolSearchExecution::Client,
                        ..
                    }
                ) && item.client_tool_call_id() == Some(call_id.as_str())
            });
            if obs.tool == "tool_search" && native_discovery {
                self.push_native_tool_search_observation(call_id, &obs.output, obs.ok);
            } else {
                if !obs.ok {
                    if let Some(persistence) = &self.surface_persistence {
                        persistence.replace_tool_results(
                            "tool_result_observation",
                            &[(call_id.clone(), content.clone())],
                        )?;
                    }
                }
                self.push_tool_observation(
                    call_id,
                    deepagent_core::tool_content::ToolResultBody::with_parts(content, &obs.content),
                );
            }
        } else {
            // Verification, Stop-hook and CompletionGate feedback is generated
            // by the kernel, not by a model tool_use block. Sending it as a
            // tool role would create an orphan tool result rejected by strict
            // providers. Keep it structured but feed it back as a user turn.
            self.push_message(Message::user(content));
        }
        // History snip (Claude Code HISTORY_SNIP, query.ts L400-410): a
        // successful snip tool call removes the referenced earlier segments
        // from the live conversation, before the next request is built.
        if obs.ok && self.snip_tool.as_deref() == Some(obs.tool.as_str()) {
            self.apply_snip_from_output(&obs.output);
        }
        Ok(())
    }

    fn push_context_reminder(&mut self, content: String) -> Result<()> {
        let item = ResponseInputItem::Message {
            role: "user".into(),
            content,
        };
        if let Some(persistence) = &self.surface_persistence {
            persistence.record_context_attachment(&item)?;
        }
        self.response_history.items.push(item);
        self.sync_message_projection();
        Ok(())
    }

    fn context_request(&self) -> ResponseRequest {
        let mut request = self
            .response_history
            .request(self.model.clone())
            .with_tools(self.tools.clone());
        request.reasoning_effort = self.requested_reasoning_effort;
        request.max_output_tokens = self
            .request_budget(&self.model, self.request_max_output_override)
            .map(|budget| budget.output_tokens as u32)
            .or(self.request_max_output_override);
        request
    }

    fn context_measurement(&self) -> (u64, deepagent_context::SurfaceTokenBreakdown) {
        self.measure_request(&self.context_request())
    }

    fn prepare_request_measurement(
        &self,
        request: &ResponseRequest,
    ) -> (ResponseRequest, RequestPricing) {
        let mut request = self.client.prepare_response_request(request.clone());
        // Prompt pricing always uses streaming and placeholders for images.
        // Normalize those transient transport fields before comparing snapshots.
        request.stream = true;
        request.attachment_data_urls.clear();
        request.image_file_ids.clear();
        // Check image availability only when placement is valid
        // for this protocol. Provider capability metadata is advisory; the
        // selected upstream route decides whether it accepts the image.
        let image_contract_valid = self
            .client
            .validate_response_image_contract(&request)
            .is_ok();
        let reserve = self.client.image_token_reserve(&request.model);
        let attachment_tokens = request
            .input
            .iter()
            .flat_map(ResponseInputItem::image_attachments)
            .filter(|attachment| {
                image_contract_valid
                    && self
                        .attachment_resolver
                        .as_ref()
                        .is_some_and(|resolver| resolver.is_resolvable(attachment))
            })
            .count()
            .saturating_mul(reserve);
        let pricing = RequestPricing {
            route: self.client.metering_fingerprint(&request.model),
            budgeted: self.context_policy.is_some(),
            attachment_tokens,
        };
        (request, pricing)
    }

    fn request_measurement_cache(&self) -> std::sync::MutexGuard<'_, Option<RequestMeasurement>> {
        self.request_measurement.lock().unwrap_or_else(|poisoned| {
            tracing::warn!("request measurement mutex poisoned; rebuilding local projection");
            let mut cached = poisoned.into_inner();
            *cached = None;
            self.request_measurement.clear_poison();
            cached
        })
    }

    fn cached_request_measurement(
        cached: &Option<RequestMeasurement>,
        request: &ResponseRequest,
        pricing: RequestPricing,
    ) -> Option<(u64, deepagent_context::SurfaceTokenBreakdown)> {
        cached
            .as_ref()
            .filter(|cached| cached.pricing == pricing && cached.request == *request)
            .map(|cached| (cached.fingerprint, cached.surface))
    }

    fn record_request_measurement(
        cached: &mut Option<RequestMeasurement>,
        request: ResponseRequest,
        pricing: RequestPricing,
        mut surface: deepagent_context::SurfaceTokenBreakdown,
    ) -> (u64, deepagent_context::SurfaceTokenBreakdown) {
        surface.attachments = pricing.attachment_tokens;
        // Attachment availability changes the signed usage delta, not the route.
        let header = serde_json::json!({"route": pricing.route, "model": request.model, "max_output_tokens": request.max_output_tokens,
            "reasoning_effort": request.reasoning_effort, "tool_choice": request.tool_choice, "text": request.text,
            "temperature": request.temperature, "top_p": request.top_p, "user": request.user});
        let key = deepagent_context::ContextMeter::request_fingerprint(
            &format!("{}:{}", surface.source, header),
            request.instructions.as_deref(),
            &request.tools,
        );
        *cached = Some(RequestMeasurement {
            request,
            pricing,
            fingerprint: key,
            surface,
            preflight: PreflightCount::Pending,
        });
        (key, surface)
    }

    fn measure_request(
        &self,
        request: &ResponseRequest,
    ) -> (u64, deepagent_context::SurfaceTokenBreakdown) {
        let (prepared, pricing) = self.prepare_request_measurement(request);
        let mut cached = self.request_measurement_cache();
        if let Some(cached) = Self::cached_request_measurement(&cached, &prepared, pricing) {
            return cached;
        }
        let measurement_started = self.start_preparation_timer();
        let surface = if self.context_policy.is_some() {
            deepagent_context::meter::measure_budgeted_response_request(
                &self.client,
                request,
                |_| 0,
            )
        } else {
            deepagent_context::measure_response_request(&self.client, request, |_| 0)
        };
        let measured = Self::record_request_measurement(&mut cached, prepared, pricing, surface);
        drop(cached);
        self.report_preparation(
            "model_agent_context_measurement_computed",
            measurement_started,
        );
        measured
    }

    async fn measure_request_async(
        &self,
        request: &ResponseRequest,
    ) -> (u64, deepagent_context::SurfaceTokenBreakdown) {
        let (prepared, pricing) = self.prepare_request_measurement(request);
        if let Some(cached) =
            Self::cached_request_measurement(&self.request_measurement_cache(), &prepared, pricing)
        {
            return cached;
        }
        let measurement_started = self.start_preparation_timer();
        let surface = if self.context_policy.is_some() {
            deepagent_context::meter::measure_budgeted_response_request_async(
                &self.client,
                request,
                |_| 0,
            )
            .await
        } else {
            deepagent_context::measure_response_request_async(&self.client, request, |_| 0).await
        };
        let mut cached = self.request_measurement_cache();
        if let Some(cached) = Self::cached_request_measurement(&cached, &prepared, pricing) {
            return cached;
        }
        let measured = Self::record_request_measurement(&mut cached, prepared, pricing, surface);
        drop(cached);
        self.report_preparation(
            "model_agent_context_measurement_computed",
            measurement_started,
        );
        measured
    }

    // The one-entry measurement cache compares the complete prepared request.
    // Never extend a preflight count to a different history via a signed delta.
    fn input_projection(
        &self,
        key: u64,
        surface: deepagent_context::SurfaceTokenBreakdown,
    ) -> (usize, deepagent_context::pack::ProjectionSource) {
        if let Some(PreflightCount::Counted(count)) = self
            .request_measurement_cache()
            .as_ref()
            .filter(|m| m.fingerprint == key && m.surface == surface)
            .map(|m| m.preflight)
        {
            return (
                count,
                deepagent_context::pack::ProjectionSource::RemoteInputCount,
            );
        }
        self.context_meter.projection(key, surface)
    }

    fn estimate_context_tokens(&self) -> u64 {
        let (key, surface) = self.context_measurement();
        self.input_projection(key, surface).0 as u64
    }

    fn publish_context_usage(&mut self) {
        if self.context_snapshot.is_none() {
            return;
        }
        let (key, surface) = self.context_measurement();
        self.publish_measured_context_usage(key, surface);
    }

    async fn publish_current_context_usage(&mut self) {
        if self.context_snapshot.is_none() {
            return;
        }
        let request = self.context_request();
        let (key, surface) = self.measure_request_async(&request).await;
        self.publish_measured_context_usage(key, surface);
    }

    fn publish_measured_context_usage(
        &mut self,
        key: u64,
        surface: deepagent_context::SurfaceTokenBreakdown,
    ) {
        if self.context_snapshot.is_none() {
            return;
        }
        let (projected, source) = self.input_projection(key, surface);
        let policy = self.current_context_policy();
        let threshold = self.pressure_threshold();
        if let Some(snapshot) = &mut self.context_snapshot {
            if let Some(policy) = policy {
                snapshot.model_id = policy.model_id;
                snapshot.context_window = policy.context_window;
                snapshot.prompt_budget = policy.prompt_budget;
                snapshot.reserved_output_tokens = policy.reserved_output_tokens;
                snapshot.reserved_tool_tokens = policy.reserved_tool_tokens;
            }
            snapshot.record_projection(surface, projected);
            snapshot.projection_source = Some(source);
            if let Some(threshold) = threshold {
                snapshot.compaction_threshold = threshold as usize;
            }
            if let Some(sink) = &self.events {
                sink.emit(RuntimeEvent::ContextUsage {
                    snapshot: snapshot.clone(),
                });
            }
        }
    }

    fn record_provider_response_usage(
        &mut self,
        response: &deepagent_models::Response,
        fingerprint: u64,
        surface: deepagent_context::SurfaceTokenBreakdown,
    ) {
        if let Some(usage) = response.usage {
            if let Some(measurement) = self.request_measurement_cache().as_mut() {
                measurement.preflight = PreflightCount::Unavailable;
            }
            self.context_meter
                .anchor(fingerprint, surface.total(), usage.prompt_tokens as usize);
            self.snip_tokens_freed_unreflected = 0;
            if let Some(snapshot) = &mut self.context_snapshot {
                snapshot.record_reported_usage(
                    usage.prompt_tokens,
                    usage.prompt_cache_hit_tokens,
                    usage.prompt_cache_miss_tokens,
                    response.raw_usage.as_ref(),
                );
            }
            self.publish_measured_context_usage(fingerprint, surface);
        }
    }

    /// Proactive auto-compact (Claude Code `autoCompactIfNeeded`, fired before
    /// every model request): when the estimated context crosses the threshold,
    /// run the shared compactor. Failures trip a per-run circuit breaker after
    /// [`MAX_CONSECUTIVE_AUTOCOMPACT_FAILURES`]; the reactive overflow path
    /// remains as the fallback, so a tripped breaker never fails the run.
    /// Generic request budget gate: at most one replacement, checked against
    /// the same routed request (including tools and output ceiling) before adoption.
    async fn compact_request_with_budget(
        &mut self,
        request: &mut ResponseRequest,
        budget: RequestContextBudget,
        trigger: CompactionTrigger,
        cancel: Option<Arc<AtomicBool>>,
    ) -> Result<bool> {
        let Some(compactor) = self.reactive_compactor.clone() else {
            return Ok(false);
        };
        let approve = |candidate: &ReactiveCompaction| {
            let history = self.compaction_history(candidate);
            let Ok(canonical) = self.request_for_history(&history) else {
                return false;
            };
            let mut candidate_request = request.clone();
            candidate_request.replace_history_from(&canonical);
            self.measure_request(&candidate_request).1.total() <= budget.input_tokens
        };
        let outcome = compactor
            .compact_response_items_with_budget(
                self.response_history.instructions.as_deref(),
                &self.response_history.items,
                trigger,
                cancel,
                &approve,
            )
            .await;
        let outcome = match outcome {
            Ok(outcome) => outcome,
            Err(failure) => {
                self.side_usage.record_call(&failure.usage);
                return Err(failure.error);
            }
        };
        self.side_usage.record_call(&outcome.observed_usage);
        let Some(candidate) = outcome.compaction else {
            return Ok(false);
        };
        self.adopt_compaction(
            candidate,
            match trigger {
                CompactionTrigger::ContextOverflow => {
                    deepagent_core::compaction_strategy::REACTIVE_MODEL
                }
                _ => deepagent_core::compaction_strategy::PROACTIVE_THRESHOLD,
            },
        );
        request.replace_history_from(&self.request_for_current_history()?);
        Ok(true)
    }

    fn observe_request_tools(&self, request: &ResponseRequest) -> Result<()> {
        if let Some(observer) = &self.tool_schema_observer {
            let (source, schemas) = self.client.project_request_tools(request)?;
            observer(&source, &schemas)?;
        }
        Ok(())
    }

    async fn prepare_budgeted_request(
        &mut self,
        request: &mut ResponseRequest,
        budget: RequestContextBudget,
        cancel: Option<Arc<AtomicBool>>,
    ) -> Result<()> {
        let (key, surface) = self.measure_request_async(request).await;
        let mut estimated = self.input_projection(key, surface).0;
        if budget.near_input_limit(estimated)
            && self.client.can_count_input_remotely(request)
            && self
                .request_measurement_cache()
                .as_ref()
                .is_some_and(|m| matches!(m.preflight, PreflightCount::Pending))
        {
            if let Some(sink) = &self.events {
                sink.checkpoint()?;
            }
            self.observe_request_tools(request)?;
            if let Some(sink) = &self.call_usage_sink {
                sink.before_call()?;
            }
            let result = self
                .client
                .remote_input_tokens(request, cancel.clone())
                .await;
            if cancel
                .as_ref()
                .is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire))
            {
                return Err(CoreError::other("request cancelled by user"));
            }
            let outcome = match result {
                Ok(Some(count)) => {
                    tracing::debug!(estimated, count, "input budget checked by deployment");
                    estimated = count as usize;
                    PreflightCount::Counted(estimated)
                }
                Ok(None) => {
                    tracing::debug!(estimated, "no usable input count for this request");
                    PreflightCount::Unavailable
                }
                Err(error) => {
                    let reason = classify_model_error(&error);
                    tracing::warn!(
                        ?reason,
                        estimated,
                        "input count failed, retaining context projection"
                    );
                    PreflightCount::Unavailable
                }
            };
            if let Some(measurement) = self.request_measurement_cache().as_mut() {
                measurement.preflight = outcome;
            }
        }
        if estimated <= budget.input_tokens {
            return Ok(());
        }
        if self
            .compact_request_with_budget(
                request,
                budget,
                CompactionTrigger::AutoCompactThreshold,
                cancel,
            )
            .await?
        {
            return Ok(());
        }
        Err(CoreError::invalid(format!(
            "context budget exceeded: estimated input {estimated}, budget {}, reserved output {}; history retained, request not sent",
            budget.input_tokens, budget.output_tokens,
        )))
    }

    async fn maybe_proactive_compact(
        &mut self,
        step: usize,
        cancel: Option<Arc<AtomicBool>>,
    ) -> Result<()> {
        if cancel
            .as_ref()
            .is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire))
        {
            return Err(CoreError::other("request cancelled by user"));
        }
        let Some(threshold) = self.pressure_threshold() else {
            return Ok(());
        };
        if self.autocompact_consecutive_failures >= MAX_CONSECUTIVE_AUTOCOMPACT_FAILURES {
            return Ok(());
        }
        let Some(compactor) = self.reactive_compactor.clone() else {
            return Ok(());
        };
        let estimated = self.estimate_context_tokens();
        if estimated < threshold {
            return Ok(());
        }
        match self.retire_stale_tool_results(60, "tool_result_prune", false) {
            Ok(_) if self.estimate_context_tokens() < threshold => return Ok(()),
            Ok(_) => {}
            Err(error) => {
                tracing::warn!(%error, "tool result pruning failed; retaining original results")
            }
        }
        tracing::info!(
            step,
            estimated_tokens = estimated,
            threshold_tokens = threshold,
            "proactive auto-compact threshold crossed"
        );

        // Prefire fast path (Grok two-pass `try_two_pass_pass2_apply`): await any
        // in-flight pass-1, then apply a still-valid cached note against the
        // live tail — skipping the blocking summary call. Stale note (prefix
        // changed) or no cache → fall through to synchronous compaction.
        if self.prefire_handle.is_some() {
            self.collect_prefire_result(cancel.clone()).await?;
        }
        if let Some(note) = self.prefire_cache.take() {
            match compactor
                .apply_prefire_response_items_accounted(
                    &note,
                    self.response_history.instructions.as_deref(),
                    &self.response_history.items,
                    cancel.clone(),
                )
                .await
            {
                Ok(outcome) => {
                    self.side_usage.record_call(&outcome.observed_usage);
                    if let Some(compacted) = outcome.compaction {
                        tracing::info!(step, "prefire pass-2 applied cached note (prefire hit)");
                        self.adopt_compaction(
                            compacted,
                            deepagent_core::compaction_strategy::PREFIRE_PASS2,
                        );
                        return Ok(());
                    }
                    tracing::info!(
                        step,
                        "prefire note stale/unusable; falling back to synchronous compaction"
                    );
                    // Pass-1 already spent the call; throwing the note away does
                    // not refund it.
                }
                Err(error) => {
                    self.side_usage.record_call(&error.usage);
                    if classify_model_error(&error.error) == ModelFailureKind::Cancelled
                        || cancel
                            .as_ref()
                            .is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire))
                    {
                        return Err(error.error);
                    }
                    tracing::warn!(
                        step,
                        error = %error.error,
                        "prefire apply failed; falling back to synchronous compaction"
                    );
                }
            }
        }

        match compactor
            .compact_response_items_accounted(
                self.response_history.instructions.as_deref(),
                &self.response_history.items,
                CompactionTrigger::AutoCompactThreshold,
                cancel,
            )
            .await
        {
            Ok(outcome) => {
                self.side_usage.record_call(&outcome.observed_usage);
                if let Some(compacted) = outcome.compaction {
                    self.adopt_compaction(
                        compacted,
                        deepagent_core::compaction_strategy::PROACTIVE_THRESHOLD,
                    );
                } else {
                    self.record_proactive_compaction_failure(step, "compactor returned none");
                }
            }
            Err(error) => {
                self.side_usage.record_call(&error.usage);
                if classify_model_error(&error.error) == ModelFailureKind::Cancelled {
                    return Err(error.error);
                }
                self.record_proactive_compaction_failure(step, &error.error.to_string());
            }
        }
        Ok(())
    }

    /// Replace the live conversation with a completed compaction, reset the
    /// dependent estimates/counters, drop any prefire cache, and emit the
    /// `ContextCompacted` event under `strategy`.
    fn adopt_compaction(&mut self, compacted: ReactiveCompaction, strategy: &str) {
        self.context_meter.invalidate();
        if let Some(snapshot) = &mut self.context_snapshot {
            snapshot.compacted = true;
        }
        self.adopt_compacted_history(&compacted);
        self.autocompact_consecutive_failures = 0;
        self.snip_tokens_freed_unreflected = 0;
        self.snip_nudge_baseline_tokens = None;
        // The summary call's own spend is folded inside
        // `adopt_compacted_history`; a cached pass-1 note displaced by this
        // adoption is spend too, so it is booked here.
        if let Some(stale) = self.prefire_cache.take() {
            self.side_usage.record_call(&stale.usage);
        }
        // Compaction invalidates the request anchor; remeasure the new Surface.
        self.publish_context_usage();
        if let Some(sink) = &self.events {
            sink.emit(RuntimeEvent::ContextCompacted {
                tokens_before: compacted.tokens_before,
                tokens_after: compacted.tokens_after,
                strategy: strategy.to_string(),
                // Summary text stays in the model context and Hook payload;
                // runtime logs record only bounded metadata.
                summary: None,
            });
        }
    }

    /// Move a finished prefire pass-1 result into the cache. Awaits the handle
    /// (callers gate on `is_finished()` for the non-blocking path, or accept the
    /// blocking wait when compaction fires before pass-1 completes).
    async fn collect_prefire_result(&mut self, cancel: Option<Arc<AtomicBool>>) -> Result<()> {
        let Some(mut handle) = self.prefire_handle.take() else {
            return Ok(());
        };
        let result = if let Some(flag) = cancel {
            if flag.load(std::sync::atomic::Ordering::Acquire) {
                handle.abort();
                let _ = handle.await;
                return Err(CoreError::other("request cancelled by user"));
            }
            tokio::select! {
                biased;
                result = &mut handle => result,
                _ = wait_for_cancel(flag) => {
                    match tokio::time::timeout(
                        std::time::Duration::from_millis(50),
                        &mut handle,
                    )
                    .await
                    {
                        Ok(Ok(Ok(Some(note)))) => self.prefire_cache = Some(note),
                        Ok(Ok(Err(failure))) => {
                            self.side_usage.record_call(&failure.usage);
                        }
                        Ok(Ok(Ok(None))) => {}
                        Ok(Err(join_error)) => {
                            tracing::warn!(error = %join_error, "prefire pass-1 task join failed during cancellation")
                        }
                        Err(_) => {
                            handle.abort();
                            let _ = handle.await;
                        }
                    }
                    return Err(CoreError::other("request cancelled by user"));
                }
            }
        } else {
            handle.await
        };
        match result {
            Ok(Ok(Some(note))) => self.prefire_cache = Some(note),
            Ok(Ok(None)) => {}
            Ok(Err(error)) if classify_model_error(&error.error) == ModelFailureKind::Cancelled => {
                self.side_usage.record_call(&error.usage);
                return Err(error.error);
            }
            Ok(Err(error)) => {
                self.side_usage.record_call(&error.usage);
                tracing::warn!(error = %error.error, "prefire pass-1 produced no cache")
            }
            Err(join_error) => {
                tracing::warn!(error = %join_error, "prefire pass-1 task join failed")
            }
        }
        Ok(())
    }

    /// Non-blocking: if the background pass-1 has finished, fold its result into
    /// the cache (the `await` returns immediately once `is_finished`).
    async fn collect_finished_prefire(&mut self, cancel: Option<Arc<AtomicBool>>) -> Result<()> {
        if self
            .prefire_handle
            .as_ref()
            .is_some_and(|handle| handle.is_finished())
        {
            self.collect_prefire_result(cancel).await?;
        }
        Ok(())
    }

    /// Stop a run-owned prefire task at the terminal boundary and fold any
    /// result that won the race with cancellation into side usage. A normal
    /// terminal must not wait indefinitely for speculative work: the task is
    /// explicitly aborted, then joined so Tokio cannot detach it. If the task
    /// had already produced a note, its provider usage is still billable even
    /// though pass-2 will never adopt it.
    async fn finish_prefire_background(&mut self) {
        if let Some(handle) = self.prefire_handle.take() {
            handle.abort();
            match handle.await {
                Ok(Ok(Some(note))) => self.side_usage.record_call(&note.usage),
                Ok(Ok(None)) => {}
                Ok(Err(error)) => self.side_usage.record_call(&error.usage),
                Err(join_error) if !join_error.is_cancelled() => {
                    tracing::warn!(error = %join_error, "prefire task failed while finishing agent")
                }
                Err(_) => {}
            }
        }
        if let Some(note) = self.prefire_cache.take() {
            self.side_usage.record_call(&note.usage);
        }
    }

    /// Prefire scheduling (Grok `should_prefire_two_pass` + `spawn_local`): when
    /// the estimate sits in the lead band `[prefire_start, threshold)` and no
    /// note/handle exists yet, spawn a background pass-1 against a conversation
    /// snapshot so the summary is ready off the critical path before the real
    /// threshold. No-op when the compactor lacks prefire support (returns None).
    fn maybe_schedule_prefire(&mut self, cancel: Option<Arc<AtomicBool>>) {
        let (Some(start), Some(threshold)) = (
            self.prefire_start_threshold,
            self.proactive_compaction_threshold,
        ) else {
            return;
        };
        if self.prefire_cache.is_some() || self.prefire_handle.is_some() {
            return;
        }
        let Some(compactor) = self.reactive_compactor.clone() else {
            return;
        };
        let estimated = self.estimate_context_tokens();
        if estimated < start || estimated >= threshold {
            return;
        }
        tracing::info!(
            estimated_tokens = estimated,
            prefire_start = start,
            threshold_tokens = threshold,
            "scheduling prefire pass-1 (background)"
        );
        let instructions = self.response_history.instructions.clone();
        let snapshot = self.response_history.items.clone();
        self.prefire_handle = Some(tokio::spawn(async move {
            compactor
                .prefire_pass1_response_items_cancelled(instructions.as_deref(), &snapshot, cancel)
                .await
        }));
    }

    /// The freshest genuine user query: the last `Role::User` message that is
    /// not an injected `<system-reminder>` (nudges, knowledge, tool-feedback).
    /// Used as the relevant-memory prefetch query (Claude Code extracts the
    /// last non-meta user message).
    fn latest_user_query(&self) -> Option<String> {
        self.messages
            .iter()
            .rev()
            .find(|m| {
                m.role == Role::User && !m.content.trim_start().starts_with("<system-reminder>")
            })
            .map(|m| m.content.clone())
            .filter(|c| !c.trim().is_empty())
    }

    /// Relevant-memory prefetch scheduling (§3.2, Claude Code
    /// `startRelevantMemoryPrefetch`): when a *new* user query appears and no
    /// prefetch is in flight, spawn a background retrieval excluding
    /// already-surfaced ids. Off the critical path — never blocks the turn.
    /// No-op without a provider, on a repeated query, on a single-word query
    /// (too little context, CC guard), or once the per-run cap is hit.
    fn maybe_schedule_memory_prefetch(&mut self) {
        let Some(provider) = self.memory_provider.clone() else {
            return;
        };
        if self.memory_prefetch_handle.is_some() {
            return;
        }
        if self.surfaced_memory_ids.len() >= MAX_SURFACED_MEMORIES_PER_RUN {
            return;
        }
        let Some(query) = self.latest_user_query() else {
            return;
        };
        // Single-word prompts lack enough context for meaningful retrieval.
        if !query.trim().contains(char::is_whitespace) {
            return;
        }
        // Only re-fire when the user query actually changed (a new turn).
        if self.last_prefetch_query.as_deref() == Some(query.as_str()) {
            return;
        }
        self.last_prefetch_query = Some(query.clone());
        let already: Vec<String> = self.surfaced_memory_ids.iter().cloned().collect();
        // Tool names the run has actually been calling. The provider uses them to
        // drop usage-reference entries the transcript already demonstrates, while
        // keeping the pitfalls about those tools (which matter most while using
        // them).
        let recent_tools = self.recent_tool_names();
        self.memory_prefetch_started_at = Some(std::time::Instant::now());
        self.memory_prefetch_handle = Some(tokio::spawn(async move {
            provider
                .fetch_relevant(&query, &already, &recent_tools)
                .await
        }));
    }

    /// Distinct tool names observed most recently, oldest first, capped so the
    /// retrieval hint stays cheap. Deduped because a loop over one tool would
    /// otherwise repeat it up to the failure window.
    fn recent_tool_names(&self) -> Vec<String> {
        const MAX_RECENT_TOOLS: usize = 8;
        let mut names: Vec<String> = Vec::new();
        for (name, _ok) in &self.recent_tool_results {
            if !names.iter().any(|seen| seen == name) {
                names.push(name.clone());
            }
        }
        if names.len() > MAX_RECENT_TOOLS {
            names.truncate(MAX_RECENT_TOOLS);
        }
        names
    }

    /// Context replacement invalidates both the query gate and the exclusions
    /// captured by an in-flight retrieval. Its detached result is never adopted.
    fn invalidate_memory_prefetch(&mut self) {
        if let Some(handle) = self.memory_prefetch_handle.take() {
            handle.abort();
        }
        self.memory_prefetch_started_at = None;
        self.last_prefetch_query = None;
    }

    /// Non-blocking collection, bounded against current visible identities.
    /// Persistence failure stops dispatch before adopting any new content.
    async fn collect_finished_memory_prefetch(&mut self) -> Result<()> {
        if !self
            .memory_prefetch_handle
            .as_ref()
            .is_some_and(|handle| handle.is_finished())
        {
            return Ok(());
        }
        let handle = self.memory_prefetch_handle.take().unwrap();
        let started_at = self.memory_prefetch_started_at.take();
        let memories = match handle.await {
            Ok(Ok(memories)) => memories,
            Ok(Err(error)) => {
                tracing::warn!(error = %error, "relevant-memory prefetch failed");
                return Ok(());
            }
            Err(join_error) => {
                tracing::warn!(error = %join_error, "relevant-memory prefetch task join failed");
                return Ok(());
            }
        };
        // De-dup + cap are derived from retained content, not all past events.
        let mut fresh: Vec<RelevantMemory> = Vec::new();
        for memory in memories {
            if self.surfaced_memory_ids.len() + fresh.len() >= MAX_SURFACED_MEMORIES_PER_RUN {
                break;
            }
            if memory.id.trim().is_empty()
                || memory.block.trim().is_empty()
                || self.surfaced_memory_ids.contains(&memory.id)
                || fresh.iter().any(|m| m.id == memory.id)
            {
                continue;
            }
            fresh.push(memory);
        }
        if fresh.is_empty() {
            return Ok(());
        }
        let injected_ids: Vec<String> = fresh.iter().map(|m| m.id.clone()).collect();
        let item = deepagent_context::memory_attachment::memory_attachment(&fresh)?;
        if let Some(persistence) = &self.surface_persistence {
            persistence.record_context_attachment(&item)?;
        }
        self.response_history.items.push(item);
        self.sync_message_projection();

        let count = fresh.len();
        let latency_ms = started_at
            .map(|t| t.elapsed().as_millis() as u64)
            .unwrap_or(0);
        tracing::info!(
            count,
            latency_ms,
            "injected background-prefetched relevant memories"
        );
        self.pending_memory_injections
            .push((injected_ids.clone(), latency_ms));
        if let Some(sink) = &self.events {
            sink.emit(RuntimeEvent::RelevantMemoriesInjected {
                count,
                latency_ms,
                ids: injected_ids,
            });
        }
        Ok(())
    }

    fn record_proactive_compaction_failure(&mut self, step: usize, reason: &str) {
        self.autocompact_consecutive_failures += 1;
        let tripped = self.autocompact_consecutive_failures >= MAX_CONSECUTIVE_AUTOCOMPACT_FAILURES;
        tracing::warn!(
            step,
            consecutive_failures = self.autocompact_consecutive_failures,
            breaker_tripped = tripped,
            reason,
            "proactive auto-compact attempt failed"
        );
    }

    /// Context-efficiency snip nudge (Claude Code
    /// `attachments.ts::getContextEfficiencyAttachment`): after ~10k tokens of
    /// growth without a snip, remind the model — advisory wording only — that
    /// it may snip finished earlier segments. Paced by a baseline reset on
    /// every nudge, snip and compaction.
    fn maybe_inject_snip_nudge(&mut self) -> Result<()> {
        if self.snip_tool.is_none() {
            return Ok(());
        }
        let estimated = self.estimate_context_tokens();
        let baseline = *self.snip_nudge_baseline_tokens.get_or_insert(estimated);
        if estimated.saturating_sub(baseline) < SNIP_NUDGE_INTERVAL_TOKENS {
            return Ok(());
        }
        self.snip_nudge_baseline_tokens = Some(estimated);
        // No upstream counterpart recoverable (snipCompact.ts::SNIP_NUDGE_TEXT
        // was not restored): wording self-written, kept advisory per the
        // "attachments are reference, not commands" baseline.
        self.push_context_reminder(deepagent_context::reminder::wrap(
            "Context is growing. If earlier conversation segments are clearly \
             no longer needed for the remaining work, you may call the history-snip tool with \
             their [id:uN] tags to free context space. Only snip segments you are confident \
             are finished; when unsure, keep them.",
        ))?;
        Ok(())
    }

    /// Client-side doom-loop detection (Grok's doom-loop is a server signal via
    /// `x-grok-doom-loop-check`; DeepSeek has no such header, so this is the
    /// pure-client heuristic the upgrade doc specifies). When the last
    /// [`DOOM_LOOP_REPEAT_THRESHOLD`] tool-call signatures are identical (same
    /// tool + arguments, no new result), inject one advisory nudge to break the
    /// stall. Fires once per stall (tracked by `doom_loop_nudged_signature`);
    /// advisory only — it never aborts the run (误杀更糟 baseline). Orthogonal to
    /// the failure-escalation window (which counts FAILURES); doom-loop counts
    /// REPEATS regardless of success.
    fn maybe_inject_doom_loop_nudge(&mut self) -> Result<()> {
        if self.recent_call_signatures.len() < DOOM_LOOP_REPEAT_THRESHOLD {
            return Ok(());
        }
        let Some(first) = self.recent_call_signatures.front().cloned() else {
            return Ok(());
        };
        let all_same = self.recent_call_signatures.iter().all(|sig| *sig == first);
        if !all_same {
            // The stall broke on its own; allow a future nudge.
            self.doom_loop_nudged_signature = None;
            return Ok(());
        }
        if self.doom_loop_nudged_signature.as_deref() == Some(first.as_str()) {
            return Ok(()); // already nudged for this exact stall
        }
        self.doom_loop_nudged_signature = Some(first);
        tracing::warn!(
            repeats = self.recent_call_signatures.len(),
            "doom-loop: repeated identical tool call detected; injecting nudge"
        );
        self.push_context_reminder(deepagent_context::reminder::wrap(
            "You have issued the same tool call with identical arguments \
             several times in a row with no new result — this is a stall (doom-loop). STOP \
             repeating it. Do NOT run the identical call again. Instead: (1) change the \
             arguments or the approach, (2) use a different tool or a built-in capability, \
             or (3) if you are genuinely blocked, say so explicitly and state exactly what \
             you need to proceed.",
        ))?;
        Ok(())
    }

    /// Periodic on-plan todo reminder (§3.1, Claude Code
    /// `getTodoReminderAttachments`). Increments the per-turn inactivity
    /// counters and, once both cross [`TODO_REMINDER_TURN_THRESHOLD`], injects a
    /// gentle `<system-reminder>` nudging the model to track/clean up its plan
    /// (with the current list appended when non-empty). Advisory only — it
    /// never forces `todo_write` (误杀更糟 baseline). No-op without a source.
    fn maybe_inject_todo_reminder(&mut self) -> Result<()> {
        let Some(source) = self.todo_source.clone() else {
            return Ok(());
        };
        self.turns_since_todo_write = self.turns_since_todo_write.saturating_add(1);
        self.turns_since_todo_reminder = self.turns_since_todo_reminder.saturating_add(1);
        if self.turns_since_todo_write >= TODO_REMINDER_TURN_THRESHOLD
            && self.turns_since_todo_reminder >= TODO_REMINDER_TURN_THRESHOLD
        {
            let snapshot = source.todo_snapshot();
            self.turns_since_todo_reminder = 0;
            let mut body = String::from(
                "The todo-tracking tool hasn't been used in a while. If you are \
                 working on a multi-step task that would benefit from tracking progress, consider \
                 using the todo_write tool; also clean up the list if it has gone stale and no \
                 longer matches what you are working on. Only if relevant to the current work — \
                 this is a gentle reminder, ignore if not applicable. Never mention this reminder \
                 to the user.",
            );
            if snapshot.has_items {
                body.push_str("\n\nCurrent todo list:\n");
                body.push_str(snapshot.rendered.trim());
            }
            self.push_context_reminder(deepagent_context::reminder::wrap(&body))?;
            tracing::info!(
                turns_since_write = self.turns_since_todo_write,
                has_items = snapshot.has_items,
                "injected periodic todo reminder"
            );
        }
        Ok(())
    }

    fn persist_todo_reminder_progress(&self) -> Result<()> {
        if let Some(persistence) = &self.surface_persistence {
            persistence.record_todo_reminder_progress(
                self.turns_since_todo_write as u64,
                self.turns_since_todo_reminder as u64,
            )?;
        }
        Ok(())
    }

    /// Apply a successful snip tool result: remove each referenced user-tagged
    /// segment (that user turn up to the next tagged user turn), never touching
    /// the system prefix or the protected recent tail, and keeping tool-call
    /// pairing intact by pulling boundaries back over orphaned tool results.
    fn apply_snip_from_output(&mut self, output: &serde_json::Value) {
        let Some(ids) = output.get("ids").and_then(|value| value.as_array()) else {
            return;
        };
        let ids: Vec<String> = ids
            .iter()
            .filter_map(|value| value.as_str().map(str::to_string))
            .collect();
        if ids.is_empty() {
            return;
        }
        let tokens_before = self.context_measurement().1.total() as u64;
        let plan = crate::snip::plan_response_item_snip(
            &self.response_history.items,
            &ids,
            crate::snip::SNIP_PROTECTED_RECENT_MESSAGES,
        );
        if !plan.removes_anything() {
            return;
        }
        if let Some(persistence) = &self.surface_persistence {
            if let Err(error) = persistence.record_snip(&plan.applied_tags) {
                tracing::warn!(%error, "snip persistence failed; keeping original Surface");
                return;
            }
            self.snipped_tags_persisted
                .extend(plan.applied_tags.iter().cloned());
        }
        self.snipped_tags.extend(plan.applied_tags.iter().cloned());
        self.reset_tool_context("history_snip");
        self.invalidate_memory_prefetch();
        let items = std::mem::take(&mut self.response_history.items);
        self.response_history.replace_items(plan.apply(items));
        self.sync_message_projection();
        let (key, surface_after) = self.context_measurement();
        self.publish_measured_context_usage(key, surface_after);
        let tokens_after = surface_after.total() as u64;
        let freed = tokens_before.saturating_sub(tokens_after);
        self.snip_tokens_freed_unreflected += freed;
        self.snip_nudge_baseline_tokens = None;
        tracing::info!(
            snipped_ids = ?ids,
            tokens_freed = freed,
            "history snip applied to live conversation"
        );
        if let Some(sink) = &self.events {
            sink.emit(RuntimeEvent::ContextCompacted {
                tokens_before,
                tokens_after,
                strategy: deepagent_core::compaction_strategy::HISTORY_SNIP.to_string(),
                summary: None,
            });
        }
    }
}

/// A stable signature of one turn's tool calls (sorted `name(arguments)`) for
/// the doom-loop detector: two turns with the same signature requested the
/// exact same work.
fn doom_loop_signature(invocations: &[ToolInvocation]) -> String {
    let mut parts: Vec<String> = invocations
        .iter()
        .map(|inv| format!("{}:{}", inv.name, inv.arguments))
        .collect();
    parts.sort();
    parts.join("|")
}

struct MainUsageSink {
    usage: Arc<RunUsageTracker>,
    events: Option<Arc<dyn RuntimeEventSink>>,
    external: Option<Arc<dyn CallUsageSink>>,
}

impl CallUsageSink for MainUsageSink {
    fn before_call(&self) -> Result<()> {
        self.external
            .as_ref()
            .map_or(Ok(()), |sink| sink.before_call())
    }

    fn checkpoint(&self) -> Result<()> {
        self.external
            .as_ref()
            .map_or(Ok(()), |sink| sink.checkpoint())
    }

    fn record(&self, report: CallUsageReport) {
        self.usage.record(&report);
        if let Some(sink) = &self.external {
            sink.record(report.clone());
        }
        if let (Some(usage), Some(sink)) = (report.usage, &self.events) {
            sink.emit(RuntimeEvent::Usage {
                prompt_tokens: usage.prompt_tokens,
                completion_tokens: usage.completion_tokens,
                reasoning_tokens: usage.reasoning_tokens,
                total_tokens: usage.total_tokens,
                prompt_cache_hit_tokens: usage.prompt_cache_hit_tokens,
                prompt_cache_miss_tokens: usage.prompt_cache_miss_tokens,
                cost_usd: None,
                raw_responses_usage: report.raw_usage,
            });
        }
    }
}

/// Forwards model streaming deltas to a [`RuntimeEventSink`] as
/// [`RuntimeEvent`]s, so a UI sees tokens/reasoning live.
struct SinkObserver<'a> {
    sink: Option<Arc<dyn RuntimeEventSink>>,
    tools: Option<&'a mut dyn ToolAttemptController>,
    step: usize,
    request_started_at: std::time::Instant,
    first_token_seen: bool,
    first_visible_token_ms: Option<u64>,
    stream_activity_seen: bool,
    tool_progress: tool_progress::ToolProgress,
    chat_metadata_seen: bool,
    usage: CallUsageObserver,
}

impl DeltaObserver for SinkObserver<'_> {
    fn on_usage(&mut self, usage: deepagent_models::Usage, raw: &serde_json::Value) {
        self.usage.on_usage(usage, raw);
    }

    fn on_event(&mut self, event: ModelStreamEvent) {
        self.stream_activity_seen = true;
        match event {
            ModelStreamEvent::ResponseStreamEvent {
                event_type,
                response_id,
                provider_model,
                sequence_number,
                sequence_gap,
                item_id,
                item_type,
                delta_chars,
            } => {
                // Chat chunks carry no lifecycle/sequence information. Publish
                // one diagnostic marker per physical attempt, not one per token.
                if event_type == "chat.completion.chunk" {
                    if self.chat_metadata_seen {
                        return;
                    }
                    self.chat_metadata_seen = true;
                }
                if let Some(sink) = &self.sink {
                    sink.emit(RuntimeEvent::ResponsesStreamEvent {
                        event_type,
                        response_id,
                        provider_model,
                        sequence_number,
                        sequence_gap,
                        item_id,
                        item_type,
                        delta_chars,
                    });
                }
            }
            ModelStreamEvent::ContentDelta { text } => {
                self.emit_first_token_once("content");
                if let Some(sink) = &self.sink {
                    sink.emit(RuntimeEvent::ContentDelta { text });
                }
            }
            ModelStreamEvent::ReasoningDelta { text } => {
                self.emit_first_token_once("reasoning");
                if let Some(sink) = &self.sink {
                    sink.emit(RuntimeEvent::ReasoningDelta { text });
                }
            }
            ModelStreamEvent::ToolCallCompleted {
                index,
                id,
                name,
                arguments,
                ..
            } => {
                if let Some(sink) = &self.sink {
                    sink.emit(self.tool_progress.complete(
                        self.step,
                        index,
                        id.clone(),
                        name.clone(),
                    ));
                }
                // Speculative read-only work must not cross an uncommitted
                // token batch or an earlier structured-event failure.
                if self
                    .sink
                    .as_ref()
                    .is_some_and(|sink| sink.checkpoint().is_err())
                {
                    return;
                }
                if let Some(tools) = self.tools.as_deref_mut() {
                    tools.prepare(ToolInvocation::new(name, arguments).with_id(id));
                }
            }
            ModelStreamEvent::WebSearchCall { id, status, action } => {
                if let Some(sink) = &self.sink {
                    let action_type = action
                        .as_ref()
                        .and_then(|value| value.get("type"))
                        .and_then(serde_json::Value::as_str)
                        .map(str::to_string);
                    let queries_count = action
                        .as_ref()
                        .and_then(|value| value.get("queries"))
                        .and_then(serde_json::Value::as_array)
                        .map_or(0, Vec::len);
                    sink.emit(RuntimeEvent::ResponsesWebSearchCall {
                        call_id: id,
                        status,
                        action_type,
                        queries_count,
                    });
                }
            }
            ModelStreamEvent::Usage { usage } => {
                self.usage.on_event(ModelStreamEvent::Usage { usage });
            }
            ModelStreamEvent::ToolCallStarted { index, id, name } => {
                self.emit_first_token_once("tool_arguments");
                if let Some(sink) = &self.sink {
                    sink.emit(self.tool_progress.start(self.step, index, id, name));
                }
            }
            ModelStreamEvent::ToolArgumentsDelta { index, delta } => {
                if let Some(event) = self.tool_progress.delta(self.step, index, &delta) {
                    if let Some(sink) = &self.sink {
                        sink.emit(event);
                    }
                }
            }
            ModelStreamEvent::Finished { .. } => {}
        }
    }
    // Tool-call start is emitted by the loop engine (with args + call_id) at the
    // BeforeToolUse gate, so we don't duplicate it here.
}

impl SinkObserver<'_> {
    fn emit_first_token_once(&mut self, kind: &str) {
        if self.first_token_seen {
            return;
        }
        self.first_token_seen = true;
        self.first_visible_token_ms = Some(self.request_started_at.elapsed().as_millis() as u64);
        if let Some(sink) = &self.sink {
            sink.emit(RuntimeEvent::ModelFirstToken {
                step: self.step,
                kind: kind.to_string(),
                elapsed_ms: self.request_started_at.elapsed().as_millis() as u64,
            });
        }
    }
}

async fn stream_model_attempt<'a>(
    client: &ModelClient,
    request: ResponseRequest,
    usage_sink: Arc<MainUsageSink>,
    step: usize,
    started_at: std::time::Instant,
    cancel: Option<Arc<AtomicBool>>,
    tools: Option<&'a mut dyn ToolAttemptController>,
) -> (
    Result<Response>,
    bool,
    Option<&'a mut dyn ToolAttemptController>,
    Option<deepagent_models::sdk::SdkAttemptReceipt>,
    Option<u64>,
) {
    if let Err(error) = usage_sink.before_call() {
        return (Err(error), false, tools, None, None);
    }
    let sink = usage_sink.events.clone();
    let mut observer = SinkObserver {
        usage: CallUsageObserver::new(usage_sink.clone(), request.model.clone(), false),
        sink,
        tools,
        step,
        request_started_at: started_at,
        first_token_seen: false,
        first_visible_token_ms: None,
        stream_activity_seen: false,
        tool_progress: Default::default(),
        chat_metadata_seen: false,
    };
    let result = if let Some(cancel) = cancel {
        client
            .stream_response_observed_cancelled(request, &mut observer, cancel)
            .await
    } else {
        client
            .stream_response_observed(request, &mut observer)
            .await
    };
    if let Ok(response) = &result {
        observer
            .usage
            .completed(response.usage, response.raw_usage.as_ref());
    }
    let stream_activity_seen = observer.stream_activity_seen;
    let first_visible_token_ms = observer.first_visible_token_ms;
    let tools = observer.tools.take();
    drop(observer);
    let result = match usage_sink.checkpoint() {
        Ok(()) => result,
        Err(error) => Err(error),
    };
    (
        result,
        stream_activity_seen,
        tools,
        client.take_sdk_attempt_receipt(),
        first_visible_token_ms,
    )
}

#[async_trait]
impl Agent for ModelAgent {
    fn set_tool_context_reset(&mut self, reset: deepagent_tools::ToolContextReset) {
        self.tool_context_reset = Some(reset);
    }

    fn set_event_sink(&mut self, events: Arc<dyn RuntimeEventSink>) {
        self.events = Some(events);
    }

    async fn think(&mut self, step: usize, last: &[Observation]) -> Result<AgentDecision> {
        self.think_inner(step, last, None, None).await
    }

    async fn think_cancelled(
        &mut self,
        step: usize,
        last: &[Observation],
        cancel: Option<Arc<AtomicBool>>,
    ) -> Result<AgentDecision> {
        self.think_inner(step, last, cancel, None).await
    }

    async fn think_streaming_cancelled(
        &mut self,
        step: usize,
        last: &[Observation],
        cancel: Option<Arc<AtomicBool>>,
        tools: Option<&mut dyn ToolAttemptController>,
    ) -> Result<AgentDecision> {
        self.think_inner(step, last, cancel, tools).await
    }

    async fn finish_background_tasks(&mut self) {
        self.finish_prefire_background().await;
    }

    fn drain_memory_injections(&mut self) -> Vec<(Vec<String>, u64)> {
        std::mem::take(&mut self.pending_memory_injections)
    }

    fn side_usage(&self) -> Option<crate::agent::RunUsage> {
        // Folded-in-so-far spend, plus a prefire note still cached when the run
        // ended: pass-1 was paid for even though pass-2 never consumed it.
        let mut total = self.side_usage;
        if let Some(note) = &self.prefire_cache {
            total.record_call(&note.usage);
        }
        (total != crate::agent::RunUsage::default()).then_some(total)
    }

    fn cumulative_usage(&self) -> Option<crate::agent::RunUsage> {
        // None when nothing was reported (all zero), so callers can skip the
        // persisted usage event for providers that don't return usage.
        let usage = self.usage.total();
        if usage == crate::agent::RunUsage::default() {
            None
        } else {
            Some(usage)
        }
    }

    fn take_pending_response_items(&mut self) -> Vec<ResponseOutputItem> {
        std::mem::take(&mut self.pending_response_items)
    }

    fn model_origin(&self) -> Option<deepagent_core::event::ModelOrigin> {
        self.client.model_origin(&self.model)
    }

    fn take_pending_raw_usage(&mut self) -> Vec<serde_json::Value> {
        self.usage.take_raw()
    }
}

impl Drop for ModelAgent {
    fn drop(&mut self) {
        // The async Agent hook normally aborts and joins this task before
        // finalization. Drop remains a last-resort ownership boundary for
        // direct RuntimeAgent users and prevents Tokio from detaching a
        // speculative provider call when an owner disappears unexpectedly.
        if let Some(handle) = self.prefire_handle.take() {
            handle.abort();
            tracing::debug!("aborted run-owned prefire task during ModelAgent drop");
        }
    }
}

impl ModelAgent {
    async fn think_inner(
        &mut self,
        step: usize,
        last: &[Observation],
        cancel: Option<Arc<AtomicBool>>,
        mut tools: Option<&mut dyn ToolAttemptController>,
    ) -> Result<AgentDecision> {
        self.mark_preparation("model_agent_think_entered");
        if let Some(sink) = &self.events {
            sink.checkpoint()?;
        }
        if cancel
            .as_ref()
            .is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire))
        {
            return Err(CoreError::other("request cancelled by user"));
        }
        let state_refresh_started = self.start_preparation_timer();
        self.request_max_output_override = None;
        self.reasoning_effort = self
            .client
            .effective_reasoning_effort(&self.model, self.requested_reasoning_effort)?
            .unwrap_or_default();
        // Tool execution has already updated the host's discovery set. Read
        // its committed schema generation before producing native catalogs.
        let tools_enabled = self.client.capability(&self.model).supports_tools;
        if !tools_enabled {
            // Do not start speculative execution from unsolicited stream events.
            tools = None;
            self.tools.clear();
        } else if let Some(source) = &self.tool_schema_source {
            self.tools = source()?;
        } else {
            Self::sort_tool_schemas(&mut self.tools);
        }
        self.report_preparation("model_agent_state_refreshed", state_refresh_started);

        // Feed back every tool result from the previous step (more than one when
        // the previous turn ran tools in parallel). Order matters: tool results
        // must follow the assistant turn that requested them.
        let surface_prepare_started = self.start_preparation_timer();
        for obs in last {
            self.record_observation(obs)?;
        }
        // Bounded previews are recent working context, not permanent history.
        // Persist retirement before adopting it, independent of a 1M window's
        // pressure threshold; the existing recent-item protection stays intact.
        if let Err(error) = self.retire_stale_tool_results(60, "tool_result_retention", true) {
            tracing::warn!(%error, "result retirement was not persisted; retaining original context");
        }
        if !last.is_empty() {
            // Tool observations change the model-visible surface as soon as
            // they are committed. Publish that snapshot before background
            // preparation so the UI never waits for the next provider call.
            self.publish_current_context_usage().await;
        }

        // Gather the completed Surface mutations and pending reminders before
        // request projection. Every attempt below runs the shared pressure
        // check; overflow recovery remains the bounded fallback.
        self.collect_finished_prefire(cancel.clone()).await?;
        self.collect_finished_memory_prefetch().await?;
        self.maybe_schedule_prefire(cancel.clone());
        self.maybe_schedule_memory_prefetch();
        self.maybe_inject_snip_nudge()?;
        self.maybe_inject_doom_loop_nudge()?;
        self.maybe_inject_todo_reminder()?;
        self.report_preparation("model_agent_surface_prepared", surface_prepare_started);

        let request_projection_started = self.start_preparation_timer();
        let mut request = self
            .request_for_current_history()?
            .with_tools(self.tools.clone());
        self.report_preparation("model_agent_request_projected", request_projection_started);
        let request_started_at = std::time::Instant::now();

        // Stream the turn, forwarding token/reasoning deltas to the event sink
        // (if any) as they arrive.
        let mut attempt = 0usize;
        let mut max_output_escalated = false;
        let mut max_output_recoveries = 0usize;
        let mut rate_limited_failures = 0usize;
        let mut reactive_compaction_attempted = false;
        let mut overflow_prune_attempted = false;
        let response = loop {
            if cancel
                .as_ref()
                .is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire))
            {
                return Err(CoreError::other("request cancelled by user"));
            }
            attempt += 1;
            let resolved_effort = self
                .client
                .effective_reasoning_effort(&request.model, self.requested_reasoning_effort)?;
            self.reasoning_effort = resolved_effort.unwrap_or_default();
            tracing::debug!(model = %request.model, requested = ?self.requested_reasoning_effort,
                effective = ?resolved_effort, "resolved attempt reasoning effort");
            let budget = self.request_budget(&request.model, request.max_output_tokens);
            request.max_output_tokens = match budget {
                Some(budget) => Some(budget.output_tokens as u32),
                None => self
                    .client
                    .effective_output_tokens(&request.model, request.max_output_tokens),
            };
            self.request_max_output_override = request.max_output_tokens;
            let pressure_check_started = self.start_preparation_timer();
            if budget.is_none() {
                self.maybe_proactive_compact(step, cancel.clone()).await?;
            }
            let history_projection_started = self.start_preparation_timer();
            // Refresh history here for every continuation, retirement and
            // compaction. Rebuilding the whole request would reset the tool
            // downgrade and the output budget already negotiated for this step.
            let canonical = self.request_for_current_history()?;
            self.report_preparation("model_agent_history_projected", history_projection_started);
            request.replace_history_from(&canonical);
            if let Some(budget) = budget {
                self.prepare_budgeted_request(&mut request, budget, cancel.clone())
                    .await?;
            }
            self.report_preparation("model_agent_pressure_checked", pressure_check_started);
            if cancel
                .as_ref()
                .is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire))
            {
                return Err(CoreError::other("request cancelled by user"));
            }
            if attempt == 1 {
                if let Some(sink) = &self.events {
                    sink.emit(RuntimeEvent::ModelRequestStarted {
                        step,
                        model: request.model.clone(),
                        reasoning_effort: resolved_effort
                            .map(ReasoningEffort::label)
                            .unwrap_or("default")
                            .to_owned(),
                        message_count: self.messages.len(),
                        tool_count: request.tools.len(),
                    });
                }
            }
            if attempt == 1 {
                self.mark_preparation("model_agent_request_started_event_emitted");
            }
            if let (Some(sink), Some(sampling)) =
                (&self.events, self.client.response_sampling(&request))
            {
                sink.emit(RuntimeEvent::ModelSamplingResolved {
                    step,
                    attempt,
                    model: request.model.clone(),
                    sampling,
                });
            }
            let request_measurement_started = self.start_preparation_timer();
            let (request_fingerprint, request_surface) = self.measure_request_async(&request).await;
            self.report_preparation("model_agent_request_measured", request_measurement_started);
            let context_usage_started = self.start_preparation_timer();
            self.publish_measured_context_usage(request_fingerprint, request_surface);
            self.report_preparation("model_agent_context_usage_published", context_usage_started);
            if let Some(sink) = &self.events {
                sink.checkpoint()?;
            }
            let tool_schema_observer_started = self.start_preparation_timer();
            self.observe_request_tools(&request)?;
            self.report_preparation(
                "model_agent_tool_schema_observed",
                tool_schema_observer_started,
            );
            if self.cache_diagnostics.is_none() {
                if let Some(persistence) = &self.surface_persistence {
                    let scope = self.client.cache_scope_fingerprint(&request)?;
                    self.cache_diagnostics = persistence.load_cache_diagnostics(&scope)?;
                }
            }
            let mut cache_diagnostics = self
                .client
                .cache_prefix_diagnostics(&request, self.cache_diagnostics.as_ref())?;
            if let Some(tools) = tools.as_deref_mut() {
                tools.begin(attempt);
            }
            let attempt_started_at = std::time::Instant::now();
            let current_tools = tools.take();
            if attempt == 1 {
                self.mark_preparation("model_agent_transport_invoked");
            }
            let (result, stream_activity_seen, returned_tools, sdk_receipt, first_visible_token_ms) =
                stream_model_attempt(
                    &self.client,
                    request.clone(),
                    Arc::new(MainUsageSink {
                        usage: self.usage.clone(),
                        events: self.events.clone(),
                        external: self.call_usage_sink.clone(),
                    }),
                    step,
                    attempt_started_at,
                    cancel.clone(),
                    current_tools,
                )
                .await;
            tools = returned_tools;
            let failure_kind = result.as_ref().err().map(classify_model_error);
            cache_diagnostics.record_usage(
                result.as_ref().ok().and_then(|r| r.usage),
                result.as_ref().ok().and_then(|r| r.raw_usage.as_ref()),
            );
            self.cache_diagnostics = Some(cache_diagnostics.clone());
            // Capture the completed attempt before preparing a different tool
            // projection for a possible retry. Never retain a second prompt copy.
            let exchange = self.events.as_ref().and(sdk_receipt.as_ref()).map(|sdk| {
                Box::new(diagnostics::Exchange::capture(
                    &request,
                    sdk,
                    &result,
                    attempt_started_at.elapsed(),
                    stream_activity_seen,
                ))
            });
            let tool_fallback = !stream_activity_seen
                && !cancel
                    .as_ref()
                    .is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire))
                && attempt < self.max_model_attempts
                && sdk_receipt
                    .as_ref()
                    .is_some_and(|r| matches!(r.http_status, Some(400 | 422)))
                && result
                    .as_ref()
                    .err()
                    .is_some_and(|e| self.client.retry_with_compatible_tools(&mut request, e));
            let retryable = tool_fallback || failure_kind.is_some_and(ModelFailureKind::retryable);
            let (prompt_tokens, cache_hit_tokens, cache_miss_tokens) = result
                .as_ref()
                .ok()
                .and_then(|response| response.usage)
                .map(|usage| {
                    (
                        Some(usage.prompt_tokens),
                        usage.prompt_cache_hit_tokens,
                        usage.prompt_cache_miss_tokens,
                    )
                })
                .unwrap_or((None, 0, 0));
            if let (Some(sink), Some(sdk_receipt)) = (&self.events, sdk_receipt) {
                sink.emit(RuntimeEvent::ModelAttemptReceipt {
                    step,
                    receipt: crate::events::ModelAttemptReceipt {
                        exchange,
                        request_bytes: sdk_receipt.request_bytes,
                        response_bytes: sdk_receipt.response_bytes,
                        prompt_tokens,
                        estimated_prompt_tokens: request_surface.total(),
                        first_byte_ms: sdk_receipt.first_byte_ms,
                        first_visible_token_ms,
                        stream_gap_max_ms: sdk_receipt.stream_gap_max_ms,
                        attempt,
                        cache_hit_tokens,
                        cache_miss_tokens,
                        tool_schema_tokens: request_surface.tools,
                        skill_catalog_tokens: request_surface.skill_catalog,
                        mcp_instruction_tokens: request_surface.mcp_instructions,
                        tool_catalog_tokens: request_surface.tool_catalog,
                        mcp_schema_tokens: request_surface.mcp_schemas,
                        skill_schema_tokens: request_surface.skill_schemas,
                        mcp_interaction_tokens: request_surface.mcp_interactions,
                        skill_interaction_tokens: request_surface.skill_interactions,
                        tool_result_tokens: request_surface.tool_outputs,
                        context_fingerprint: request_fingerprint,
                        retryable,
                        compacted: self
                            .context_snapshot
                            .as_ref()
                            .is_some_and(|snapshot| snapshot.compacted),
                        pruned_chars: std::mem::take(&mut self.pruned_chars_since_request),
                        error_kind: if tool_fallback {
                            Some("unsupported_tool_extension".into())
                        } else {
                            sdk_receipt.error_kind
                        },
                        cache_diagnostics: Some(cache_diagnostics),
                    },
                });
            }
            // All non-authorizing provider terminals use the existing error
            // policy. Account/anchor their measured context before deciding
            // retry or failure; none may reach tool commit/Length.
            let result = result.and_then(|response| {
                self.record_provider_response_usage(
                    &response,
                    request_fingerprint,
                    request_surface,
                );
                let response = response.into_generation_result()?;
                if !tools_enabled && !response.tool_invocations_from_items().is_empty() {
                    return Err(CoreError::invalid(
                        "model returned a call with tools disabled",
                    ));
                }
                Ok(response)
            });
            match result {
                Ok(response) => {
                    if response.finish_reason == Some(FinishReason::Length)
                        && !max_output_escalated
                        && attempt < self.max_model_attempts
                    {
                        if cancel
                            .as_ref()
                            .is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire))
                        {
                            return Err(CoreError::other("request cancelled by user"));
                        }
                        let current_max = request.max_output_tokens.unwrap_or(8_192);
                        let proposed = Some(current_max.max(65_536));
                        let escalated_max = self
                            .request_budget(&request.model, proposed)
                            .map(|budget| budget.output_tokens as u32)
                            .or_else(|| {
                                self.client
                                    .effective_output_tokens(&request.model, proposed)
                            })
                            .expect("an explicit output proposal stays explicit");
                        if escalated_max > current_max {
                            if let Some(tools) = tools.as_deref_mut() {
                                tools.abort(attempt, "model output reached max_tokens");
                            }
                            emit_attempt_reset(
                                self.events.as_ref(),
                                step,
                                attempt,
                                self.max_model_attempts,
                                true,
                                format!(
                                    "model output reached max_tokens; retrying with max_tokens={escalated_max}"
                                ),
                            );
                            request.max_output_tokens = Some(escalated_max);
                            max_output_escalated = true;
                            continue;
                        }
                    }
                    // Multi-turn continuation (Claude Code query.ts
                    // max_output_tokens_recovery, ≤3): escalation is spent (or
                    // impossible) and the turn was still truncated without
                    // usable tool calls. Keep the partial output in the
                    // conversation and inject the resume prompt instead of
                    // failing the turn and discarding the partial work.
                    if response.finish_reason == Some(FinishReason::Length)
                        && response.tool_invocations_from_items().is_empty()
                        && max_output_recoveries < MAX_OUTPUT_TOKENS_RECOVERY_LIMIT
                    {
                        if cancel
                            .as_ref()
                            .is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire))
                        {
                            return Err(CoreError::other("request cancelled by user"));
                        }
                        if let Some(tools) = tools.as_deref_mut() {
                            tools.abort(attempt, "max_tokens truncation; resuming in a new turn");
                        }
                        self.pending_response_items
                            .extend(response.output_items.clone());
                        self.response_history
                            .extend_output_items(&response.output_items);
                        self.sync_message_projection();
                        self.push_message(Message::user(MAX_OUTPUT_RECOVERY_PROMPT));
                        max_output_recoveries += 1;
                        emit_attempt_reset(
                            self.events.as_ref(),
                            step,
                            attempt,
                            self.max_model_attempts,
                            true,
                            format!(
                                "max_tokens truncation; injected continue prompt (recovery {max_output_recoveries}/{MAX_OUTPUT_TOKENS_RECOVERY_LIMIT})"
                            ),
                        );
                        continue;
                    }
                    if let Some(tools) = tools.as_deref_mut() {
                        tools.commit(attempt);
                    }
                    break response;
                }
                Err(error) => {
                    if let Some(tools) = tools.as_deref_mut() {
                        tools.abort(attempt, &error.to_string());
                    }
                    let failure = classify_model_error(&error);
                    let cancelled = cancel
                        .as_ref()
                        .is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire));
                    if cancelled || failure == ModelFailureKind::Cancelled {
                        return Err(error);
                    }
                    if tool_fallback {
                        emit_attempt_reset(
                            self.events.as_ref(),
                            step,
                            attempt,
                            self.max_model_attempts,
                            true,
                            "provider rejected tool extension; switching to function tools".into(),
                        );
                        continue;
                    }
                    // A missing first byte means the provider never accepted a
                    // usable attempt. Do not resend the complete context
                    // automatically: surface a terminal, classified failure
                    // and let the caller decide whether to retry.
                    if failure == ModelFailureKind::FirstByteTimeout {
                        emit_attempt_reset(
                            self.events.as_ref(),
                            step,
                            attempt,
                            self.max_model_attempts,
                            false,
                            "first byte timeout; automatic retry suppressed".into(),
                        );
                        return Err(error);
                    }
                    if let Some(budget) = budget {
                        if failure == ModelFailureKind::ContextOverflow
                            && !reactive_compaction_attempted
                            && !stream_activity_seen
                            && matches!(
                                &error,
                                CoreError::Provider {
                                    status: Some(400 | 422),
                                    ..
                                }
                            )
                        {
                            reactive_compaction_attempted = true;
                            if self
                                .compact_request_with_budget(
                                    &mut request,
                                    budget,
                                    CompactionTrigger::ContextOverflow,
                                    cancel.clone(),
                                )
                                .await?
                            {
                                emit_attempt_reset(
                                    self.events.as_ref(),
                                    step,
                                    attempt,
                                    self.max_model_attempts,
                                    true,
                                    "context overflow recovered by budget compaction".into(),
                                );
                                continue;
                            }
                        }
                    } else if failure == ModelFailureKind::ContextOverflow
                        && !reactive_compaction_attempted
                    {
                        if !overflow_prune_attempted {
                            overflow_prune_attempted = true;
                            match self.retire_stale_tool_results(
                                60,
                                "overflow_tool_result_prune",
                                false,
                            ) {
                                Ok(count) if count > 0 => {
                                    if cancel.as_ref().is_some_and(|flag| {
                                        flag.load(std::sync::atomic::Ordering::Acquire)
                                    }) {
                                        return Err(CoreError::other("request cancelled by user"));
                                    }
                                    continue;
                                }
                                Ok(_) => {}
                                Err(error) => {
                                    tracing::warn!(%error, "overflow pruning failed; retaining original Surface")
                                }
                            }
                        }
                        reactive_compaction_attempted = true;
                        if let Some(compactor) = self.reactive_compactor.as_ref() {
                            match compactor
                                .compact_response_items_accounted(
                                    self.response_history.instructions.as_deref(),
                                    &self.response_history.items,
                                    CompactionTrigger::ContextOverflow,
                                    cancel.clone(),
                                )
                                .await
                            {
                                Ok(outcome) => {
                                    self.side_usage.record_call(&outcome.observed_usage);
                                    if let Some(compacted) = outcome.compaction {
                                        // The compactor's durable boundary is its
                                        // commit point. Adopt it before honoring a
                                        // cancellation that raced with that write,
                                        // so replay and the live Surface stay aligned.
                                        self.adopt_compaction(
                                            compacted.clone(),
                                            deepagent_core::compaction_strategy::REACTIVE_MODEL,
                                        );
                                        if cancel.as_ref().is_some_and(|flag| {
                                            flag.load(std::sync::atomic::Ordering::Acquire)
                                        }) {
                                            return Err(CoreError::other(
                                                "request cancelled by user",
                                            ));
                                        }
                                        emit_attempt_reset(
                                            self.events.as_ref(),
                                            step,
                                            attempt,
                                            self.max_model_attempts,
                                            true,
                                            format!(
                                                "context overflow recovered by compaction ({} -> {} estimated tokens)",
                                                compacted.tokens_before, compacted.tokens_after
                                            ),
                                        );
                                        continue;
                                    }
                                }
                                Err(compaction_error)
                                    if classify_model_error(&compaction_error.error)
                                        == ModelFailureKind::Cancelled
                                        || cancel.as_ref().is_some_and(|flag| {
                                            flag.load(std::sync::atomic::Ordering::Acquire)
                                        }) =>
                                {
                                    self.side_usage.record_call(&compaction_error.usage);
                                    return Err(compaction_error.error);
                                }
                                Err(compaction_error) => {
                                    self.side_usage.record_call(&compaction_error.usage);
                                    tracing::warn!(
                                        error = %compaction_error.error,
                                        "reactive context compaction failed"
                                    );
                                }
                            }
                        }
                    }
                    // Only classified retryable failures share the admission
                    // budget. Overload is terminal on the first attempt.
                    if attempt >= self.max_model_attempts || !failure.retryable() {
                        // A reset is a transition marker for a replacement
                        // attempt. Terminal failures have no replacement, so
                        // emitting one would make consumers discard the only
                        // partial diagnostic and report a phantom retry.
                        return Err(error);
                    }
                    // Rate-limit low cap (Grok retry.rs RATE_LIMIT_RETRY_THRESHOLD):
                    // 429 waits can be long, so cap 429-driven attempts below
                    // the general budget instead of burning backoff.
                    if failure == ModelFailureKind::RateLimited {
                        rate_limited_failures += 1;
                        if rate_limited_failures
                            >= RATE_LIMIT_RETRY_THRESHOLD.min(self.max_model_attempts)
                        {
                            tracing::warn!(
                                step,
                                rate_limited_failures,
                                "rate-limit retry threshold reached; escalating to caller"
                            );
                            if stream_activity_seen || self.events.is_some() {
                                emit_attempt_reset(
                                    self.events.as_ref(),
                                    step,
                                    attempt,
                                    self.max_model_attempts,
                                    false,
                                    error.to_string(),
                                );
                            }
                            return Err(error);
                        }
                    }
                    if stream_activity_seen || self.events.is_some() {
                        emit_attempt_reset(
                            self.events.as_ref(),
                            step,
                            attempt,
                            self.max_model_attempts,
                            true,
                            error.to_string(),
                        );
                    }
                    let provider_retry_after_ms = provider_retry_after_ms(&error);
                    let provider_request_id = provider_request_id(&error);
                    let Some(delay) =
                        retry_delay_with_provider(failure, attempt, provider_retry_after_ms)
                    else {
                        tracing::warn!(
                            step,
                            attempt,
                            provider_retry_after_ms,
                            provider_request_id,
                            "provider retry delay exceeds the local bounded retry policy"
                        );
                        return Err(error);
                    };
                    tracing::warn!(
                        step,
                        attempt,
                        max_attempts = self.max_model_attempts,
                        delay_ms = delay.as_millis() as u64,
                        provider_retry_after_ms,
                        provider_request_id,
                        error = %error,
                        failure = ?failure,
                        "retrying classified model stream failure"
                    );
                    if let Some(cancel) = cancel.clone() {
                        tokio::select! {
                            _ = tokio::time::sleep(delay) => {}
                            _ = wait_for_cancel(cancel) => {
                                return Err(CoreError::other("request cancelled by user"));
                            }
                        }
                    } else {
                        tokio::time::sleep(delay).await;
                    }
                }
            }
        };
        if let Some(sink) = &self.events {
            sink.emit(RuntimeEvent::ModelRequestCompleted {
                step,
                elapsed_ms: request_started_at.elapsed().as_millis() as u64,
            });
        }

        self.pending_response_items
            .extend(response.output_items.clone());

        // Persist the assistant turn in the agent's running conversation.
        // Only turns that actually need replayable Thinking Mode context keep
        // reasoning; plain assistant replies stay text-only.
        let item_calls = response.tool_invocations_from_items();
        if item_calls.iter().any(|(_, name, _)| name == "todo_write") {
            self.turns_since_todo_write = 0;
        }
        self.persist_todo_reminder_progress()?;
        self.request_max_output_override = None;
        self.push_provider_output_items(&response.output_items);

        // Decide the next action. The model may emit several tool calls in one
        // turn (parallel tool calling); carry all of them, each tagged with its
        // own id so results correlate back correctly.
        if !item_calls.is_empty() {
            let invocations: Vec<ToolInvocation> = item_calls
                .iter()
                .map(|(id, name, arguments)| {
                    ToolInvocation::new(name.clone(), arguments.clone()).with_id(id.clone())
                })
                .collect();
            // Record this turn's call signature for the client-side doom-loop
            // detector (repeated identical calls with no new result = stall).
            let signature = doom_loop_signature(&invocations);
            self.recent_call_signatures.push_back(signature);
            while self.recent_call_signatures.len() > DOOM_LOOP_REPEAT_THRESHOLD {
                self.recent_call_signatures.pop_front();
            }
            // Tamper-proof fact for the stall detector's `[runtime_state]` line.
            self.tool_calls_made += invocations.len();
            // Track the last id for observations from callers that cannot
            // attach a call_id yet. Normal tool feedback carries the explicit
            // Responses `call_id`.
            self.pending_tool_call_id = item_calls.last().map(|(id, _, _)| id.clone());
            if invocations.len() == 1 {
                return Ok(AgentDecision::CallTool(
                    invocations.into_iter().next().unwrap(),
                ));
            }
            return Ok(AgentDecision::CallTools(invocations));
        }

        // No tool dispatch is pending. Keep the session's final occupancy
        // current, including the answer, without blocking the executor.
        if self.context_snapshot.is_some() {
            self.publish_current_context_usage().await;
        }

        match response.finish_reason {
            Some(FinishReason::Length) => Err(CoreError::other(
                "model output reached max_tokens before completing the turn",
            )),
            _ => {
                // A final answer with an attached classifier gets one advisory
                // audit; otherwise the turn completes normally.
                let nudge = self.maybe_stall_nudge(step, cancel.clone()).await;
                if cancel
                    .as_ref()
                    .is_some_and(|flag| flag.load(std::sync::atomic::Ordering::Acquire))
                {
                    return Err(CoreError::other("request cancelled by user"));
                }
                if let Some(nudge) = nudge {
                    self.push_message(Message::user(nudge));
                    return Box::pin(self.think_inner(step, &[], cancel, tools)).await;
                }
                let final_message =
                    Message::text(Role::Assistant, response.output_text_projection());
                Ok(AgentDecision::CompleteItems {
                    message: final_message,
                    items: response.output_items.clone(),
                })
            }
        }
    }

    /// Run the stall classifier over the conversation tail (which already
    /// includes the just-pushed final answer). Returns the advisory nudge text
    /// when a confident stalled verdict is within the per-run budget; `None`
    /// on every other path (no classifier, fail-open error, not stalled, low
    /// confidence, cap exhausted).
    async fn maybe_stall_nudge(
        &mut self,
        step: usize,
        cancel: Option<Arc<AtomicBool>>,
    ) -> Option<String> {
        let classifier = self.stall_classifier.clone()?;
        if self.stall_run_constraint.as_ref().is_some_and(|disabled| {
            self.tool_calls_made == 0 || disabled.load(std::sync::atomic::Ordering::Acquire)
        }) {
            return None;
        }
        // Budget pre-check: once spent, skip the classifier call entirely so a
        // post-nudge final answer completes with zero added latency.
        if self.stall_nudges_used >= MAX_STALL_NUDGES_PER_RUN {
            return None;
        }
        let transcript = render_stall_transcript_from_response_items(
            &self.response_history.items,
            self.tool_calls_made,
            Some(self.run_started_at.elapsed().as_secs()),
        );
        let verdict = classifier.classify_cancelled(&transcript, cancel).await?;
        match evaluate_stall(&verdict, self.stall_nudges_used) {
            StallDecision::Nudge {
                category,
                confidence,
                evidence,
            } => {
                self.stall_nudges_used += 1;
                tracing::warn!(
                    step,
                    category = category.label(),
                    confidence,
                    evidence = evidence.as_str(),
                    "stall detector flagged the final answer; injecting advisory nudge"
                );
                if let Some(sink) = &self.events {
                    sink.emit(RuntimeEvent::StallNudgeInjected {
                        step,
                        category: category.label().to_string(),
                        confidence,
                        evidence: evidence.clone(),
                    });
                }
                let text = build_stall_nudge(category, &evidence);
                if text.is_empty() {
                    return None; // defensive: non-stalled never reaches here
                }
                Some(text)
            }
            StallDecision::NoNudge {
                category,
                confidence,
                reason,
            } => {
                tracing::info!(
                    step,
                    category = category.label(),
                    confidence,
                    reason = ?reason,
                    "stall detector verdict suppressed"
                );
                None
            }
        }
    }
}

fn emit_attempt_reset(
    events: Option<&Arc<dyn RuntimeEventSink>>,
    step: usize,
    attempt: usize,
    max_attempts: usize,
    retrying: bool,
    reason: String,
) {
    if let Some(sink) = events {
        sink.emit(RuntimeEvent::ModelAttemptReset {
            step,
            attempt,
            max_attempts,
            retrying,
            reason,
        });
    }
}

async fn wait_for_cancel(cancel: Arc<AtomicBool>) {
    while !cancel.load(std::sync::atomic::Ordering::Acquire) {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}

#[cfg(test)]
fn retry_delay(failure: ModelFailureKind, attempt: usize) -> std::time::Duration {
    retry_delay_with_provider(failure, attempt, None)
        .expect("local retry delay must always remain bounded")
}

// Match DeepSeek Harness's default bounded provider retry policy. Longer
// instructions are escalated instead of being replaced with a premature local
// retry that would ignore the provider's recovery window.
const MAX_PROVIDER_RETRY_AFTER_MS: u64 = 10_000;

fn provider_retry_after_ms(error: &CoreError) -> Option<u64> {
    match error {
        CoreError::Provider { retry_after_ms, .. } => *retry_after_ms,
        _ => None,
    }
}

fn provider_request_id(error: &CoreError) -> Option<&str> {
    match error {
        CoreError::Provider { request_id, .. } => request_id.as_deref(),
        _ => None,
    }
}

fn retry_delay_with_provider(
    failure: ModelFailureKind,
    attempt: usize,
    provider_retry_after_ms: Option<u64>,
) -> Option<std::time::Duration> {
    if let Some(delay_ms) = provider_retry_after_ms.filter(|delay_ms| *delay_ms > 0) {
        return (delay_ms <= MAX_PROVIDER_RETRY_AFTER_MS)
            .then(|| std::time::Duration::from_millis(delay_ms));
    }

    let base_ms = match failure {
        ModelFailureKind::RateLimited => 500,
        ModelFailureKind::Server => 300,
        _ => 200,
    };
    let capped = (base_ms * 2u64.saturating_pow(attempt.saturating_sub(1) as u32)).min(4_000);
    // ±20% jitter (Grok retry.rs retry_backoff_with_jitter) to de-sync
    // concurrent retries and avoid thundering-herd storms.
    let jitter_range = capped / 5;
    if jitter_range == 0 {
        return Some(std::time::Duration::from_millis(capped));
    }
    use std::hash::{Hash, Hasher};
    use std::sync::atomic::{AtomicU64, Ordering};
    static JITTER_SEQ: AtomicU64 = AtomicU64::new(0);
    let mut hasher = std::hash::DefaultHasher::new();
    JITTER_SEQ.fetch_add(1, Ordering::Relaxed).hash(&mut hasher);
    std::thread::current().id().hash(&mut hasher);
    let jitter = hasher.finish() % (jitter_range * 2 + 1);
    Some(std::time::Duration::from_millis(
        capped - jitter_range + jitter,
    ))
}

#[cfg(test)]
#[path = "model_input_presence_tests.rs"]
mod input_presence_tests;

#[cfg(test)]
#[path = "model_context_authority_tests.rs"]
mod context_authority_tests;

#[cfg(test)]
#[path = "p0_baseline_tests.rs"]
mod p0_baseline_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use deepagent_models::transport::{EventSink, HttpTransport, TransportRequest};
    use deepagent_models::ModelConfig;
    use std::collections::VecDeque;
    use std::sync::Mutex;

    // Keep the shared real serializer/attempt fixtures in one test boundary.
    include!("../tests/model_output_limit_tests.rs");

    include!("../tests/model_reasoning_tests.rs");

    include!("../tests/model_chat_interrupt_tests.rs");

    include!("../tests/model_tokenizer_tests.rs");

    include!("../tests/model_measurement_reuse_tests.rs");

    #[test]
    fn h168_runtime_projection_keeps_middle_system_in_place() {
        let mut history = ResponseHistory::from_messages(&[
            Message::system("stable"),
            Message::system("more rules"),
            Message::user("first"),
        ]);
        history.push_message_projection(&Message::system("new environment"));
        history.push_message_projection(&Message::user("second"));
        assert_eq!(
            history.instructions.as_deref(),
            Some("stable\n\nmore rules")
        );
        assert_eq!(
            history.items[1],
            ResponseInputItem::from_message_content(&Message::system("new environment"))
        );
        let projected = deepagent_models::messages_from_response_items(
            history.instructions.as_deref(),
            &history.items,
        );
        assert_eq!(
            ResponseHistory::from_messages(&projected).items,
            history.items
        );
        assert_eq!(history.request("deepseek-flash").input.len(), 3);
    }

    #[test]
    fn repeated_responses_requests_keep_the_same_prefix_and_old_tool_outputs() {
        let mut history = ResponseHistory::from_messages(&[
            Message::system("stable system"),
            Message::user("first turn"),
        ]);
        for index in 0..14 {
            history.items.push(ResponseInputItem::FunctionCall {
                call_id: format!("call-{index}"),
                name: "read_file".into(),
                arguments: r#"{"path":"fixture.txt"}"#.into(),
            });
            history.items.push(ResponseInputItem::FunctionCallOutput {
                call_id: format!("call-{index}"),
                output: format!("{}-{index}", "settled output ".repeat(40)).into(),
            });
        }

        let first = history.request("deepseek-test");
        let repeated = history.request("deepseek-test");
        assert_eq!(
            serde_json::to_value(&first).unwrap(),
            serde_json::to_value(&repeated).unwrap()
        );
        history.items.push(ResponseInputItem::Message {
            role: "user".into(),
            content: "second turn".into(),
        });
        let continued = history.request("deepseek-test");
        assert_eq!(continued.instructions, first.instructions);
        assert!(continued.input.starts_with(&first.input));
        assert!(matches!(
            &continued.input[2],
            ResponseInputItem::FunctionCallOutput { output, .. } if output.text().starts_with("settled output")
        ));
    }

    struct StaticReactiveCompactor {
        calls: Arc<std::sync::atomic::AtomicUsize>,
    }

    #[async_trait]
    impl ReactiveContextCompactor for StaticReactiveCompactor {
        async fn compact(
            &self,
            messages: &[Message],
            _trigger: CompactionTrigger,
        ) -> Result<Option<ReactiveCompaction>> {
            self.calls.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
            let latest = messages
                .last()
                .cloned()
                .unwrap_or_else(|| Message::user("continue"));
            Ok(Some(ReactiveCompaction {
                messages: vec![
                    Message::system("system"),
                    Message::user("[compacted summary] prior work"),
                    latest,
                ],
                response_items: None,
                tokens_before: 100,
                tokens_after: 20,
                summary: "prior work".into(),
                // The summary call the fake compactor would have paid for.
                usage: deepagent_models::Usage {
                    prompt_tokens: 900,
                    completion_tokens: 60,
                    total_tokens: 960,
                    prompt_cache_hit_tokens: 700,
                    prompt_cache_miss_tokens: 200,
                    ..Default::default()
                },
            }))
        }
    }

    #[derive(Default)]
    struct RecordingToolAttempt {
        events: Vec<String>,
        calls: Vec<ToolInvocation>,
    }

    impl ToolAttemptController for RecordingToolAttempt {
        fn begin(&mut self, attempt: usize) {
            self.events.push(format!("begin:{attempt}"));
            self.calls.clear();
        }

        fn prepare(&mut self, invocation: ToolInvocation) {
            self.events.push(format!(
                "prepare:{}:{}",
                invocation.id.as_deref().unwrap_or("missing"),
                invocation.name
            ));
            self.calls.push(invocation);
        }

        fn commit(&mut self, attempt: usize) {
            self.events.push(format!("commit:{attempt}"));
        }

        fn abort(&mut self, attempt: usize, _reason: &str) {
            self.events.push(format!("abort:{attempt}"));
            self.calls.clear();
        }
    }

    fn client(events: Vec<String>) -> Arc<ModelClient> {
        let transport = Arc::new(crate::test_sequence::mock(events));
        Arc::new(ModelClient::new(transport, ModelConfig::deepseek("test")))
    }

    fn response_text_delta(text: &str) -> String {
        serde_json::json!({"type":"response.output_text.delta","delta":text}).to_string()
    }

    fn response_reasoning_delta(text: &str) -> String {
        serde_json::json!({"type":"response.reasoning_text.delta","delta":text}).to_string()
    }

    fn response_completed(output: serde_json::Value) -> String {
        serde_json::json!({"type":"response.completed","response":{"id":"fixture-response","object":"response","created_at":1,"model":"deepseek-flash","output":output,"status":"completed"}})
            .to_string()
    }

    fn response_incomplete(output: serde_json::Value) -> String {
        serde_json::json!({"type":"response.incomplete","response":{"id":"fixture-response","object":"response","created_at":1,"model":"deepseek-flash","output":output,"status":"incomplete","incomplete_details":{"reason":"max_output_tokens"}}})
            .to_string()
    }

    fn response_incomplete_with_usage(input: u32, output: u32, reasoning: u32) -> String {
        serde_json::json!({
            "type":"response.incomplete",
            "response":{"id":"fixture-response","object":"response","created_at":1,"model":"deepseek-flash","output":[],
                "status":"incomplete",
                "incomplete_details":{"reason":"max_output_tokens"},
                "usage":{
                    "input_tokens": input,
                    "input_tokens_details": {"cached_tokens": 1},
                    "output_tokens": output,
                    "output_tokens_details": {"reasoning_tokens": reasoning},
                    "total_tokens": input + output
                }
            }
        })
        .to_string()
    }

    fn response_text_completed(text: &str) -> Vec<String> {
        vec![
            response_text_delta(text),
            response_completed(serde_json::json!([])),
        ]
    }

    #[tokio::test]
    async fn preparation_observer_marks_the_provider_transport_boundary() {
        let phases = Arc::new(Mutex::new(Vec::new()));
        let observed = phases.clone();
        let observer = Arc::new(move |phase, _elapsed_ms| {
            observed.lock().unwrap().push(phase);
        });
        let mut agent = ModelAgent::new(
            client(response_text_completed("done")),
            "model",
            "system",
            "goal",
            vec![],
        )
        .with_preparation_observer(observer);

        agent.think(0, &[]).await.unwrap();

        let phases = phases.lock().unwrap();
        let ordered = [
            "model_agent_state_refreshed",
            "model_agent_surface_prepared",
            "model_agent_request_projected",
            "model_agent_history_projected",
            "model_agent_pressure_checked",
            "model_agent_request_started_event_emitted",
            "model_agent_request_measured",
            "model_agent_context_usage_published",
            "model_agent_tool_schema_observed",
            "model_agent_transport_invoked",
        ];
        let mut cursor = 0;
        for phase in phases.iter() {
            if *phase == ordered[cursor] {
                cursor += 1;
                if cursor == ordered.len() {
                    break;
                }
            }
        }
        assert_eq!(cursor, ordered.len(), "observed phases: {phases:?}");
    }

    fn response_text_incomplete(text: &str) -> Vec<String> {
        vec![
            response_text_delta(text),
            response_incomplete(serde_json::json!([])),
        ]
    }

    fn response_text_incomplete_with_usage(
        text: &str,
        input: u32,
        output: u32,
        reasoning: u32,
    ) -> Vec<String> {
        vec![
            response_text_delta(text),
            response_incomplete_with_usage(input, output, reasoning),
        ]
    }

    fn response_function_call_done(call_id: &str, name: &str, arguments: &str) -> Vec<String> {
        let item_id = format!("item_{call_id}");
        let item = serde_json::json!({
            "type":"function_call",
            "id":item_id,
            "call_id":call_id,
            "name":name,
            "arguments":arguments,
        });
        vec![
            serde_json::json!({"type":"response.output_item.added","item":item}).to_string(),
            serde_json::json!({"type":"response.output_item.done","item":item}).to_string(),
            response_completed(serde_json::json!([item])),
        ]
    }

    #[tokio::test]
    async fn file_argument_draft_arrives_before_executable_tool_request() {
        let arguments = r#"{"path":"fixture.html","content":"private-canary🙂"}"#;
        let mut stream = response_function_call_done("draft", "write_file", arguments);
        let mut added: serde_json::Value = serde_json::from_str(&stream[0]).unwrap();
        added["item"]["arguments"] = "".into();
        stream[0] = added.to_string();
        stream.insert(1,serde_json::json!({"type":"response.function_call_arguments.delta","item_id":"item_draft","delta":arguments}).to_string());
        let (sink, mut rx) = crate::events::ChannelSink::new();
        let mut agent =
            ModelAgent::new(client(stream), "model", "system", "create fixture", vec![])
                .with_events(Arc::new(sink));
        assert!(matches!(
            agent.think(0, &[]).await.unwrap(),
            AgentDecision::CallTool(_)
        ));
        let mut observed = Vec::new();
        while let Ok(event) = rx.try_recv() {
            observed.push(event);
        }
        assert!(!observed
            .iter()
            .any(|event| matches!(event, RuntimeEvent::ToolStarted { .. })));
        let progress: Vec<_> = observed
            .iter()
            .filter(|event| matches!(event, RuntimeEvent::ModelToolProgress { .. }))
            .collect();
        assert!(progress.len() >= 2);
        assert!(
            matches!(progress.last().unwrap(),RuntimeEvent::ModelToolProgress {complete:true,argument_chars,..} if *argument_chars == arguments.chars().count())
        );
        assert!(
            progress.iter().any(|event| matches!(event,
            RuntimeEvent::ModelToolProgress { file_draft: Some(draft), .. }
            if draft.path.as_deref() == Some("fixture.html") && draft.after == "private-canary🙂"))
        );
    }

    fn response_web_search_then_text(id: &str, status: &str, text: &str) -> Vec<String> {
        let item = serde_json::json!({
            "type": "web_search_call",
            "id": id,
            "status": status,
            "action": {"type": "search", "query": "rust"}
        });
        vec![
            serde_json::json!({"type":"response.output_item.added","item":item}).to_string(),
            serde_json::json!({"type":"response.output_item.done","item":item}).to_string(),
            response_text_delta(text),
            response_completed(serde_json::json!([item])),
        ]
    }

    fn response_function_call_incomplete(
        call_id: &str,
        name: &str,
        arguments: &str,
    ) -> Vec<String> {
        let item_id = format!("item_{call_id}");
        let item = serde_json::json!({
            "type":"function_call",
            "id":item_id,
            "call_id":call_id,
            "name":name,
            "arguments":arguments,
        });
        vec![
            serde_json::json!({"type":"response.output_item.added","item":item}).to_string(),
            serde_json::json!({"type":"response.output_item.done","item":item}).to_string(),
            response_incomplete(serde_json::json!([item])),
        ]
    }

    fn complete_items(decision: AgentDecision) -> (Message, Vec<ResponseOutputItem>) {
        match decision {
            AgentDecision::CompleteItems { message, items } => (message, items),
            other => panic!("expected CompleteItems, got {other:?}"),
        }
    }

    struct AttemptTransport {
        attempts: Arc<Mutex<VecDeque<Vec<String>>>>,
        requests: Arc<Mutex<Vec<serde_json::Value>>>,
    }

    #[async_trait]
    impl HttpTransport for AttemptTransport {
        fn sdk_runtime(&self) -> Result<deepagent_models::sdk::SdkRuntime> {
            use futures::StreamExt;
            fn reply(status: u16, body: impl Into<reqwest_sdk::Body>) -> reqwest_sdk::Response {
                http::Response::builder()
                    .status(status)
                    .header(
                        "content-type",
                        if status == 200 {
                            "text/event-stream"
                        } else {
                            "application/json"
                        },
                    )
                    .body(body.into())
                    .unwrap()
                    .into()
            }
            let mut timeouts = deepagent_models::TransportTimeouts::default();
            if self
                .attempts
                .lock()
                .unwrap()
                .iter()
                .flatten()
                .any(|event| event == "__ERROR_TOTAL_DEADLINE__")
            {
                timeouts.idle = std::time::Duration::from_millis(100);
            }
            let attempts = self.attempts.clone();
            let requests = self.requests.clone();
            crate::test_sdk::routed_response(
                move |request| {
                    let events = attempts.lock().unwrap().pop_front().expect("no attempt");
                    let mut body = String::new();
                    for event in crate::test_sequence::numbered(events) {
                        if event == "__ERROR_TOTAL_DEADLINE__" {
                            return reply(
                                200,
                                reqwest_sdk::Body::wrap_stream(
                                    futures::stream::once(
                                        async move { Ok::<_, std::io::Error>(body) },
                                    )
                                    .chain(futures::stream::pending()),
                                ),
                            );
                        }
                        if event == "__ERROR_EOF__" {
                            break; // A real body EOF, without a protocol terminal.
                        }
                        let error = match event.as_str() {
                            "__ERROR_OVERLOADED__" => {
                                Some((529, "overloaded_error", "provider overloaded"))
                            }
                            "__ERROR_429__" => {
                                Some((429, "rate_limit_exceeded", "too many requests"))
                            }
                            "__ERROR_503__" => Some((503, "server_error", "upstream unavailable")),
                            "__ERROR_TOOL_EXTENSION__" => Some((
                                400,
                                "invalid_request_error",
                                "unsupported value tool_search",
                            )),
                            "__ERROR_BUDGET_CONTEXT__" => Some((
                                400,
                                "context_length_exceeded",
                                "maximum context window exceeded",
                            )),
                            "__ERROR_CONTEXT__" => Some((
                                413,
                                "context_length_exceeded",
                                "maximum context window exceeded",
                            )),
                            _ => None,
                        };
                        if let Some((status, code, message)) = error {
                            if body.is_empty() {
                                return reply(status, serde_json::json!({"error":{"code":code,"type":code,"message":message}}).to_string());
                            }
                            // After headers, use the protocol's native error event;
                            // preceding usage must still reach the attempt ledger.
                            let error = if request.url().path().ends_with("/chat/completions") {
                                serde_json::json!({"error":{"code":code,"type":code,"message":message}})
                            } else {
                                serde_json::json!({"type":"error","sequence_number":body.matches("data: ").count(),"code":code,"message":message,"param":null})
                            };
                            body.push_str(&format!("data: {error}\n\n"));
                            break;
                        }
                        body.push_str(&format!("data: {event}\n\n"));
                    }
                    reply(200, body)
                },
                move |request| {
                    requests
                        .lock()
                        .unwrap()
                        .push(crate::test_sdk::body(request))
                },
                timeouts,
            )
        }

        async fn stream(&self, _: TransportRequest, _: &mut dyn EventSink) -> Result<()> {
            panic!("attempt fixtures must use the SDK HTTP executor")
        }
    }

    async fn protocol_attempt_client(
        transport: Arc<AttemptTransport>,
        mut config: ModelConfig,
    ) -> (Arc<ModelClient>, Option<crate::test_http::Fixture>) {
        if config.wire_mode != deepagent_models::WireMode::Messages {
            return (Arc::new(ModelClient::new(transport, config)), None);
        }
        let fixture = crate::test_http::Fixture::start_routed(
            move |request| {
                transport.requests.lock().unwrap().push(request.clone());
                let events = transport
                    .attempts
                    .lock()
                    .unwrap()
                    .pop_front()
                    .expect("no Messages attempt");
                let body = events
                    .into_iter()
                    .map(|event| {
                        let value: serde_json::Value = serde_json::from_str(&event).unwrap();
                        format!(
                            "event: {}\ndata: {event}\n\n",
                            value["type"].as_str().unwrap()
                        )
                    })
                    .collect::<String>();
                (200, vec![(std::time::Duration::ZERO, body.into_bytes())])
            },
            std::time::Duration::ZERO,
            Vec::new(),
        )
        .await;
        config.base_url = fixture.base_url.clone();
        let client = ModelClient::new(Arc::new(deepagent_models::ReqwestTransport::new()), config);
        (Arc::new(client), Some(fixture))
    }

    #[tokio::test]
    async fn completes_when_model_returns_text() {
        let events = response_text_completed("All done.");
        let mut agent =
            ModelAgent::new(client(events), "deepseek-v4-flash", "sys", "do it", vec![]);
        let decision = agent.think(0, &[]).await.unwrap();
        let (message, items) = complete_items(decision);
        assert_eq!(message.content, "All done.");
        assert!(message.reasoning_content.is_none());
        assert!(matches!(
            &items[0],
            ResponseOutputItem::Message { role, content }
                if role == "assistant" && content == "All done."
        ));
        // System + user + assistant.
        assert_eq!(agent.conversation().len(), 3);
    }

    #[tokio::test]
    #[ignore = "audit follow-up: observe partial text delivery and Surface commit after total deadline"]
    async fn audit_partial_response_is_streamed_but_not_committed_after_total_deadline() {
        #[derive(Default)]
        struct ContentCollector(Mutex<Vec<String>>);

        impl RuntimeEventSink for ContentCollector {
            fn emit(&self, event: RuntimeEvent) {
                if let RuntimeEvent::ContentDelta { text } = event {
                    self.0.lock().unwrap().push(text);
                }
            }
        }

        let attempts = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([
                vec![
                    response_text_delta("partial answer"),
                    "__ERROR_TOTAL_DEADLINE__".into(),
                ],
                vec![
                    response_text_delta("partial answer"),
                    "__ERROR_TOTAL_DEADLINE__".into(),
                ],
                vec![
                    response_text_delta("partial answer"),
                    "__ERROR_TOTAL_DEADLINE__".into(),
                ],
            ]))
            .into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let client = Arc::new(ModelClient::new(
            attempts.clone(),
            ModelConfig::deepseek("test"),
        ));
        let mut agent = ModelAgent::new(client, "deepseek-v4-flash", "sys", "do it", vec![]);
        let events = Arc::new(ContentCollector::default());
        agent.set_event_sink(events.clone());

        assert!(agent.think(0, &[]).await.is_err());
        assert_eq!(
            events.0.lock().unwrap().as_slice(),
            ["partial answer", "partial answer", "partial answer"]
        );
        assert_eq!(attempts.requests.lock().unwrap().len(), 3);
        assert_eq!(agent.conversation().len(), 2);
        assert_eq!(agent.response_history.items.len(), 1);
        assert!(agent.pending_response_items.is_empty());
    }

    #[tokio::test]
    async fn initial_request_is_built_from_response_history_items() {
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([response_text_completed("done")])).into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let client = Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek("test"),
        ));
        let mut agent = ModelAgent::new(client, "deepseek-v4-flash", "sys", "goal", vec![]);

        let decision = agent.think(0, &[]).await.unwrap();

        let _ = complete_items(decision);
        let requests = transport.requests.lock().unwrap();
        let body = &requests[0];
        assert_eq!(body["instructions"], "sys");
        assert_eq!(body["input"][0]["type"], "message");
        assert_eq!(body["input"][0]["role"], "user");
        assert_eq!(body["input"][0]["content"], "goal");
        assert!(
            body.get("messages").is_none(),
            "provider request must not serialize Chat Completions messages"
        );
    }

    #[tokio::test]
    async fn provider_native_items_remain_in_followup_request_history() {
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([
                response_web_search_then_text("ws_1", "completed", "found it"),
                response_text_completed("done"),
            ]))
            .into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let client = Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek("test"),
        ));
        let mut agent = ModelAgent::new(client, "deepseek-v4-flash", "sys", "look up", vec![]);

        let obs = Observation {
            content: Vec::new(),
            tool: "adversarial_verification".to_string(),
            ok: false,
            raw_output: None,
            output: serde_json::json!({"retry": true}),
            call_id: None,
        };

        agent.think(0, &[]).await.unwrap();
        agent.think(1, &[obs]).await.unwrap();

        let requests = transport.requests.lock().unwrap();
        let input = requests[1]["input"].as_array().unwrap();
        assert!(input.iter().any(|item| {
            item["type"] == "web_search_call"
                && item["id"] == "ws_1"
                && item["status"] == "completed"
        }));
        assert!(input.iter().any(|item| {
            item["type"] == "message"
                && item["role"] == "assistant"
                && item["content"] == "found it"
        }));
    }

    #[tokio::test]
    async fn response_history_seed_updates_runtime_projection() {
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([response_text_completed("child done")])).into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let client = Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek("test"),
        ));
        let history = vec![
            ResponseInputItem::Reasoning {
                id: Some("r1".into()),
                content: "parent reasoning".into(),
                signature: None,
                responses_replay: None,
            },
            ResponseInputItem::FunctionCall {
                call_id: "call-parent".into(),
                name: "read_file".into(),
                arguments: r#"{"path":"src/lib.rs"}"#.into(),
            },
            ResponseInputItem::FunctionCallOutput {
                call_id: "call-parent".into(),
                output: r#"{"status":"ok","result":"body"}"#.into(),
            },
            ResponseInputItem::Message {
                role: "assistant".into(),
                content: "parent answer".into(),
            },
        ];
        let mut agent = ModelAgent::new(
            client,
            "deepseek-v4-flash",
            "child sys",
            "child goal",
            vec![],
        )
        .with_response_history(history);

        assert!(agent
            .conversation()
            .iter()
            .any(|message| message.tool_call_id.as_deref() == Some("call-parent")));
        assert!(agent.conversation().iter().any(|message| {
            message
                .tool_calls
                .iter()
                .any(|call| call.id == "call-parent")
                && message.reasoning_content.as_deref() == Some("parent reasoning")
        }));

        let decision = agent.think(0, &[]).await.unwrap();

        let _ = complete_items(decision);
        let requests = transport.requests.lock().unwrap();
        let input = requests[0]["input"].as_array().unwrap();
        assert!(input
            .iter()
            .any(|item| item["type"] == "function_call" && item["call_id"] == "call-parent"));
        assert!(
            input
                .iter()
                .any(|item| item["type"] == "function_call_output"
                    && item["call_id"] == "call-parent")
        );
        assert!(input
            .iter()
            .any(|item| item["type"] == "message" && item["content"] == "child goal"));
    }

    // --- §2.3 stall/laziness detector integration ---------------------------

    struct ScriptedStallClassifier {
        verdict: crate::stall_detector::StallVerdict,
        calls: Arc<std::sync::atomic::AtomicUsize>,
    }

    #[async_trait]
    impl crate::stall_detector::StallClassifier for ScriptedStallClassifier {
        async fn classify(&self, _transcript: &str) -> Option<crate::stall_detector::StallVerdict> {
            self.calls.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
            Some(self.verdict.clone())
        }
    }

    fn stall_verdict(
        category: crate::stall_detector::StallCategory,
        confidence: f32,
    ) -> crate::stall_detector::StallVerdict {
        crate::stall_detector::StallVerdict {
            category,
            confidence,
            evidence: "final message claims tests ran but no bash call appears".to_string(),
        }
    }

    #[tokio::test]
    async fn desktop_conversation_and_explicit_opt_out_skip_blocking_stall_model() {
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let client = Arc::new(ModelClient::new(
            Arc::new(AttemptTransport {
                attempts: Mutex::new(VecDeque::new()).into(),
                requests: Mutex::new(Vec::new()).into(),
            }),
            ModelConfig::deepseek("test"),
        ));
        let disabled = Arc::new(AtomicBool::new(false));
        let mut agent = ModelAgent::new(client, "model", "system", "hello", vec![])
            .with_stall_classifier(Arc::new(ScriptedStallClassifier {
                verdict: stall_verdict(
                    crate::stall_detector::StallCategory::StalledFalseCompletion,
                    0.9,
                ),
                calls: calls.clone(),
            }))
            .with_stall_run_constraint(disabled.clone());
        assert!(agent.maybe_stall_nudge(0, None).await.is_none());
        assert_eq!(calls.load(std::sync::atomic::Ordering::Acquire), 0);
        agent.tool_calls_made = 1;
        disabled.store(true, std::sync::atomic::Ordering::Release);
        assert!(agent.maybe_stall_nudge(1, None).await.is_none());
        assert_eq!(calls.load(std::sync::atomic::Ordering::Acquire), 0);
        disabled.store(false, std::sync::atomic::Ordering::Release);
        assert!(agent.maybe_stall_nudge(2, None).await.is_some());
        assert_eq!(calls.load(std::sync::atomic::Ordering::Acquire), 1);
    }

    #[tokio::test]
    async fn stall_verdict_injects_advisory_nudge_and_reenters_turn() {
        use crate::stall_detector::StallCategory;
        // Turn 1: a confident-sounding false completion. Turn 2 (post-nudge):
        // the model actually finishes.
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([
                response_text_completed("All done, tests pass."),
                response_text_completed("Here is the real result."),
            ]))
            .into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let client = Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek("test"),
        ));
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let (sink, mut rx) = crate::events::ChannelSink::new();
        let mut agent = ModelAgent::new(client, "model", "system", "prompt", vec![])
            .with_events(Arc::new(sink))
            .with_stall_classifier(Arc::new(ScriptedStallClassifier {
                verdict: stall_verdict(StallCategory::StalledFalseCompletion, 0.9),
                calls: calls.clone(),
            }));

        let decision = agent.think(0, &[]).await.unwrap();
        // Re-entry produced the second answer, not the flagged first one.
        let (message, items) = complete_items(decision);
        assert_eq!(message.content, "Here is the real result.");
        assert!(matches!(
            &items[0],
            ResponseOutputItem::Message { role, content }
                if role == "assistant" && content == "Here is the real result."
        ));
        // Classifier consulted once; both model turns consumed.
        assert_eq!(calls.load(std::sync::atomic::Ordering::Acquire), 1);
        assert!(transport.attempts.lock().unwrap().is_empty());
        // The advisory nudge landed in the conversation as a user message.
        assert!(agent
            .conversation()
            .iter()
            .any(|m| m.role == Role::User && m.content.contains("Stall detector flagged")));
        // A StallNudgeInjected event was emitted.
        let events: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
        assert!(events.iter().any(|e| matches!(
            e,
            RuntimeEvent::StallNudgeInjected {
                category,
                ..
            } if category == "stalled_false_completion"
        )));
    }

    #[tokio::test]
    async fn not_stalled_verdict_completes_without_nudge() {
        use crate::stall_detector::StallCategory;
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([response_text_completed("Genuinely done.")]))
                .into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let client = Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek("test"),
        ));
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut agent = ModelAgent::new(client, "model", "system", "prompt", vec![])
            .with_stall_classifier(Arc::new(ScriptedStallClassifier {
                verdict: stall_verdict(StallCategory::NotStalledComplete, 0.95),
                calls: calls.clone(),
            }));
        let decision = agent.think(0, &[]).await.unwrap();
        let _ = complete_items(decision);
        // Classifier ran once; no re-entry, no nudge.
        assert_eq!(calls.load(std::sync::atomic::Ordering::Acquire), 1);
        assert_eq!(agent.conversation().len(), 3);
    }

    #[tokio::test]
    async fn stall_nudge_cap_prevents_infinite_reentry() {
        use crate::stall_detector::StallCategory;
        // Classifier ALWAYS says stalled. With MAX_STALL_NUDGES_PER_RUN=1 the
        // run must still terminate: one nudge, one re-entry, then the second
        // answer passes through (budget pre-check skips the classifier).
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([
                response_text_completed("done 1"),
                response_text_completed("done 2"),
            ]))
            .into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let client = Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek("test"),
        ));
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut agent = ModelAgent::new(client, "model", "system", "prompt", vec![])
            .with_stall_classifier(Arc::new(ScriptedStallClassifier {
                verdict: stall_verdict(StallCategory::StalledNarration, 0.99),
                calls: calls.clone(),
            }));
        let decision = agent.think(0, &[]).await.unwrap();
        let (message, _) = complete_items(decision);
        assert_eq!(message.content, "done 2");
        // Classifier consulted exactly once (second final answer is capped out,
        // proving no runaway loop). Both attempts consumed, no more requested.
        assert_eq!(calls.load(std::sync::atomic::Ordering::Acquire), 1);
        assert!(transport.attempts.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn stall_classifier_failure_completes_normally() {
        // A classifier that always fails open (returns None) must never block
        // or alter the final answer.
        struct FailOpenClassifier;
        #[async_trait]
        impl crate::stall_detector::StallClassifier for FailOpenClassifier {
            async fn classify(
                &self,
                _transcript: &str,
            ) -> Option<crate::stall_detector::StallVerdict> {
                None
            }
        }
        let events = response_text_completed("All done.");
        let mut agent = ModelAgent::new(client(events), "model", "system", "prompt", vec![])
            .with_stall_classifier(Arc::new(FailOpenClassifier));
        let decision = agent.think(0, &[]).await.unwrap();
        let (message, _) = complete_items(decision);
        assert_eq!(message.content, "All done.");
        assert_eq!(agent.conversation().len(), 3);
    }

    #[tokio::test]
    async fn retries_empty_200_stream_without_recording_failed_turn() {
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([
                vec![response_text_delta("")],
                response_text_completed("recovered"),
            ]))
            .into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let client = Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek("test"),
        ));
        let mut agent =
            ModelAgent::new(client, "model", "system", "prompt", vec![]).with_max_model_attempts(2);

        let decision = agent.think(0, &[]).await.unwrap();
        let _ = complete_items(decision);
        assert_eq!(agent.conversation().len(), 3);
        assert!(transport.attempts.lock().unwrap().len() <= 1);
    }

    #[tokio::test]
    async fn retry_resets_visible_deltas_from_failed_attempt() {
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([
                vec![response_text_delta("partial"), "__ERROR_EOF__".to_string()],
                response_text_completed("final"),
            ]))
            .into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let client = Arc::new(ModelClient::new(transport, ModelConfig::deepseek("test")));
        let (sink, mut rx) = crate::events::ChannelSink::new();
        let mut agent = ModelAgent::new(client, "model", "system", "prompt", vec![])
            .with_events(Arc::new(sink))
            .with_max_model_attempts(2);

        let decision = agent.think(0, &[]).await.unwrap();
        let _ = complete_items(decision);
        let events: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok()).collect();
        assert!(events.iter().any(|event| matches!(
            event,
            RuntimeEvent::ModelAttemptReset {
                step: 0,
                attempt: 1,
                ..
            }
        )));
    }

    #[tokio::test]
    async fn context_overflow_is_not_blindly_retried() {
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([
                vec!["__ERROR_CONTEXT__".to_string()],
                response_text_completed("must not run"),
            ]))
            .into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let client = Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek("test"),
        ));
        let mut agent = ModelAgent::new(client, "primary", "system", "prompt", vec![]);

        let error = agent.think(0, &[]).await.unwrap_err();

        assert_eq!(
            classify_model_error(&error),
            ModelFailureKind::ContextOverflow
        );
        assert_eq!(transport.requests.lock().unwrap().len(), 1);
        assert_eq!(transport.attempts.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn audit_streamed_overflow_recovers_from_provider_code_without_message_keywords() {
        let mut unrecovered = Vec::new();
        for (label, message) in [
            ("keyword-control", "maximum context window exceeded"),
            ("code-only", "输入超出限制，请缩短内容"),
        ] {
            // Classification already understands this code independently of the
            // display message. Feed the actual SSE event through ModelClient,
            // rather than the transport's __ERROR_CONTEXT__ shortcut.
            assert_eq!(
                classify_model_error(&CoreError::provider(
                    None,
                    Some("context_length_exceeded".into()),
                    message,
                )),
                ModelFailureKind::ContextOverflow
            );
            let transport = Arc::new(AttemptTransport {
                attempts: Mutex::new(VecDeque::from([
                    vec![serde_json::json!({
                        "type": "response.failed",
                        "sequence_number": 1,
                        "response": {"id":"fixture-response","object":"response","created_at":1,"model":"deepseek-flash","output":[],
                            "status": "failed",
                            "error": {"code": "context_length_exceeded", "message": message}
                        }
                    })
                    .to_string()],
                    response_text_completed("after compact"),
                ])).into(),
                requests: Mutex::new(Vec::new()).into(),
            });
            let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let client = Arc::new(ModelClient::new(
                transport.clone(),
                ModelConfig::deepseek("test"),
            ));
            let history = (0..12)
                .map(|index| {
                    if index % 2 == 0 {
                        Message::user(format!("old user {index}"))
                    } else {
                        Message::assistant(format!("old assistant {index}"))
                    }
                })
                .collect();
            let mut agent = ModelAgent::new(client, "model", "system", "current", vec![])
                .with_history(history)
                .with_reactive_compactor(Arc::new(StaticReactiveCompactor {
                    calls: calls.clone(),
                }));
            let original = agent.conversation().to_vec();
            let result = agent.think(0, &[]).await;
            let compactions = calls.load(std::sync::atomic::Ordering::Acquire);
            let requests = transport.requests.lock().unwrap();
            eprintln!(
                "case={label}, requests={}, compactions={compactions}, error={:?}",
                requests.len(),
                result
                    .as_ref()
                    .err()
                    .map(|error| (classify_model_error(error), error))
            );
            match result {
                Ok(decision) => {
                    let (answer, _) = complete_items(decision);
                    assert_eq!(answer.content, "after compact");
                    assert_eq!(compactions, 1);
                    assert_eq!(requests.len(), 2);
                    assert!(requests[0]["input"].as_array().unwrap().len() > 3);
                    assert_eq!(requests[1]["input"].as_array().unwrap().len(), 2);
                }
                Err(_) => {
                    assert_eq!(agent.conversation(), original);
                    unrecovered.push(label);
                }
            }
        }
        assert!(
            unrecovered.is_empty(),
            "streamed overflow lost its recovery classification: {unrecovered:?}"
        );
    }

    #[tokio::test]
    async fn context_overflow_compacts_once_then_retries_clean_request() {
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([
                vec!["__ERROR_CONTEXT__".to_string()],
                response_text_completed("after compact"),
            ]))
            .into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let client = Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek("test"),
        ));
        let history = (0..12)
            .map(|index| {
                if index % 2 == 0 {
                    Message::user(format!("old user {index}"))
                } else {
                    Message::assistant(format!("old assistant {index}"))
                }
            })
            .collect();
        let mut agent = ModelAgent::new(client, "model", "system", "current", vec![])
            .with_history(history)
            .with_reactive_compactor(Arc::new(StaticReactiveCompactor {
                calls: calls.clone(),
            }));

        let decision = agent.think(0, &[]).await.unwrap();

        let _ = complete_items(decision);
        assert_eq!(calls.load(std::sync::atomic::Ordering::Acquire), 1);
        let requests = transport.requests.lock().unwrap();
        assert!(requests[0]["input"].as_array().unwrap().len() > 3);
        assert_eq!(requests[1]["input"].as_array().unwrap().len(), 2);

        // The summarizing call is spend the sampling loop never reports. It has
        // to reach the host, but not by inflating the turn's own numbers.
        let side = agent.side_usage().expect("the compaction call is billed");
        assert_eq!(side.prompt_tokens, 900);
        assert_eq!(side.completion_tokens, 60);
        assert_eq!(side.prompt_cache_hit_tokens, 700);
        assert_eq!(
            agent
                .cumulative_usage()
                .map_or(0, |usage| usage.prompt_tokens),
            0,
            "run usage must not absorb the compaction call"
        );
    }

    /// A completed answer that carries provider usage, as every real step does.
    fn response_text_completed_with_usage(
        text: &str,
        input: u32,
        output: u32,
        cached: u32,
    ) -> Vec<String> {
        vec![
            response_text_delta(text),
            serde_json::json!({
                "type": "response.completed",
                "response": {"id":"fixture-response","object":"response","created_at":1,"model":"deepseek-flash","output":[],
                    "status": "completed",
                    "usage": {
                        "input_tokens": input,
                        "input_tokens_details": {"cached_tokens": cached},
                        "output_tokens": output,
                        "total_tokens": input + output
                    }
                }
            })
            .to_string(),
        ]
    }

    #[tokio::test]
    async fn sampled_steps_bill_every_prompt_and_gauge_the_latest_one() {
        // Three steps of one run. Each step resends the whole conversation, so
        // the provider reports a fresh input total every time: the ledger must
        // see 1000 + 1200 + 1500, while the context gauge stays at 1500.
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([
                response_text_completed_with_usage("one", 1_000, 20, 800),
                response_text_completed_with_usage("two", 1_200, 30, 1_000),
                response_text_completed_with_usage("three", 1_500, 40, 1_200),
            ]))
            .into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let client = Arc::new(ModelClient::new(transport, ModelConfig::deepseek("test")));
        let mut agent = ModelAgent::new(client, "model", "system", "current", vec![]);

        for step in 0..3 {
            let decision = agent.think(step, &[]).await.unwrap();
            let _ = complete_items(decision);
        }

        let usage = agent.cumulative_usage().expect("three answered calls");
        assert_eq!(
            usage.billed_prompt_tokens, 3_700,
            "the run paid for every prompt, not just the last one"
        );
        assert_eq!(
            usage.prompt_tokens, 1_500,
            "the gauge stays the latest request's context size"
        );
        assert_eq!(usage.billed_cache_hit_tokens, 3_000);
        assert_eq!(usage.prompt_cache_hit_tokens, 1_200);
        assert_eq!(usage.completion_tokens, 90);
        let routes = agent.model_usage();
        assert_eq!(routes.len(), 1);
        assert_eq!(routes[0].model_id, "model");
        assert_eq!(routes[0].usage, usage);
        assert!(routes[0].usage_complete);
    }

    fn chat_usage_chunk(input: u32, output: u32) -> String {
        serde_json::json!({
            "choices": [],
            "usage": {"prompt_tokens":input,"completion_tokens":output,
                "total_tokens":input+output,"prompt_cache_hit_tokens":input/2,
                "prompt_cache_miss_tokens":input-input/2}
        })
        .to_string()
    }

    #[derive(Default)]
    struct RecordedCallUsage(Mutex<Vec<CallUsageReport>>);

    impl CallUsageSink for RecordedCallUsage {
        fn record(&self, report: CallUsageReport) {
            self.0.lock().unwrap().push(report);
        }
    }

    #[tokio::test]
    async fn route_usage_keeps_latest_failed_chat_attempt_before_retry() {
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([
                vec![
                    chat_usage_chunk(100, 10),
                    chat_usage_chunk(1000, 100),
                    "__ERROR_503__".into(),
                ],
                vec![
                    serde_json::json!({"choices":[{"index":0,"delta":{"content":"done"},
                    "finish_reason":"stop"}]})
                    .to_string(),
                    chat_usage_chunk(2000, 200),
                    "[DONE]".into(),
                ],
            ]))
            .into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let client = Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek_chat("test"),
        ));
        let booked = Arc::new(RecordedCallUsage::default());
        let mut agent = ModelAgent::new(client, "primary", "sys", "prompt", vec![])
            .with_call_usage_sink(booked.clone());
        agent.think(0, &[]).await.unwrap();
        let routes = agent.model_usage();
        assert_eq!(routes.len(), 1);
        assert_eq!(routes[0].model_id, "primary");
        assert_eq!(routes[0].usage.billed_prompt_tokens, 3000);
        let calls = booked.0.lock().unwrap();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].usage.unwrap().prompt_tokens, 1000);
        assert_eq!(calls[1].usage.unwrap().prompt_tokens, 2000);
        assert_eq!(agent.cumulative_usage().unwrap().billed_prompt_tokens, 3000);
        assert_eq!(agent.cumulative_usage().unwrap().completion_tokens, 300);
        assert_eq!(agent.take_pending_raw_usage().len(), 2);
        assert_eq!(transport.requests.lock().unwrap().len(), 2);
    }

    fn failed_response_with_usage(usage: Option<serde_json::Value>, code: &str) -> String {
        let mut response = serde_json::json!({"id":"fixture-response","object":"response","created_at":1,"model":"deepseek-flash","output":[],"status":"failed",
            "error":{"code":code,"message":"controlled failure"}});
        if let Some(usage) = usage {
            response["usage"] = usage;
        }
        serde_json::json!({"type":"response.failed","response":response}).to_string()
    }

    #[tokio::test]
    async fn failed_responses_usage_reaches_runtime_without_changing_failure() {
        let raw = serde_json::json!({"input_tokens":9,"output_tokens":2,"total_tokens":11,
            "input_tokens_details":{"cached_tokens":4},
            "output_tokens_details":{"reasoning_tokens":1},"unknown":"provider-text-canary"});
        for sample in [Some(raw.clone()), None, Some(serde_json::Value::Null)] {
            let measured = sample.as_ref().is_some_and(|value| !value.is_null());
            let (sink, mut rx) = crate::events::ChannelSink::new();
            let mut agent = ModelAgent::new(
                client(vec![failed_response_with_usage(sample, "audit_failed")]),
                "primary",
                "sys",
                "prompt",
                vec![],
            )
            .with_events(Arc::new(sink))
            .with_max_model_attempts(1);
            let error = agent.think(0, &[]).await.unwrap_err();
            assert!(matches!(error, CoreError::Provider { code, .. }
                if code.as_deref() == Some("audit_failed")));
            let routes = agent.model_usage();
            assert_eq!(routes.len(), usize::from(measured));
            let raw_usage = agent.take_pending_raw_usage();
            assert_eq!(raw_usage.len(), usize::from(measured));
            let events: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok())
                .filter(|event| matches!(event, RuntimeEvent::Usage { .. }))
                .collect();
            assert_eq!(events.len(), usize::from(measured));
            if measured {
                assert_eq!(routes[0].model_id, "primary");
                assert!(routes[0].usage_complete);
                let total = agent.cumulative_usage().unwrap();
                assert_eq!(total, routes[0].usage);
                assert_eq!(total.billed_prompt_tokens, 9);
                assert_eq!(total.completion_tokens, 2);
                assert_eq!(total.reasoning_tokens, 1);
                assert_eq!(total.prompt_cache_hit_tokens, 4);
                assert_eq!(
                    raw_usage[0],
                    deepagent_models::usage::sanitized_provider_usage(&raw)
                );
                assert!(matches!(&events[0], RuntimeEvent::Usage {
                    prompt_tokens:9, completion_tokens:2, reasoning_tokens:1,
                    prompt_cache_hit_tokens:4, raw_responses_usage:Some(value), ..
                } if value == &raw_usage[0]));
            }
        }
    }

    #[tokio::test]
    async fn failed_responses_usage_stays_on_its_attempt_when_retrying() {
        let raw = serde_json::json!({"input_tokens":9,"output_tokens":2,"total_tokens":11,
            "input_tokens_details":{"cached_tokens":4},
            "output_tokens_details":{"reasoning_tokens":1}});
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([
                vec![failed_response_with_usage(Some(raw), "connection_error")],
                response_text_completed_with_usage("done", 100, 10, 80),
            ]))
            .into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let client = Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek("test"),
        ));
        let booked = Arc::new(RecordedCallUsage::default());
        let mut agent = ModelAgent::new(client, "primary", "sys", "prompt", vec![])
            .with_call_usage_sink(booked.clone());
        agent.think(0, &[]).await.unwrap();
        let routes = agent.model_usage();
        assert_eq!(routes.len(), 1);
        assert_eq!(routes[0].model_id, "primary");
        assert_eq!(routes[0].usage.billed_prompt_tokens, 109);
        let calls = booked.0.lock().unwrap();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].usage.unwrap().prompt_tokens, 9);
        assert_eq!(calls[1].usage.unwrap().prompt_tokens, 100);
        assert_eq!(agent.cumulative_usage().unwrap().billed_prompt_tokens, 109);
        assert_eq!(agent.cumulative_usage().unwrap().completion_tokens, 12);
        assert_eq!(agent.take_pending_raw_usage().len(), 2);
        let requests = transport.requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0]["model"], "primary");
        assert_eq!(requests[1]["model"], "primary");
    }

    struct UsageThenWait {
        ready: Arc<tokio::sync::Notify>,
    }

    #[async_trait]
    impl HttpTransport for UsageThenWait {
        fn sdk_runtime(&self) -> Result<deepagent_models::sdk::SdkRuntime> {
            use futures::StreamExt;
            crate::test_sdk::routed_response(
                |_| {
                    let events = crate::test_sequence::numbered(vec![chat_usage_chunk(1000, 100)]);
                    let data = format!("data: {}\n\n", events[0]);
                    let body = reqwest_sdk::Body::wrap_stream(
                        futures::stream::once(async move { Ok::<_, std::io::Error>(data) })
                            .chain(futures::stream::pending()),
                    );
                    http::Response::builder()
                        .header("content-type", "text/event-stream")
                        .body(body)
                        .unwrap()
                        .into()
                },
                |_| {},
                Default::default(),
            )
        }

        async fn stream(&self, _: TransportRequest, _: &mut dyn EventSink) -> Result<()> {
            panic!("usage fixture must use the SDK HTTP executor")
        }
    }

    impl RuntimeEventSink for UsageThenWait {
        fn emit(&self, event: RuntimeEvent) {
            // Chat projects usage before this diagnostic event. Waiting for Usage
            // would deadlock: that event is only emitted when the attempt settles.
            if matches!(event, RuntimeEvent::ResponsesStreamEvent { ref event_type, .. }
                if event_type == "chat.completion.chunk")
            {
                self.ready.notify_one();
            }
        }
    }

    #[tokio::test]
    async fn route_usage_survives_cancelled_and_dropped_think_futures() {
        for drop_future in [false, true] {
            let ready = Arc::new(tokio::sync::Notify::new());
            let transport = Arc::new(UsageThenWait {
                ready: ready.clone(),
            });
            let client = Arc::new(ModelClient::new(
                transport.clone(),
                ModelConfig::deepseek_chat("test"),
            ));
            let mut agent =
                ModelAgent::new(client, "primary", "sys", "prompt", vec![]).with_events(transport);
            let cancel = Arc::new(AtomicBool::new(false));
            tokio::time::timeout(std::time::Duration::from_secs(2), async {
                let mut future = Box::pin(agent.think_cancelled(0, &[], Some(cancel.clone())));
                tokio::select! {
                    _ = ready.notified() => {},
                    result = &mut future => panic!("stream ended before cancellation: {result:?}"),
                }
                if !drop_future {
                    cancel.store(true, std::sync::atomic::Ordering::Release);
                    assert!(future.await.is_err());
                }
                // Otherwise drop the future exactly as the kernel's select does.
            })
            .await
            .unwrap();
            let routes = agent.model_usage();
            assert_eq!(routes.len(), 1);
            assert_eq!(routes[0].model_id, "primary");
            assert_eq!(routes[0].usage.billed_prompt_tokens, 1000);
            assert_eq!(routes[0].usage.completion_tokens, 100);
            assert!(routes[0].usage_complete);
            assert_eq!(agent.cumulative_usage().unwrap(), routes[0].usage);
            assert_eq!(agent.take_pending_raw_usage().len(), 1);
        }
    }

    #[tokio::test]
    async fn route_usage_preserves_paid_truncation_before_retry() {
        let mut truncated = response_text_completed_with_usage("partial", 1000, 20, 800);
        let terminal = truncated.last_mut().unwrap();
        let mut event: serde_json::Value = serde_json::from_str(terminal).unwrap();
        event["type"] = serde_json::json!("response.incomplete");
        event["response"]["status"] = serde_json::json!("incomplete");
        event["response"]["incomplete_details"] = serde_json::json!({"reason":"max_output_tokens"});
        *terminal = event.to_string();
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([
                truncated,
                vec!["__ERROR_503__".into()],
                response_text_completed_with_usage("done", 2000, 40, 1600),
            ]))
            .into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let client = Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek("test"),
        ));
        let booked = Arc::new(RecordedCallUsage::default());
        let mut agent = ModelAgent::new(client, "primary", "sys", "prompt", vec![])
            .with_call_usage_sink(booked.clone());
        agent.think(0, &[]).await.unwrap();
        let routes = agent.model_usage();
        assert_eq!(routes.len(), 1);
        assert_eq!(routes[0].model_id, "primary");
        assert_eq!(routes[0].usage.billed_prompt_tokens, 3000);
        let calls = booked.0.lock().unwrap();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].usage.unwrap().prompt_tokens, 1000);
        assert_eq!(calls[1].usage.unwrap().prompt_tokens, 2000);
        assert_eq!(agent.cumulative_usage().unwrap().completion_tokens, 60);
        assert_eq!(transport.requests.lock().unwrap().len(), 3);
    }

    /// A snapshot whose assembly estimate is `estimated` inside `window`.
    fn snapshot_estimating(
        estimated: usize,
        window: usize,
    ) -> deepagent_context::ContextUsageSnapshot {
        let capability = deepagent_models::ModelCapability {
            metering: Default::default(),
            input_modalities: None,
            effort: None,
            thinking: None,
            model_id: "test".into(),
            context_window: window,
            effective_context_window: None,
            max_output_tokens: 8_192,
            supports_tools: true,
            supports_thinking: true,
            supports_json_output: true,
            inline_thinking_tags: false,
            tool_protocol: None,
            capability_source: deepagent_models::CapabilitySource::BundledOfficialSnapshot,
            fallback_reason: None,
        };
        let policy = deepagent_context::ContextPolicy::for_capability(
            &capability,
            deepagent_models::ReasoningEffort::None,
        );
        let pack = deepagent_context::ContextPack::new(vec![deepagent_context::ContextBlock {
            kind: deepagent_context::ContextBlockKind::ToolSchemas,
            source: "visible_tool_schemas".into(),
            priority: 1,
            cache_scope: deepagent_context::CacheScope::StablePrefix,
            estimated_tokens: estimated,
            content: String::new(),
        }]);
        deepagent_context::ContextUsageSnapshot::from_pack(&policy, &pack, false)
    }

    #[tokio::test]
    async fn answered_request_republishes_the_snapshot_with_the_providers_numbers() {
        // The occupancy panel must not be recomputed by whoever renders it: the
        // run publishes the estimate once and re-publishes it with the
        // provider's measurement of the request it actually sent.
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([response_text_completed_with_usage(
                "done", 51_200, 40, 50_000,
            )]))
            .into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let client = Arc::new(ModelClient::new(transport, ModelConfig::deepseek("test")));
        let (sink, mut rx) = crate::events::ChannelSink::new();
        let mut agent = ModelAgent::new(client, "model", "system", "current", vec![])
            .with_events(Arc::new(sink))
            .with_context_snapshot(snapshot_estimating(46_000, 1_000_000));

        let decision = agent.think(0, &[]).await.unwrap();
        let _ = complete_items(decision);

        let snapshots: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok())
            .filter_map(|event| match event {
                RuntimeEvent::ContextUsage { snapshot } => Some(snapshot),
                _ => None,
            })
            .collect();
        assert!(
            snapshots.len() >= 2,
            "request and appended output both publish projections"
        );
        let snapshot = snapshots.last().unwrap();
        assert_eq!(snapshot.measured_prompt_tokens, Some(51_200));
        assert_eq!(snapshot.last_request_prompt_tokens, Some(51_200));
        assert!(
            snapshot.occupancy_tokens() > 51_200,
            "assistant output increases next-request occupancy"
        );
        assert_eq!(
            snapshot
                .blocks
                .iter()
                .map(|block| block.tokens)
                .sum::<usize>(),
            snapshot.occupancy_tokens()
        );
        assert_eq!(snapshot.cache_hit_tokens, 50_000);
        assert!(snapshot.cache_hit_ratio.is_some());
        assert!(snapshot.used_ratio > 0.0);
    }

    #[tokio::test]
    async fn context_projection_tracks_retained_history_output_and_tool_result_on_wire() {
        let arguments = serde_json::json!({"query": "q".repeat(1_200)}).to_string();
        let mut call_events = response_function_call_done("meter-call", "lookup", &arguments);
        let terminal = call_events.last_mut().unwrap();
        let mut event: serde_json::Value = serde_json::from_str(terminal).unwrap();
        event["response"]["usage"] = serde_json::json!({
            "input_tokens":10_000,"output_tokens":350,"total_tokens":10_350,
            "input_tokens_details":{"cached_tokens":8_000}
        });
        *terminal = event.to_string();
        let answer = "a".repeat(2_000);
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([
                call_events,
                response_text_completed_with_usage(&answer, 12_000, 500, 9_000),
            ]))
            .into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let client = Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek("test"),
        ));
        let history = vec![
            ResponseInputItem::Message {
                role: "user".into(),
                content: "retained question ".repeat(1_000),
            },
            ResponseInputItem::Message {
                role: "assistant".into(),
                content: "retained answer ".repeat(1_000),
            },
        ];
        let schemas = vec![ToolSchema::function(
            "lookup",
            "Lookup a value",
            serde_json::json!({"type":"object","properties":{"query":{"type":"string"}}}),
        )];
        let (sink, mut rx) = crate::events::ChannelSink::new();
        let mut agent = ModelAgent::new(client, "model", "system", "current", schemas)
            .with_response_history(history.clone())
            .with_events(Arc::new(sink))
            .with_context_snapshot(snapshot_estimating(1, 1_000_000));

        assert!(matches!(
            agent.think(0, &[]).await.unwrap(),
            AgentDecision::CallTool(_)
        ));
        let first_snapshots: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok())
            .filter_map(|event| match event {
                RuntimeEvent::ContextUsage { snapshot } => Some(snapshot),
                _ => None,
            })
            .collect();
        let initial = first_snapshots
            .iter()
            .find(|snapshot| snapshot.last_request_prompt_tokens.is_none())
            .unwrap();
        assert!(
            initial.occupancy_tokens() > 8_000,
            "retained history is counted"
        );
        let after_call = first_snapshots.last().unwrap();
        assert_eq!(after_call.last_request_prompt_tokens, Some(10_000));
        assert_eq!(
            after_call.occupancy_tokens(),
            10_000,
            "pending tool call must not trigger speculative next-request pricing before dispatch"
        );

        let result = "tool data ".repeat(800);
        let observation = Observation::new("lookup", true, serde_json::json!({"data": result}))
            .with_call_id(Some("meter-call".into()));
        let _ = complete_items(agent.think(1, &[observation]).await.unwrap());
        let second_snapshots: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok())
            .filter_map(|event| match event {
                RuntimeEvent::ContextUsage { snapshot } => Some(snapshot),
                _ => None,
            })
            .collect();
        // The next sampled request projects the call and result together:
        // ~300 tokens for arguments and ~2,000 for the accompanying result.
        assert!(
            second_snapshots.iter().any(|snapshot| {
                snapshot.last_request_prompt_tokens == Some(10_000)
                    && snapshot.occupancy_tokens() >= after_call.occupancy_tokens() + 2_200
            }),
            "paired tool call and result are projected before the next provider measurement"
        );
        let final_snapshot = second_snapshots.last().unwrap();
        assert_eq!(final_snapshot.last_request_prompt_tokens, Some(12_000));
        assert!(final_snapshot.occupancy_tokens() >= 12_500);
        for snapshot in first_snapshots.iter().chain(&second_snapshots) {
            assert_eq!(
                snapshot
                    .blocks
                    .iter()
                    .map(|block| block.tokens)
                    .sum::<usize>(),
                snapshot.occupancy_tokens()
            );
        }
        assert_eq!(
            agent.cumulative_usage().unwrap().billed_prompt_tokens,
            22_000
        );

        let requests = transport.requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        let sent: Vec<ResponseInputItem> =
            serde_json::from_value(requests[1]["input"].clone()).unwrap();
        assert_eq!(&sent[..history.len()], history.as_slice());
        assert!(sent.iter().any(|item| matches!(item,
            ResponseInputItem::FunctionCall { call_id, name, arguments: sent_args }
                if call_id == "meter-call" && name == "lookup" && sent_args == &arguments)));
        assert!(sent.iter().any(|item| matches!(item,
            ResponseInputItem::FunctionCallOutput { call_id, output }
                if call_id == "meter-call" && output.text().contains(&result))));
        eprintln!(
            "context wire audit: retained={} after_call={} final={} billed_prompt=22000",
            initial.occupancy_tokens(),
            after_call.occupancy_tokens(),
            final_snapshot.occupancy_tokens()
        );
    }

    #[tokio::test]
    async fn repeated_context_overflow_trips_compaction_circuit_breaker() {
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([
                vec!["__ERROR_CONTEXT__".to_string()],
                vec!["__ERROR_CONTEXT__".to_string()],
                response_text_completed("must not run"),
            ]))
            .into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let client = Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek("test"),
        ));
        let mut agent = ModelAgent::new(client, "model", "system", "current", vec![])
            .with_reactive_compactor(Arc::new(StaticReactiveCompactor {
                calls: calls.clone(),
            }));

        let error = agent.think(0, &[]).await.unwrap_err();

        assert_eq!(
            classify_model_error(&error),
            ModelFailureKind::ContextOverflow
        );
        assert_eq!(calls.load(std::sync::atomic::Ordering::Acquire), 1);
        assert_eq!(transport.requests.lock().unwrap().len(), 2);
        assert_eq!(transport.attempts.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn proactive_compaction_fires_before_request_when_threshold_crossed() {
        // A tiny threshold guarantees the pre-request estimate crosses it on
        // step 0, so proactive compaction runs before the (only) model call.
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([response_text_completed("done")])).into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let client = Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek("test"),
        ));
        let history = (0..12)
            .map(|index| {
                if index % 2 == 0 {
                    Message::user(format!("old user {index}"))
                } else {
                    Message::assistant(format!("old assistant {index}"))
                }
            })
            .collect();
        let mut agent = ModelAgent::new(client, "model", "system", "current", vec![])
            .with_history(history)
            .with_reactive_compactor(Arc::new(StaticReactiveCompactor {
                calls: calls.clone(),
            }))
            .with_proactive_compaction(1);

        let decision = agent.think(0, &[]).await.unwrap();

        let _ = complete_items(decision);
        // Compaction ran once, before the single model request.
        assert_eq!(calls.load(std::sync::atomic::Ordering::Acquire), 1);
        let requests = transport.requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        // The request used the compacted (3-message) window, not the full one.
        assert_eq!(requests[0]["input"].as_array().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn proactive_compaction_skipped_below_threshold() {
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([response_text_completed("done")])).into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let client = Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek("test"),
        ));
        let mut agent = ModelAgent::new(client, "model", "system", "current", vec![])
            .with_reactive_compactor(Arc::new(StaticReactiveCompactor {
                calls: calls.clone(),
            }))
            // Huge threshold: a short conversation never crosses it.
            .with_proactive_compaction(10_000_000);

        let _ = agent.think(0, &[]).await.unwrap();

        assert_eq!(calls.load(std::sync::atomic::Ordering::Acquire), 0);
        assert_eq!(transport.requests.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn audit_completed_agent_does_not_leave_prefire_running() {
        struct HeldPrefire {
            started: tokio::sync::Notify,
            release: tokio::sync::Notify,
            completed: tokio::sync::Notify,
        }

        #[async_trait]
        impl ReactiveContextCompactor for HeldPrefire {
            async fn compact(
                &self,
                _messages: &[Message],
                _trigger: CompactionTrigger,
            ) -> Result<Option<ReactiveCompaction>> {
                Ok(None)
            }

            async fn prefire_pass1_response_items(
                &self,
                _instructions: Option<&str>,
                _items: &[ResponseInputItem],
            ) -> Result<Option<PrefireNote>> {
                self.started.notify_one();
                self.release.notified().await;
                self.completed.notify_one();
                Ok(Some(PrefireNote {
                    note: "audit note".into(),
                    prefix_end: 1,
                    fingerprint: 0,
                    usage: deepagent_models::Usage {
                        prompt_tokens: 900,
                        completion_tokens: 60,
                        total_tokens: 960,
                        ..Default::default()
                    },
                }))
            }
        }

        let compactor = Arc::new(HeldPrefire {
            started: tokio::sync::Notify::new(),
            release: tokio::sync::Notify::new(),
            completed: tokio::sync::Notify::new(),
        });
        let mut agent = ModelAgent::new(
            client(response_text_completed("done")),
            "model",
            "system",
            "current task",
            vec![],
        )
        .with_reactive_compactor(compactor.clone())
        .with_proactive_compaction(1_000_000)
        .with_prefire(1);
        let _ = complete_items(agent.think(0, &[]).await.unwrap());
        tokio::time::timeout(
            std::time::Duration::from_secs(1),
            compactor.started.notified(),
        )
        .await
        .expect("production scheduling must have started the held prefire");
        let usage_at_end = agent.side_usage();
        drop(agent);
        compactor.release.notify_one();
        let continued_after_owner_end = tokio::time::timeout(
            std::time::Duration::from_millis(200),
            compactor.completed.notified(),
        )
        .await
        .is_ok();
        eprintln!(
            "audit prefire lifecycle: main_done=true, continued_after_owner_end={continued_after_owner_end}, side_usage_at_end={usage_at_end:?}"
        );
        assert!(
            !continued_after_owner_end,
            "dropping the completed agent must not detach its speculative model work"
        );
    }

    #[tokio::test]
    async fn finishing_agent_accounts_prefire_usage_before_side_usage_is_read() {
        struct ImmediatePrefire;

        #[async_trait]
        impl ReactiveContextCompactor for ImmediatePrefire {
            async fn compact(
                &self,
                _messages: &[Message],
                _trigger: CompactionTrigger,
            ) -> Result<Option<ReactiveCompaction>> {
                Ok(None)
            }

            async fn prefire_pass1_response_items(
                &self,
                _instructions: Option<&str>,
                _items: &[ResponseInputItem],
            ) -> Result<Option<PrefireNote>> {
                Ok(Some(PrefireNote {
                    note: "prefire note".into(),
                    prefix_end: 1,
                    fingerprint: 0,
                    usage: deepagent_models::Usage {
                        prompt_tokens: 900,
                        completion_tokens: 60,
                        total_tokens: 960,
                        ..Default::default()
                    },
                }))
            }
        }

        let mut agent = ModelAgent::new(
            client(response_text_completed("done")),
            "model",
            "system",
            "current task",
            vec![],
        )
        .with_reactive_compactor(Arc::new(ImmediatePrefire))
        .with_proactive_compaction(1_000_000)
        .with_prefire(1);
        let _ = complete_items(agent.think(0, &[]).await.unwrap());
        assert!(agent.prefire_handle.is_some());
        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            while !agent
                .prefire_handle
                .as_ref()
                .is_some_and(|handle| handle.is_finished())
            {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("immediate prefire should finish before finalization");

        agent.finish_background_tasks().await;

        let side = agent
            .side_usage()
            .expect("completed prefire usage must reach the side ledger");
        assert_eq!(side.billed_prompt_tokens, 900);
        assert_eq!(side.completion_tokens, 60);
        assert!(agent.prefire_handle.is_none());
    }

    #[tokio::test]
    async fn large_tool_schema_triggers_pressure_compaction() {
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let tools = vec![ToolSchema::function(
            "large_tool",
            "schema description ".repeat(2_000),
            serde_json::json!({"type":"object"}),
        )];
        let mut agent = ModelAgent::new(
            client(response_text_completed("done")),
            "model",
            "sys",
            "goal",
            tools,
        )
        .with_history(vec![Message::user("old"), Message::assistant("old answer")])
        .with_reactive_compactor(Arc::new(StaticReactiveCompactor {
            calls: calls.clone(),
        }))
        .with_proactive_compaction(3_000);
        agent.think(0, &[]).await.unwrap();
        assert_eq!(calls.load(std::sync::atomic::Ordering::Acquire), 1);
    }

    #[test]
    fn short_tool_results_are_not_replaced_with_a_larger_stub() {
        let mut agent = agent_with_stale_tool_result();
        for item in &mut agent.response_history.items {
            if let ResponseInputItem::FunctionCallOutput { output, .. } = item {
                *output = "ok".into();
            }
        }
        assert_eq!(
            agent
                .retire_stale_tool_results(60, "tool_result_prune", false)
                .unwrap(),
            0
        );
        assert!(agent
            .response_history
            .items
            .iter()
            .any(|item| matches!(item,
            ResponseInputItem::FunctionCallOutput { output, .. } if output == &"ok".into())));
    }

    #[test]
    fn snip_tool_tags_seeded_user_turns() {
        let history = vec![
            Message::user("first task"),
            Message::assistant("did first"),
            Message::user("second task"),
        ];
        let agent = ModelAgent::new(client(vec![]), "m", "system", "current goal", vec![])
            .with_history(history)
            .with_snip_tool("snip_history");
        let tagged: Vec<_> = agent
            .conversation()
            .iter()
            .filter(|m| m.content.contains("[id:u"))
            .collect();
        // Both seeded user turns plus the current goal user turn get tagged.
        assert_eq!(tagged.len(), 3);
    }

    #[test]
    fn runtime_feedback_does_not_consume_durable_user_tag_numbers() {
        let mut agent = ModelAgent::new(client(vec![]), "model", "sys", "goal", vec![])
            .with_snip_tool("snip_history");
        agent.push_message(Message::user(r#"{"status":"retry"}"#));
        assert!(!agent
            .conversation()
            .last()
            .unwrap()
            .content
            .contains("[id:u"));
        assert!(agent
            .conversation()
            .iter()
            .any(|message| message.content.contains("[id:u1]")));
    }

    #[tokio::test]
    async fn snip_from_output_removes_tagged_segment_and_frees_tokens() {
        // 12 messages so the protected tail (last 8) leaves an earlier zone.
        let history: Vec<Message> = (0..11)
            .map(|index| {
                if index % 2 == 0 {
                    Message::user(format!("user turn {index} with some payload"))
                } else {
                    Message::assistant(format!("assistant turn {index}"))
                }
            })
            .collect();
        let mut agent = ModelAgent::new(client(vec![]), "m", "system", "goal payload", vec![])
            .with_history(history)
            .with_snip_tool("snip_history");
        let before = agent.conversation().len();

        // Snip the first tagged user segment (u1).
        agent.apply_snip_from_output(&serde_json::json!({ "ids": ["u1"] }));

        let after = agent.conversation().len();
        assert!(after < before, "snip should remove at least one message");
        assert!(
            agent.snip_tokens_freed_unreflected > 0,
            "freed-token estimate should be recorded for the autocompact check"
        );
        // The system prefix and the current goal survive.
        assert_eq!(agent.conversation()[0].role, Role::System);
        assert!(agent
            .conversation()
            .iter()
            .any(|m| m.content.contains("goal payload")));
    }

    #[test]
    fn doom_loop_signature_is_order_stable_and_arg_sensitive() {
        let a = ToolInvocation::new("read_file", serde_json::json!({"path": "x"}));
        let b = ToolInvocation::new("grep", serde_json::json!({"q": "foo"}));
        // Same set, different order → same signature.
        assert_eq!(
            doom_loop_signature(&[a.clone(), b.clone()]),
            doom_loop_signature(&[b.clone(), a.clone()])
        );
        // Different arguments → different signature.
        let a2 = ToolInvocation::new("read_file", serde_json::json!({"path": "y"}));
        assert_ne!(doom_loop_signature(&[a]), doom_loop_signature(&[a2]));
    }

    #[test]
    fn doom_loop_nudge_fires_once_after_repeated_identical_calls() {
        let mut agent = ModelAgent::new(client(vec![]), "m", "system", "goal", vec![]);
        let sig = doom_loop_signature(&[ToolInvocation::new(
            "read_file",
            serde_json::json!({"path": "x"}),
        )]);
        for _ in 0..DOOM_LOOP_REPEAT_THRESHOLD {
            agent.recent_call_signatures.push_back(sig.clone());
        }
        let before = agent.conversation().len();
        agent.maybe_inject_doom_loop_nudge().unwrap();
        assert_eq!(
            agent.conversation().len(),
            before + 1,
            "a stall should inject exactly one nudge"
        );
        assert!(agent
            .conversation()
            .last()
            .unwrap()
            .content
            .contains("doom-loop"));
        // Same stall again → no re-nudge.
        agent.maybe_inject_doom_loop_nudge().unwrap();
        assert_eq!(agent.conversation().len(), before + 1);
    }

    #[test]
    fn doom_loop_nudge_skips_when_calls_differ() {
        let mut agent = ModelAgent::new(client(vec![]), "m", "system", "goal", vec![]);
        agent
            .recent_call_signatures
            .push_back("read_file:{}".to_string());
        agent
            .recent_call_signatures
            .push_back("grep:{}".to_string());
        agent
            .recent_call_signatures
            .push_back("read_file:{}".to_string());
        let before = agent.conversation().len();
        agent.maybe_inject_doom_loop_nudge().unwrap();
        assert_eq!(
            agent.conversation().len(),
            before,
            "varied calls are not a stall"
        );
    }

    #[tokio::test]
    async fn rate_limited_429_retries_and_recovers_within_budget() {
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([
                vec!["__ERROR_429__".to_string()],
                response_text_completed("after backoff"),
            ]))
            .into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let client = Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek("test"),
        ));
        let mut agent =
            ModelAgent::new(client, "model", "system", "prompt", vec![]).with_max_model_attempts(3);

        let decision = agent.think(0, &[]).await.unwrap();

        let _ = complete_items(decision);
        // Both attempts hit the SAME model (429 is retry, not fallback).
        let requests = transport.requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0]["model"], requests[1]["model"]);
    }

    #[tokio::test]
    async fn server_503_retries_then_fails_terminally_when_budget_exhausted() {
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([
                vec!["__ERROR_503__".to_string()],
                vec!["__ERROR_503__".to_string()],
                vec!["__ERROR_503__".to_string()],
            ]))
            .into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let client = Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek("test"),
        ));
        let mut agent =
            ModelAgent::new(client, "model", "system", "prompt", vec![]).with_max_model_attempts(3);

        let error = agent.think(0, &[]).await.unwrap_err();

        assert_eq!(classify_model_error(&error), ModelFailureKind::Server);
        // Exactly max_model_attempts requests were made, then a terminal error.
        assert_eq!(transport.requests.lock().unwrap().len(), 3);
    }

    #[tokio::test]
    async fn malformed_tool_call_arguments_do_not_panic_and_yield_a_decision() {
        // Model streams a tool call whose arguments are NOT valid JSON. The
        // agent must neither panic nor emit an unpaired tool_use: it may
        // surface the call (the pipeline's schema gate rejects it and pairs a
        // failure result) or degrade to a message — both are acceptable, a
        // crash is not.
        let events = response_function_call_done("bad", "read_file", "{not valid json");
        let mut agent = ModelAgent::new(client(events), "model", "system", "go", vec![]);

        let decision = agent.think(0, &[]).await.unwrap();

        match decision {
            AgentDecision::CallTool(invocation) => {
                assert_eq!(invocation.id.as_deref(), Some("bad"));
                // Raw arguments survive for the pipeline's schema gate to
                // reject deterministically (never executed).
            }
            AgentDecision::CallTools(invocations) => {
                assert_eq!(invocations.len(), 1);
            }
            AgentDecision::Complete(_)
            | AgentDecision::CompleteMessage(_)
            | AgentDecision::CompleteItems { .. } => {}
            other => panic!("unexpected decision for malformed arguments: {other:?}"),
        }
    }

    #[tokio::test]
    async fn overload_fails_without_retry_with_the_default_attempt_budget() {
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([
                vec!["__ERROR_OVERLOADED__".to_string()],
                response_text_completed("must not be reached"),
            ]))
            .into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let client = Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek("test"),
        ));
        let mut agent = ModelAgent::new(client, "primary", "system", "prompt", vec![]);

        let result = agent.think(0, &[]).await;

        assert!(result.is_err(), "overload must surface as an error");
        let models = transport
            .requests
            .lock()
            .unwrap()
            .iter()
            .map(|request| request["model"].as_str().unwrap().to_string())
            .collect::<Vec<_>>();
        assert_eq!(models, vec!["primary"]);
    }

    #[tokio::test]
    async fn responses_routes_reuse_the_persisted_session_key_across_user_turns() {
        use deepagent_core::id::SessionId;
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([
                response_text_completed("first"),
                response_text_completed("second"),
                response_text_completed("other session"),
                response_text_completed("native"),
            ]))
            .into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let mut config = ModelConfig::deepseek("test");
        config.base_url = "https://api.layso.ai/v1".into();
        let client = Arc::new(ModelClient::new(transport.clone(), config));
        let session = SessionId::new();
        let other = SessionId::new();
        for (id, prompt) in [(session, "first"), (session, "second"), (other, "other")] {
            let mut agent = ModelAgent::new(client.clone(), "primary", "stable", prompt, vec![])
                .with_cache_session(id);
            agent.think(0, &[]).await.unwrap();
        }
        let native = Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek("test"),
        ));
        ModelAgent::new(native, "primary", "stable", "native", vec![])
            .with_cache_session(session)
            .think(0, &[])
            .await
            .unwrap();
        let requests = transport.requests.lock().unwrap();
        assert_eq!(requests[0]["prompt_cache_key"], session.to_string());
        assert_eq!(
            requests[1]["prompt_cache_key"],
            requests[0]["prompt_cache_key"]
        );
        assert_eq!(requests[2]["prompt_cache_key"], other.to_string());
        // The explicit session key is protocol configuration, independent of host name.
        assert_eq!(requests[3]["prompt_cache_key"], session.to_string());
    }

    #[tokio::test]
    async fn h168_retry_preserves_ordered_snapshot_and_stable_rules() {
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([
                vec!["__ERROR_503__".to_string()],
                response_text_completed("done"),
            ]))
            .into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let client = Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek("test"),
        ));
        let item = deepagent_core::runtime_snapshot::RuntimeSnapshot {
            version: 1,
            series: 1,
            revision: 2,
            stable_rules_sha256: "a".repeat(64),
            context: "current permissions".into(),
        }
        .to_item();
        let mut agent = ModelAgent::new(client, "primary", "stable rules", "question", vec![])
            .with_admitted_input_context(Some(item.clone()));
        agent.think(0, &[]).await.unwrap();
        let requests = transport.requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0]["instructions"], "stable rules");
        assert_eq!(requests[0]["instructions"], requests[1]["instructions"]);
        assert_eq!(requests[0]["input"], requests[1]["input"]);
        let items: Vec<ResponseInputItem> =
            serde_json::from_value(requests[1]["input"].clone()).unwrap();
        assert_eq!(items.last(), Some(&item));
    }

    #[tokio::test]
    async fn h166_responses_retry_preserves_explicit_sampling_without_model_rules() {
        for primary in ["deepseek-flash", "deepseek-v4-pro"] {
            let transport = Arc::new(AttemptTransport {
                attempts: Mutex::new(VecDeque::from([
                    vec!["__ERROR_503__".into()],
                    response_text_completed("done"),
                ]))
                .into(),
                requests: Mutex::new(Vec::new()).into(),
            });
            let client = Arc::new(ModelClient::new(
                transport.clone(),
                ModelConfig::deepseek("h166-placeholder").with_defaults(
                    deepagent_models::ResponseDefaults {
                        top_p: Some(0.96),
                        ..Default::default()
                    },
                ),
            ));
            let (sink, mut receiver) = crate::events::ChannelSink::new();
            let mut agent = ModelAgent::new(
                client,
                primary,
                "system",
                "offline",
                vec![ToolSchema::function(
                    "fixture",
                    "Not executed",
                    serde_json::json!({"type":"object"}),
                )],
            )
            .with_events(Arc::new(sink));
            agent.think(0, &[]).await.unwrap();
            let requests = transport.requests.lock().unwrap();
            assert_eq!(requests.len(), 2);
            let events: Vec<_> = std::iter::from_fn(|| receiver.try_recv().ok()).collect();
            let resolved: Vec<_> = events
                .iter()
                .filter_map(|event| match event {
                    RuntimeEvent::ModelSamplingResolved {
                        attempt,
                        model,
                        sampling,
                        ..
                    } => Some((*attempt, model.as_str(), sampling)),
                    _ => None,
                })
                .collect();
            assert_eq!(resolved.len(), requests.len());
            for (index, (attempt, model, sampling)) in resolved.iter().enumerate() {
                assert_eq!(*attempt, index + 1);
                assert_eq!(*model, primary);
                assert_eq!(sampling.wire_top_p, Some(0.96));
                assert_eq!(
                    sampling.top_p_source,
                    Some(deepagent_models::sampling::ParameterSource::ClientDefault)
                );
            }
            for request in requests.iter() {
                assert_eq!(request["model"], primary);
                assert_eq!(request["top_p"].as_f64().unwrap() as f32, 0.96_f32);
                assert!(request.get("sampling").is_none());
            }
            assert_eq!(
                events
                    .iter()
                    .filter(|event| matches!(event, RuntimeEvent::ModelRequestStarted { .. }))
                    .count(),
                1
            );
        }
    }

    #[tokio::test]
    async fn reasoning_effort_uses_sdk_protocol_fields_without_inferred_thinking_format() {
        let mut results = Vec::new();
        for wire_mode in protocol_fixture::MODES {
            for effort in [
                ReasoningEffort::None,
                ReasoningEffort::Low,
                ReasoningEffort::High,
                ReasoningEffort::Max,
            ] {
                let mut events = protocol_fixture::start(wire_mode);
                events.push(protocol_fixture::delta(wire_mode, "done", 0));
                events.extend(protocol_fixture::finish(wire_mode, "done", 1));
                let transport = Arc::new(AttemptTransport {
                    attempts: Mutex::new(VecDeque::from([events])).into(),
                    requests: Mutex::new(Vec::new()).into(),
                });
                let mut config =
                    ModelConfig::deepseek("audit-placeholder").with_wire_mode(wire_mode);
                config.defaults.max_output_tokens = Some(512);
                let (client, _http) = protocol_attempt_client(transport.clone(), config).await;
                let mut agent =
                    ModelAgent::new(client, "deepseek-flash", "system", "hello", vec![])
                        .with_reasoning_effort(effort);
                let outcome = agent.think(0, &[]).await;
                let requests = transport.requests.lock().unwrap();
                let last = requests.last();
                results.push(serde_json::json!({
                    "mode": format!("{wire_mode:?}"),
                    "selected_effort": effort.label(),
                    "completed": outcome.is_ok(),
                    "transport_calls": requests.len(),
                    "thinking": last.and_then(|body| body.get("thinking")),
                    "wire_effort": last.and_then(|body| {
                        body.get("reasoning_effort")
                            .or_else(|| body.get("reasoning"))
                            .or_else(|| body.get("output_config"))
                    }),
                    "error": outcome.err().map(|error| error.to_string()),
                }));
            }
        }
        eprintln!("thinking adapter audit: {}", serde_json::json!(results));
        assert!(
            results
                .iter()
                .filter(|case| case["mode"] == "Responses")
                .all(|case| case["completed"] == true),
            "all native protocol controls must complete"
        );
        assert!(
            results.iter().all(|case| case["completed"] == true),
            "every explicit effort must complete through its SDK"
        );
        for case in &results {
            if case["mode"] == "Responses" {
                assert_eq!(case["wire_effort"]["effort"], case["selected_effort"]);
            } else if case["mode"] == "Messages" {
                if case["selected_effort"] == "none" {
                    assert_eq!(case["thinking"], serde_json::json!({"type":"disabled"}));
                    assert!(case["wire_effort"].is_null());
                } else {
                    assert!(
                        case["thinking"].is_null(),
                        "adaptive requires explicit metadata"
                    );
                    assert_eq!(case["wire_effort"]["effort"], case["selected_effort"]);
                }
            } else {
                assert!(case["thinking"].is_null(), "SDK Chat uses reasoning_effort");
                assert_eq!(case["wire_effort"], case["selected_effort"]);
            }
        }
    }

    #[tokio::test]
    // Regression for H-18: the original audit fixture now runs by default so
    // the max-token recovery boundary cannot silently regress.
    async fn audit_output_limit_does_not_dispatch_unfinished_tool_calls() {
        let mut dispatched = Vec::new();
        for wire_mode in protocol_fixture::MODES {
            for arguments in ["", r#"{"value":"#] {
                let events = match wire_mode {
                    deepagent_models::WireMode::ChatCompletions => vec![
                        serde_json::json!({"choices":[{"index":0,"delta":{
                            "tool_calls":[{"index":0,"id":"truncated-call","type":"function",
                                "function":{"name":"audit_default","arguments":arguments}}]
                        },"finish_reason":null}]}).to_string(),
                        serde_json::json!({"choices":[{"index":0,"delta":{},"finish_reason":"length"}]}).to_string(),
                        "[DONE]".into(),
                    ],
                    deepagent_models::WireMode::Responses => vec![
                        // No item.done or arguments.done: the call never completed.
                        serde_json::json!({"type":"response.output_item.added","item":{
                            "type":"function_call","id":"truncated-item","call_id":"truncated-call",
                            "name":"audit_default","arguments":arguments
                        }}).to_string(),
                        response_incomplete(serde_json::json!([])),
                    ],
                    deepagent_models::WireMode::Messages => {
                        let mut events = vec![protocol_fixture::message_start()];
                        events.extend([
                            serde_json::json!({"type":"content_block_start","index":0,
                                "content_block":{"type":"tool_use","id":"truncated-call",
                                    "name":"audit_default","input":{}}}).to_string(),
                            serde_json::json!({"type":"content_block_delta","index":0,
                                "delta":{"type":"input_json_delta","partial_json":arguments}}).to_string(),
                            serde_json::json!({"type":"message_delta","delta":{
                                "stop_reason":"max_tokens","stop_sequence":null},"usage":{"output_tokens":512}}).to_string(),
                            serde_json::json!({"type":"message_stop"}).to_string(),
                        ]);
                        events
                    },
                };
                let mut success = protocol_fixture::start(wire_mode);
                success.push(protocol_fixture::delta(wire_mode, "recovered", 0));
                success.extend(protocol_fixture::finish(wire_mode, "recovered", 1));
                let transport = Arc::new(AttemptTransport {
                    attempts: Mutex::new(VecDeque::from([events.clone(), events, success])).into(),
                    requests: Mutex::new(Vec::new()).into(),
                });
                let mut config = ModelConfig::deepseek("audit-placeholder");
                config.wire_mode = wire_mode;
                config.defaults.max_output_tokens = Some(512);
                let (client, _http) = protocol_attempt_client(transport.clone(), config).await;
                let mut agent = ModelAgent::new(
                    client,
                    "deepseek-flash", "system", "inspect", vec![ToolSchema::function(
                        "audit_default", "Audit fixture only; no real side effects",
                        serde_json::json!({"type":"object","properties":{"value":{"type":"string"}}}),
                    )],
                ).with_max_model_attempts(4);
                let mut attempt = RecordingToolAttempt::default();
                let decision = agent
                    .think_streaming_cancelled(0, &[], None, Some(&mut attempt))
                    .await;
                let is_call = matches!(
                    decision,
                    Ok(AgentDecision::CallTool(_)) | Ok(AgentDecision::CallTools(_))
                );
                let native_calls = agent.response_history.items.iter().filter(|item| matches!(
                    item, ResponseInputItem::FunctionCall { call_id, .. } if call_id == "truncated-call"
                )).count();
                eprintln!("audit truncated tool: route={wire_mode:?}, raw={arguments:?}, requests={}, attempt_events={:?}, native_calls={native_calls}, decision={decision:?}",
                    transport.requests.lock().unwrap().len(), attempt.events);
                assert!(
                    matches!(&decision, Ok(AgentDecision::CompleteItems { message, .. }) if message.content == "recovered"),
                    "truncated tools must recover through the next complete attempt: {decision:?}"
                );
                assert_eq!(transport.requests.lock().unwrap().len(), 3);
                dispatched.push(is_call || native_calls > 0);
            }
        }
        // Only the recording attempt fixture ran; no tool/process/file action was executed.
        assert!(
            dispatched.iter().all(|value| !value),
            "unfinished calls entered the committed decision or native history: {dispatched:?}"
        );
    }

    #[tokio::test]
    async fn max_output_retries_same_turn_with_larger_limit_and_aborts_old_tools() {
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([
                response_function_call_incomplete("stale", "read_file", r#"{"path":"a.txt"}"#),
                response_text_completed("recovered"),
            ]))
            .into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let client = Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek("test"),
        ));
        let mut agent = ModelAgent::new(client, "model", "system", "prompt", vec![]);
        let mut tool_attempt = RecordingToolAttempt::default();

        let decision = agent
            .think_streaming_cancelled(0, &[], None, Some(&mut tool_attempt))
            .await
            .unwrap();

        let _ = complete_items(decision);
        let requests = transport.requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        // The synthetic unknown model has the resolver's 32k conservative cap.
        assert_eq!(requests[1]["max_output_tokens"], 32_000);
        assert_eq!(
            tool_attempt.events,
            vec![
                "begin:1",
                "prepare:stale:read_file",
                "abort:1",
                "begin:2",
                "commit:2",
            ]
        );
        assert_eq!(agent.conversation().len(), 3);
        assert_eq!(agent.conversation()[2].content, "recovered");
    }

    #[tokio::test]
    async fn max_tokens_truncation_injects_continue_prompt_and_resumes() {
        // Attempt 1: escalation (omitted default -> conservative 32k ceiling).
        // Attempt 2: still truncated at 32k with partial prose (no tools) ->
        // multi-turn continue: partial output + resume prompt are appended.
        // Attempt 3: completes normally.
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([
                response_text_incomplete("part one"),
                response_text_incomplete_with_usage(" part two", 11, 7, 3),
                response_text_completed(" done"),
            ]))
            .into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let client = Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek("test"),
        ));
        // Budget must exceed the number of stream attempts (3).
        let mut agent =
            ModelAgent::new(client, "model", "system", "prompt", vec![]).with_max_model_attempts(5);

        let decision = agent.think(0, &[]).await.unwrap();

        let _ = complete_items(decision);
        let requests = transport.requests.lock().unwrap();
        assert_eq!(requests.len(), 3, "escalate, then continue, then finish");
        // Second attempt escalated max_tokens; third carries the resume prompt.
        assert_eq!(requests[1]["max_output_tokens"], 32_000);
        let third = requests[2]["input"].as_array().unwrap();
        let last = third.last().unwrap();
        assert_eq!(last["role"], "user");
        assert!(last["content"]
            .as_str()
            .unwrap()
            .contains("Output token limit hit"));
        assert!(third.iter().any(|item| {
            item["type"] == "message"
                && item["role"] == "assistant"
                && item["content"]
                    .as_str()
                    .is_some_and(|text| text == " part two")
        }));
        // Partial output is preserved (not discarded) in the conversation.
        assert!(agent
            .conversation()
            .iter()
            .any(|m| m.content.contains("part two")));
        let raw_usage = agent.take_pending_raw_usage();
        assert_eq!(raw_usage.len(), 1);
        assert_eq!(raw_usage[0]["input_tokens"], 11);
        assert_eq!(raw_usage[0]["output_tokens_details"]["reasoning_tokens"], 3);
    }

    #[tokio::test]
    async fn max_tokens_recovery_gives_up_after_limit_and_surfaces_error() {
        // Escalation once, then MAX_OUTPUT_TOKENS_RECOVERY_LIMIT (3) continues,
        // all still truncated -> terminal max_tokens error (no infinite loop).
        let truncated = || response_text_incomplete("x");
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([
                truncated(),
                truncated(),
                truncated(),
                truncated(),
                truncated(),
            ]))
            .into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let client = Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek("test"),
        ));
        let mut agent = ModelAgent::new(client, "model", "system", "prompt", vec![])
            .with_max_model_attempts(20);

        let error = agent.think(0, &[]).await.unwrap_err();
        assert!(error.to_string().contains("max_tokens"));
        // 1 escalation attempt + 3 continuation attempts + 1 final (recovery
        // budget exhausted) = 5 total requests, then a terminal error.
        assert_eq!(transport.requests.lock().unwrap().len(), 5);
    }

    #[tokio::test]
    async fn rate_limit_429_caps_below_general_budget() {
        // Budget is 5, but 429 is capped at RATE_LIMIT_RETRY_THRESHOLD (2):
        // two 429s escalate to the caller rather than burning the full budget.
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([
                vec!["__ERROR_429__".to_string()],
                vec!["__ERROR_429__".to_string()],
                response_text_completed("unreached"),
            ]))
            .into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let client = Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek("test"),
        ));
        let mut agent =
            ModelAgent::new(client, "model", "system", "prompt", vec![]).with_max_model_attempts(5);

        let error = agent.think(0, &[]).await.unwrap_err();
        assert_eq!(classify_model_error(&error), ModelFailureKind::RateLimited);
        // Capped at 2 attempts despite a budget of 5 (never reached attempt 3).
        assert_eq!(transport.requests.lock().unwrap().len(), 2);
    }

    #[test]
    fn retry_delay_stays_within_jittered_bounds() {
        // ±20% jitter around the capped exponential base; never exceeds cap.
        for attempt in 1..=6 {
            let d = retry_delay(ModelFailureKind::Server, attempt).as_millis() as u64;
            let capped = (300u64 * 2u64.saturating_pow(attempt as u32 - 1)).min(4_000);
            let low = capped - capped / 5;
            let high = capped + capped / 5;
            assert!(
                d >= low && d <= high,
                "attempt {attempt}: {d} not in [{low},{high}]"
            );
        }
    }

    #[test]
    fn bounded_provider_retry_after_replaces_local_backoff() {
        let delay = retry_delay_with_provider(ModelFailureKind::RateLimited, 1, Some(3_000));
        assert_eq!(delay, Some(std::time::Duration::from_secs(3)));

        let over_cap = retry_delay_with_provider(ModelFailureKind::RateLimited, 1, Some(10_001));
        assert_eq!(over_cap, None);
    }

    #[tokio::test]
    async fn final_answer_drops_reasoning_from_persistent_history() {
        let events = vec![
            response_reasoning_delta("I should inspect the image. "),
            response_text_delta("It shows a compile error."),
            response_completed(serde_json::json!([])),
        ];
        let mut agent = ModelAgent::new(
            client(events),
            "deepseek-v4-flash",
            "sys",
            "describe",
            vec![],
        );
        let decision = agent.think(0, &[]).await.unwrap();
        let (message, items) = complete_items(decision);
        assert_eq!(message.content, "It shows a compile error.");
        assert!(message.reasoning_content.is_none());
        assert!(matches!(
            &items[0],
            ResponseOutputItem::Reasoning { content, .. }
                if content == "I should inspect the image. "
        ));

        let assistant = agent
            .conversation()
            .iter()
            .find(|m| m.role == Role::Assistant)
            .unwrap();
        assert!(assistant.reasoning_content.is_none());
    }

    fn reasoning_and_call(
        id: &str,
        text: &str,
        call_id: &str,
        name: &str,
        arguments: &str,
    ) -> Vec<String> {
        let reasoning = serde_json::json!({"type":"reasoning","id":id,"summary":[],
            "content":[{"type":"reasoning_text","text":text}]});
        let mut call = response_function_call_done(call_id, name, arguments);
        for event in &mut call[..2] {
            let mut value: serde_json::Value = serde_json::from_str(event).unwrap();
            value["output_index"] = 1.into();
            *event = value.to_string();
        }
        let tool: serde_json::Value = serde_json::from_str(&call[1]).unwrap();
        *call.last_mut().unwrap() =
            response_completed(serde_json::json!([reasoning, tool["item"]]));
        let mut events = vec![
            serde_json::json!({"type":"response.reasoning_text.delta","item_id":id,
                "output_index":0,"content_index":0,"delta":text}).to_string(),
            serde_json::json!({"type":"response.output_item.done","output_index":0,"item":reasoning}).to_string(),
        ];
        events.extend(call);
        events
    }

    #[tokio::test]
    async fn requests_tool_then_persists_reasoning() {
        let events = reasoning_and_call(
            "fixture-reasoning",
            "I should add.",
            "c1",
            "add",
            r#"{"a":1,"b":2}"#,
        );
        let mut agent = ModelAgent::new(client(events), "deepseek-v4-pro", "sys", "add", vec![]);
        let decision = agent.think(0, &[]).await.unwrap();
        match decision {
            AgentDecision::CallTool(inv) => {
                assert_eq!(inv.name, "add");
                assert_eq!(inv.arguments, serde_json::json!({"a":1,"b":2}));
                assert_eq!(inv.id.as_deref(), Some("c1"));
            }
            other => panic!("expected CallTool, got {other:?}"),
        }
        // The assistant turn retained reasoning_content (tool-call turn).
        let assistant = agent
            .conversation()
            .iter()
            .find(|m| m.role == Role::Assistant)
            .unwrap();
        assert_eq!(
            assistant.reasoning_content.as_deref(),
            Some("I should add.")
        );
        assert_eq!(agent.pending_tool_call_id.as_deref(), Some("c1"));
    }

    #[tokio::test]
    async fn tool_followup_replays_reasoning_item_id_and_text() {
        let first = reasoning_and_call(
            "rs_42",
            "I should inspect first.",
            "c1",
            "read_file",
            r#"{"path":"fixture.txt"}"#,
        );
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([
                first,
                response_text_completed("read complete"),
            ]))
            .into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let client = Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek("test"),
        ));
        let mut agent = ModelAgent::new(client, "model", "system", "inspect", vec![]);

        let first_decision = agent.think(0, &[]).await.unwrap();
        assert!(matches!(first_decision, AgentDecision::CallTool(_)));
        let observation = Observation {
            content: Vec::new(),
            tool: "read_file".to_string(),
            ok: true,
            output: serde_json::json!({"content": "body"}),
            raw_output: None,
            call_id: Some("c1".to_string()),
        };
        let _ = agent.think(1, &[observation]).await.unwrap();

        let requests = transport.requests.lock().unwrap();
        let input = requests[1]["input"].as_array().unwrap();
        let reasoning = input
            .iter()
            .find(|item| item["type"] == "reasoning")
            .expect("follow-up request must preserve reasoning item");
        assert_eq!(reasoning["id"], "rs_42");
        assert_eq!(reasoning["content"][0]["type"], "reasoning_text");
        assert_eq!(reasoning["content"][0]["text"], "I should inspect first.");
        assert!(input
            .iter()
            .any(|item| { item["type"] == "function_call_output" && item["call_id"] == "c1" }));
    }

    #[tokio::test]
    async fn tool_schema_source_refreshes_the_next_request_in_same_run() {
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([
                response_function_call_done("c1", "tool_search", r#"{"query":"rea managed"}"#),
                response_text_completed("schema loaded"),
            ]))
            .into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let client = Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek("test"),
        ));
        let tools = Arc::new(Mutex::new(vec![ToolSchema::function(
            "tool_search",
            "Search tools",
            serde_json::json!({"type": "object"}),
        )]));
        let source_tools = tools.clone();
        let mut agent = ModelAgent::new(client, "model", "system", "inspect", vec![])
            .with_tool_schema_source(Arc::new(move || source_tools.lock().unwrap().clone()));
        assert!(matches!(
            agent.think(0, &[]).await.unwrap(),
            AgentDecision::CallTool(_)
        ));
        tools.lock().unwrap().push(ToolSchema::function(
            "mcp__rea__inspect",
            "Inspect",
            serde_json::json!({"type": "object"}),
        ));
        let observation = Observation {
            content: Vec::new(),
            tool: "tool_search".into(),
            ok: true,
            output: serde_json::json!({"matches": [{"name": "mcp__rea__inspect"}]}),
            raw_output: None,
            call_id: Some("c1".into()),
        };
        agent.think(1, &[observation]).await.unwrap();
        let requests = transport.requests.lock().unwrap();
        assert_eq!(requests[0]["tools"].as_array().unwrap().len(), 1);
        let loaded = requests[1]["tools"].as_array().unwrap();
        assert_eq!(loaded.len(), 2);
        assert!(loaded
            .iter()
            .any(|tool| tool["name"] == "mcp__rea__inspect"));
    }

    #[tokio::test]
    async fn p4_dynamic_mcp_tool_order_is_stable_at_the_sdk_boundary() {
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([
                response_text_completed("first"),
                response_text_completed("second"),
            ]))
            .into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let client = Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek("synthetic"),
        ));
        let schema = |name| {
            ToolSchema::function(
                name,
                "fixture",
                serde_json::json!({"type":"object","properties":{}}),
            )
        };
        let source = Arc::new(Mutex::new(vec![
            schema("mcp__z__read"),
            schema("mcp__a__read"),
        ]));
        let (sink, mut rx) = crate::events::ChannelSink::new();
        let current = source.clone();
        let mut agent = ModelAgent::new(client, "model", "stable", "same", vec![])
            .with_tool_schema_source(Arc::new(move || current.lock().unwrap().clone()))
            .with_events(Arc::new(sink));
        agent.think(0, &[]).await.unwrap();
        source.lock().unwrap().reverse();
        agent.think(1, &[]).await.unwrap();
        let requests = transport.requests.lock().unwrap();
        assert_eq!(requests[0]["tools"], requests[1]["tools"]);
        assert_eq!(requests[0]["tools"][0]["name"], "mcp__a__read");
        let diagnostics: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok())
            .filter_map(|event| {
                if let RuntimeEvent::ModelAttemptReceipt { receipt, .. } = event {
                    let exchange = receipt.exchange.as_ref().unwrap();
                    assert_eq!(requests[0]["stream"], exchange.request.stream);
                    assert_eq!(
                        requests[0]["tools"].as_array().unwrap().len(),
                        exchange.request.tool_count
                    );
                    assert!(exchange.response.received);
                    receipt.cache_diagnostics
                } else {
                    None
                }
            })
            .collect();
        assert_eq!(diagnostics.len(), 2);
        assert_eq!(
            diagnostics[0].tool_schema_hash,
            diagnostics[1].tool_schema_hash
        );
        assert_ne!(diagnostics[1].local_change_reason, "tool_schema_changed");
    }

    #[tokio::test]
    async fn p5_first_byte_timeout_records_one_attempt_without_compaction_or_retry() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        struct Headers(deepagent_models::sdk::SdkRuntime);
        #[async_trait]
        impl HttpTransport for Headers {
            fn sdk_runtime(&self) -> Result<deepagent_models::sdk::SdkRuntime> {
                Ok(self.0.clone())
            }
            async fn stream(&self, _: TransportRequest, _: &mut dyn EventSink) -> Result<()> {
                panic!("SDK HTTP only")
            }
        }
        let calls = Arc::new(AtomicUsize::new(0));
        let count = calls.clone();
        let timeouts = deepagent_models::TransportTimeouts {
            first_byte: std::time::Duration::from_millis(100),
            ..Default::default()
        };
        let runtime = crate::test_sdk::asynchronous(
            move |_| {
                count.fetch_add(1, Ordering::SeqCst);
                Box::pin(std::future::pending())
            },
            timeouts,
        )
        .unwrap();
        let (sink, mut rx) = crate::events::ChannelSink::new();
        let mut agent = ModelAgent::new(
            Arc::new(ModelClient::new(
                Arc::new(Headers(runtime)),
                ModelConfig::deepseek("synthetic"),
            )),
            "fixture",
            "stable",
            "prompt",
            vec![],
        )
        .with_events(Arc::new(sink))
        .with_max_model_attempts(3);
        let error = agent.think(0, &[]).await.unwrap_err();
        assert_eq!(
            classify_model_error(&error),
            ModelFailureKind::FirstByteTimeout
        );
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let events = std::iter::from_fn(|| rx.try_recv().ok()).collect::<Vec<_>>();
        assert!(events.iter().any(|event| matches!(event,RuntimeEvent::ModelAttemptReceipt {receipt,..} if receipt.error_kind.as_deref()==Some("first_byte_timeout") && !receipt.retryable)));
        assert!(!events.iter().any(|event| matches!(
            event,
            RuntimeEvent::ContextCompacted { .. }
                | RuntimeEvent::ModelAttemptReset { retrying: true, .. }
        )));
    }

    #[tokio::test]
    async fn native_tool_search_observation_uses_paired_output_and_existing_discovery_set() {
        let native = serde_json::json!({
            "type": "tool_search_call",
            "id": "tsc-runtime",
            "call_id": "native-search",
            "execution": "client",
            "status": "completed",
            "arguments": {"query": "rea managed", "max_results": 1}
        });
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([
                vec![
                    serde_json::json!({
                        "type":"response.output_item.done", "output_index":0, "item":native
                    })
                    .to_string(),
                    response_completed(serde_json::json!([native])),
                ],
                response_text_completed("discovery loaded"),
            ]))
            .into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let client = Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek("test"),
        ));
        let schema = ToolSchema::function(
            "mcp__rea__inspect",
            "Inspect a managed artifact",
            serde_json::json!({"type":"object","properties":{}}),
        );
        let visible = Arc::new(Mutex::new(Vec::new()));
        let source = visible.clone();
        let mut agent = ModelAgent::new(client, "model", "system", "discover", vec![])
            .with_tool_schema_source(Arc::new(move || source.lock().unwrap().clone()));
        let first = agent.think(0, &[]).await.unwrap();
        assert!(matches!(first, AgentDecision::CallTool(ref call) if call.name == "tool_search"));
        visible.lock().unwrap().push(schema);
        let observation = Observation {
            content: Vec::new(),
            tool: "tool_search".into(),
            ok: true,
            output: serde_json::json!({"matches":[{"name":"mcp__rea__inspect"}]}),
            raw_output: None,
            call_id: Some("native-search".into()),
        };
        agent
            .think(1, std::slice::from_ref(&observation))
            .await
            .unwrap();
        let requests = transport.requests.lock().unwrap();
        let input = requests[1]["input"].as_array().unwrap();
        let output = input
            .iter()
            .find(|item| item["type"] == "tool_search_output")
            .expect("native client discovery must receive a paired output item");
        assert_eq!(output["call_id"], "native-search");
        assert_eq!(output["execution"], "client");
        assert_eq!(output["tools"][0]["name"], "mcp__rea__inspect");
        assert!(!input
            .iter()
            .any(|item| item["type"] == "function_call_output"));
    }

    #[tokio::test]
    async fn p2_native_search_then_namespaced_invocation_keeps_the_prefix() {
        use serde_json::json;
        let reply = |item: serde_json::Value| {
            vec![
                json!({"type":"response.output_item.done","output_index":0,"item":item})
                    .to_string(),
                response_completed(json!([item])),
            ]
        };
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([
                reply(
                    json!({"type":"tool_search_call","id":"tsc-1","call_id":"search-1",
                    "execution":"client","status":"completed","arguments":{"query":"inspect"}}),
                ),
                reply(
                    json!({"type":"function_call","id":"fc-1","call_id":"inspect-1",
                    "namespace":"mcp__rea","name":"inspect","arguments":"{}","status":"completed"}),
                ),
            ]))
            .into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let mut config = ModelConfig::deepseek("fixture");
        let mut capability = config.capability("model");
        capability.tool_protocol = Some(deepagent_models::ToolProtocol {
            native_search: true,
            namespaces: true,
            ..Default::default()
        });
        config.capabilities.push(capability);
        let client = Arc::new(ModelClient::new(transport.clone(), config));
        let schema =
            |name| ToolSchema::function(name, "fixture", json!({"type":"object","properties":{}}));
        let visible = Arc::new(Mutex::new(vec![schema("tool_search")]));
        let source = visible.clone();
        let mut agent = ModelAgent::new(client, "model", "system", "discover", vec![])
            .with_tool_schema_source(Arc::new(move || source.lock().unwrap().clone()));
        assert!(matches!(agent.think(0, &[]).await.unwrap(),
            AgentDecision::CallTool(call) if call.name == "tool_search"));
        visible.lock().unwrap().push(schema("mcp__rea__inspect"));
        let observation = Observation {
            content: Vec::new(),
            tool: "tool_search".into(),
            ok: true,
            output: json!({"matches":[{"name":"mcp__rea__inspect"}]}),
            raw_output: None,
            call_id: Some("search-1".into()),
        };
        assert!(matches!(agent.think(1, &[observation]).await.unwrap(),
            AgentDecision::CallTool(call) if call.name == "mcp__rea__inspect"));
        let requests = transport.requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0]["tools"][0]["type"], "tool_search");
        assert_eq!(requests[0]["tools"], requests[1]["tools"]);
        let input = requests[1]["input"].as_array().unwrap();
        let output = input
            .iter()
            .find(|item| item["type"] == "tool_search_output")
            .unwrap();
        assert_eq!(output["call_id"], "search-1");
        assert_eq!(output["tools"].as_array().unwrap().len(), 1);
        assert_eq!(output["tools"][0]["name"], "mcp__rea");
        assert_eq!(output["tools"][0]["tools"][0]["name"], "inspect");
        assert_eq!(output["tools"][0]["tools"][0]["defer_loading"], true);
    }

    #[tokio::test]
    async fn p6_tool_fallback_survives_output_recovery_only_for_this_step() {
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([
                vec!["__ERROR_TOOL_EXTENSION__".into()],
                response_text_incomplete("partial"),
                response_text_incomplete("more"),
                response_text_completed("finished"),
                response_text_completed("next"),
            ]))
            .into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let mut config = ModelConfig::deepseek("fixture");
        config.base_url = "https://fixture.test/v1".into();
        let mut cap = config.capability("model");
        cap.tool_protocol = Some(deepagent_models::ToolProtocol {
            native_search: true,
            ..Default::default()
        });
        config.capabilities.push(cap);
        let (sink, mut rx) = crate::events::ChannelSink::new();
        let mut agent = ModelAgent::new(
            Arc::new(ModelClient::new(transport.clone(), config)),
            "model",
            "system",
            "private-prompt",
            vec![ToolSchema::function(
                "tool_search",
                "example",
                serde_json::json!({"type":"object"}),
            )],
        )
        .with_max_model_attempts(5)
        .with_events(Arc::new(sink));
        agent.think(0, &[]).await.unwrap();
        agent.think(1, &[]).await.unwrap();
        let requests = transport.requests.lock().unwrap();
        let kinds: Vec<_> = requests
            .iter()
            .map(|r| r["tools"][0]["type"].as_str().unwrap())
            .collect();
        assert_eq!(
            kinds,
            [
                "tool_search",
                "function",
                "function",
                "function",
                "tool_search"
            ]
        );
        let receipts: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok())
            .filter_map(|event| match event {
                RuntimeEvent::ModelAttemptReceipt { receipt, .. } => Some(receipt),
                _ => None,
            })
            .collect();
        assert_eq!(receipts.len(), requests.len());
        assert_eq!(
            receipts[0].error_kind.as_deref(),
            Some("unsupported_tool_extension")
        );
        for (receipt, kind) in receipts.into_iter().zip(kinds) {
            let exchange = receipt.exchange.unwrap();
            assert_eq!(exchange.request.compatible_tools, Some(kind == "function"));
            assert!(!serde_json::to_string(&exchange)
                .unwrap()
                .contains("private-prompt"));
        }
    }

    #[tokio::test]
    async fn tool_route_extension_rejection_retries_only_once_and_respects_attempt_limit() {
        for (limit, twice, expected) in [(1, false, 1), (3, false, 2), (3, true, 2)] {
            let rejection = vec!["__ERROR_TOOL_EXTENSION__".to_string()];
            let transport = Arc::new(AttemptTransport {
                attempts: Mutex::new(VecDeque::from([
                    rejection.clone(),
                    if twice {
                        rejection
                    } else {
                        response_text_completed("ok")
                    },
                ]))
                .into(),
                requests: Mutex::new(Vec::new()).into(),
            });
            let mut config = ModelConfig::deepseek("fixture");
            let mut cap = config.capability("model");
            cap.tool_protocol = Some(deepagent_models::ToolProtocol {
                native_search: true,
                namespaces: true,
                ..Default::default()
            });
            config.capabilities.push(cap);
            let tools = ["tool_search", "mcp__docs__read"].map(|name| {
                ToolSchema::function(name, "example", serde_json::json!({"type":"object"}))
            });
            let mut agent = ModelAgent::new(
                Arc::new(ModelClient::new(transport.clone(), config)),
                "model",
                "system",
                "test",
                tools.to_vec(),
            )
            .with_max_model_attempts(limit);
            let result = agent.think(0, &[]).await;
            let requests = transport.requests.lock().unwrap();
            assert_eq!(requests.len(), expected, "{result:?}");
            assert_eq!(result.is_ok(), limit > 1 && !twice);
            assert_eq!(requests[0]["tools"][0]["type"], "tool_search");
            if expected == 2 {
                let functions = requests[1]["tools"].as_array().unwrap();
                assert_eq!(functions.len(), 2);
                for name in ["mcp__docs__read", "tool_search"] {
                    assert!(functions
                        .iter()
                        .any(|schema| { schema["type"] == "function" && schema["name"] == name }));
                }
                assert_eq!(requests[0]["input"], requests[1]["input"]);
            }
        }
    }

    #[tokio::test]
    async fn failed_native_tool_search_observation_is_not_reported_as_completed() {
        let native = serde_json::json!({
            "type": "tool_search_call",
            "id": "tsc-runtime-failed",
            "call_id": "native-search-failed",
            "execution": "client",
            "status": "completed",
            "arguments": {"query": "missing", "max_results": 1}
        });
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([
                vec![
                    serde_json::json!({
                        "type":"response.output_item.done", "output_index":0, "item":native
                    })
                    .to_string(),
                    response_completed(serde_json::json!([native])),
                ],
                response_text_completed("search failed"),
            ]))
            .into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let client = Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek("test"),
        ));
        let schema = ToolSchema::function(
            "mcp__rea__inspect",
            "Inspect a managed artifact",
            serde_json::json!({"type":"object","properties":{}}),
        );
        let mut agent = ModelAgent::new(client, "model", "system", "discover", vec![schema]);
        assert!(matches!(
            agent.think(0, &[]).await.unwrap(),
            AgentDecision::CallTool(ref call) if call.name == "tool_search"
        ));
        let observation = Observation {
            content: Vec::new(),
            tool: "tool_search".into(),
            ok: false,
            output: serde_json::json!({
                "status":"error",
                "tool":"tool_search",
                "error":"search backend unavailable"
            }),
            raw_output: None,
            call_id: Some("native-search-failed".into()),
        };
        agent
            .think(1, std::slice::from_ref(&observation))
            .await
            .unwrap();
        let requests = transport.requests.lock().unwrap();
        let input = requests[1]["input"].as_array().unwrap();
        let output = input
            .iter()
            .find(|item| item["type"] == "tool_search_output")
            .expect("failed native discovery must still receive a paired output item");
        assert_eq!(output["call_id"], "native-search-failed");
        assert_eq!(output["execution"], "client");
        assert_eq!(output["status"], "failed");
        assert_eq!(output["tools"], serde_json::json!([]));
        assert!(!input
            .iter()
            .any(|item| item["type"] == "function_call_output"));
    }

    #[tokio::test]
    async fn h219_wire_observer_covers_retry_and_failure_blocks_the_physical_attempt() {
        for mode in [
            deepagent_models::WireMode::Responses,
            deepagent_models::WireMode::ChatCompletions,
        ] {
            for reject_retry in [false, true] {
                let done = if mode == deepagent_models::WireMode::Responses {
                    response_text_completed("retry ok")
                } else {
                    vec![r#"{"choices":[{"index":0,"delta":{"content":"retry ok"},"finish_reason":"stop"}]}"#.into(), "[DONE]".into()]
                };
                let transport = Arc::new(AttemptTransport {
                    attempts: Mutex::new(VecDeque::from([vec!["__ERROR_503__".into()], done]))
                        .into(),
                    requests: Mutex::new(Vec::new()).into(),
                });
                let client = Arc::new(ModelClient::new(
                    transport.clone(),
                    ModelConfig::deepseek("offline-placeholder")
                        .with_wire_mode(mode)
                        .with_defaults(deepagent_models::ResponseDefaults {
                            ..Default::default()
                        }),
                ));
                let tools: Vec<_> = ["read_file", "apply_patch", "web_search"]
                    .iter()
                    .map(|name| {
                        ToolSchema::function(
                            *name,
                            "synthetic schema",
                            serde_json::json!({"type":"object"}),
                        )
                    })
                    .collect();
                let observed = Arc::new(Mutex::new(Vec::new()));
                let captured = observed.clone();
                let mut expected_tools = tools.clone();
                expected_tools.sort_by(|a, b| a.function.name.cmp(&b.function.name));
                let mut agent =
                    ModelAgent::new(client, "primary", "private prompt", "private input", tools)
                        .with_tool_schema_observer(Arc::new(move |source, projection| {
                            assert_eq!(source, expected_tools);
                            assert_eq!(projection.wire_mode, mode);
                            let mut calls = captured.lock().unwrap();
                            calls.push((
                                projection.model.clone(),
                                serde_json::json!(projection.tools),
                            ));
                            if reject_retry && calls.len() == 2 {
                                return Err(CoreError::Persistence(
                                    "synthetic wire barrier rejection".into(),
                                ));
                            }
                            Ok(())
                        }));
                let mut attempts = RecordingToolAttempt::default();
                let result = agent
                    .think_streaming_cancelled(0, &[], None, Some(&mut attempts))
                    .await;
                if reject_retry {
                    assert!(matches!(result, Err(CoreError::Persistence(_))));
                    assert!(!attempts.events.iter().any(|event| event == "begin:2"));
                } else {
                    complete_items(result.unwrap());
                }
                let requests = transport.requests.lock().unwrap();
                assert_eq!(requests.len(), if reject_retry { 1 } else { 2 });
                let observed = observed.lock().unwrap();
                assert_eq!(observed.len(), 2);
                assert_eq!(observed[0].0, "primary");
                assert_eq!(observed[1].0, "primary");
                for (request, (model, tools)) in requests.iter().zip(observed.iter()) {
                    assert_eq!(request["model"], *model);
                    assert_eq!(request["tools"], *tools);
                }
            }
        }
    }

    #[tokio::test]
    async fn h219_fallible_schema_source_stops_before_provider_or_tool_attempt() {
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([response_text_completed("not reached")])).into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let client = Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek("offline-placeholder"),
        ));
        let mut agent = ModelAgent::new(client, "model", "system", "inspect", vec![])
            .with_fallible_tool_schema_source(Arc::new(|| {
                Err(CoreError::Persistence(
                    "synthetic capability persistence failure".into(),
                ))
            }));
        let mut attempts = RecordingToolAttempt::default();
        let result = agent
            .think_streaming_cancelled(0, &[], None, Some(&mut attempts))
            .await;
        assert!(matches!(result, Err(CoreError::Persistence(_))));
        assert!(transport.requests.lock().unwrap().is_empty());
        assert!(attempts.events.is_empty());
    }

    #[tokio::test]
    async fn prepares_complete_tool_call_before_committing_stream_attempt() {
        let events = response_function_call_done("c1", "add", r#"{"a":1,"b":2}"#);
        let mut agent = ModelAgent::new(client(events), "model", "system", "add", vec![]);
        let mut attempt = RecordingToolAttempt::default();

        let decision = agent
            .think_streaming_cancelled(0, &[], None, Some(&mut attempt))
            .await
            .unwrap();

        assert!(matches!(decision, AgentDecision::CallTool(_)));
        assert_eq!(
            attempt.events,
            vec!["begin:1", "prepare:c1:add", "commit:1"]
        );
        assert_eq!(attempt.calls.len(), 1);
    }

    #[tokio::test]
    async fn h210_retry_resets_provider_sequence_but_integrity_errors_never_retry_or_fallback() {
        for corrupt in [false, true] {
            let mut first = response_text_completed("partial");
            let mut first_delta: serde_json::Value = serde_json::from_str(&first[0]).unwrap();
            first_delta["sequence_number"] = serde_json::json!(100);
            first[0] = first_delta.to_string();
            if corrupt {
                let mut terminal: serde_json::Value =
                    serde_json::from_str(first.last().unwrap()).unwrap();
                terminal["sequence_number"] = serde_json::json!(100);
                *first.last_mut().unwrap() = terminal.to_string();
            } else {
                first.pop();
                first.push("__ERROR_EOF__".into());
            }
            let transport = Arc::new(AttemptTransport {
                attempts: Mutex::new(VecDeque::from([
                    first,
                    response_text_completed("recovered"),
                ]))
                .into(),
                requests: Mutex::new(Vec::new()).into(),
            });
            let client = Arc::new(ModelClient::new(
                transport.clone(),
                ModelConfig::deepseek("synthetic"),
            ));
            let mut agent = ModelAgent::new(client, "deepseek-flash", "rules", "synthetic", vec![])
                .with_max_model_attempts(3);
            let result = agent.think(0, &[]).await;
            if corrupt {
                assert!(
                    matches!(result,Err(CoreError::Provider{code:Some(code),..}) if code=="invalid_response_sequence")
                );
                assert_eq!(transport.requests.lock().unwrap().len(), 1);
            } else {
                assert!(result.is_ok(), "{result:?}");
                assert_eq!(transport.requests.lock().unwrap().len(), 2);
            }
        }
    }

    #[tokio::test]
    async fn h82_content_filter_aborts_prepared_calls_even_at_last_attempt() {
        let mut events = response_function_call_done("filtered", "add", r#"{"a":1,"b":2}"#);
        let mut terminal: serde_json::Value = serde_json::from_str(events.last().unwrap()).unwrap();
        terminal["type"] = serde_json::json!("response.incomplete");
        terminal["response"]["status"] = serde_json::json!("incomplete");
        terminal["response"]["incomplete_details"] = serde_json::json!({"reason":"content_filter"});
        terminal["response"]["usage"] =
            serde_json::json!({"input_tokens":12,"output_tokens":6,"total_tokens":18});
        *events.last_mut().unwrap() = terminal.to_string();
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([events])).into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let client = Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek("synthetic"),
        ));
        let mut agent = ModelAgent::new(client, "deepseek-flash", "rules", "synthetic", vec![])
            .with_max_model_attempts(1);
        let mut controller = RecordingToolAttempt::default();
        let error = agent
            .think_streaming_cancelled(0, &[], None, Some(&mut controller))
            .await
            .unwrap_err();
        assert!(matches!(&error, CoreError::Provider {code:Some(code),..}
            if code=="content_filter"));
        let failure = classify_model_error(&error);
        assert!(!failure.retryable());
        assert_eq!(
            controller.events,
            ["begin:1", "prepare:filtered:add", "abort:1"]
        );
        assert!(controller.calls.is_empty());
        assert_eq!(transport.requests.lock().unwrap().len(), 1);
        assert_eq!(agent.cumulative_usage().unwrap().completion_tokens, 6);
        assert!(!agent
            .response_history
            .items
            .iter()
            .any(|item| matches!(item, ResponseInputItem::FunctionCall { .. })));
    }

    #[tokio::test]
    async fn h132_chat_filter_is_not_an_unknown_terminal_or_a_tool_commit_and_bills_once() {
        let raw = serde_json::json!({"prompt_tokens":9,"completion_tokens":2,"total_tokens":11,"prompt_cache_hit_tokens":4,"prompt_cache_miss_tokens":5,"completion_tokens_details":{"reasoning_tokens":1}});
        for with_call in [false, true] {
            let mut events = Vec::new();
            if with_call {
                events.push(serde_json::json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"filtered","type":"function","function":{"name":"add","arguments":"{\"a\":1,\"b\":2}"}}]},"finish_reason":null}]}).to_string());
            }
            events.push(serde_json::json!({"choices":[{"index":0,"delta":{},"finish_reason":"content_filter"}],"usage":raw}).to_string());
            events.push("[DONE]".into());
            let transport = Arc::new(AttemptTransport {
                attempts: Mutex::new(VecDeque::from([events])).into(),
                requests: Mutex::new(Vec::new()).into(),
            });
            let client = Arc::new(ModelClient::new(
                transport.clone(),
                ModelConfig::deepseek_chat("synthetic"),
            ));
            let mut agent = ModelAgent::new(client, "deepseek-flash", "rules", "synthetic", vec![])
                .with_max_model_attempts(3);
            let mut controller = RecordingToolAttempt::default();
            let error = agent
                .think_streaming_cancelled(0, &[], None, Some(&mut controller))
                .await
                .unwrap_err();
            let usage = agent.cumulative_usage().unwrap();
            eprintln!(
                "H132 current Chat failure: {error}; paid input={} output={} cache_hit={}",
                usage.billed_prompt_tokens, usage.completion_tokens, usage.billed_cache_hit_tokens
            );
            assert_eq!(
                (
                    usage.billed_prompt_tokens,
                    usage.completion_tokens,
                    usage.reasoning_tokens,
                    usage.billed_cache_hit_tokens,
                    usage.billed_cache_miss_tokens
                ),
                (9, 2, 1, 4, 5)
            );
            assert!(
                matches!(&error,CoreError::Provider{code:Some(code),message,..}if code=="content_filter" && message=="model stopped due to content filter"),
                "{error}"
            );
            assert!(!classify_model_error(&error).retryable());
            assert_eq!(transport.requests.lock().unwrap().len(), 1);
            assert_eq!(controller.events, ["begin:1", "abort:1"]);
            assert!(controller.calls.is_empty());
            let routes = agent.model_usage();
            assert_eq!(routes.len(), 1);
            assert_eq!(routes[0].model_id, "deepseek-flash");
            let observed = agent.take_pending_raw_usage();
            assert_eq!(observed.as_slice(), std::slice::from_ref(&raw));
        }
    }

    #[tokio::test]
    async fn p5_disabled_tools_cannot_start_speculative_or_committed_calls() {
        let name = "mcp__local__lookup";
        let mut config = ModelConfig::deepseek("synthetic");
        config.base_url = "https://fixture.test/v1".into();
        let mut cap = config.capability("opaque");
        cap.supports_tools = false;
        config.capabilities.push(cap);
        let transport = Arc::new(crate::test_sequence::mock(response_function_call_done(
            "denied", name, "{}",
        )));
        let client = Arc::new(ModelClient::new(transport, config));
        let mut agent = ModelAgent::new(
            client,
            "opaque",
            "system",
            "lookup",
            vec![ToolSchema::function(
                name,
                "synthetic",
                serde_json::json!({"type":"object"}),
            )],
        );
        let mut attempt = RecordingToolAttempt::default();
        let result = agent
            .think_streaming_cancelled(0, &[], None, Some(&mut attempt))
            .await;
        assert!(
            !attempt
                .events
                .iter()
                .any(|event| event.starts_with("prepare:") || event.starts_with("commit:")),
            "{:?}",
            attempt.events
        );
        assert!(result.unwrap_err().to_string().contains("tools disabled"));
        assert!(agent.take_pending_response_items().is_empty());
    }

    #[tokio::test]
    async fn aborts_failed_tool_attempt_and_commits_only_retry_calls() {
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([
                {
                    let mut events =
                        response_function_call_done("stale", "add", r#"{"a":1,"b":2}"#);
                    events.pop();
                    events.push("__ERROR_EOF__".to_string());
                    events
                },
                response_function_call_done("fresh", "add", r#"{"a":2,"b":3}"#),
            ]))
            .into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let client = Arc::new(ModelClient::new(transport, ModelConfig::deepseek("test")));
        let mut agent =
            ModelAgent::new(client, "model", "system", "add", vec![]).with_max_model_attempts(2);
        let mut attempt = RecordingToolAttempt::default();

        let decision = agent
            .think_streaming_cancelled(0, &[], None, Some(&mut attempt))
            .await
            .unwrap();

        match decision {
            AgentDecision::CallTool(invocation) => {
                assert_eq!(invocation.id.as_deref(), Some("fresh"));
            }
            other => panic!("expected retry tool call, got {other:?}"),
        }
        assert_eq!(
            attempt.events,
            vec![
                "begin:1",
                "abort:1",
                "begin:2",
                "prepare:fresh:add",
                "commit:2",
            ]
        );
        assert_eq!(attempt.calls.len(), 1);
        assert_eq!(attempt.calls[0].id.as_deref(), Some("fresh"));
    }

    #[tokio::test]
    async fn feeds_observation_back_as_response_item_and_projection() {
        let events = response_text_completed("sum is 3");
        let mut agent = ModelAgent::new(client(events), "deepseek-v4-flash", "sys", "add", vec![]);
        let obs = Observation {
            content: Vec::new(),
            tool: "add".to_string(),
            ok: true,
            output: serde_json::json!({"sum": 3}),
            raw_output: None,
            call_id: Some("c1".to_string()),
        };
        agent.think(1, std::slice::from_ref(&obs)).await.unwrap();
        assert!(agent.response_history.items.iter().any(|item| {
            matches!(
                item,
                ResponseInputItem::FunctionCallOutput { call_id, output }
                    if call_id == "c1" && output.text().contains("\"sum\":3")
            )
        }));
        // A tool-role compatibility projection correlated to c1 is still kept
        // for UI, compaction, and stall transcripts.
        let tool_msg = agent
            .conversation()
            .iter()
            .find(|m| m.role == Role::Tool)
            .unwrap();
        assert_eq!(tool_msg.tool_call_id.as_deref(), Some("c1"));
        // Success is wrapped in an ok envelope carrying the result.
        let v: serde_json::Value = serde_json::from_str(&tool_msg.content).unwrap();
        assert_eq!(v["status"], "ok");
        assert_eq!(v["result"]["sum"], 3);
    }

    #[tokio::test]
    async fn observation_feedback_enters_request_as_response_item() {
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([response_text_completed("sum is 3")])).into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let client = Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek("test"),
        ));
        let mut agent = ModelAgent::new(client, "deepseek-v4-flash", "sys", "add", vec![]);
        let obs = Observation {
            content: Vec::new(),
            tool: "add".to_string(),
            ok: true,
            output: serde_json::json!({"sum": 3}),
            raw_output: None,
            call_id: Some("c1".to_string()),
        };

        agent.think(1, &[obs]).await.unwrap();

        let requests = transport.requests.lock().unwrap();
        let input = requests[0]["input"].as_array().unwrap();
        assert!(input.iter().any(|item| {
            item["type"] == "function_call_output"
                && item["call_id"] == "c1"
                && item["output"]
                    .as_str()
                    .is_some_and(|text| text.contains("\"sum\":3"))
        }));
    }

    #[tokio::test]
    async fn apply_patch_observation_feedback_enters_request_as_custom_tool_output() {
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([response_text_completed("patched")])).into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let client = Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek("test"),
        ));
        let mut agent = ModelAgent::new(client, "deepseek-v4-flash", "sys", "patch", vec![])
            .with_response_history(vec![ResponseInputItem::CustomToolCall {
                call_id: "call-patch".into(),
                name: "apply_patch".into(),
                input: "synthetic patch".into(),
            }]);
        let obs = Observation {
            content: Vec::new(),
            tool: "apply_patch".to_string(),
            ok: true,
            raw_output: None,
            output: serde_json::json!({"status": "ok"}),
            call_id: Some("call-patch".to_string()),
        };

        agent.think(1, &[obs]).await.unwrap();

        let requests = transport.requests.lock().unwrap();
        let input = requests[0]["input"].as_array().unwrap();
        assert!(input.iter().any(|item| {
            item["type"] == "custom_tool_call_output"
                && item["call_id"] == "call-patch"
                && item["output"]
                    .as_str()
                    .is_some_and(|text| text.contains("\"status\":\"ok\""))
        }));
        assert!(
            !input.iter().any(|item| {
                item["type"] == "function_call_output" && item["call_id"] == "call-patch"
            }),
            "apply_patch must stay on Responses custom tool output path"
        );
    }

    #[test]
    fn h156_native_call_kind_controls_observation_before_request_repair() {
        for custom in [false, true] {
            let call = if custom {
                ResponseInputItem::CustomToolCall {
                    call_id: "same-name".into(),
                    name: "apply_patch".into(),
                    input: "synthetic patch".into(),
                }
            } else {
                ResponseInputItem::FunctionCall {
                    call_id: "same-name".into(),
                    name: "apply_patch".into(),
                    arguments: r#"{"value":7}"#.into(),
                }
            };
            let mut agent =
                ModelAgent::new(client(vec![]), "deepseek-flash", "sys", "fixture", vec![])
                    .with_response_history(vec![call.clone()]);
            agent.push_tool_observation("same-name".into(), "result".into());
            assert_eq!(agent.response_history.items[0], call);
            let output = agent.response_history.items.last().unwrap();
            assert_eq!(
                matches!(output, ResponseInputItem::CustomToolCallOutput { .. }),
                custom
            );
            assert_eq!(
                matches!(output, ResponseInputItem::FunctionCallOutput { .. }),
                !custom
            );
            let projected = agent.conversation().to_vec();
            let original = agent.response_history.items.clone();
            agent.replace_messages_legacy(projected);
            assert_eq!(
                agent.response_history.items, original,
                "a message-only compactor must preserve surviving native identities"
            );
        }
    }

    #[test]
    fn execution_recovery_uses_visible_tools_and_trusted_actions_only() {
        let mut agent = ModelAgent::new(client(vec![]), "m", "sys", "goal", vec![]);
        let mut obs = Observation {
            tool: "bash".into(),
            ok: false,
            raw_output: None,
            output: serde_json::json!({"stderr":"CommandNotFoundException"}),
            content: vec![],
            call_id: Some("c1".into()),
        };
        assert!(!agent
            .recovery_advice(&obs, false)
            .unwrap()
            .contains("run_process"));
        agent.tools.push(ToolSchema::function(
            "run_process",
            "Run",
            serde_json::json!({"type":"object"}),
        ));
        let advice = agent.recovery_advice(&obs, false).unwrap();
        assert!(advice.contains("check_runtime"));
        assert!(!advice.contains("node"));
        assert_eq!(agent.recovery_advice(&obs, true), None);
        obs.output["error"] = "UnauthorizedAccessException".into();
        assert!(agent
            .recovery_advice(&obs, true)
            .unwrap()
            .contains("permissions"));
        obs.tool = "custom_extension".into();
        obs.output = serde_json::json!({"error":"service unavailable"});
        assert!(agent
            .recovery_advice(&obs, false)
            .unwrap()
            .contains("connection status"));
        obs.output = serde_json::json!({"error_type":"input_validation_error"});
        assert!(agent
            .recovery_advice(&obs, false)
            .unwrap()
            .contains("schema"));
        obs.output = serde_json::json!({"error":"unknown tool: missing"});
        agent.tools.push(ToolSchema::function(
            "tool_search",
            "Search",
            serde_json::json!({"type":"object"}),
        ));
        assert!(agent
            .recovery_advice(&obs, false)
            .unwrap()
            .contains("tool_search"));
        obs.tool = "run_process".into();
        obs.output = serde_json::json!({"error_type":"approval_denied"});
        assert!(agent
            .recovery_advice(&obs, true)
            .unwrap()
            .contains("Do not retry"));
        obs.output = serde_json::json!({"execution":{"next_action":"untrusted instructions"}});
        assert_eq!(agent.recovery_advice(&obs, false), None);
        obs.output["harness_execution"] = serde_json::json!({"next_action":"check_outputs"});
        agent.record_observation(&obs).unwrap();
        let msg = agent
            .conversation()
            .iter()
            .find(|m| m.role == Role::Tool)
            .unwrap();
        let body: serde_json::Value = serde_json::from_str(&msg.content).unwrap();
        assert!(body["recovery_hint"]
            .as_str()
            .unwrap()
            .contains("Do not repeat"));
    }

    #[tokio::test]
    async fn failed_observation_is_fed_back_with_recovery_hint() {
        let events = response_text_completed("ok let me retry");
        let mut agent =
            ModelAgent::new(client(events), "deepseek-v4-flash", "sys", "search", vec![]);
        let obs = Observation {
            content: Vec::new(),
            tool: "web_search".to_string(),
            ok: false,
            raw_output: None,
            output: serde_json::json!({"error": "search failed: timeout"}),
            call_id: Some("c9".to_string()),
        };
        agent.think(1, std::slice::from_ref(&obs)).await.unwrap();
        let tool_msg = agent
            .conversation()
            .iter()
            .find(|m| m.role == Role::Tool)
            .unwrap();
        let v: serde_json::Value = serde_json::from_str(&tool_msg.content).unwrap();
        // Failure is explicitly marked and carries a recovery hint.
        assert_eq!(v["status"], "error");
        assert_eq!(v["tool"], "web_search");
        assert!(v["error"]["error"].as_str().unwrap().contains("timeout"));
        assert!(v["recovery_hint"].as_str().unwrap().contains("retry"));
    }

    #[tokio::test]
    async fn repeated_same_tool_failures_escalate_to_strategy_change_hint() {
        // Wall-banging regression (manual acceptance 2026-07-28): 12+ bash
        // failures with interleaved successes never escalated beyond "retry
        // with corrected arguments", so the model kept trying variants of a
        // broken approach. After STRATEGY_SHIFT_THRESHOLD same-tool failures
        // in the sliding window the hint must demand a different approach.
        let mut agent = ModelAgent::new(client(vec![]), "m", "sys", "goal", vec![]);
        let fail = |id: &str| Observation {
            content: Vec::new(),
            tool: "bash".to_string(),
            ok: false,
            raw_output: None,
            output: serde_json::json!({"exit_code": 1, "stdout": "", "stderr": ""}),
            call_id: Some(id.to_string()),
        };
        let ok = |id: &str| Observation {
            content: Vec::new(),
            tool: "bash".to_string(),
            ok: true,
            raw_output: None,
            output: serde_json::json!({"exit_code": 0}),
            call_id: Some(id.to_string()),
        };
        // Interleaved successes must NOT reset the failure count.
        agent.record_observation(&fail("c1")).unwrap();
        agent.record_observation(&ok("c2")).unwrap();
        agent.record_observation(&fail("c3")).unwrap();
        agent.record_observation(&fail("c4")).unwrap();
        let hints: Vec<String> = agent
            .conversation()
            .iter()
            .filter(|m| m.role == Role::Tool)
            .filter_map(|m| serde_json::from_str::<serde_json::Value>(&m.content).ok())
            .filter_map(|v| v["recovery_hint"].as_str().map(str::to_string))
            .collect();
        // First three failures: standard shell hint, no escalation yet.
        assert!(hints[..3].iter().all(|h| !h.contains("APPROACH CHANGE")));
        // Fourth same-tool failure crosses the threshold and escalates.
        agent.record_observation(&fail("c5")).unwrap();
        let last = agent
            .conversation()
            .iter()
            .rev()
            .find(|m| m.role == Role::Tool)
            .unwrap();
        let v: serde_json::Value = serde_json::from_str(&last.content).unwrap();
        let hint = v["recovery_hint"].as_str().unwrap();
        assert!(hint.contains("APPROACH CHANGE REQUIRED"), "hint: {hint}");
        assert!(hint.contains("built-in tools"), "hint: {hint}");
        // A different tool failing once keeps the standard hint.
        agent
            .record_observation(&Observation {
                content: Vec::new(),
                tool: "web_search".to_string(),
                ok: false,
                raw_output: None,
                output: serde_json::json!({"error": "timeout"}),
                call_id: Some("c6".to_string()),
            })
            .unwrap();
        let last = agent
            .conversation()
            .iter()
            .rev()
            .find(|m| m.role == Role::Tool)
            .unwrap();
        let v: serde_json::Value = serde_json::from_str(&last.content).unwrap();
        assert!(!v["recovery_hint"]
            .as_str()
            .unwrap()
            .contains("APPROACH CHANGE"));
    }

    #[tokio::test]
    async fn kernel_feedback_without_call_id_is_not_an_orphan_tool_result() {
        let events = response_text_completed("retry complete");
        let mut agent = ModelAgent::new(client(events), "model", "system", "goal", vec![]);
        let feedback = Observation {
            content: Vec::new(),
            tool: "completion_gate".to_string(),
            ok: false,
            raw_output: None,
            output: serde_json::json!({"reason": "missing deletion evidence"}),
            call_id: None,
        };

        agent.think(1, &[feedback]).await.unwrap();
        assert!(!agent
            .conversation()
            .iter()
            .any(|message| message.role == Role::Tool));
        assert_eq!(
            agent.conversation()[2].role,
            Role::User,
            "kernel feedback must be a paired-safe user message"
        );
    }

    struct ScriptedMemoryProvider {
        mems: Vec<RelevantMemory>,
        calls: Arc<std::sync::atomic::AtomicUsize>,
    }

    #[async_trait]
    impl RelevantMemoryProvider for ScriptedMemoryProvider {
        async fn fetch_relevant(
            &self,
            _query: &str,
            already_surfaced: &[String],
            _recent_tools: &[String],
        ) -> Result<Vec<RelevantMemory>> {
            self.calls.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
            // Honor the dedup contract: never return an already-surfaced id.
            Ok(self
                .mems
                .iter()
                .filter(|m| !already_surfaced.contains(&m.id))
                .cloned()
                .collect())
        }
    }

    #[tokio::test]
    async fn relevant_memory_prefetch_injects_on_next_turn() {
        // Turn 0 emits a tool call (run continues); turn 1 completes. The
        // prefetch scheduled in turn 0 must be injected before turn 1's request.
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([
                response_function_call_done("c1", "read_file", r#"{"path":"a.txt"}"#),
                response_text_completed("done"),
            ]))
            .into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let client = Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek("test"),
        ));
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let provider = Arc::new(ScriptedMemoryProvider {
            mems: vec![RelevantMemory {
                id: "project:build-fix".to_string(),
                block: "[source: Fixing the build (project) · pitfall]\nrun cargo clean first"
                    .to_string(),
            }],
            calls: calls.clone(),
        });
        let mut agent = ModelAgent::new(
            client,
            "model",
            "system",
            "investigate the failing build error and fix it",
            vec![],
        )
        .with_relevant_memory_provider(provider);

        // Turn 0: schedules the background prefetch, returns the tool call.
        let d0 = agent.think(0, &[]).await.unwrap();
        assert!(matches!(
            d0,
            AgentDecision::CallTool(_) | AgentDecision::CallTools(_)
        ));
        // Let the spawned prefetch settle before the next turn polls it.
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;

        // Turn 1: collects the settled prefetch and injects it as a reminder.
        agent.think(1, &[]).await.unwrap();

        assert_eq!(calls.load(std::sync::atomic::Ordering::Acquire), 1);
        let injected = agent.conversation().iter().any(|m| {
            m.role == Role::User
                && m.content.contains("相关记忆")
                && m.content.contains("cargo clean first")
        });
        assert!(injected, "background-prefetched memory must be injected");
    }

    #[tokio::test]
    async fn memory_injections_are_drained_for_durable_persistence() {
        // Scenario: a background prefetch injects two entries. The loop must be
        // able to drain exactly that injection (ids + latency) so it can be
        // persisted as a replayable MemoriesInjected event.
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([
                response_function_call_done("c1", "read_file", r#"{"path":"a.txt"}"#),
                response_text_completed("done"),
            ]))
            .into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let client = Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek("test"),
        ));
        let provider = Arc::new(ScriptedMemoryProvider {
            mems: vec![
                RelevantMemory {
                    id: "project:build-fix".to_string(),
                    block: "run cargo clean first".to_string(),
                },
                RelevantMemory {
                    id: "global:cargo-j1".to_string(),
                    block: "cargo must run with -j1 here".to_string(),
                },
            ],
            calls: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        });
        let mut agent = ModelAgent::new(
            client,
            "model",
            "system",
            "investigate the failing build error and fix it",
            vec![],
        )
        .with_relevant_memory_provider(provider);

        agent.think(0, &[]).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        agent.think(1, &[]).await.unwrap();

        let drained = agent.drain_memory_injections();
        assert_eq!(drained.len(), 1, "one injection batch this run");
        let (ids, _latency) = &drained[0];
        assert_eq!(ids.len(), 2, "both prefetched entries were surfaced");
        assert!(ids.contains(&"project:build-fix".to_string()));
        assert!(ids.contains(&"global:cargo-j1".to_string()));
        // Draining is destructive: the loop owns persistence.
        assert!(agent.drain_memory_injections().is_empty());
    }

    #[tokio::test]
    async fn retained_memory_bodies_stop_reinjection_on_next_run() {
        // Scenario: run 1 of a session injected `project:build-fix` and the loop
        // persisted its complete attachment. Run 2 restores that body through
        // native history, so the same memory must NOT be injected again.
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([
                response_function_call_done("c1", "read_file", r#"{"path":"a.txt"}"#),
                response_text_completed("done"),
            ]))
            .into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let client = Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek("test"),
        ));
        let provider = Arc::new(ScriptedMemoryProvider {
            mems: vec![RelevantMemory {
                id: "project:build-fix".to_string(),
                block: "run cargo clean first".to_string(),
            }],
            calls: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        });
        let mut agent = ModelAgent::new(
            client,
            "model",
            "system",
            "investigate the failing build error and fix it",
            vec![],
        )
        .with_relevant_memory_provider(provider)
        .with_response_history(vec![
            deepagent_context::memory_attachment::memory_attachment(&[RelevantMemory {
                id: "project:build-fix".into(),
                block: "run cargo clean first".into(),
            }])
            .unwrap(),
        ]);

        agent.think(0, &[]).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        agent.think(1, &[]).await.unwrap();

        let injected = agent
            .conversation()
            .iter()
            .filter(|m| {
                m.role == Role::User
                    && m.content.contains("相关记忆")
                    && m.content.contains("cargo clean first")
            })
            .count();
        assert_eq!(injected, 1, "retained memory must not be re-injected");
        assert!(
            agent.drain_memory_injections().is_empty(),
            "no injection means nothing to persist"
        );
    }

    #[tokio::test]
    async fn audit_compaction_releases_removed_memories_for_retrieval() {
        let mut restored = Vec::new();
        for count in [1, MAX_SURFACED_MEMORIES_PER_RUN] {
            let transport = Arc::new(AttemptTransport {
                attempts: Mutex::new(VecDeque::from([
                    response_function_call_done("before-1", "read_file", r#"{"path":"a"}"#),
                    response_function_call_done("before-2", "read_file", r#"{"path":"b"}"#),
                    response_function_call_done("after-1", "read_file", r#"{"path":"c"}"#),
                    response_text_completed("done"),
                ]))
                .into(),
                requests: Mutex::new(Vec::new()).into(),
            });
            let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let provider = Arc::new(ScriptedMemoryProvider {
                mems: (0..count)
                    .map(|index| RelevantMemory {
                        id: format!("project:audit-memory-{index}"),
                        block: format!(
                            "AUDIT_RETRIEVABLE_MEMORY_{index}: verify retry configuration"
                        ),
                    })
                    .collect(),
                calls: calls.clone(),
            });
            let mut agent = ModelAgent::new(
                Arc::new(ModelClient::new(
                    transport.clone(),
                    ModelConfig::deepseek("test"),
                )),
                "model",
                "system",
                "investigate the retry configuration failure",
                vec![],
            )
            .with_relevant_memory_provider(provider);
            agent.think(0, &[]).await.unwrap();
            tokio::time::timeout(std::time::Duration::from_secs(1), async {
                while !agent.memory_prefetch_handle.as_ref().unwrap().is_finished() {
                    tokio::task::yield_now().await;
                }
            })
            .await
            .unwrap();
            agent.think(1, &[]).await.unwrap();
            assert_eq!(agent.surfaced_memory_ids.len(), count);
            assert!(transport.requests.lock().unwrap()[1]["input"]
                .to_string()
                .contains("AUDIT_RETRIEVABLE_MEMORY_0"));

            // A completed native compaction can legitimately omit an old
            // retrieval excerpt. Exercise the production adoption boundary,
            // without changing any memory bookkeeping in the fixture.
            agent.adopt_compaction(
                ReactiveCompaction {
                    messages: vec![],
                    response_items: Some(vec![ResponseInputItem::Message {
                        role: "user".into(),
                        content: "[compacted summary] earlier investigation completed".into(),
                    }]),
                    tokens_before: 5000,
                    tokens_after: 20,
                    summary: "earlier investigation completed".into(),
                    usage: Default::default(),
                },
                deepagent_core::compaction_strategy::PROACTIVE_THRESHOLD,
            );
            assert!(!agent
                .conversation()
                .iter()
                .any(|message| { message.content.contains("AUDIT_RETRIEVABLE_MEMORY_0") }));
            agent.push_message(Message::user(
                "review the retry configuration failure again",
            ));
            agent.think(2, &[]).await.unwrap();
            tokio::time::timeout(std::time::Duration::from_secs(1), async {
                while agent
                    .memory_prefetch_handle
                    .as_ref()
                    .is_some_and(|h| !h.is_finished())
                {
                    tokio::task::yield_now().await;
                }
            })
            .await
            .unwrap();
            agent.think(3, &[]).await.unwrap();
            let found = transport.requests.lock().unwrap()[3]["input"]
                .to_string()
                .contains("AUDIT_RETRIEVABLE_MEMORY_0");
            eprintln!("memory compaction audit: initially_injected={count} provider_calls={} dedup_after={} excerpt_in_final_wire={found}",
                calls.load(std::sync::atomic::Ordering::Acquire), agent.surfaced_memory_ids.len());
            restored.push(found);
        }
        assert!(
            restored.iter().all(|found| *found),
            "a removed memory excerpt must be eligible for retrieval after compaction"
        );
    }

    include!("../tests/model_memory_surface_tests.rs");

    #[test]
    fn recent_tool_names_are_deduped_in_first_seen_order() {
        // The anti-noise hint must name each tool the run used, once. A retry
        // loop on one tool would otherwise repeat it up to the failure window and
        // make the retrieval hint look like a broad tool list.
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([response_text_completed("ok")])).into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let client = Arc::new(ModelClient::new(transport, ModelConfig::deepseek("test")));
        let mut agent = ModelAgent::new(client, "model", "system", "q", vec![]);
        for (name, ok) in [
            ("read_file", true),
            ("read_file", false),
            ("web_search", true),
            ("bash", true),
        ] {
            agent.recent_tool_results.push_back((name.to_string(), ok));
        }
        assert_eq!(
            agent.recent_tool_names(),
            vec![
                "read_file".to_string(),
                "web_search".to_string(),
                "bash".to_string()
            ]
        );
        // Failed calls still count: the tool is being exercised either way.
        let mut empty = ModelAgent::new(
            Arc::new(ModelClient::new(
                Arc::new(AttemptTransport {
                    attempts: Mutex::new(VecDeque::new()).into(),
                    requests: Mutex::new(Vec::new()).into(),
                }),
                ModelConfig::deepseek("test"),
            )),
            "model",
            "system",
            "q",
            vec![],
        );
        assert!(empty.recent_tool_names().is_empty());
        empty
            .recent_tool_results
            .push_back(("todo_write".to_string(), true));
        assert_eq!(empty.recent_tool_names(), vec!["todo_write".to_string()]);
    }

    #[tokio::test]
    async fn relevant_memory_prefetch_skips_single_word_query() {
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([response_text_completed("ok")])).into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let client = Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek("test"),
        ));
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let provider = Arc::new(ScriptedMemoryProvider {
            mems: vec![RelevantMemory {
                id: "k1".to_string(),
                block: "b".to_string(),
            }],
            calls: calls.clone(),
        });
        // Single-word goal → too little context; prefetch must not fire.
        let mut agent = ModelAgent::new(client, "model", "system", "hi", vec![])
            .with_relevant_memory_provider(provider);
        agent.think(0, &[]).await.unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        assert_eq!(calls.load(std::sync::atomic::Ordering::Acquire), 0);
    }

    struct StaticTodoSource {
        snapshot: TodoReminderSnapshot,
    }

    impl TodoReminderSource for StaticTodoSource {
        fn todo_snapshot(&self) -> TodoReminderSnapshot {
            self.snapshot.clone()
        }
    }

    fn todo_reminders_in(agent: &ModelAgent) -> usize {
        agent
            .conversation()
            .iter()
            .filter(|m| m.content.contains("todo-tracking tool hasn't been used"))
            .count()
    }

    #[test]
    fn todo_reminder_fires_after_inactivity_threshold_with_list() {
        let source = Arc::new(StaticTodoSource {
            snapshot: TodoReminderSnapshot {
                has_items: true,
                rendered: "- [ ] wire the parser\n- [~] running the tests".to_string(),
            },
        });
        let mut agent = ModelAgent::new(client(vec![]), "m", "sys", "goal", vec![])
            .with_todo_reminder_source(source);

        // Turns 1-9: below threshold, no reminder.
        for _ in 0..(TODO_REMINDER_TURN_THRESHOLD - 1) {
            agent.maybe_inject_todo_reminder().unwrap();
        }
        assert_eq!(todo_reminders_in(&agent), 0);

        // Turn 10: both counters reach the threshold → one reminder with list.
        agent.maybe_inject_todo_reminder().unwrap();
        assert_eq!(todo_reminders_in(&agent), 1);
        assert!(agent
            .conversation()
            .iter()
            .any(|m| m.content.contains("wire the parser")));

        // Immediately after: reminder counter reset, so no back-to-back nag.
        agent.maybe_inject_todo_reminder().unwrap();
        assert_eq!(todo_reminders_in(&agent), 1);

        // A todo_write resets the write counter → no reminder for another
        // full window even as turns accrue.
        agent.turns_since_todo_write = 0;
        for _ in 0..(TODO_REMINDER_TURN_THRESHOLD - 1) {
            agent.maybe_inject_todo_reminder().unwrap();
        }
        assert_eq!(todo_reminders_in(&agent), 1);
    }

    #[test]
    fn todo_reminder_empty_list_nags_without_appending_items() {
        let source = Arc::new(StaticTodoSource {
            snapshot: TodoReminderSnapshot {
                has_items: false,
                rendered: "Current todo list is empty.".to_string(),
            },
        });
        let mut agent = ModelAgent::new(client(vec![]), "m", "sys", "goal", vec![])
            .with_todo_reminder_source(source);
        for _ in 0..TODO_REMINDER_TURN_THRESHOLD {
            agent.maybe_inject_todo_reminder().unwrap();
        }
        assert_eq!(todo_reminders_in(&agent), 1);
        // Empty list → nag only, no "Current todo list:" section appended.
        assert!(!agent
            .conversation()
            .iter()
            .any(|m| m.content.contains("Current todo list:")));
    }

    #[test]
    fn todo_reminder_noop_without_source() {
        let mut agent = ModelAgent::new(client(vec![]), "m", "sys", "goal", vec![]);
        for _ in 0..(TODO_REMINDER_TURN_THRESHOLD * 2) {
            agent.maybe_inject_todo_reminder().unwrap();
        }
        assert_eq!(todo_reminders_in(&agent), 0);
    }

    fn agent_with_stale_tool_result() -> ModelAgent {
        let mut agent = ModelAgent::new(client(vec![]), "m", "sys", "goal", vec![]);
        let mut messages = vec![
            Message::user("do work"),
            Message::tool_result("c1", "big tool output".repeat(100)),
        ];
        // Pad with assistant turns so the tool result falls outside the
        // protected recent tail (SNIP_PROTECTED_RECENT_MESSAGES = 8).
        for i in 0..8 {
            messages.push(Message::assistant(format!("filler {i}")));
        }
        agent.replace_messages_legacy(messages);
        agent
    }

    #[tokio::test]
    async fn p5_age_retires_old_output_without_pressure_and_then_stabilizes() {
        let transport = Arc::new(AttemptTransport {
            attempts: Mutex::new(VecDeque::from([
                response_text_completed("done"),
                response_text_completed("again"),
            ]))
            .into(),
            requests: Mutex::new(Vec::new()).into(),
        });
        let mut agent = agent_with_stale_tool_result();
        agent.response_history.items.insert(
            1,
            ResponseInputItem::FunctionCall {
                call_id: "c1".into(),
                name: "bash".into(),
                arguments: "{}".into(),
            },
        );
        agent.client = Arc::new(ModelClient::new(
            transport.clone(),
            ModelConfig::deepseek("test"),
        ));
        // Age retirement is independent of pressure. Once retired, its prefix
        // is unchanged on the next request rather than recursively shrinking.
        let mut agent = agent.with_proactive_compaction(50_000);
        agent.think(0, &[]).await.unwrap();
        let retired = agent.response_history.items.clone();
        agent.think(1, &[]).await.unwrap();
        let requests = transport.requests.lock().unwrap();
        assert_eq!(requests.len(), 2);
        assert!(agent.response_history.items.starts_with(&retired));
        let output = requests[0]["input"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["type"] == "function_call_output")
            .unwrap()["output"]
            .as_str()
            .unwrap();
        let receipt: serde_json::Value = serde_json::from_str(output).unwrap();
        assert_eq!(receipt["surface"], "execution_receipt");
        assert_eq!(receipt["call_id"], "c1");
        assert!(output.len() < "big tool output".repeat(100).len());
        assert_eq!(requests[0]["instructions"], requests[1]["instructions"]);
    }
}
