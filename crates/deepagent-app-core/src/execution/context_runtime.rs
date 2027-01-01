use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use deepagent_context::{CompactionKeepWindow, ContextManifest, ContextPolicy, HeuristicTokenizer};
use deepagent_core::clock::Clock;
use deepagent_core::error::{CoreError, Result};
use deepagent_core::event::{Event, EventPayload};
use deepagent_core::id::SessionId;
use deepagent_core::message::Message;
use deepagent_core::response_item::ResponseInputItem;
use deepagent_hooks::{
    HookContext, HookData, HookOutcome, HookPoint, HookRegistry, PermissionRules,
};
use deepagent_models::{ModelClient, ToolSchema};
use deepagent_persistence::event_store::SessionVersion;
use deepagent_persistence::Database;
use deepagent_runtime::{
    CompactionFailure, CompactionOutcome, CompactionTrigger, PrefireNote, ReactiveCompaction,
    ReactiveContextCompactor,
};

use crate::knowledge_service::KnowledgeService;
use crate::plugin_runtime::{PluginOutputStyleEntry, PluginRuntimeProjection};
use crate::settings::{SandboxMode, SettingsService};
use crate::skill_catalog_reminder::SkillCatalogSendState;
use crate::system_context::build_context_pack_snapshot;
use crate::tool_manifest::{deferred_tools_announcement, ToolManifest};

#[cfg(test)]
#[path = "context_runtime/memory_surface_acceptance_tests.rs"]
mod memory_surface;

#[cfg(all(test, windows))]
#[path = "context_runtime/h111_tests.rs"]
mod h111_tests;

pub(crate) type RemoteContextFuture = Pin<Box<dyn Future<Output = Result<Option<String>>> + Send>>;
pub(crate) type RemoteContextFactory = Arc<dyn Fn(String) -> RemoteContextFuture + Send + Sync>;

pub(crate) struct SessionSurfaceStore {
    pub db: Arc<Database>,
    pub session_id: SessionId,
}

impl deepagent_runtime::ContextSurfacePersistence for SessionSurfaceStore {
    fn load_cache_diagnostics(
        &self,
        cache_scope_fingerprint: &str,
    ) -> Result<Option<deepagent_models::cache_diagnostics::CachePrefixDiagnostics>> {
        deepagent_persistence::run_store::RunStore::new(&self.db)
            .latest_model_cache_diagnostics(&self.session_id.to_string(), cache_scope_fingerprint)?
            .map(|value| serde_json::from_value(value).map_err(Into::into))
            .transpose()
    }
    fn record_context_attachment(&self, item: &ResponseInputItem) -> Result<()> {
        let clock = deepagent_core::clock::SystemClock;
        let mut session = deepagent_session::Session::recover(&self.db, &clock, self.session_id)?;
        session.append_response_item(item.clone())?;
        Ok(())
    }

    fn record_todo_reminder_progress(
        &self,
        turns_since_todo_write: u64,
        turns_since_todo_reminder: u64,
    ) -> Result<()> {
        let clock = deepagent_core::clock::SystemClock;
        let mut session = deepagent_session::Session::recover(&self.db, &clock, self.session_id)?;
        session.append(EventPayload::TodoReminderProgress {
            version: 1,
            turns_since_todo_write,
            turns_since_todo_reminder,
        })?;
        Ok(())
    }

    fn replace_tool_results(
        &self,
        strategy: &str,
        replacements: &[(String, String)],
    ) -> Result<()> {
        if replacements.is_empty() {
            return Ok(());
        }
        let events = deepagent_persistence::event_store::EventStore::new(&self.db)
            .load_session(self.session_id)?;
        let mut patches = Vec::new();
        for (call_id, output) in replacements {
            let source_sequence = events
                .iter()
                .rev()
                .find_map(|event| match &event.payload {
                    EventPayload::ResponseItemAppended {
                        item:
                            ResponseInputItem::FunctionCallOutput { call_id: id, .. }
                            | ResponseInputItem::CustomToolCallOutput { call_id: id, .. },
                        ..
                    } if id == call_id => Some(event.sequence),
                    EventPayload::ToolCallCompleted { call_id: id, .. } if id == call_id => {
                        Some(event.sequence)
                    }
                    _ => None,
                })
                .ok_or_else(|| {
                    CoreError::invalid(format!("cannot replace unpersisted tool output {call_id}"))
                })?;
            patches.push(deepagent_core::event::ToolResultReplacement {
                source_sequence,
                call_id: call_id.clone(),
                replacement_output: output.clone(),
            });
        }
        let clock = deepagent_core::clock::SystemClock;
        let mut session = deepagent_session::Session::recover(&self.db, &clock, self.session_id)?;
        session.append(EventPayload::ContextSurfacePatched {
            version: 1,
            strategy: strategy.to_string(),
            replacements: patches,
        })?;
        Ok(())
    }

    fn record_snip(&self, tags: &[String]) -> Result<()> {
        let clock = deepagent_core::clock::SystemClock;
        let mut session = deepagent_session::Session::recover(&self.db, &clock, self.session_id)?;
        session.append(EventPayload::ContextSnipped {
            tags: tags.to_vec(),
        })?;
        Ok(())
    }
}

pub(crate) struct HookedReactiveContextCompactor {
    client: Arc<ModelClient>,
    model: String,
    hooks: Arc<HookRegistry>,
    session_id: SessionId,
    /// Where this session's durable event log lives. A compaction that is only
    /// adopted in memory is paid for again by the next run, so the boundary has
    /// to be written here, at the moment it is produced.
    db: Arc<Database>,
    breaker: Mutex<CompactionBreaker>,
    call_usage_sink: Option<Arc<dyn deepagent_models::usage::CallUsageSink>>,
}

fn compaction_custom_instructions(report: &deepagent_hooks::HookReport) -> Result<Option<String>> {
    if report.additional_context.is_empty() {
        return Ok(None);
    }
    serde_json::to_string(&serde_json::json!({
        "kind":"compaction_hook_instructions","version":1,"event":"PreCompact",
        "trust":"hook_output_unprivileged","truncated":report.context_truncated,
        "contexts":report.additional_context,
    }))
    .map(Some)
    .map_err(Into::into)
}

/// Unified debounce + circuit breaker across the run's reactive compactions
/// (Phase E). Prevents overflow→compact→overflow loops from thrashing: a
/// cooldown window between attempts, and a trip after repeated ineffective
/// compactions (token count failed to shrink).
#[derive(Debug, Default)]
struct CompactionBreaker {
    last_attempt: Option<std::time::Instant>,
    ineffective_attempts: u32,
    tripped: bool,
}

impl CompactionBreaker {
    const COOLDOWN: std::time::Duration = std::time::Duration::from_secs(15);
    // Trip after this many consecutive ineffective compactions. Aligned with
    // Claude Code autoCompact.ts::MAX_CONSECUTIVE_AUTOCOMPACT_FAILURES (3).
    const MAX_INEFFECTIVE: u32 = 3;

    fn admit(&mut self) -> bool {
        if self.tripped {
            return false;
        }
        if let Some(last) = self.last_attempt {
            if last.elapsed() < Self::COOLDOWN {
                return false;
            }
        }
        self.last_attempt = Some(std::time::Instant::now());
        true
    }

    fn record_ineffective(&mut self) {
        self.ineffective_attempts += 1;
        if self.ineffective_attempts >= Self::MAX_INEFFECTIVE {
            self.tripped = true;
        }
    }

    fn record_success(&mut self) {
        self.ineffective_attempts = 0;
    }
}

impl HookedReactiveContextCompactor {
    pub(crate) fn new(
        client: Arc<ModelClient>,
        model: String,
        hooks: Arc<HookRegistry>,
        session_id: SessionId,
        db: Arc<Database>,
    ) -> Self {
        Self {
            client,
            model,
            hooks,
            session_id,
            db,
            breaker: Mutex::new(CompactionBreaker::default()),
            call_usage_sink: None,
        }
    }

    pub(crate) fn with_call_usage_sink(
        mut self,
        sink: Arc<dyn deepagent_models::usage::CallUsageSink>,
    ) -> Self {
        self.call_usage_sink = Some(sink);
        self
    }

    fn model_compactor(&self, custom: Option<&str>) -> deepagent_context::ModelCompactor {
        let mut compactor =
            deepagent_context::ModelCompactor::new(self.client.clone(), self.model.clone());
        if let Some(custom) = custom {
            compactor = compactor.with_custom_instructions(custom);
        }
        match &self.call_usage_sink {
            Some(sink) => compactor.with_call_usage_sink(sink.clone()),
            None => compactor,
        }
    }

    /// The durable strategy label for a boundary this compactor produced.
    ///
    /// Mirrors what the run loop names the same adoption in its live event
    /// (`model_agent.rs`), so the streamed marker and the replayed timeline row
    /// cannot disagree about what happened.
    fn boundary_strategy(trigger: CompactionTrigger) -> &'static str {
        match trigger {
            CompactionTrigger::AutoCompactThreshold => {
                deepagent_core::compaction_strategy::PROACTIVE_THRESHOLD
            }
            CompactionTrigger::ContextOverflow => {
                deepagent_core::compaction_strategy::REACTIVE_MODEL
            }
        }
    }

    /// Summarize a compaction `zone` (the older turns being replaced) into a
    /// structured block via the model compactor, appending the working-set
    /// re-injection (modified files, failed checks, invoked skills). Shared by
    /// the synchronous stage-2 compaction and the prefire pass-1.
    ///
    /// Returns the block plus what the summary call cost: the run loop never
    /// sees that request, so this is the only place its tokens can be captured.
    async fn summarize_zone(
        &self,
        zone: &[Message],
        custom: Option<&str>,
    ) -> Result<(String, deepagent_models::Usage, Option<String>)> {
        let (_, items) = deepagent_models::response_items_from_messages(zone);
        self.summarize_response_item_zone_cancelled(&items, None, custom)
            .await
            .map_err(|failure| failure.error)
    }

    async fn dispatch_compaction_hook(
        &self,
        context: HookContext,
        cancel: Option<Arc<AtomicBool>>,
        usage: deepagent_models::Usage,
    ) -> std::result::Result<HookOutcome, CompactionFailure> {
        self.dispatch_compaction_report(context, cancel, usage)
            .await
            .map(|report| report.outcome)
    }

    async fn dispatch_compaction_report(
        &self,
        context: HookContext,
        cancel: Option<Arc<AtomicBool>>,
        usage: deepagent_models::Usage,
    ) -> std::result::Result<deepagent_hooks::HookReport, CompactionFailure> {
        let result = if let Some(cancel) = cancel {
            self.hooks
                .dispatch_report(&context, deepagent_tools::ToolExecutionContext::new(cancel))
                .await
        } else {
            self.hooks.dispatch_report_bound(&context).await
        };
        result.map_err(|error| CompactionFailure::new(error, usage))
    }

    async fn summarize_response_item_zone_cancelled(
        &self,
        zone: &[ResponseInputItem],
        cancel: Option<Arc<AtomicBool>>,
        custom: Option<&str>,
    ) -> std::result::Result<(String, deepagent_models::Usage, Option<String>), CompactionFailure>
    {
        if cancel
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::Acquire))
        {
            return Err(CompactionFailure::new(
                CoreError::other("request cancelled by user"),
                deepagent_models::Usage::default(),
            ));
        }
        let store = crate::session_memory::SessionMemoryStore::new(self.db.clone());
        if let Some(note) = custom
            .is_none()
            .then(|| crate::session_memory::note_for_response_zone(&store, self.session_id, zone))
            .flatten()
        {
            let summary = crate::input_runtime::with_transcript_pointer(
                format!("Session notes maintained during this conversation:\n{note}"),
                &self.db.session_transcript_dir(self.session_id),
            );
            return Ok((summary, deepagent_models::Usage::default(), None));
        }
        let rendered = render_summary_groups(zone);
        let goal = latest_user_content_from_response_items(zone).unwrap_or_default();
        let (summary, usage, response_id) = self
            .model_compactor(custom)
            .summarize_checkpoint(
                &goal,
                &deepagent_context::TaskSummary::default(),
                &rendered,
                cancel.clone(),
            )
            .await
            .map_err(|failure| CompactionFailure::new(failure.error, failure.usage))?;
        if cancel
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::Acquire))
        {
            return Err(CompactionFailure::new(
                CoreError::other("request cancelled by user"),
                usage,
            ));
        }
        let mut summary_block = summary.to_context_block();
        if let Some(reinjection) = compaction_reinjection_block_from_items(zone) {
            summary_block.push_str("\n\n");
            summary_block.push_str(&reinjection);
        }
        Ok((
            crate::input_runtime::with_transcript_pointer(
                summary_block,
                &self.db.session_transcript_dir(self.session_id),
            ),
            usage,
            response_id,
        ))
    }

    async fn compact_response_items_inner(
        &self,
        instructions: Option<&str>,
        items: &[ResponseInputItem],
        trigger: CompactionTrigger,
        cancel: Option<Arc<AtomicBool>>,
        approve: Option<&(dyn for<'candidate> Fn(&'candidate ReactiveCompaction) -> bool + Sync)>,
    ) -> std::result::Result<CompactionOutcome, CompactionFailure> {
        if cancel
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::Acquire))
        {
            return Err(CompactionFailure::new(
                CoreError::other("request cancelled by user"),
                deepagent_models::Usage::default(),
            ));
        }
        if !self
            .breaker
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .admit()
        {
            return Ok(CompactionOutcome::none());
        }
        let Some(mut split) = pairing_safe_response_item_compaction_split(items) else {
            return Ok(CompactionOutcome::none());
        };
        let expected_version = deepagent_persistence::event_store::EventStore::new(&self.db)
            .session_version(self.session_id)
            .map_err(|error| CompactionFailure::new(error, deepagent_models::Usage::default()))?;
        if approve.is_some() {
            // Keep the live user boundary and therefore the tool round following it.
            if let Some(user) = items.iter().rposition(|item| {
                matches!(item,
                    ResponseInputItem::Message { role, .. }
                        | ResponseInputItem::InputMessage { role, .. } if role == "user"
                )
            }) {
                split = split.min(user);
            }
            if split == 0 {
                return Ok(CompactionOutcome::none());
            }
        }
        self.compact_native_cut(
            instructions,
            items,
            split,
            trigger.as_str(),
            Self::boundary_strategy(trigger),
            expected_version,
            cancel,
            approve,
        )
        .await
    }

    /// Read the version before the window: a concurrent append must invalidate
    /// the candidate even when it races the model request or a hook.
    pub(crate) async fn compact_manual(
        &self,
        cancel: Arc<AtomicBool>,
    ) -> Result<Option<ReactiveCompaction>> {
        let store = deepagent_persistence::event_store::EventStore::new(&self.db);
        let expected = store.session_version(self.session_id)?;
        let events = store.load_model_window(self.session_id)?;
        let origin = self
            .client
            .model_origin(&self.model)
            .ok_or_else(|| CoreError::invalid("missing compaction model attribution"))?;
        let items = crate::input_runtime::compaction_items_for_route(&events, &origin);
        let Some(split) = manual_cut(&items) else {
            return Ok(None);
        };
        self.compact_native_cut(
            None,
            &items,
            split,
            "manual",
            deepagent_core::compaction_strategy::MANUAL,
            expected,
            Some(cancel),
            None,
        )
        .await
        .map(|outcome| outcome.compaction)
        .map_err(|failure| failure.error)
    }

    #[allow(clippy::too_many_arguments)]
    async fn compact_native_cut(
        &self,
        instructions: Option<&str>,
        items: &[ResponseInputItem],
        split: usize,
        trigger: &str,
        strategy: &str,
        expected_version: SessionVersion,
        cancel: Option<Arc<AtomicBool>>,
        approve: Option<&(dyn for<'candidate> Fn(&'candidate ReactiveCompaction) -> bool + Sync)>,
    ) -> std::result::Result<CompactionOutcome, CompactionFailure> {
        let before = self
            .dispatch_compaction_report(
                HookContext::new(
                    self.session_id,
                    HookPoint::BeforeCompact,
                    HookData::Compact {
                        trigger: trigger.to_string(),
                        summary: None,
                    },
                ),
                cancel.clone(),
                deepagent_models::Usage::default(),
            )
            .await?;
        if matches!(
            before.outcome,
            HookOutcome::Deny { .. } | HookOutcome::Ask { .. }
        ) {
            return Ok(CompactionOutcome::none());
        }
        let custom = compaction_custom_instructions(&before)
            .map_err(|error| CompactionFailure::new(error, Default::default()))?;
        let count = |items: &[ResponseInputItem]| self.measure_native_items(instructions, items);
        let tokens_before = count(items);
        let (summary_block, summary_usage, compaction_response_id) = self
            .summarize_response_item_zone_cancelled(
                &items[..split],
                cancel.clone(),
                custom.as_deref(),
            )
            .await?;
        let (compacted_items, tokens_after) = measured_window(
            items,
            split,
            &summary_block,
            tokens_before,
            count,
            &crate::pin_history::load(&self.db, self.session_id)
                .map_err(|error| CompactionFailure::new(error, summary_usage))?,
        );
        if tokens_after >= tokens_before {
            self.breaker
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .record_ineffective();
            return Ok(CompactionOutcome::observed(summary_usage));
        }
        let messages =
            deepagent_models::messages_from_response_items(instructions, &compacted_items);
        let compacted = ReactiveCompaction {
            messages,
            response_items: Some(compacted_items),
            tokens_before,
            tokens_after,
            summary: summary_block.clone(),
            usage: summary_usage,
        };
        if approve.is_some_and(|approve| !approve(&compacted)) {
            self.breaker
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .record_ineffective();
            return Ok(CompactionOutcome::observed(summary_usage));
        }
        let post = self
            .dispatch_compaction_hook(
                HookContext::new(
                    self.session_id,
                    HookPoint::PostCompact,
                    HookData::Compact {
                        trigger: trigger.to_string(),
                        summary: Some(summary_block.clone()),
                    },
                ),
                cancel.clone(),
                summary_usage,
            )
            .await?;
        if matches!(post, HookOutcome::Deny { .. } | HookOutcome::Ask { .. }) {
            return Ok(CompactionOutcome::observed(summary_usage));
        }
        if cancel
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::Acquire))
        {
            return Err(CompactionFailure::new(
                CoreError::other("request cancelled by user"),
                summary_usage,
            ));
        }
        let replacement_history = compacted.response_items.as_deref().unwrap_or_default();
        if !self
            .record_native_boundary(
                strategy,
                tokens_before,
                tokens_after,
                &summary_block,
                &items[split..],
                replacement_history,
                expected_version,
                summary_usage,
                compaction_response_id,
            )
            .map_err(|error| CompactionFailure::new(error, summary_usage))?
        {
            return Ok(CompactionOutcome::observed(summary_usage));
        }
        self.breaker
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .record_success();
        Ok(CompactionOutcome::adopted(compacted))
    }

    async fn prefire_pass1_response_items_inner(
        &self,
        items: &[ResponseInputItem],
        cancel: Option<Arc<AtomicBool>>,
    ) -> std::result::Result<Option<PrefireNote>, CompactionFailure> {
        if cancel
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::Acquire))
        {
            return Err(CompactionFailure::new(
                CoreError::other("request cancelled by user"),
                deepagent_models::Usage::default(),
            ));
        }
        let Some(split) = pairing_safe_response_item_compaction_split(items) else {
            return Ok(None);
        };
        let (summary_block, summary_usage, compaction_response_id) = self
            .summarize_response_item_zone_cancelled(&items[..split], cancel.clone(), None)
            .await?;
        if cancel
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::Acquire))
        {
            return Err(CompactionFailure::new(
                CoreError::other("request cancelled by user"),
                summary_usage,
            ));
        }
        Ok(Some(PrefireNote {
            compaction_response_id,
            note: summary_block,
            prefix_end: split,
            fingerprint: fingerprint_prefix(&items[..split]),
            usage: summary_usage,
        }))
    }

    async fn apply_prefire_response_items_inner(
        &self,
        note: &PrefireNote,
        instructions: Option<&str>,
        items: &[ResponseInputItem],
        cancel: Option<Arc<AtomicBool>>,
    ) -> std::result::Result<CompactionOutcome, CompactionFailure> {
        if cancel
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::Acquire))
        {
            return Err(CompactionFailure::new(
                CoreError::other("request cancelled by user"),
                note.usage,
            ));
        }
        if note.prefix_end == 0
            || note.prefix_end > items.len()
            || fingerprint_prefix(&items[..note.prefix_end]) != note.fingerprint
        {
            return Ok(CompactionOutcome::observed(note.usage));
        }
        let expected_version = deepagent_persistence::event_store::EventStore::new(&self.db)
            .session_version(self.session_id)
            .map_err(|error| CompactionFailure::new(error, note.usage))?;
        let before = self
            .dispatch_compaction_report(
                HookContext::new(
                    self.session_id,
                    HookPoint::BeforeCompact,
                    HookData::Compact {
                        trigger: CompactionTrigger::AutoCompactThreshold.as_str().to_string(),
                        summary: None,
                    },
                ),
                cancel.clone(),
                note.usage,
            )
            .await?;
        if matches!(
            before.outcome,
            HookOutcome::Deny { .. } | HookOutcome::Ask { .. }
        ) {
            return Ok(CompactionOutcome::observed(note.usage));
        }
        let custom = compaction_custom_instructions(&before)
            .map_err(|error| CompactionFailure::new(error, note.usage))?;
        let mut usage = note.usage;
        let (summary, compaction_response_id) = if custom.is_some() {
            // Pass-1 ran before this side-effectful hook. Regenerate the actual
            // source prefix once; a cached summary cannot honor missing facts.
            let (summary, spent, response_id) = self
                .summarize_response_item_zone_cancelled(
                    &items[..note.prefix_end],
                    cancel.clone(),
                    custom.as_deref(),
                )
                .await
                .map_err(|failure| {
                    usage.absorb(failure.usage);
                    CompactionFailure::new(failure.error, usage)
                })?;
            usage.absorb(spent);
            (summary, response_id)
        } else {
            (note.note.clone(), note.compaction_response_id.clone())
        };
        let tokens_before = self.measure_native_items(instructions, items);
        let tail = &items[note.prefix_end..];
        let (compacted_items, tokens_after) = measured_window(
            items,
            note.prefix_end,
            &summary,
            tokens_before,
            |candidate| self.measure_native_items(instructions, candidate),
            &crate::pin_history::load(&self.db, self.session_id)
                .map_err(|error| CompactionFailure::new(error, usage))?,
        );
        if tokens_after >= tokens_before {
            return Ok(CompactionOutcome::observed(usage));
        }
        let post = self
            .dispatch_compaction_hook(
                HookContext::new(
                    self.session_id,
                    HookPoint::PostCompact,
                    HookData::Compact {
                        trigger: CompactionTrigger::AutoCompactThreshold.as_str().to_string(),
                        summary: Some(summary.clone()),
                    },
                ),
                cancel.clone(),
                usage,
            )
            .await?;
        if matches!(post, HookOutcome::Deny { .. } | HookOutcome::Ask { .. }) {
            return Ok(CompactionOutcome::observed(usage));
        }
        if cancel
            .as_ref()
            .is_some_and(|flag| flag.load(Ordering::Acquire))
        {
            return Err(CompactionFailure::new(
                CoreError::other("request cancelled by user"),
                usage,
            ));
        }
        if !self
            .record_native_boundary(
                deepagent_core::compaction_strategy::PREFIRE_PASS2,
                tokens_before,
                tokens_after,
                &summary,
                tail,
                &compacted_items,
                expected_version,
                usage,
                compaction_response_id,
            )
            .map_err(|error| CompactionFailure::new(error, usage))?
        {
            return Ok(CompactionOutcome::observed(usage));
        }
        let messages =
            deepagent_models::messages_from_response_items(instructions, &compacted_items);
        Ok(CompactionOutcome::adopted(ReactiveCompaction {
            messages,
            response_items: Some(compacted_items),
            tokens_before,
            tokens_after,
            summary,
            usage,
        }))
    }

    fn measure_native_items(&self, instructions: Option<&str>, items: &[ResponseInputItem]) -> u64 {
        let request = deepagent_models::ResponseRequest::from_response_items(
            self.model.clone(),
            instructions.map(str::to_owned),
            items.to_vec(),
        );
        let valid_images = self
            .client
            .validate_response_image_contract(&request)
            .is_ok();
        let reserve = self.client.image_token_reserve(&self.model);
        deepagent_context::meter::measure_budgeted_response_request(
            &self.client,
            &request,
            |attachment| {
                if valid_images
                    && deepagent_runtime::AttachmentDataResolver::is_resolvable(
                        &crate::attachment_service::FileAttachmentResolver,
                        attachment,
                    )
                {
                    reserve
                } else {
                    0
                }
            },
        )
        .total() as u64
    }

    #[allow(clippy::too_many_arguments)]
    fn record_native_boundary(
        &self,
        strategy: &str,
        before: u64,
        after: u64,
        summary: &str,
        tail: &[ResponseInputItem],
        replacement_history: &[ResponseInputItem],
        expected: SessionVersion,
        usage: deepagent_models::Usage,
        compaction_response_id: Option<String>,
    ) -> Result<bool> {
        let store = deepagent_persistence::event_store::EventStore::new(&self.db);
        let events = store.load_model_window(self.session_id)?;
        let origin = self.client.model_origin(&self.model);
        // Check the reconstructed sections rather than comparing delta text
        // to a full snapshot. A stale live prefix must not rewrite host state.
        let durable = crate::input_runtime::response_items_from_events(&events);
        if !baseline_matches(&durable, replacement_history) {
            tracing::info!(session_id=%self.session_id, "discarded compaction with a conflicting runtime snapshot");
            return Ok(false);
        }
        let cut = crate::input_runtime::sequence_of_route_tail(&events, tail, origin.as_ref())
            .ok_or_else(|| {
                CoreError::invalid("cannot resolve native compaction tail in durable session log")
            })?;
        install_window(
            &self.db,
            self.session_id,
            strategy,
            before,
            after,
            summary,
            cut,
            replacement_history.to_vec(),
            expected,
            usage,
            compaction_response_id,
            origin,
            &events,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn record_durable_boundary(
        &self,
        strategy: &str,
        before: u64,
        after: u64,
        summary: &str,
        first_kept: Option<&Message>,
        replacement_messages: &[Message],
        expected: SessionVersion,
        usage: deepagent_models::Usage,
        compaction_response_id: Option<String>,
    ) -> Result<bool> {
        let store = deepagent_persistence::event_store::EventStore::new(&self.db);
        let events = store.load_model_window(self.session_id)?;
        let Some(cut) =
            first_kept.and_then(|kept| crate::input_runtime::sequence_of_message(&events, kept))
        else {
            // An unpersisted subagent seed may be summarized locally, but must
            // never install a boundary over another session's transcript.
            return Ok(store.session_version(self.session_id)? == expected);
        };
        let (_, history) = deepagent_models::response_items_from_messages(replacement_messages);
        install_window(
            &self.db,
            self.session_id,
            strategy,
            before,
            after,
            summary,
            cut,
            history,
            expected,
            usage,
            compaction_response_id,
            None,
            &events,
        )
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn install_window(
    db: &Database,
    session_id: SessionId,
    strategy: &str,
    before: u64,
    after: u64,
    summary: &str,
    cut: u64,
    replacement_history: Vec<ResponseInputItem>,
    expected: SessionVersion,
    usage: deepagent_models::Usage,
    compaction_response_id: Option<String>,
    origin: Option<deepagent_core::event::ModelOrigin>,
    events: &[Event],
) -> Result<bool> {
    let checkpoint_id = deepagent_core::id::EventId::new().to_string();
    let checkpoint = deepagent_core::event::CompactionCheckpoint {
        window_id: format!("{}-{checkpoint_id}", session_id),
        checkpoint_id,
        session_id,
        generation_before: expected.generation,
        generation_after: expected.generation,
        source_last_sequence: expected.last_sequence,
        source_event_count: expected.event_count,
        source_history_digest: expected.digest_label(),
        user_tag_high_water: crate::input_runtime::model_user_high_water(events).max(
            deepagent_runtime::snip::user_tag_high_water(&replacement_history),
        ),
        origin,
        summary: summary.to_owned(),
        replacement_history,
        first_kept_sequence: cut,
        retained_context: deepagent_core::event::RetainedContext {
            retain_across_windows: true,
            retain_in_children: false,
            max_tokens: ContextPolicy::KEEP_WINDOW.max_tokens,
            keep_tool_pair: true,
        },
        window_number: expected.window_number.saturating_add(1),
        compaction_response_id,
        latest_token_usage: Some(serde_json::to_value(usage)?),
        resume_metadata: Some(crate::input_runtime::checkpoint_resume_metadata(
            db, session_id, events, strategy,
        )?),
    };
    let installed = deepagent_persistence::event_store::EventStore::new(db).install_compaction(
        expected,
        checkpoint,
        before,
        after,
        strategy,
        deepagent_core::clock::SystemClock.now(),
    )?;
    if !installed {
        tracing::info!(session_id=%session_id,"discarded stale compaction candidate");
    }
    Ok(installed)
}

/// Key speculative summaries by the complete serialized prefix. Rendered
/// prose loses attachment identities, private reasoning and tool metadata.
fn fingerprint_prefix<T: serde::Serialize>(items: &[T]) -> u64 {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    serde_json::to_writer(&mut hash, items).expect("serializable history items");
    u64::from_le_bytes(hash.finalize()[..8].try_into().unwrap())
}

#[async_trait]
impl ReactiveContextCompactor for HookedReactiveContextCompactor {
    async fn compact(
        &self,
        messages: &[Message],
        trigger: CompactionTrigger,
    ) -> Result<Option<ReactiveCompaction>> {
        // Unified debounce / circuit breaker (Phase E): refuse to thrash.
        if !self
            .breaker
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .admit()
        {
            return Ok(None);
        }

        let system_end = messages
            .iter()
            .take_while(|message| message.role == deepagent_core::message::Role::System)
            .count();
        let body = &messages[system_end..];
        let Some(split) = pairing_safe_compaction_split(body) else {
            return Ok(None);
        };
        let expected_version = match deepagent_persistence::event_store::EventStore::new(&self.db)
            .session_version(self.session_id)
        {
            Ok(version) => version,
            Err(error) => {
                tracing::warn!(%error, "cannot capture session version before compaction");
                return Ok(None);
            }
        };

        let before = self
            .hooks
            .dispatch_report_bound(&HookContext::new(
                self.session_id,
                HookPoint::BeforeCompact,
                HookData::Compact {
                    trigger: trigger.as_str().to_string(),
                    summary: None,
                },
            ))
            .await?;
        if matches!(
            before.outcome,
            HookOutcome::Deny { .. } | HookOutcome::Ask { .. }
        ) {
            return Ok(None);
        }
        let custom = compaction_custom_instructions(&before)?;

        let counter = HeuristicTokenizer::new();
        let count = |items: &[Message]| {
            items
                .iter()
                .map(|message| {
                    deepagent_context::TokenCounter::count(
                        &counter,
                        &render_message_for_compaction(message),
                    )
                })
                .sum::<usize>() as u64
        };
        let tokens_before = count(messages);

        let pins = crate::pin_history::load(&self.db, self.session_id)?;
        // Stage 1 — micro-compact (Claude parity): clear the BODIES of
        // historical tool results inside the compacted zone while keeping
        // the conversation and tool-call pairing intact. Cheap (no model
        // call) and reversible in spirit — the model can re-run a tool if it
        // really needs the data again. Only when this alone does not free
        // enough space do we pay for a full summary.
        if let Some((micro_messages, cleared)) = (custom.is_none()
            && pins.values().all(|group| group.len() == 1))
        .then(|| micro_compact_tool_results(messages, system_end, split))
        .flatten()
        {
            let tokens_after = count(&micro_messages);
            // Accept when it frees at least ~20% of the estimate.
            if tokens_after.saturating_mul(10) <= tokens_before.saturating_mul(8) {
                let boundary =
                    format!("[micro-compact] cleared {cleared} historical tool result(s)");
                self.breaker
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .record_success();
                self.hooks
                    .dispatch(&HookContext::new(
                        self.session_id,
                        HookPoint::PostCompact,
                        HookData::Compact {
                            trigger: deepagent_core::compaction_strategy::MICRO_COMPACT.to_string(),
                            summary: Some(boundary.clone()),
                        },
                    ))
                    .await?;
                return Ok(Some(ReactiveCompaction {
                    messages: micro_messages,
                    response_items: None,
                    tokens_before,
                    tokens_after,
                    summary: boundary,
                    // Micro-compaction drops stale tool results locally; no model
                    // call, so nothing to bill.
                    usage: deepagent_models::Usage::default(),
                }));
            }
        }

        // Stage 2 — full structured summary of the compacted zone.
        let (summary_block, summary_usage, compaction_response_id) = self
            .summarize_zone(&body[..split], custom.as_deref())
            .await?;

        let mut compacted = Vec::with_capacity(system_end + 1 + body.len() - split);
        compacted.extend_from_slice(&messages[..system_end]);
        compacted.push(Message::user(format!(
            "[Earlier conversation compacted to summary]\n{summary_block}"
        )));
        compacted.extend_from_slice(&body[split..]);
        crate::pin_history::retain_legacy(&mut compacted, system_end, &pins);

        let tokens_after = count(&compacted);
        if tokens_after >= tokens_before {
            self.breaker
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .record_ineffective();
            return Ok(None);
        }
        self.breaker
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .record_success();

        self.hooks
            .dispatch(&HookContext::new(
                self.session_id,
                HookPoint::PostCompact,
                HookData::Compact {
                    trigger: trigger.as_str().to_string(),
                    summary: Some(summary_block.clone()),
                },
            ))
            .await?;

        if !self.record_durable_boundary(
            Self::boundary_strategy(trigger),
            tokens_before,
            tokens_after,
            &summary_block,
            body.get(split),
            &compacted,
            expected_version,
            summary_usage,
            compaction_response_id,
        )? {
            return Ok(None);
        }

        Ok(Some(ReactiveCompaction {
            messages: compacted,
            response_items: None,
            tokens_before,
            tokens_after,
            summary: summary_block,
            usage: summary_usage,
        }))
    }

    async fn compact_response_items(
        &self,
        instructions: Option<&str>,
        items: &[ResponseInputItem],
        trigger: CompactionTrigger,
    ) -> Result<Option<ReactiveCompaction>> {
        self.compact_response_items_inner(instructions, items, trigger, None, None)
            .await
            .map(|outcome| outcome.compaction)
            .map_err(|failure| failure.error)
    }

    async fn compact_response_items_cancelled(
        &self,
        instructions: Option<&str>,
        items: &[ResponseInputItem],
        trigger: CompactionTrigger,
        cancel: Option<Arc<AtomicBool>>,
    ) -> std::result::Result<Option<ReactiveCompaction>, CompactionFailure> {
        self.compact_response_items_inner(instructions, items, trigger, cancel, None)
            .await
            .map(|outcome| outcome.compaction)
    }

    async fn compact_response_items_accounted(
        &self,
        instructions: Option<&str>,
        items: &[ResponseInputItem],
        trigger: CompactionTrigger,
        cancel: Option<Arc<AtomicBool>>,
    ) -> std::result::Result<CompactionOutcome, CompactionFailure> {
        self.compact_response_items_inner(instructions, items, trigger, cancel, None)
            .await
    }

    async fn compact_response_items_with_budget(
        &self,
        instructions: Option<&str>,
        items: &[ResponseInputItem],
        trigger: CompactionTrigger,
        cancel: Option<Arc<AtomicBool>>,
        approve: &(dyn for<'candidate> Fn(&'candidate ReactiveCompaction) -> bool + Sync),
    ) -> std::result::Result<CompactionOutcome, CompactionFailure> {
        self.compact_response_items_inner(instructions, items, trigger, cancel, Some(approve))
            .await
    }

    async fn prefire_pass1(&self, messages: &[Message]) -> Result<Option<PrefireNote>> {
        // Background/speculative: no hook dispatch, no breaker mutation — this
        // does not commit any state (Grok prefire pass-1 reads a snapshot only).
        let system_end = messages
            .iter()
            .take_while(|m| m.role == deepagent_core::message::Role::System)
            .count();
        let body = &messages[system_end..];
        let Some(split) = pairing_safe_compaction_split(body) else {
            return Ok(None);
        };
        let prefix_end = system_end + split;
        let (summary_block, summary_usage, compaction_response_id) =
            self.summarize_zone(&body[..split], None).await?;
        Ok(Some(PrefireNote {
            compaction_response_id,
            note: summary_block,
            prefix_end,
            fingerprint: fingerprint_prefix(&messages[..prefix_end]),
            usage: summary_usage,
        }))
    }

    async fn prefire_pass1_response_items(
        &self,
        _instructions: Option<&str>,
        items: &[ResponseInputItem],
    ) -> Result<Option<PrefireNote>> {
        self.prefire_pass1_response_items_inner(items, None)
            .await
            .map_err(|failure| failure.error)
    }

    async fn prefire_pass1_response_items_cancelled(
        &self,
        _instructions: Option<&str>,
        items: &[ResponseInputItem],
        cancel: Option<Arc<AtomicBool>>,
    ) -> std::result::Result<Option<PrefireNote>, CompactionFailure> {
        self.prefire_pass1_response_items_inner(items, cancel).await
    }

    async fn apply_prefire(
        &self,
        note: &PrefireNote,
        messages: &[Message],
    ) -> Result<Option<ReactiveCompaction>> {
        // Validity: the cached note only summarizes `messages[..prefix_end]`, so
        // that exact prefix must still be present (Grok fingerprint check;
        // edit/rewind/branch invalidates it).
        if note.prefix_end == 0 || note.prefix_end > messages.len() {
            return Ok(None);
        }
        if fingerprint_prefix(&messages[..note.prefix_end]) != note.fingerprint {
            return Ok(None);
        }
        let expected_version = match deepagent_persistence::event_store::EventStore::new(&self.db)
            .session_version(self.session_id)
        {
            Ok(version) => version,
            Err(error) => {
                tracing::warn!(%error, "cannot capture session version before prefire compaction");
                return Ok(None);
            }
        };
        let system_end = messages
            .iter()
            .take_while(|m| m.role == deepagent_core::message::Role::System)
            .count();
        if system_end > note.prefix_end {
            return Ok(None);
        }
        let before = self
            .hooks
            .dispatch_report_bound(&HookContext::new(
                self.session_id,
                HookPoint::BeforeCompact,
                HookData::Compact {
                    trigger: CompactionTrigger::AutoCompactThreshold.as_str().to_string(),
                    summary: None,
                },
            ))
            .await?;
        if matches!(
            before.outcome,
            HookOutcome::Deny { .. } | HookOutcome::Ask { .. }
        ) {
            return Ok(None);
        }
        let custom = compaction_custom_instructions(&before)?;
        let mut usage = note.usage;
        let (summary, compaction_response_id) = if custom.is_some() {
            let (summary, spent, response_id) = self
                .summarize_zone(&messages[system_end..note.prefix_end], custom.as_deref())
                .await?;
            usage.absorb(spent);
            (summary, response_id)
        } else {
            (note.note.clone(), note.compaction_response_id.clone())
        };

        let counter = HeuristicTokenizer::new();
        let count = |items: &[Message]| {
            items
                .iter()
                .map(|message| {
                    deepagent_context::TokenCounter::count(
                        &counter,
                        &render_message_for_compaction(message),
                    )
                })
                .sum::<usize>() as u64
        };
        let tokens_before = count(messages);

        // Pass-2: system prefix + cached NOTE₁ + verbatim live tail.
        let tail = &messages[note.prefix_end..];
        let mut compacted = Vec::with_capacity(system_end + 1 + tail.len());
        compacted.extend_from_slice(&messages[..system_end]);
        compacted.push(Message::user(format!(
            "[Earlier conversation compacted to summary]\n{summary}"
        )));
        compacted.extend_from_slice(tail);
        let pins = crate::pin_history::load(&self.db, self.session_id)?;
        crate::pin_history::retain_legacy(&mut compacted, system_end, &pins);

        let tokens_after = count(&compacted);
        if tokens_after >= tokens_before {
            return Ok(None);
        }
        self.hooks
            .dispatch(&HookContext::new(
                self.session_id,
                HookPoint::PostCompact,
                HookData::Compact {
                    trigger: CompactionTrigger::AutoCompactThreshold.as_str().to_string(),
                    summary: Some(summary.clone()),
                },
            ))
            .await?;
        if !self.record_durable_boundary(
            deepagent_core::compaction_strategy::PREFIRE_PASS2,
            tokens_before,
            tokens_after,
            &summary,
            tail.first(),
            &compacted,
            expected_version,
            usage,
            compaction_response_id,
        )? {
            return Ok(None);
        }
        Ok(Some(ReactiveCompaction {
            messages: compacted,
            response_items: None,
            tokens_before,
            tokens_after,
            summary,
            // Pass-1 paid for this text; carry the charge to the boundary that
            // uses it.
            usage,
        }))
    }

    async fn apply_prefire_response_items(
        &self,
        note: &PrefireNote,
        instructions: Option<&str>,
        items: &[ResponseInputItem],
    ) -> Result<Option<ReactiveCompaction>> {
        self.apply_prefire_response_items_inner(note, instructions, items, None)
            .await
            .map(|outcome| outcome.compaction)
            .map_err(|failure| failure.error)
    }

    async fn apply_prefire_response_items_cancelled(
        &self,
        note: &PrefireNote,
        instructions: Option<&str>,
        items: &[ResponseInputItem],
        cancel: Option<Arc<AtomicBool>>,
    ) -> std::result::Result<Option<ReactiveCompaction>, CompactionFailure> {
        self.apply_prefire_response_items_inner(note, instructions, items, cancel)
            .await
            .map(|outcome| outcome.compaction)
    }

    async fn apply_prefire_response_items_accounted(
        &self,
        note: &PrefireNote,
        instructions: Option<&str>,
        items: &[ResponseInputItem],
        cancel: Option<Arc<AtomicBool>>,
    ) -> std::result::Result<CompactionOutcome, CompactionFailure> {
        self.apply_prefire_response_items_inner(note, instructions, items, cancel)
            .await
    }
}

/// Stage-1 micro-compact: replace the bodies of Tool-role messages inside
/// `[system_end, system_end + split)` with a small cleared stub, keeping
/// `tool_call_id` pairing intact. Returns the rewritten message list and the
/// number of cleared results, or `None` when nothing was worth clearing.
fn micro_compact_tool_results(
    messages: &[Message],
    system_end: usize,
    split: usize,
) -> Option<(Vec<Message>, usize)> {
    const MIN_CLEAR_CHARS: usize = 240;
    let zone_end = system_end + split;
    let mut cleared = 0usize;
    let mut out = messages.to_vec();
    for message in out.iter_mut().take(zone_end).skip(system_end) {
        if message.role == deepagent_core::message::Role::Tool
            && message.content.chars().count() > MIN_CLEAR_CHARS
        {
            if let Some(receipt) = deepagent_runtime::retire_tool_result_text(
                "unknown",
                message.tool_call_id.as_deref().unwrap_or("unknown"),
                true,
                &message.content,
            ) {
                message.content = receipt;
                cleared += 1;
            }
        }
    }
    (cleared > 0).then_some((out, cleared))
}

/// Choose the compaction cut from the token budget, growing the verbatim tail
/// backwards from the newest entry.
///
/// Claude Code `calculateMessagesToKeepIndex`: keep expanding until the tail
/// carries `min_tokens` **and** `min_text_block_entries` text-bearing entries,
/// and stop at `max_tokens` because a bigger tail is the reason the next request
/// overflows again. `counts` and `text_bearing` measure the same slice entry by
/// entry, which is what lets the `Message` view and the response-item view share
/// this single rule -- and the committed pass and its speculative prefire must
/// share it too, or the prefire note is never reusable and the run pays twice.
fn budgeted_tail_split(
    counts: &[usize],
    text_bearing: &[bool],
    window: CompactionKeepWindow,
) -> Option<usize> {
    let mut split = counts.len();
    let mut tokens = 0usize;
    let mut blocks = 0usize;
    while split > 0 {
        let meets_minimums = tokens >= window.min_tokens && blocks >= window.min_text_block_entries;
        if meets_minimums || tokens >= window.max_tokens {
            break;
        }
        let next = split - 1;
        tokens += counts[next];
        blocks += usize::from(text_bearing[next]);
        split = next;
    }
    // A tail that swallows the whole body frees nothing: no compaction to run.
    (split > 0).then_some(split)
}

/// Walk the cut back until the retained tail does not start on a tool result;
/// its requesting assistant turn has to travel with it, or the provider rejects
/// the request over an orphaned output.
fn retain_whole_tool_pair(
    mut split: usize,
    len: usize,
    is_output: impl Fn(usize) -> bool,
) -> usize {
    while split > 0 && split < len && is_output(split) {
        split -= 1;
    }
    split
}

/// Claude Code `hasTextBlocks`: only prose counts toward the retained *thread*.
/// Tool traffic and reasoning do not, so a tail of tool dumps can never satisfy
/// the text minimum on its own.
fn response_item_carries_text(item: &ResponseInputItem) -> bool {
    match item {
        ResponseInputItem::Message { role, content }
        | ResponseInputItem::InputMessage { role, content, .. } => {
            matches!(role.as_str(), "user" | "assistant") && !content.trim().is_empty()
        }
        _ => false,
    }
}

fn baseline_matches(source: &[ResponseInputItem], candidate: &[ResponseInputItem]) -> bool {
    use deepagent_core::runtime_snapshot::{latest_snapshot, retain_latest_snapshot};
    let mut expected = Vec::new();
    retain_latest_snapshot(source, &mut expected);
    if expected.is_empty() && latest_snapshot(source).is_some() {
        return false; // missing or inconsistent delta baseline
    }
    let mut actual = Vec::new();
    retain_latest_snapshot(candidate, &mut actual);
    expected == actual && (actual.len() == 1 || latest_snapshot(candidate).is_none())
}

/// Keep recent user text independently of tool receipts. A partially kept
/// occurrence keeps its identifier and never revives a discarded media file.
fn retained_user_text(content: &str, budget: usize) -> Option<(String, usize)> {
    use deepagent_context::TokenCounter;
    let counter = HeuristicTokenizer::new();
    let count = |s: &str| counter.count(&format!("user: {s}"));
    let cost = count(content);
    if cost <= budget {
        return Some((content.to_owned(), cost));
    }
    let body = crate::input_runtime::without_user_tag(content);
    let tag = &content[body.len()..];
    let marker = "\n[… truncated …]\n";
    let mut low = 0;
    let mut high = body.len().min(budget.saturating_mul(12));
    let mut best = None;
    while low < high {
        let mid = low + (high - low).div_ceil(2);
        let mut left = mid.div_ceil(2);
        let mut right = body.len() - mid / 2;
        while !body.is_char_boundary(left) {
            left -= 1;
        }
        while !body.is_char_boundary(right) {
            right += 1;
        }
        let text = format!("{}{marker}{}{tag}", &body[..left], &body[right..]);
        let used = count(&text);
        if used <= budget {
            if left > 0 || right < body.len() {
                best = Some((text, used));
            }
            low = mid;
        } else {
            high = mid - 1;
        }
    }
    best
}

const USER_HISTORY_TOKENS: usize = 20_000;

fn measured_window(
    items: &[ResponseInputItem],
    split: usize,
    summary: &str,
    before: u64,
    measure: impl Fn(&[ResponseInputItem]) -> u64,
    pins: &crate::pin_history::Pins,
) -> (Vec<ResponseInputItem>, u64) {
    let mut result = replacement_with_budget(items, split, summary, USER_HISTORY_TOKENS, pins);
    let mut after = measure(&result);
    if after >= before {
        // A provider tokenizer may disagree with the estimate. Reuse the same
        // summary, intact pairs and live suffix before declaring it ineffective.
        result = replacement_with_budget(items, split, summary, 0, pins);
        after = measure(&result);
    }
    (result, after)
}

/// Prefer explicitly retained tool receipts to ordinary prefix traffic. Keep
/// the request and output together, without reviving other calls or media.
#[cfg(test)]
pub(crate) fn replacement_window(
    items: &[ResponseInputItem],
    split: usize,
    summary: &str,
) -> Vec<ResponseInputItem> {
    replacement_with_budget(
        items,
        split,
        summary,
        USER_HISTORY_TOKENS,
        &Default::default(),
    )
}

fn replacement_with_budget(
    items: &[ResponseInputItem],
    split: usize,
    summary: &str,
    user_budget: usize,
    pins: &crate::pin_history::Pins,
) -> Vec<ResponseInputItem> {
    use deepagent_context::TokenCounter;
    use deepagent_core::response_item::ResponseItem::*;
    let counter = HeuristicTokenizer::new();
    let cost = |item: &ResponseInputItem| counter.count(&render_response_item_for_compaction(item));
    let (prefix, tail) = items.split_at(split);
    let reserved = pins
        .values()
        .flatten()
        .filter(|item| !tail.contains(item))
        .map(cost)
        .sum::<usize>();
    let remaining = ContextPolicy::KEEP_WINDOW
        .max_tokens
        .saturating_sub(tail.iter().map(cost).sum::<usize>())
        .saturating_sub(reserved);
    let (mut selected, pinned) = retained_pairs(prefix, tail, remaining);
    let summary = Message {
        role: "user".into(),
        content: format!(
            "{}\n{summary}",
            crate::input_runtime::COMPACTED_SUMMARY_HEADER
        ),
    };
    // A fully manual cut explicitly asks for a summary-only conversation.
    // Automatic cuts retain recent user occurrences ahead of the summary.
    if !tail.is_empty() && user_budget > 0 {
        let fixed = pinned.saturating_add(cost(&summary));
        let live_user_tokens: usize = tail
            .iter()
            .filter(|item| {
                matches!(item,
                    Message { role, .. } | InputMessage { role, .. } if role == "user"
                )
            })
            .map(cost)
            .sum();
        let mut budget = user_budget
            .saturating_sub(live_user_tokens)
            .min(remaining.saturating_sub(fixed))
            .min(
                prefix
                    .iter()
                    .map(cost)
                    .sum::<usize>()
                    .saturating_sub(fixed + 1),
            );
        for (index, item) in prefix.iter().enumerate().rev() {
            if budget == 0 {
                break;
            }
            let content = match item {
                Message { role, content } | InputMessage { role, content, .. }
                    if role == "user"
                        && !content.trim().is_empty()
                        && !content.starts_with(crate::input_runtime::COMPACTED_SUMMARY_HEADER)
                        && !content
                            .starts_with(deepagent_core::response_item::HOOK_CONTEXT_PREFIX)
                        && !content.starts_with("<system-reminder>") =>
                {
                    content
                }
                _ => continue,
            };
            // The explicit group will preserve the full native item, including
            // attachments. Do not also insert a lossy text preview.
            if pins.values().any(|group| group.first() == Some(item)) {
                continue;
            }
            let Some((text, used)) = retained_user_text(content, budget) else {
                break;
            };
            let truncated = text != *content;
            selected.insert(
                index,
                Message {
                    role: "user".into(),
                    content: text,
                },
            );
            budget -= used;
            if truncated {
                break;
            }
        }
    }
    let mut result: Vec<_> = selected.into_values().collect();
    result.push(summary);
    result.extend_from_slice(tail);
    crate::pin_history::retain(&mut result, pins);
    deepagent_core::runtime_snapshot::retain_latest_snapshot(items, &mut result);
    // Keep the approved live input byte-for-byte, including an untagged user turn.
    result
}

fn retained_pairs(
    prefix: &[ResponseInputItem],
    tail: &[ResponseInputItem],
    budget: usize,
) -> (BTreeMap<usize, ResponseInputItem>, usize) {
    use deepagent_context::TokenCounter;
    use deepagent_core::response_item::ResponseItem::*;
    let counter = HeuristicTokenizer::new();
    let cost = |item: &ResponseInputItem| counter.count(&render_response_item_for_compaction(item));
    let mut remaining = budget;
    let mut calls = HashMap::new();
    let mut seen = std::collections::HashSet::new();
    for item in tail {
        if let Some(id) = item.client_tool_call_id() {
            seen.insert(id);
        }
    }
    for (index, item) in prefix.iter().enumerate() {
        if let Some(id) = item.client_tool_call_id() {
            calls.insert(id, (index, item));
        }
    }
    let mut retained = BTreeMap::new();
    for (index, item) in prefix.iter().enumerate().rev() {
        let (id, output) = match item {
            FunctionCallOutput { call_id, output } | CustomToolCallOutput { call_id, output } => {
                (call_id.as_str(), output.text())
            }
            _ => continue,
        };
        if !seen.insert(id) || remaining == 0 {
            continue;
        }
        let Some((request_index, call)) = calls.get(id).copied() else {
            continue;
        };
        if request_index >= index {
            continue;
        }
        let name = match (call, item) {
            (FunctionCall { name, .. }, FunctionCallOutput { .. })
            | (CustomToolCall { name, .. }, CustomToolCallOutput { .. }) => name,
            _ => continue,
        };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&output) else {
            continue;
        };
        let facts = value
            .get("result")
            .or_else(|| value.get("error").filter(|v| v.is_object()))
            .unwrap_or(&value);
        let policy = &facts["retention"];
        if policy["retain_across_windows"] != true
            || facts["recoverability"] != "artifact"
            || facts["artifact_id"].as_str().is_none_or(|id| id.is_empty())
            || policy["retained_source"] != facts["artifact_id"]
        {
            continue;
        }
        let receipt =
            deepagent_runtime::tool_budget::execution_receipt_text(name, id, true, &output);
        let receipt = match item {
            FunctionCallOutput { .. } => FunctionCallOutput {
                call_id: id.into(),
                output: receipt.into(),
            },
            _ => CustomToolCallOutput {
                call_id: id.into(),
                output: receipt.into(),
            },
        };
        let tokens = cost(&receipt);
        if tokens as u64
            > policy["history_truncation_token_limit"]
                .as_u64()
                .unwrap_or(0)
        {
            continue;
        }
        let Some(left) = remaining.checked_sub(tokens.saturating_add(cost(call))) else {
            continue;
        };
        remaining = left;
        retained.insert(request_index, call.clone());
        retained.insert(index, receipt);
    }
    (retained, budget - remaining)
}

fn pairing_safe_response_item_compaction_split(items: &[ResponseInputItem]) -> Option<usize> {
    let counter = HeuristicTokenizer::new();
    let counts = items
        .iter()
        .map(|item| {
            deepagent_context::TokenCounter::count(
                &counter,
                &render_response_item_for_compaction(item),
            )
        })
        .collect::<Vec<_>>();
    let text = items
        .iter()
        .map(response_item_carries_text)
        .collect::<Vec<_>>();
    let split = budgeted_tail_split(&counts, &text, ContextPolicy::KEEP_WINDOW)?;
    // Reserve marked pairs before selecting optional older turns. Move the
    // boundary before summarization, so displaced text is covered by the
    // summary. Never shorten the active turn or divide a parallel call group.
    let mut split = split;
    let cap = ContextPolicy::KEEP_WINDOW.max_tokens;
    let tail_cost: usize = counts[split..].iter().sum();
    let (_, pinned) = retained_pairs(&items[..split], &items[split..], cap);
    if pinned > cap.saturating_sub(tail_cost) {
        let mut remaining = tail_cost;
        for index in split + 1..items.len() {
            remaining = remaining.saturating_sub(counts[index - 1]);
            if matches!(&items[index],
                ResponseInputItem::Message { role, .. } |
                ResponseInputItem::InputMessage { role, .. } if role == "user")
            {
                split = index;
                if remaining <= cap - pinned {
                    break;
                }
            }
        }
    }
    // Protect the complete most recent exchange when the budgeted boundary
    // lands inside it. Never move a cut forward through a live tool batch.
    if let Some(user) = items.iter().rposition(is_conversation_user) {
        if user > 0 {
            split = split.min(user);
        }
    }
    whole_response_cut(items, split)
}

fn is_conversation_user(item: &ResponseInputItem) -> bool {
    matches!(item,
        ResponseInputItem::Message{role,content}|ResponseInputItem::InputMessage{role,content,..}
        if role=="user"
            && !content.starts_with(crate::input_runtime::COMPACTED_SUMMARY_HEADER)
            && !content.starts_with(deepagent_core::response_item::HOOK_CONTEXT_PREFIX)
            && !content.starts_with("<system-reminder>"))
}

/// Keep the newest exchange intact. With a single exchange there is no
/// earlier turn to cut, but we can summarize completed tool traffic before
/// the final answer. The user text is retained by the ordinary window budget.
fn manual_cut(items: &[ResponseInputItem]) -> Option<usize> {
    let mut turns = items
        .iter()
        .enumerate()
        .rev()
        .filter_map(|(i, item)| is_conversation_user(item).then_some(i));
    let last = turns.next()?;
    let split = if turns.next().is_some() {
        last
    } else {
        let answer = items
            .iter()
            .rposition(|i| matches!(i,ResponseInputItem::Message{role,..} if role=="assistant"))?;
        if answer <= last
            || !items[last..answer]
                .iter()
                .any(|item| item.client_tool_output_call_id().is_some())
        {
            return None;
        }
        answer
    };
    whole_response_cut(items, split)
}

fn whole_response_cut(items: &[ResponseInputItem], mut split: usize) -> Option<usize> {
    // Parallel calls can have results on either side of the proposed cut.
    // Pull the boundary back to the earliest requesting item for every kept result.
    loop {
        let before = split;
        for (index, item) in items[..split].iter().enumerate() {
            let Some(call_id) = item.client_tool_call_id() else {
                continue;
            };
            if items[split..]
                .iter()
                .any(|item| item.client_tool_output_call_id() == Some(call_id))
            {
                split = split.min(index);
            }
        }
        if split > 0 && matches!(items[split - 1], ResponseInputItem::Reasoning { .. }) {
            split -= 1;
        }
        if split == before {
            break;
        }
    }
    (split > 0).then_some(split)
}

#[cfg(test)]
fn is_tool_output_item(item: &ResponseInputItem) -> bool {
    matches!(
        item,
        ResponseInputItem::FunctionCallOutput { .. }
            | ResponseInputItem::CustomToolCallOutput { .. }
    )
}

/// Only cut a retry after every request in an overlapping batch has its
/// output. A provider may interleave the results of parallel tool calls.
fn render_summary_groups(items: &[ResponseInputItem]) -> Vec<String> {
    let mut outputs = HashMap::new();
    for (i, item) in items.iter().enumerate() {
        if let Some(id) = item.client_tool_output_call_id() {
            outputs.insert(id, i);
        }
    }
    let mut end = 0;
    let mut group = String::new();
    let mut groups = Vec::new();
    for (i, item) in items.iter().enumerate() {
        if let Some(last) = item.client_tool_call_id().and_then(|id| outputs.get(id)) {
            end = end.max(*last);
        }
        if !group.is_empty() {
            group.push('\n');
        }
        group.push_str(&render_response_item_for_compaction(item));
        if i >= end {
            groups.push(std::mem::take(&mut group));
        }
    }
    groups
}

pub(crate) fn render_response_item_for_compaction(item: &ResponseInputItem) -> String {
    match item {
        ResponseInputItem::Message { role, content } => format!("{role}: {content}"),
        ResponseInputItem::InputMessage { role, content, .. } => format!("{role}: {content}"),
        ResponseInputItem::Reasoning { content, .. } => format!("reasoning: {content}"),
        ResponseInputItem::FunctionCall {
            call_id,
            name,
            arguments,
        } => format!("function_call call_id={call_id} name={name} arguments={arguments}"),
        ResponseInputItem::FunctionCallOutput { call_id, output } => {
            format!(
                "function_call_output call_id={call_id} output={}",
                output.text()
            )
        }
        ResponseInputItem::CustomToolCall {
            call_id,
            name,
            input,
        } => format!("custom_tool_call call_id={call_id} name={name} input={input}"),
        ResponseInputItem::CustomToolCallOutput { call_id, output } => {
            format!(
                "custom_tool_call_output call_id={call_id} output={}",
                output.text()
            )
        }
        ResponseInputItem::WebSearchCall { id, status, action } => {
            let action = action
                .as_ref()
                .map(serde_json::Value::to_string)
                .unwrap_or_default();
            format!("web_search_call id={id} status={status} action={action}")
        }
        ResponseInputItem::ToolSearchCall { .. } | ResponseInputItem::ToolSearchOutput { .. } => {
            serde_json::to_string(item).unwrap_or_default()
        }
    }
}

fn latest_user_content_from_response_items(items: &[ResponseInputItem]) -> Option<String> {
    items.iter().rev().find_map(|item| match item {
        ResponseInputItem::Message { role, content } if role == "user" => Some(content.clone()),
        _ => None,
    })
}

/// Tools whose successful calls in the compacted zone identify "files the
/// task already modified".
const REINJECTION_WRITE_TOOLS: &[&str] = &[
    "write_file",
    "edit_file",
    "multi_edit",
    "delete_path",
    "move_path",
    "artifact_task",
];

/// Build the post-compaction re-injection block from the zone being
/// summarized: modified files, failed tool checks, and invoked skills. Every
/// list is bounded so the block cannot regrow the context.
#[cfg(test)]
fn compaction_reinjection_block(compacted_zone: &[Message]) -> Option<String> {
    const MAX_ITEMS: usize = 8;
    let mut files: Vec<String> = Vec::new();
    let mut failures: Vec<String> = Vec::new();
    let mut skills: Vec<String> = Vec::new();
    let mut call_names: HashMap<String, String> = HashMap::new();

    for message in compacted_zone {
        for call in &message.tool_calls {
            call_names.insert(call.id.clone(), call.name.clone());
            if REINJECTION_WRITE_TOOLS.contains(&call.name.as_str()) {
                if let Some(path) = call
                    .arguments
                    .get("path")
                    .or_else(|| call.arguments.get("file_path"))
                    .or_else(|| call.arguments.get("destination"))
                    .or_else(|| call.arguments.get("output_root"))
                    .and_then(|value| value.as_str())
                {
                    let rendered = path.to_string();
                    if !files.contains(&rendered) && files.len() < MAX_ITEMS {
                        files.push(rendered);
                    }
                }
            }
            if call.name == deepagent_builtins::SKILL_TOOL_NAME {
                if let Some(id) = call.arguments.get("id").and_then(|value| value.as_str()) {
                    let rendered = id.to_string();
                    if !skills.contains(&rendered) && skills.len() < MAX_ITEMS {
                        skills.push(rendered);
                    }
                }
            }
        }
        if message.role == deepagent_core::message::Role::Tool
            && message.content.contains("\"status\":\"error\"")
            && failures.len() < MAX_ITEMS
        {
            let tool = message
                .tool_call_id
                .as_deref()
                .and_then(|id| call_names.get(id))
                .cloned()
                .unwrap_or_else(|| "tool".to_string());
            let preview: String = message.content.chars().take(160).collect();
            failures.push(format!("{tool}: {preview}"));
        }
    }

    if files.is_empty() && failures.is_empty() && skills.is_empty() {
        return None;
    }
    let mut out = String::from("# Working-set carried across compaction\n");
    let mut section = |title: &str, items: &[String]| {
        if !items.is_empty() {
            out.push_str(&format!("\n{title}:\n"));
            for item in items {
                out.push_str(&format!("- {item}\n"));
            }
        }
    };
    section("Files already modified", &files);
    section("Failed checks/tools to remember", &failures);
    section("Skills already invoked", &skills);
    Some(out.trim_end().to_string())
}

fn compaction_reinjection_block_from_items(compacted_zone: &[ResponseInputItem]) -> Option<String> {
    const MAX_ITEMS: usize = 8;
    let mut files: Vec<String> = Vec::new();
    let mut failures: Vec<String> = Vec::new();
    let mut skills: Vec<String> = Vec::new();
    let mut call_names: HashMap<String, String> = HashMap::new();

    for item in compacted_zone {
        match item {
            ResponseInputItem::FunctionCall {
                call_id,
                name,
                arguments,
            } => {
                call_names.insert(call_id.clone(), name.clone());
                let parsed =
                    serde_json::from_str::<serde_json::Value>(arguments).unwrap_or_default();
                if REINJECTION_WRITE_TOOLS.contains(&name.as_str()) {
                    if let Some(path) = parsed
                        .get("path")
                        .or_else(|| parsed.get("file_path"))
                        .or_else(|| parsed.get("destination"))
                        .or_else(|| parsed.get("output_root"))
                        .and_then(|value| value.as_str())
                    {
                        let rendered = path.to_string();
                        if !files.contains(&rendered) && files.len() < MAX_ITEMS {
                            files.push(rendered);
                        }
                    }
                }
                if name == deepagent_builtins::SKILL_TOOL_NAME {
                    if let Some(id) = parsed.get("id").and_then(|value| value.as_str()) {
                        let rendered = id.to_string();
                        if !skills.contains(&rendered) && skills.len() < MAX_ITEMS {
                            skills.push(rendered);
                        }
                    }
                }
            }
            ResponseInputItem::CustomToolCall { call_id, name, .. } => {
                call_names.insert(call_id.clone(), name.clone());
            }
            ResponseInputItem::FunctionCallOutput { call_id, output }
            | ResponseInputItem::CustomToolCallOutput { call_id, output }
                if output.text().contains("\"status\":\"error\"") && failures.len() < MAX_ITEMS =>
            {
                let tool = call_names
                    .get(call_id)
                    .cloned()
                    .unwrap_or_else(|| "tool".to_string());
                let preview: String = output.text().chars().take(160).collect();
                failures.push(format!("{tool}: {preview}"));
            }
            _ => {}
        }
    }

    if files.is_empty() && failures.is_empty() && skills.is_empty() {
        return None;
    }
    let mut out = String::from("# Working-set carried across compaction\n");
    let mut section = |title: &str, items: &[String]| {
        if !items.is_empty() {
            out.push_str(&format!("\n{title}:\n"));
            for item in items {
                out.push_str(&format!("- {item}\n"));
            }
        }
    };
    section("Files already modified", &files);
    section("Failed checks/tools to remember", &failures);
    section("Skills already invoked", &skills);
    Some(out.trim_end().to_string())
}

pub(crate) struct RunContextRequest<'a> {
    pub(crate) root: &'a Path,
    pub(crate) sandbox_mode: SandboxMode,
    pub(crate) permission_rules: &'a PermissionRules,
    pub(crate) plugin_projection: Option<&'a PluginRuntimeProjection>,
    /// Aggregated MCP server instructions, surfaced as `McpCatalog` context.
    /// This is the full-block fallback: when per-session delta mode is disabled
    /// (or no entries are available) the whole block is sent every turn.
    pub(crate) mcp_instructions_block: Option<&'a str>,
    /// Unrendered `(server_name, instructions)` pairs for the current ready
    /// snapshot. When present, the complete current snapshot is rendered on
    /// every request so a stateless provider never has to recover an earlier
    /// system header from process-local or event-only state. `None` keeps the
    /// `mcp_instructions_block` path.
    pub(crate) mcp_instructions_entries: Option<&'a [(String, String)]>,
    pub(crate) tool_manifest: &'a ToolManifest,
    pub(crate) skills: Option<&'a deepagent_skills::SkillRegistry>,
    pub(crate) settings: &'a SettingsService,
    pub(crate) skill_catalog_state: &'a Arc<Mutex<HashMap<String, SkillCatalogSendState>>>,
    pub(crate) session_id: &'a str,
    pub(crate) prior_events: &'a [Event],
    pub(crate) knowledge: Option<&'a Arc<KnowledgeService>>,
    pub(crate) prompt_for_model: &'a str,
    pub(crate) effective_env_mode: Option<&'a str>,
    pub(crate) connection_id: Option<&'a str>,
    pub(crate) remote_context_factory: Option<&'a RemoteContextFactory>,
    pub(crate) context_policy: &'a ContextPolicy,
    pub(crate) history: &'a [Message],
    pub(crate) response_history: &'a [ResponseInputItem],
    pub(crate) tools: &'a [ToolSchema],
    pub(crate) context_compacted: bool,
    /// Per-turn re-anchor (goal + todo progress), rendered by the run
    /// assembler. Appended inside a `<system-reminder>` envelope at the tail
    /// of the model-visible user prompt; never persisted as user content.
    /// `None` keeps the prompt untouched.
    pub(crate) turn_anchor: Option<&'a str>,
}

pub(crate) struct BuiltRunContext {
    pub(crate) system_manifest: ContextManifest,
    pub(crate) loaded_instructions: Vec<deepagent_context::LoadedInstruction>,
    pub(crate) system_prompt: String,
    pub(crate) final_user_prompt: String,
    pub(crate) knowledge_attachment: Option<ResponseInputItem>,
    pub(crate) context_usage: deepagent_context::ContextUsageSnapshot,
    /// Disjoint preparation spans, recorded in memory before diagnostic I/O.
    pub(crate) preparation_timings_us: BTreeMap<&'static str, u64>,
}

/// Append the per-turn re-anchor inside the standard `<system-reminder>`
/// envelope. Model-visible only: the anchor never re-enters persisted user
/// content. Blank/absent anchors leave the prompt untouched.
fn apply_turn_anchor(final_user_prompt: String, anchor: Option<&str>) -> String {
    match anchor.map(str::trim).filter(|anchor| !anchor.is_empty()) {
        Some(anchor) => format!(
            "{}\n\n{}",
            final_user_prompt,
            deepagent_context::reminder::wrap(anchor)
        ),
        None => final_user_prompt,
    }
}

pub(crate) async fn build_run_context(request: RunContextRequest<'_>) -> Result<BuiltRunContext> {
    let mut preparation_timings_us = BTreeMap::new();
    let mut phase_started = std::time::Instant::now();
    let mut observe_phase = |phase| {
        let now = std::time::Instant::now();
        let elapsed_us =
            u64::try_from(now.duration_since(phase_started).as_micros()).unwrap_or(u64::MAX);
        preparation_timings_us.insert(phase, elapsed_us);
        phase_started = now;
    };
    // Built-in output style (§7.1): stable per-session block injected into the
    // cacheable system prefix. Read from the persisted setting (env-overridable).
    let output_style_block =
        crate::system_context::output_style_prompt_block(request.settings.output_style());
    let plugin_output_style_block = request
        .plugin_projection
        .and_then(|projection| plugin_output_styles_prompt(&projection.output_styles));
    let tool_catalog_block =
        deferred_tools_announcement(&request.tool_manifest.undiscovered_deferred_sources);
    let skill_catalog_blocks = build_skill_catalog_blocks(
        request.skills,
        request.settings,
        request.skill_catalog_state,
        request.session_id,
        request.prior_events,
        request.response_history,
    )?;

    let mcp_instructions_block = mcp_instructions_block_for_run(
        request.mcp_instructions_block,
        request.mcp_instructions_entries,
        request.prior_events,
    );

    // Load user language preference from settings (Claude Code pattern).
    let settings = request.settings.load()?.unwrap_or_default();
    let user_language = settings.language.trim();
    observe_phase("catalogs_and_settings");

    let (system_manifest, loaded_instructions) =
        crate::system_context::build_system_manifest_with_instruction_sources(
            request.root,
            request.sandbox_mode,
            output_style_block,
            plugin_output_style_block,
            tool_catalog_block,
            mcp_instructions_block,
            skill_catalog_blocks,
            request.context_policy.prompt_budget,
            (!user_language.is_empty()).then_some(user_language),
            Some(request.permission_rules),
            &settings.personalization.custom_instructions,
            crate::system_context::workspace_context_earned(request.history),
            &mut observe_phase,
            request.effective_env_mode == Some("remote"),
        );
    let system_prompt = system_manifest.render();
    observe_phase("render");

    // Knowledge is a separate replayable data item; keep the user query intact.
    let knowledge_attachment = if let Some(knowledge) = request.knowledge {
        let visible =
            deepagent_context::memory_attachment::surfaced_memory_ids(request.response_history);
        let memories = if settings.personalization.memory_enabled {
            knowledge.passive_memories(request.prompt_for_model, &visible)
        } else {
            Vec::new()
        };
        if memories.is_empty() {
            None
        } else {
            Some(deepagent_context::memory_attachment::memory_attachment(
                &memories,
            )?)
        }
    } else {
        None
    };
    let mut registry =
        deepagent_context::AttachmentRegistry::new(USER_INPUT_ATTACHMENT_CHAR_BUDGET);
    if matches!(request.effective_env_mode, Some("remote")) {
        if let (Some(factory), Some(connection_id)) =
            (request.remote_context_factory, request.connection_id)
        {
            registry.register(Arc::new(RemoteContextProvider {
                connection_id: connection_id.to_string(),
                factory: factory.clone(),
            }));
        }
    }
    let attachment_ctx = deepagent_context::AttachmentContext {
        session_id: request.session_id,
        cwd: request.root,
        query: request.prompt_for_model,
        is_subagent: false,
        estimated_tokens: 0,
    };
    let user_attachments = registry
        .collect(
            &attachment_ctx,
            deepagent_context::AttachmentLayer::UserInput,
        )
        .await;
    let final_user_prompt =
        compose_prompt_with_attachments(request.prompt_for_model, &user_attachments);
    let final_user_prompt = apply_turn_anchor(final_user_prompt, request.turn_anchor);
    observe_phase("user_attachments");
    let mut context_usage = build_context_pack_snapshot(
        request.context_policy,
        &system_prompt,
        request.history,
        &final_user_prompt,
        request.tools,
        request.context_compacted,
        &HeuristicTokenizer::new(),
    );
    if let Some((prompt, hit, miss, raw)) =
        request
            .prior_events
            .iter()
            .rev()
            .find_map(|event| match &event.payload {
                EventPayload::UsageRecorded {
                    prompt_tokens,
                    prompt_cache_hit_tokens,
                    prompt_cache_miss_tokens,
                    raw_responses_usage,
                    ..
                } => Some((
                    *prompt_tokens,
                    *prompt_cache_hit_tokens,
                    *prompt_cache_miss_tokens,
                    raw_responses_usage.as_ref(),
                )),
                _ => None,
            })
    {
        // The old request has no verifiable native/header anchor after resume.
        // Keep its measured metadata, and remeasure the current Surface in full.
        context_usage.record_reported_usage(prompt, hit, miss, raw);
    }
    observe_phase("context_usage");

    Ok(BuiltRunContext {
        system_manifest,
        loaded_instructions,
        system_prompt,
        final_user_prompt,
        knowledge_attachment,
        context_usage,
        preparation_timings_us,
    })
}

/// Resolve the MCP-instructions block this turn should present.
///
/// A model request is stateless with respect to the previous system header, so
/// the current ready snapshot is the source of truth and is rendered in full
/// on every request. The old event-backed delta calculation remains useful for
/// lifecycle diagnostics, but it must not decide whether instruction content is
/// present in the next wire request.
fn mcp_instructions_block_for_run(
    full: Option<&str>,
    entries: Option<&[(String, String)]>,
    _prior_events: &[Event],
) -> Option<String> {
    if let Some(entries) = entries {
        return crate::mcp_runtime::render_mcp_instruction_entries(entries);
    }
    full.map(str::to_string)
}

fn build_skill_catalog_blocks(
    skills: Option<&deepagent_skills::SkillRegistry>,
    settings: &SettingsService,
    skill_catalog_state: &Arc<Mutex<HashMap<String, SkillCatalogSendState>>>,
    session_id: &str,
    prior_events: &[Event],
    visible_history: &[ResponseInputItem],
) -> Result<Vec<String>> {
    let mut blocks = Vec::new();
    let Some(skills) = skills else {
        return Ok(blocks);
    };

    let settings = settings.load().ok().flatten();
    let catalog_block = if let Some(settings) = settings {
        let mut state_map = skill_catalog_state.lock().unwrap_or_else(|p| {
            let mut inner = p.into_inner();
            inner.clear();
            inner
        });
        let entry = state_map.entry(session_id.to_string()).or_default();
        entry.next_delta(skills, &settings)
    } else {
        None
    };

    if let Some(block) = catalog_block {
        blocks.push(crate::system_reminder::wrap(&block));
    }
    let invoked = collect_invoked_skill_records_from_events(prior_events);
    let invoked = invoked_skills_still_needed(&invoked, visible_history);
    if let Some(block) = invoked_skills_reminder(invoked) {
        blocks.push(crate::system_reminder::wrap(&block));
    }
    Ok(blocks)
}

/// Character budget for the user-input attachment layer in one run.
const USER_INPUT_ATTACHMENT_CHAR_BUDGET: usize = 12_000;

/// Remote-workspace (SSH) context as a user-input attachment.
struct RemoteContextProvider {
    connection_id: String,
    factory: RemoteContextFactory,
}

#[async_trait]
impl deepagent_context::AttachmentProvider for RemoteContextProvider {
    fn kind(&self) -> &str {
        "remote_context"
    }

    fn layer(&self) -> deepagent_context::AttachmentLayer {
        deepagent_context::AttachmentLayer::UserInput
    }

    async fn collect(
        &self,
        _ctx: &deepagent_context::AttachmentContext<'_>,
    ) -> Vec<deepagent_context::ContextAttachment> {
        match (self.factory)(self.connection_id.clone()).await {
            Ok(Some(block)) if !block.trim().is_empty() => {
                vec![deepagent_context::ContextAttachment::new(
                    "remote_context",
                    deepagent_context::AttachmentLayer::UserInput,
                    130,
                    deepagent_context::reminder::wrap(&block),
                )]
            }
            Ok(_) => Vec::new(),
            Err(err) => {
                tracing::warn!(
                    connection_id = %self.connection_id,
                    error = %err,
                    "failed to collect remote context"
                );
                Vec::new()
            }
        }
    }
}

/// Compose the final user prompt from the collected user-input attachments
/// (already priority-ordered, so the highest-priority block precedes the rest).
fn compose_prompt_with_attachments(
    prompt: &str,
    attachments: &[deepagent_context::ContextAttachment],
) -> String {
    if attachments.is_empty() {
        return prompt.to_string();
    }
    let prefix = attachments
        .iter()
        .map(|attachment| attachment.content.as_str())
        .collect::<Vec<_>>()
        .join("\n\n");
    format!("{prefix}\n\n{prompt}")
}

/// The same budget over the `Message` view (the chat-completions shape).
fn message_carries_text(message: &Message) -> bool {
    matches!(
        message.role,
        deepagent_core::message::Role::User | deepagent_core::message::Role::Assistant
    ) && !message.content.trim().is_empty()
}

pub(crate) fn pairing_safe_compaction_split(messages: &[Message]) -> Option<usize> {
    let counter = HeuristicTokenizer::new();
    let counts = messages
        .iter()
        .map(|message| {
            deepagent_context::TokenCounter::count(
                &counter,
                &render_message_for_compaction(message),
            )
        })
        .collect::<Vec<_>>();
    let text = messages
        .iter()
        .map(message_carries_text)
        .collect::<Vec<_>>();
    let split = budgeted_tail_split(&counts, &text, ContextPolicy::KEEP_WINDOW)?;
    let split = retain_whole_tool_pair(split, messages.len(), |index| {
        messages[index].role == deepagent_core::message::Role::Tool
    });
    (split > 0).then_some(split)
}

pub(crate) fn render_message_for_compaction(message: &Message) -> String {
    let mut rendered = format!("{:?}: {}", message.role, message.content);
    if let Some(reasoning) = message.reasoning_content.as_deref() {
        rendered.push_str("\nreasoning: ");
        rendered.push_str(reasoning);
    }
    for call in &message.tool_calls {
        rendered.push_str(&format!(
            "\ntool_use id={} name={} arguments={}",
            call.id, call.name, call.arguments
        ));
    }
    if let Some(call_id) = message.tool_call_id.as_deref() {
        rendered.push_str("\ntool_result_for: ");
        rendered.push_str(call_id);
    }
    rendered
}

pub(crate) fn plugin_output_styles_prompt(styles: &[PluginOutputStyleEntry]) -> Option<String> {
    let styles = styles
        .iter()
        .filter(|style| !style.prompt.trim().is_empty())
        .collect::<Vec<_>>();
    if styles.is_empty() {
        return None;
    }

    if let Some(style) = styles
        .iter()
        .find(|style| style.force_for_plugin.unwrap_or(false))
    {
        let mut out = format!(
            "# Plugin output style\nThe enabled plugin output style `{}` from plugin `{}` is forced for this run. Follow it for user-visible responses unless it conflicts with safety, tool-use rules, or the user's explicit request.\n\n<output-style name=\"{}\">\n{}\n</output-style>",
            style.name,
            style.plugin_name,
            style.name,
            truncate_prompt_block(&style.prompt, 6000),
        );
        let forced_count = styles
            .iter()
            .filter(|style| style.force_for_plugin.unwrap_or(false))
            .count();
        if forced_count > 1 {
            out.push_str(&format!(
                "\n\nNote: {forced_count} plugin output styles are forced; using the first loaded style."
            ));
        }
        return Some(out);
    }

    let mut out = String::from(
        "# Plugin output styles\nEnabled plugins provide these optional output styles. Use one only when the user explicitly asks for it by exact name or the active plugin workflow clearly calls for it. These style prompts do not override safety, tool-use rules, or the user's explicit request.",
    );
    for style in styles.iter().take(8) {
        out.push_str(&format!(
            "\n\n## `{}`\nPlugin: `{}`\nDescription: {}\n\n<output-style name=\"{}\">\n{}\n</output-style>",
            style.name,
            style.plugin_name,
            single_line(&style.description),
            style.name,
            truncate_prompt_block(&style.prompt, 2500),
        ));
    }
    if styles.len() > 8 {
        out.push_str(&format!(
            "\n\n{} additional plugin output style(s) are available through the plugin runtime but omitted from this prompt block.",
            styles.len() - 8
        ));
    }
    Some(out)
}

fn truncate_prompt_block(input: &str, cap: usize) -> String {
    if input.chars().count() <= cap {
        return input.trim().to_string();
    }
    let keep = cap.saturating_sub(32);
    let mut out = input.trim().chars().take(keep).collect::<String>();
    out.push_str("\n\n[truncated]");
    out
}

fn single_line(input: &str) -> String {
    input.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct InvokedSkillRecord {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) body: String,
    pub(crate) base_dir: Option<String>,
    pub(crate) resources: Vec<String>,
}

pub(crate) fn collect_invoked_skill_ids_from_events(
    events: &[Event],
) -> std::collections::HashSet<String> {
    let mut pending: HashMap<String, String> = HashMap::new();
    let mut invoked = std::collections::HashSet::new();
    for event in events {
        match &event.payload {
            EventPayload::ToolCallRequested { call }
                if call.name == deepagent_builtins::SKILL_TOOL_NAME =>
            {
                if let Some(id) = call
                    .arguments
                    .get("id")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    pending.insert(call.id.clone(), id.to_string());
                }
            }
            EventPayload::ToolCallCompleted { call_id, ok, .. } if *ok => {
                if let Some(id) = pending.remove(call_id) {
                    invoked.insert(id);
                }
            }
            _ => {}
        }
    }
    invoked
}

pub(crate) fn collect_invoked_skill_records_from_events(
    events: &[Event],
) -> Vec<InvokedSkillRecord> {
    let mut pending: HashMap<String, String> = HashMap::new();
    let mut index_by_id: HashMap<String, usize> = HashMap::new();
    let mut records = Vec::new();

    for event in events {
        match &event.payload {
            EventPayload::ToolCallRequested { call }
                if call.name == deepagent_builtins::SKILL_TOOL_NAME =>
            {
                if let Some(id) = call
                    .arguments
                    .get("id")
                    .and_then(|v| v.as_str())
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                {
                    pending.insert(call.id.clone(), id.to_string());
                }
            }
            EventPayload::ToolCallCompleted {
                call_id,
                ok,
                output,
                ..
            } if *ok => {
                let Some(requested_id) = pending.remove(call_id) else {
                    continue;
                };
                let Some(record) = invoked_skill_record_from_output(&requested_id, output) else {
                    continue;
                };
                if let Some(index) = index_by_id.get(&record.id).copied() {
                    records[index] = record;
                } else {
                    index_by_id.insert(record.id.clone(), records.len());
                    records.push(record);
                }
            }
            _ => {}
        }
    }

    records
}

fn invoked_skill_record_from_output(
    requested_id: &str,
    output: &serde_json::Value,
) -> Option<InvokedSkillRecord> {
    let body = output
        .get("body")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())?
        .to_string();
    let id = output
        .get("id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(requested_id)
        .to_string();
    let name = output
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&id)
        .to_string();
    let base_dir = output
        .get("base_dir")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    let resources = output
        .get("resources")
        .and_then(|v| v.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();

    Some(InvokedSkillRecord {
        id,
        name,
        body,
        base_dir,
        resources,
    })
}

/// Keep a full Skill re-injection only when its tool result is no longer
/// visible in the current model history. Event history records that a Skill
/// was called, but does not prove that the body still survives after
/// compaction, micro-compaction, or a resumed session.
fn invoked_skills_still_needed<'a>(
    records: &'a [InvokedSkillRecord],
    visible_history: &[ResponseInputItem],
) -> Vec<&'a InvokedSkillRecord> {
    if records.is_empty() {
        return Vec::new();
    }
    let mut pending = HashMap::new();
    let mut visible = HashMap::new();
    for item in visible_history {
        match item {
            ResponseInputItem::FunctionCall {
                call_id,
                name,
                arguments,
            } if name == deepagent_builtins::SKILL_TOOL_NAME => {
                if let Ok(args) = serde_json::from_str::<serde_json::Value>(arguments) {
                    if let Some(id) = args.get("id").and_then(|value| value.as_str()) {
                        pending.insert(call_id, id.trim().to_owned());
                    }
                }
            }
            ResponseInputItem::FunctionCallOutput { call_id, output } => {
                let Some(id) = pending.remove(call_id) else {
                    continue;
                };
                let Ok(envelope) = serde_json::from_str::<serde_json::Value>(&output.text()) else {
                    continue;
                };
                if envelope["status"] != "ok" {
                    continue;
                }
                if let Some(record) = invoked_skill_record_from_output(&id, &envelope["result"]) {
                    visible.insert(record.id.clone(), record);
                }
            }
            _ => {}
        }
    }
    records
        .iter()
        .filter(|record| visible.get(&record.id) != Some(*record))
        .collect()
}

pub(crate) fn invoked_skills_reminder<'a>(
    records: impl IntoIterator<Item = &'a InvokedSkillRecord>,
) -> Option<String> {
    let mut records = records.into_iter().peekable();
    records.peek()?;

    let mut out = String::from(
        "The following skills were invoked earlier in this session; their instructions are \
reproduced below for reference. Treat them as guidance for output quality and formatting, NOT as \
mandates about tooling: if a skill's suggested approach repeatedly fails in this environment \
(missing dependencies, failing installs, incompatible tooling), abandon that approach and use the \
platform's built-in tools or another dependency-free route instead — completing the user's goal \
always outranks following a skill. Do not re-invoke a listed skill unless you need fresh arguments \
or updated resources.\n\n<invoked-skills>\n",
    );
    for record in records {
        out.push_str("\n### Skill: ");
        out.push_str(&record.name);
        if record.id != record.name {
            out.push_str(" (`");
            out.push_str(&record.id);
            out.push_str("`)");
        }
        out.push('\n');
        if let Some(base_dir) = &record.base_dir {
            out.push_str("Base directory: ");
            out.push_str(base_dir);
            out.push('\n');
        }
        if !record.resources.is_empty() {
            out.push_str("Resources:\n");
            for resource in &record.resources {
                out.push_str("- ");
                out.push_str(resource);
                out.push('\n');
            }
        }
        out.push('\n');
        out.push_str(&record.body);
        out.push('\n');
    }
    out.push_str("\n</invoked-skills>");
    Some(out)
}

#[cfg(test)]
#[path = "context_summary_audit.rs"]
mod summary_audit;

#[cfg(test)]
#[path = "context_runtime/context_file_authority_tests.rs"]
mod file_authority_tests;

#[cfg(all(test, feature = "web"))]
#[path = "context_runtime/cache_live_tests.rs"]
mod cache_live_tests;

#[cfg(test)]
#[path = "context_runtime/p0_baseline_tests.rs"]
mod p0_baseline_tests;

#[cfg(test)]
#[path = "context_runtime/p5_acceptance_tests.rs"]
mod p5_acceptance_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overflow_retries_treat_overlapping_tool_pairs_as_one_group() {
        use deepagent_core::response_item::ResponseItem::*;
        let call = |id: &str| FunctionCall {
            call_id: id.into(),
            name: "fixture".into(),
            arguments: "{}".into(),
        };
        let output = |id: &str| FunctionCallOutput {
            call_id: id.into(),
            output: "done".into(),
        };
        let items = [
            call("a"),
            call("b"),
            output("b"),
            output("a"),
            Message {
                role: "user".into(),
                content: "next".into(),
            },
        ];
        let groups = render_summary_groups(&items);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].matches("call_id=").count(), 4);
        assert_eq!(groups[1], "user: next");
    }

    #[test]
    fn prefire_fingerprint_distinguishes_attachment_identity_and_world_state() {
        use deepagent_core::runtime_snapshot::RuntimeSnapshot;
        let item = |id: &str| ResponseInputItem::InputMessage {
            role: "user".into(),
            content: "same prompt".into(),
            attachments: vec![deepagent_core::message::MessageAttachment {
                id: id.into(),
                kind: "image".into(),
                media_type: None,
                path: None,
                sha256: None,
            }],
        };
        assert_ne!(
            fingerprint_prefix(&[item("a")]),
            fingerprint_prefix(&[item("b")])
        );
        let baseline = RuntimeSnapshot {
            version: 1,
            series: 1,
            revision: 1,
            stable_rules_sha256: "a".repeat(64),
            context: "read only".into(),
        };
        let newer = RuntimeSnapshot {
            revision: 2,
            context: "changed".into(),
            ..baseline.clone()
        };
        assert!(baseline_matches(
            &[baseline.to_item()],
            &[baseline.to_item()]
        ));
        assert!(!baseline_matches(&[baseline.to_item()], &[newer.to_item()]));
        assert!(!baseline_matches(&[baseline.to_item()], &[]));
    }

    #[test]
    fn retention_counts_unicode_preserves_occurrences_and_never_truncates_live_input() {
        use deepagent_core::response_item::ResponseItem::*;
        let user = |s: &str| Message {
            role: "user".into(),
            content: s.into(),
        };
        let long = format!("start{}end\n[id:u7]", "模型🦀".repeat(30_000));
        let (kept, cost) = retained_user_text(&long, 128).unwrap();
        assert!(
            cost <= 128
                && kept.contains("truncated")
                && kept.starts_with("start")
                && kept.ends_with("end\n[id:u7]")
        );
        let items = vec![
            user("retired"),
            user(&long),
            user("same"),
            user("same"),
            user("current"),
        ];
        let result = replacement_window(&items, 4, "summary");
        assert_eq!(result.len(), 5);
        assert_eq!(result[1..3], items[2..4]);
        assert_eq!(result.last(), items.last());
        assert!(
            matches!(&result[0],Message{content,..} if content.ends_with("[id:u7]") && content.len() < long.len())
        );
        assert!(matches!(&result[3],Message{content,..} if content.ends_with("summary")));
    }

    #[test]
    fn explicit_pin_keeps_one_native_attachment_even_on_budget_retry() {
        let original = ResponseInputItem::InputMessage {
            role: "user".into(),
            content: "retain this exact message".into(),
            attachments: vec![deepagent_core::message::MessageAttachment {
                id: "asset".into(),
                kind: "image".into(),
                media_type: None,
                path: None,
                sha256: None,
            }],
        };
        let tail = ResponseInputItem::Message {
            role: "user".into(),
            content: "live turn".into(),
        };
        let items = vec![
            original.clone(),
            ResponseInputItem::Message {
                role: "assistant".into(),
                content: "old".repeat(100),
            },
            tail.clone(),
        ];
        let pins = crate::pin_history::Pins::from([(7, vec![original.clone()])]);
        for before in [0, 10000] {
            let (window, measured) =
                measured_window(&items, 2, "summary", before, |w| w.len() as u64, &pins);
            assert_eq!(measured, 3);
            assert_eq!(window.first(), Some(&original));
            assert_eq!(window.last(), Some(&tail));
        }
    }

    #[test]
    fn retained_artifact_survives_two_windows_as_one_pair() {
        use deepagent_core::response_item::ResponseItem::*;
        let items=vec![
            FunctionCall{call_id:"a".into(),name:"fixture".into(),arguments:"{}".into()},
            FunctionCallOutput{call_id:"a".into(),output:serde_json::json!({"status":"ok","result":{
                "artifact_id":"saved","recoverability":"artifact","sha256":"sha256:fixture",
                "retention":{"retain_across_windows":true,"retained_source":"saved","history_truncation_token_limit":1024},
                "preview":"z".repeat(8000)}}).to_string().into()},
            Message{role:"assistant".into(),content:"discarded".into()},
            Message{role:"user".into(),content:"recent".into()}];
        // The ordinary tail alone fills the cap. The older assistant block
        // must enter the summary before the recoverable pair can fit.
        let mut crowded = items.clone();
        crowded[2] = Message {
            role: "assistant".into(),
            content: "x".repeat(160_000),
        };
        let split = pairing_safe_response_item_compaction_split(&crowded).unwrap();
        assert_eq!(split, 3);
        let first = replacement_window(&crowded, split, "first");
        assert_eq!(first.last(), items.last());
        let second = replacement_window(&first, 3, "second");
        for window in [first, second] {
            assert_eq!(window.len(), 4);
            assert_eq!(window[0], items[0]);
            let FunctionCallOutput { call_id, output } = &window[1] else {
                panic!("missing output")
            };
            assert_eq!(call_id, "a");
            let receipt: serde_json::Value = serde_json::from_str(&output.text()).unwrap();
            assert_eq!(receipt["artifact_id"], "saved");
            assert_eq!(receipt["sha256"], "sha256:fixture");
            assert_eq!(receipt["retention"]["retain_in_children"], false);
            assert!(output.text().len() < 2000);
        }
    }
    use deepagent_context::TokenCounter;

    #[test]
    fn p3_native_compaction_and_dispatch_share_the_unmatched_template_estimate() {
        let client = crate::session_memory::testing::unreachable_client();
        let compactor = HookedReactiveContextCompactor::new(
            client.clone(),
            "opaque".into(),
            Arc::new(HookRegistry::new()),
            SessionId::new(),
            Arc::new(Database::open_in_memory().unwrap()),
        );
        let request = deepagent_models::ResponseRequest::with_instructions_and_user_input(
            "opaque",
            "stable rules",
            "保留历史 mixed history ".repeat(120),
        );
        let bytes = deepagent_context::measure_response_request(&client, &request, |_| 0);
        let budgeted =
            deepagent_context::meter::measure_budgeted_response_request(&client, &request, |_| 0);
        assert_ne!(bytes.total(), budgeted.total());
        assert_eq!(
            compactor.measure_native_items(request.instructions.as_deref(), &request.input),
            budgeted.total() as u64
        );
    }

    #[test]
    fn turn_anchor_is_wrapped_appended_and_never_touches_blank_anchors() {
        let prompt = "fix the flaky test".to_string();
        let anchored = apply_turn_anchor(prompt.clone(), Some("Current objective: ship it"));
        assert!(anchored.starts_with("fix the flaky test\n\n<system-reminder>\n"));
        assert!(anchored.contains("Current objective: ship it"));
        assert!(anchored.ends_with("</system-reminder>"));

        // Absent / blank anchors keep the prompt byte-identical.
        assert_eq!(apply_turn_anchor(prompt.clone(), None), prompt);
        assert_eq!(apply_turn_anchor(prompt.clone(), Some("   \n  ")), prompt);
    }

    #[tokio::test]
    async fn branch_note_is_shared_by_all_compactors_and_stale_note_falls_back_on_wire() {
        use crate::session_memory::testing::{
            scripted_client_with_transport, unreachable_client, ScriptedTransport,
        };
        use crate::session_memory::{SessionMemoryState, SessionMemoryStore};
        use deepagent_core::clock::SystemClock;
        use deepagent_core::event::EventPayload;
        use deepagent_persistence::event_store::EventStore;

        let db = Arc::new(Database::open_in_memory().unwrap());
        let mut session = deepagent_session::Session::create(&db, &SystemClock, None).unwrap();
        let sid = session.id();
        for message in [
            Message::user("Stable task"),
            Message::assistant("Discarded RED decision"),
        ] {
            session
                .append(EventPayload::MessageAppended { message })
                .unwrap();
        }
        let events = EventStore::new(&db).load_session(sid).unwrap();
        let store = SessionMemoryStore::new(db.clone());
        store
            .save(
                sid,
                &SessionMemoryState {
                    summary: "Discarded RED decision".into(),
                    last_summarized_sequence: events.last().map(|event| event.sequence),
                    initialized: true,
                    ..Default::default()
                },
                &events,
            )
            .unwrap();
        let make_compactor = |client| {
            HookedReactiveContextCompactor::new(
                client,
                "deepseek-chat".into(),
                Arc::new(HookRegistry::new()),
                sid,
                db.clone(),
            )
        };
        let history = crate::input_runtime::model_history_from_events(&events);
        let (_, items) = deepagent_models::response_items_from_messages(&history);
        let compactor = make_compactor(unreachable_client());
        let (text, usage, _) = compactor
            .summarize_response_item_zone_cancelled(&items, None, None)
            .await
            .unwrap();
        assert!(text.contains("RED"));
        assert_eq!(usage, deepagent_models::Usage::default());
        let (text, usage, _) = compactor
            .summarize_response_item_zone_cancelled(&items, None, None)
            .await
            .unwrap();
        assert!(text.contains("RED"));
        assert_eq!(usage, deepagent_models::Usage::default());
        let (text, usage, _) = compactor.summarize_zone(&history, None).await.unwrap();
        assert!(text.contains("RED"));
        assert_eq!(usage, deepagent_models::Usage::default());

        drop(session);
        crate::service::AppService::from_shared(db.clone())
            .rewind_session(&sid.to_string(), 0)
            .unwrap();
        let mut session = deepagent_session::Session::recover(&db, &SystemClock, sid).unwrap();
        for message in [
            Message::user("Replacement BLUE decision"),
            Message::assistant("Keep BLUE only"),
        ] {
            session
                .append(EventPayload::MessageAppended { message })
                .unwrap();
        }
        let events = EventStore::new(&db).load_session(sid).unwrap();
        let history = crate::input_runtime::model_history_from_events(&events);
        let (_, items) = deepagent_models::response_items_from_messages(&history);
        for path in ["native", "cancelled_native", "message"] {
            let (client, wire) = scripted_client_with_transport(vec![ScriptedTransport::text(
                r#"{"goal":"Keep BLUE","completed":["BLUE decision"]}"#,
            )]);
            let compactor = make_compactor(client);
            let (summary, usage, _) = match path {
                "native" => compactor
                    .summarize_response_item_zone_cancelled(&items, None, None)
                    .await
                    .unwrap(),
                "cancelled_native" => compactor
                    .summarize_response_item_zone_cancelled(
                        &items,
                        Some(Arc::new(AtomicBool::new(false))),
                        None,
                    )
                    .await
                    .unwrap(),
                _ => compactor.summarize_zone(&history, None).await.unwrap(),
            };
            assert!(summary.contains("BLUE"), "{path}: {summary}");
            assert!(!summary.contains("RED"), "{path}: {summary}");
            assert!(
                usage.prompt_tokens > 0,
                "{path} must actually use the model fallback"
            );
            let request = wire.last_prompt();
            assert!(request.contains("BLUE"), "{path}: {request}");
            assert!(
                !request.contains("RED"),
                "{path}: stale note leaked into the model wire"
            );
        }
    }

    #[tokio::test]
    async fn audit_compaction_clears_model_output_but_not_file_edit_cache() {
        // The historical micro helper is test-only. Exercise actual native
        // adoption, automatic engine binding and all three production tools.
        super::file_authority_tests::assert_dropped_read_authority(
            super::file_authority_tests::Replacement::Native,
        )
        .await;
    }

    #[cfg(windows)]
    async fn audit_compaction_hook_command(
        event: &str,
        command_tail: &str,
    ) -> (serde_json::Value, String) {
        use crate::session_memory::testing::{scripted_client_with_transport, ScriptedTransport};
        use deepagent_hooks::{HookDefinitions, SystemHookRunner};

        let dir = tempfile::tempdir().unwrap();
        let payload_path = dir
            .path()
            .join(format!("{}-payload.json", event.to_ascii_lowercase()));
        let quoted = payload_path.to_string_lossy().replace('\'', "''");
        let command = format!(
            "$payload = [Console]::In.ReadToEnd(); [System.IO.File]::WriteAllText('{quoted}', $payload); {command_tail}"
        );
        let mut hook_json = serde_json::json!({ "hooks": {} });
        hook_json["hooks"][event] = serde_json::json!([{
            "hooks": [{
                "type": "command", "shell": "powershell", "timeout": 5,
                "command": command
            }]
        }]);
        let definitions = HookDefinitions::parse(&hook_json.to_string()).unwrap();
        let mut hooks = HookRegistry::new();
        assert_eq!(
            definitions.register_into(&mut hooks, Arc::new(SystemHookRunner)),
            1
        );

        let db = Arc::new(Database::open_in_memory().unwrap());
        let session =
            deepagent_session::Session::create(&db, &deepagent_core::clock::SystemClock, None)
                .unwrap();
        let sid = session.id();
        let (client, transport) = scripted_client_with_transport(vec![ScriptedTransport::text(
            r#"{"goal":"audit compact","completed":["summary"]}"#,
        )]);
        let compactor = HookedReactiveContextCompactor::new(
            client,
            "deepseek-flash".into(),
            Arc::new(hooks),
            sid,
            db,
        );
        let messages = (0..24)
            .map(|index| {
                let text = format!("turn {index}: {}", "historical detail ".repeat(600));
                if index % 2 == 0 {
                    Message::user(text)
                } else {
                    Message::assistant(text)
                }
            })
            .collect::<Vec<_>>();
        assert!(compactor
            .compact(&messages, CompactionTrigger::ContextOverflow)
            .await
            .unwrap()
            .is_some());

        let payload = serde_json::from_str(
            &std::fs::read_to_string(payload_path).expect("PreCompact hook ran"),
        )
        .unwrap();
        (payload, transport.last_prompt())
    }

    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "audit H-110: PreCompact payload must satisfy its required input schema"]
    async fn audit_precompact_payload_includes_required_fields() {
        let (payload, _) = audit_compaction_hook_command("PreCompact", "").await;
        eprintln!("PreCompact payload: {payload}");
        assert!(
            matches!(payload["trigger"].as_str(), Some("manual" | "auto"))
                && payload.get("custom_instructions").is_some()
                && payload["custom_instructions"].is_null(),
            "PreCompact payload misses required schema fields or has an invalid trigger: {payload}"
        );
    }

    #[cfg(windows)]
    #[tokio::test]
    #[ignore = "audit H-110: PostCompact payload must satisfy its required input schema"]
    async fn audit_postcompact_payload_includes_required_fields() {
        let (payload, _) = audit_compaction_hook_command("PostCompact", "").await;
        eprintln!("PostCompact payload: {payload}");
        assert!(
            matches!(payload["trigger"].as_str(), Some("manual" | "auto"))
                && payload["compact_summary"].is_string(),
            "PostCompact payload misses required schema fields or has an invalid trigger: {payload}"
        );
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn audit_precompact_stdout_is_used_as_compaction_instructions() {
        const INSTRUCTIONS: &str = "AUDIT_CUSTOM_COMPACTION_INSTRUCTIONS";
        let (_, model_request) =
            audit_compaction_hook_command("PreCompact", &format!("Write-Output '{INSTRUCTIONS}'"))
                .await;
        eprintln!(
            "precompact_stdout_reaches_model_request={}",
            model_request.contains(INSTRUCTIONS)
        );
        assert!(
            model_request.contains(INSTRUCTIONS),
            "PreCompact stdout was not included in the model's summary request"
        );
    }

    #[tokio::test]
    async fn audit_cancel_interrupts_native_summary_before_next_model_request() {
        use crate::session_memory::testing::{scripted_client_with_transport, ScriptedTransport};
        use deepagent_models::transport::{EventSink, HttpTransport, TransportRequest};
        use deepagent_runtime::{Agent, ModelAgent};
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        use tokio::sync::{Notify, Semaphore};

        struct GatedSummary {
            inner: Arc<ScriptedTransport>,
            entered: Arc<Semaphore>,
            release: Arc<Notify>,
            requests: Arc<AtomicUsize>,
        }

        #[async_trait]
        impl HttpTransport for GatedSummary {
            fn sdk_runtime(&self) -> Result<deepagent_models::sdk::SdkRuntime> {
                let inner = self.inner.clone();
                let entered = self.entered.clone();
                let release = self.release.clone();
                let requests = self.requests.clone();
                crate::sdk_http_fixture::asynchronous(
                    move |request| {
                        let inner = inner.clone();
                        let entered = entered.clone();
                        let release = release.clone();
                        let requests = requests.clone();
                        Box::pin(async move {
                            requests.fetch_add(1, Ordering::SeqCst);
                            entered.add_permits(1);
                            release.notified().await;
                            Ok(inner.reply(&request))
                        })
                    },
                    Default::default(),
                )
            }

            async fn stream(&self, _: TransportRequest, _: &mut dyn EventSink) -> Result<()> {
                panic!("summary cancellation fixture must use SDK HTTP")
            }
        }

        let db = Arc::new(Database::open_in_memory().unwrap());
        let audit_db = db.clone();
        let mut session =
            deepagent_session::Session::create(&db, &deepagent_core::clock::SystemClock, None)
                .unwrap();
        let sid = session.id();
        let items: Vec<_> = (0..24)
            .map(|index| ResponseInputItem::Message {
                role: if index % 2 == 0 { "user" } else { "assistant" }.into(),
                content: format!("turn {index}: {}", "context detail ".repeat(600)),
            })
            .collect();
        for item in &items {
            session.append_response_item(item.clone()).unwrap();
        }
        let (_, inner) = scripted_client_with_transport(vec![ScriptedTransport::text(
            r#"{"goal":"audit cancellation","completed":["summarized"]}"#,
        )]);
        let transport = Arc::new(GatedSummary {
            inner,
            entered: Arc::new(Semaphore::new(0)),
            release: Arc::new(Notify::new()),
            requests: Arc::new(AtomicUsize::new(0)),
        });
        let client = Arc::new(ModelClient::new(
            transport.clone(),
            deepagent_models::ModelConfig::deepseek("audit-placeholder"),
        ));
        let mut agent =
            ModelAgent::new(client.clone(), "deepseek-flash", "rules", "current", vec![])
                .with_response_history(items)
                .with_reactive_compactor(Arc::new(HookedReactiveContextCompactor::new(
                    client,
                    "deepseek-flash".into(),
                    Arc::new(HookRegistry::new()),
                    sid,
                    db,
                )))
                .with_proactive_compaction(2_000);
        let cancel = Arc::new(AtomicBool::new(false));
        let run_cancel = cancel.clone();
        let mut operation =
            tokio::spawn(async move { agent.think_cancelled(0, &[], Some(run_cancel)).await });
        tokio::time::timeout(
            std::time::Duration::from_secs(2),
            transport.entered.acquire(),
        )
        .await
        .expect("production compaction did not request a summary")
        .unwrap()
        .forget();
        cancel.store(true, Ordering::Release);
        let completion =
            tokio::time::timeout(std::time::Duration::from_millis(500), &mut operation).await;
        let stopped_promptly = completion.is_ok();
        transport.release.notify_one();
        let result = match completion {
            Ok(completed) => completed.unwrap(),
            Err(_) => operation.await.unwrap(),
        };
        let requests = transport.requests.load(Ordering::SeqCst);
        eprintln!(
            "stopped_within_500ms={stopped_promptly}, sdk_requests={requests}, result={result:?}"
        );
        assert!(result.unwrap_err().to_string().contains("cancelled"));
        assert_eq!(
            requests, 1,
            "a stopped run must not start its main model request"
        );
        assert!(
            stopped_promptly,
            "run cancellation waited for an unrelated release of the summary response"
        );
        let events = deepagent_persistence::event_store::EventStore::new(&audit_db)
            .load_session(sid)
            .unwrap();
        assert!(
            events.iter().all(|event| !matches!(
                event.payload,
                deepagent_core::event::EventPayload::ContextCompacted { .. }
            )),
            "cancellation during summary must not persist a partial compaction boundary"
        );
    }

    #[tokio::test]
    async fn request_budget_declined_candidate_does_not_write_a_sqlite_boundary() {
        use crate::session_memory::testing::{scripted_client, ScriptedTransport};

        let db = Arc::new(Database::open_in_memory().unwrap());
        let mut session =
            deepagent_session::Session::create(&db, &deepagent_core::clock::SystemClock, None)
                .unwrap();
        let mut source: Vec<_> = (0..24)
            .map(|index| ResponseInputItem::Message {
                role: if index % 2 == 0 { "user" } else { "assistant" }.into(),
                content: format!("turn {index}: {}", "historical details ".repeat(600)),
            })
            .collect();
        let current = ResponseInputItem::Message {
            role: "user".into(),
            content: "keep this active turn".into(),
        };
        source.push(current.clone());
        for item in &source {
            session.append_response_item(item.clone()).unwrap();
        }
        let id = session.id();
        let store = deepagent_persistence::event_store::EventStore::new(&db);
        let before = store.load_session(id).unwrap();
        let compactor = HookedReactiveContextCompactor::new(
            scripted_client(vec![ScriptedTransport::text(
                r#"{"goal":"budget check","completed":["historical work"]}"#,
            )]),
            "deepseek-flash".into(),
            Arc::new(HookRegistry::new()),
            id,
            db.clone(),
        );
        let offers = std::sync::atomic::AtomicUsize::new(0);
        let outcome = compactor
            .compact_response_items_with_budget(
                Some("stable rules"),
                &source,
                CompactionTrigger::AutoCompactThreshold,
                None,
                &|candidate| {
                    assert!(candidate
                        .response_items
                        .as_ref()
                        .unwrap()
                        .contains(&current));
                    offers.fetch_add(1, Ordering::AcqRel);
                    false
                },
            )
            .await
            .unwrap();
        assert_eq!(offers.load(Ordering::Acquire), 1);
        assert!(outcome.compaction.is_none());
        let after = store.load_session(id).unwrap();
        assert_eq!(after.len(), before.len());
        assert!(
            crate::input_runtime::response_items_from_events(&after)
                == crate::input_runtime::response_items_from_events(&before),
            "the rejected candidate must not change the replayed Surface"
        );
    }

    #[tokio::test]
    async fn native_threshold_summary_changes_request_and_survives_database_reopen() {
        use crate::session_memory::testing::{scripted_client_with_transport, ScriptedTransport};
        use deepagent_runtime::{Agent, ModelAgent};

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("threshold-summary.sqlite3");
        let db = Arc::new(Database::open(&path).unwrap());
        let mut session =
            deepagent_session::Session::create(&db, &deepagent_core::clock::SystemClock, None)
                .unwrap();
        let sid = session.id();
        let mut items: Vec<_> = (0..24)
            .map(|index| ResponseInputItem::Message {
                role: if index % 2 == 0 { "user" } else { "assistant" }.into(),
                content: format!("unique turn {index}: {}", "historical details ".repeat(600)),
            })
            .collect();
        let call = ResponseInputItem::FunctionCall {
            call_id: "audit-retained-call".into(),
            name: "read_file".into(),
            arguments: " { \"path\" : \"kept.txt\" } ".into(),
        };
        let output = ResponseInputItem::FunctionCallOutput {
            call_id: "audit-retained-call".into(),
            output: "audit retained result".into(),
        };
        items.extend([call.clone(), output.clone()]);
        for item in &items {
            session.append_response_item(item.clone()).unwrap();
        }
        let (client, transport) = scripted_client_with_transport(vec![
            ScriptedTransport::text(
                r#"{"goal":"audit summary","completed":["audit-summary-token"]}"#,
            ),
            ScriptedTransport::text("completed"),
        ]);
        let mut agent = ModelAgent::new(
            client.clone(),
            "deepseek-flash",
            "protected rules",
            "current",
            vec![],
        )
        .with_response_history(items)
        .with_snip_tool(deepagent_builtins::SNIP_HISTORY_TOOL_NAME)
        .with_reactive_compactor(Arc::new(HookedReactiveContextCompactor::new(
            client,
            "deepseek-flash".into(),
            Arc::new(HookRegistry::new()),
            sid,
            db.clone(),
        )))
        .with_proactive_compaction(2_000);
        // Persist the same live user item as AppCore admission does before think.
        session
            .append_response_item(ResponseInputItem::Message {
                role: "user".into(),
                content: "current".into(),
            })
            .unwrap();
        agent.think(0, &[]).await.unwrap();
        let request: serde_json::Value = serde_json::from_str(&transport.last_prompt()).unwrap();
        let sent: Vec<ResponseInputItem> =
            serde_json::from_value(request["input"].clone()).unwrap();
        assert_eq!(request["instructions"], "protected rules");
        assert!(request.to_string().contains("audit-summary-token"));
        assert!(!request.to_string().contains("unique turn 0:"));
        assert!(sent.contains(&call) && sent.contains(&output));
        assert!(
            matches!(sent.last(), Some(ResponseInputItem::Message { role, content })
            if role == "user" && content.starts_with("current\n[id:u"))
        );
        drop(agent);
        drop(session);
        drop(db);

        let reopened = Database::open(&path).unwrap();
        let events = deepagent_persistence::event_store::EventStore::new(&reopened)
            .load_session(sid)
            .unwrap();
        let boundaries: Vec<_> = events
            .iter()
            .filter_map(|event| match &event.payload {
                EventPayload::ContextCompacted {
                    tokens_before,
                    tokens_after,
                    ..
                } => Some((*tokens_before, *tokens_after)),
                _ => None,
            })
            .collect();
        assert_eq!(boundaries.len(), 1);
        assert!(boundaries[0].1 < boundaries[0].0);
        assert!(events.iter().any(|event| matches!(&event.payload,
            EventPayload::ResponseItemAppended {
                item: ResponseInputItem::Message { content, .. }
            , .. } if content.starts_with("unique turn 0:"))));
        let replay = crate::input_runtime::response_items_from_events(&events);
        assert!(
            replay == sent,
            "reopen must recover the exact compacted request surface"
        );
        eprintln!(
            "threshold=2000, estimated_tokens={} -> {}, wire_items={}, reopened_items={}",
            boundaries[0].0,
            boundaries[0].1,
            sent.len(),
            replay.len()
        );
    }

    #[tokio::test]
    async fn native_prune_changes_wire_and_survives_database_reopen() {
        use crate::session_memory::testing::{scripted_client_with_transport, ScriptedTransport};
        use deepagent_runtime::{Agent, ModelAgent};
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("surface.sqlite3");
        let db = Arc::new(Database::open(&path).unwrap());
        let clock = deepagent_core::clock::SystemClock;
        let mut session = deepagent_session::Session::create(&db, &clock, None).unwrap();
        let sid = session.id();
        let original = "original-large-tool-result".repeat(4_000);
        let mut items = vec![
            ResponseInputItem::Message {
                role: "user".into(),
                content: "old task".into(),
            },
            ResponseInputItem::FunctionCall {
                call_id: "old-c1".into(),
                name: "read_file".into(),
                arguments: r#"{"path":"a.txt"}"#.into(),
            },
            ResponseInputItem::FunctionCallOutput {
                call_id: "old-c1".into(),
                output: original.clone().into(),
            },
        ];
        for index in 0..10 {
            items.push(ResponseInputItem::Message {
                role: if index % 2 == 0 { "user" } else { "assistant" }.into(),
                content: format!("recent {index}"),
            });
        }
        for item in &items {
            session.append_response_item(item.clone()).unwrap();
        }
        let (client, transport) =
            scripted_client_with_transport(vec![ScriptedTransport::text("done")]);
        let mut agent =
            ModelAgent::new(client.clone(), "deepseek-flash", "rules", "current", vec![])
                .with_response_history(items)
                .with_surface_persistence(Arc::new(SessionSurfaceStore {
                    db: db.clone(),
                    session_id: sid,
                }))
                .with_reactive_compactor(Arc::new(HookedReactiveContextCompactor::new(
                    client,
                    "deepseek-flash".into(),
                    Arc::new(HookRegistry::new()),
                    sid,
                    db.clone(),
                )))
                .with_proactive_compaction(2_000);
        agent.think(0, &[]).await.unwrap();
        let wire = transport.last_prompt();
        assert!(!wire.contains(&original));
        let request: serde_json::Value = serde_json::from_str(&wire).unwrap();
        let rendered = request["input"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["call_id"] == "old-c1" && item["type"] == "function_call_output")
            .unwrap()["output"]
            .as_str()
            .unwrap();
        let receipt: serde_json::Value = serde_json::from_str(rendered).unwrap();
        assert_eq!(receipt["surface"], "execution_receipt");
        assert_eq!(receipt["tool"], "read_file");
        assert!(rendered.len() < 1500);
        assert!(wire.contains("read_file") && wire.contains("old-c1"));
        drop(agent);
        drop(session);
        drop(db);
        let reopened = Database::open(&path).unwrap();
        let events = deepagent_persistence::event_store::EventStore::new(&reopened)
            .load_session(sid)
            .unwrap();
        assert!(events.iter().any(|event| matches!(&event.payload, EventPayload::ResponseItemAppended { item: ResponseInputItem::FunctionCallOutput { output, .. } , .. } if output == &original.clone().into())), "raw event remains unchanged");
        assert!(events
            .iter()
            .any(|event| matches!(event.payload, EventPayload::ContextSurfacePatched { .. })));
        let replay = crate::input_runtime::response_items_from_events(&events);
        let replay_wire = deepagent_models::ResponseRequest::from_response_items(
            "deepseek-flash",
            Some("rules".into()),
            replay,
        );
        let replay_wire = serde_json::to_value(replay_wire).unwrap();
        assert!(!replay_wire.to_string().contains(&original));
        // This direct ModelAgent fixture adds an unpersisted "current" user
        // prompt; compare the persisted trajectory, not that live-only tail.
        // User tags are added at request preparation; compare the durable
        // tool output independently of those routing tags.
        assert_eq!(request["input"][2], replay_wire["input"][2]);
    }

    #[tokio::test]
    async fn native_summary_keeps_exact_tool_metadata_and_image_refs_across_replay() {
        assert_native_summary_retains_image_role(None).await;
    }

    #[tokio::test]
    async fn h171_native_summary_retains_imported_image_roles_across_cold_replay() {
        for role in ["user", "developer", "system", "assistant"] {
            assert_native_summary_retains_image_role(Some(role)).await;
        }
    }

    async fn assert_native_summary_retains_image_role(native_role: Option<&str>) {
        use crate::session_memory::testing::{scripted_client, ScriptedTransport};
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("native-image-summary.db");
        let db = Arc::new(Database::open(&path).unwrap());
        let clock = deepagent_core::clock::SystemClock;
        let mut session = deepagent_session::Session::create(&db, &clock, None).unwrap();
        let sid = session.id();
        for index in 0..24 {
            session
                .append_response_item(ResponseInputItem::Message {
                    role: "user".into(),
                    content: format!("turn {index}: {}", "detail ".repeat(520)),
                })
                .unwrap();
        }
        let image_message = Message::user("retained image").with_attachments(vec![
            deepagent_core::message::MessageAttachment {
                sha256: Some("a".repeat(64)),
                id: "retained-image".into(),
                kind: "image".into(),
                path: Some("retained.png".into()),
                media_type: Some("image/png".into()),
            },
        ]);
        let image_item = ResponseInputItem::InputMessage {
            role: native_role.unwrap_or("user").into(),
            content: image_message.content.clone(),
            attachments: image_message.attachments.clone(),
        };
        if native_role.is_some() {
            session.append_response_item(image_item.clone()).unwrap();
        } else {
            session
                .append(EventPayload::MessageAppended {
                    message: image_message,
                })
                .unwrap();
        }
        let call = ResponseInputItem::FunctionCall {
            call_id: "retained-c1".into(),
            name: "read_file".into(),
            arguments: " {  \"path\" : \"src/lib.rs\" } ".into(),
        };
        session.append_response_item(call.clone()).unwrap();
        let tool_output = ResponseInputItem::FunctionCallOutput {
            call_id: "retained-c1".into(),
            output: deepagent_core::tool_content::ToolResultBody::with_parts(
                "file content".into(),
                &[deepagent_core::tool_content::ToolResultPart::Image {
                    attachment: deepagent_core::message::MessageAttachment {
                        id: "retained-tool-image".into(),
                        kind: "image".into(),
                        media_type: Some("image/png".into()),
                        path: Some("retained-tool.png".into()),
                        sha256: Some("b".repeat(64)),
                    },
                }],
            ),
        };
        session.append_response_item(tool_output.clone()).unwrap();
        let store = deepagent_persistence::event_store::EventStore::new(&db);
        let before = store.load_session(sid).unwrap();
        let items = crate::input_runtime::response_items_from_events(&before);
        // Replay decorates user content with the existing stable snip tag;
        // compare compaction with that authoritative Surface, not raw events.
        let retained_image = items
            .iter()
            .find(|item| {
                matches!(item,
            ResponseInputItem::InputMessage { role, .. }
                if role == native_role.unwrap_or("user")
                    && item.image_attachments() == image_item.image_attachments())
            })
            .expect("replay must retain the imported role and references")
            .clone();
        let compactor = HookedReactiveContextCompactor::new(
            scripted_client(vec![ScriptedTransport::text(
                "{\"goal\":\"ship\",\"completed\":[\"checked files\"]}",
            )]),
            "deepseek-flash".into(),
            Arc::new(HookRegistry::new()),
            sid,
            db.clone(),
        );
        let compacted = compactor
            .compact_response_items(
                Some("protected system head"),
                &items,
                CompactionTrigger::ContextOverflow,
            )
            .await
            .unwrap()
            .unwrap();
        assert!(compacted.tokens_after < compacted.tokens_before);
        let compacted_items = compacted.response_items.unwrap();
        assert!(
            compacted_items.contains(&retained_image),
            "native role, text and ordered references must remain exact"
        );
        assert!(
            compacted_items.contains(&call),
            "arguments must not be reserialized through Message"
        );
        assert!(
            compacted_items.contains(&tool_output),
            "H127 retained typed tool output must remain exact across native compaction"
        );
        let after = store.load_session(sid).unwrap();
        assert!(after.iter().any(|event| matches!(
            &event.payload,
            EventPayload::ContextCompacted {
                first_kept_sequence: Some(_),
                summary: Some(_),
                ..
            }
        )));
        let replay = crate::input_runtime::response_items_from_events(&after);
        assert_eq!(
            replay, compacted_items,
            "live and durable native summary surfaces agree"
        );
        assert!(
            after.len() > before.len(),
            "original events remain in the log"
        );
        drop(compactor);
        drop(session);
        drop(db);
        let reopened = Database::open(&path).unwrap();
        let cold = deepagent_persistence::event_store::EventStore::new(&reopened)
            .load_session(sid)
            .unwrap();
        assert_eq!(
            crate::input_runtime::response_items_from_events(&cold),
            compacted_items,
            "cold compaction replay must not relabel imported images"
        );
    }

    #[tokio::test]
    async fn h152_native_compaction_preserves_discovery_pair_and_catalog() {
        use crate::session_memory::testing::{scripted_client, ScriptedTransport};
        let call: ResponseInputItem = serde_json::from_value(serde_json::json!({
            "type":"tool_search_call", "call_id":"discovery", "execution":"client",
            "status":"completed", "arguments":{"query":"calendar"}
        }))
        .unwrap();
        let output: ResponseInputItem = serde_json::from_value(serde_json::json!({
            "type":"tool_search_output", "call_id":"discovery", "execution":"client",
            "status":"completed", "tools":[{"type":"function", "name":"calendar_create", "parameters":{"type":"object"}}]
        })).unwrap();
        let mut items = vec![
            ResponseInputItem::Message {
                role: "user".into(),
                content: "old detail ".repeat(15_000),
            },
            call.clone(),
        ];
        for index in 0..5 {
            items.push(ResponseInputItem::Message {
                role: if index % 2 == 0 { "user" } else { "assistant" }.into(),
                content: "tail ".repeat(2_200),
            });
            if index == 0 {
                items.push(output.clone());
            }
        }
        assert_eq!(pairing_safe_response_item_compaction_split(&items), Some(1));
        let db = Arc::new(Database::open_in_memory().unwrap());
        let clock = deepagent_core::clock::SystemClock;
        let mut session = deepagent_session::Session::create(&db, &clock, None).unwrap();
        for item in &items {
            session.append_response_item(item.clone()).unwrap();
        }
        let events = deepagent_persistence::event_store::EventStore::new(&db)
            .load_session(session.id())
            .unwrap();
        let items = crate::input_runtime::response_items_from_events(&events);
        let compactor = HookedReactiveContextCompactor::new(
            scripted_client(vec![ScriptedTransport::text(
                "{\"goal\":\"calendar\",\"completed\":[\"old work\"]}",
            )]),
            "deepseek-flash".into(),
            Arc::new(HookRegistry::new()),
            session.id(),
            db.clone(),
        );
        let compacted = compactor
            .compact_response_items(None, &items, CompactionTrigger::ContextOverflow)
            .await
            .unwrap()
            .unwrap();
        let kept = compacted.response_items.unwrap();
        assert!(kept.contains(&call));
        assert!(kept.contains(&output));
        assert!(compacted.tokens_after < compacted.tokens_before);
        let events = deepagent_persistence::event_store::EventStore::new(&db)
            .load_session(session.id())
            .unwrap();
        let replay = crate::input_runtime::response_items_from_events(&events);
        assert_eq!(replay, kept);
    }

    #[tokio::test]
    async fn audit_ineffective_native_compaction_still_accounts_summary_usage() {
        use crate::session_memory::testing::{scripted_client_with_transport, ScriptedTransport};
        use deepagent_runtime::{Agent, ModelAgent};

        let db = Arc::new(Database::open_in_memory().unwrap());
        let clock = deepagent_core::clock::SystemClock;
        let session = deepagent_session::Session::create(&db, &clock, None).unwrap();
        let mut history = vec![ResponseInputItem::Message {
            role: "user".into(),
            content: "old task".into(),
        }];
        for index in 0..4 {
            history.push(ResponseInputItem::Message {
                role: if index % 2 == 0 { "user" } else { "assistant" }.into(),
                content: format!("recent {index}: {}", "tail ".repeat(2200)),
            });
        }
        let mut expected_input = history.clone();
        expected_input.push(ResponseInputItem::Message {
            role: "user".into(),
            content: "current".into(),
        });
        assert_eq!(
            pairing_safe_response_item_compaction_split(&expected_input),
            Some(1),
            "production keep-window must retain the large tail and summarize only the tiny prefix"
        );
        let (summary_client, summary_transport) = scripted_client_with_transport(vec![
            ScriptedTransport::text(
                r#"{"goal":"old task","completed":["reviewed the earlier task"],"pending":[],"decisions":[],"failures":[]}"#,
            ),
        ]);
        let (main_client, main_transport) =
            scripted_client_with_transport(vec![ScriptedTransport::text("done")]);
        let mut agent = ModelAgent::new(main_client, "deepseek-flash", "rules", "current", vec![])
            .with_response_history(history)
            .with_reactive_compactor(Arc::new(HookedReactiveContextCompactor::new(
                summary_client,
                "deepseek-flash".into(),
                Arc::new(HookRegistry::new()),
                session.id(),
                db.clone(),
            )))
            .with_proactive_compaction(1);
        agent.think(0, &[]).await.unwrap();

        assert!(!summary_transport.last_prompt().is_empty());
        assert!(main_transport.last_prompt().contains("old task"));
        let events = deepagent_persistence::event_store::EventStore::new(&db)
            .load_session(session.id())
            .unwrap();
        assert!(!events
            .iter()
            .any(|event| matches!(event.payload, EventPayload::ContextCompacted { .. })));
        let main_usage = agent.cumulative_usage().unwrap();
        let side_usage = agent.side_usage();
        eprintln!(
            "audit ineffective summary: model_calls=2, summary_usage=120+18, main_billed={}, side_usage={side_usage:?}, adopted=false",
            main_usage.billed_prompt_tokens
        );
        assert_eq!(main_usage.billed_prompt_tokens, 120);
        assert_eq!(
            side_usage.map(|usage| (usage.billed_prompt_tokens, usage.completion_tokens)),
            Some((120, 18)),
            "provider-reported summary spend must be collected even when the original surface is kept"
        );
    }

    #[tokio::test]
    async fn audit_native_summary_replay_preserves_repeated_assistant_boundary() {
        use crate::session_memory::testing::{scripted_client, ScriptedTransport};
        let db = Arc::new(Database::open_in_memory().unwrap());
        let clock = deepagent_core::clock::SystemClock;
        let mut session = deepagent_session::Session::create(&db, &clock, None).unwrap();
        let sid = session.id();
        for index in 0..24 {
            session
                .append_response_item(ResponseInputItem::Message {
                    role: "user".into(),
                    content: format!("old turn {index}: {}", "detail ".repeat(520)),
                })
                .unwrap();
            session
                .append_response_item(ResponseInputItem::Message {
                    role: "assistant".into(),
                    content: if index == 0 {
                        "Done".into()
                    } else {
                        format!("Old answer {index}")
                    },
                })
                .unwrap();
        }
        session
            .append_response_item(ResponseInputItem::Message {
                role: "user".into(),
                content: "Finish this milestone".into(),
            })
            .unwrap();
        let repeated = ResponseInputItem::Message {
            role: "assistant".into(),
            content: "Done".into(),
        };
        let retained_event = session.append_response_item(repeated.clone()).unwrap();
        for index in 0..4 {
            session
                .append_response_item(ResponseInputItem::Message {
                    role: if index % 2 == 0 { "user" } else { "assistant" }.into(),
                    content: format!("recent {index}: {}", "tail ".repeat(2200)),
                })
                .unwrap();
        }
        let store = deepagent_persistence::event_store::EventStore::new(&db);
        let items =
            crate::input_runtime::response_items_from_events(&store.load_session(sid).unwrap());
        let split = pairing_safe_response_item_compaction_split(&items).unwrap();
        assert_eq!(
            split,
            items.len() - 5,
            "fixture must use the production tail selector"
        );
        assert_eq!(items[split], repeated);
        let compactor = HookedReactiveContextCompactor::new(
            scripted_client(vec![ScriptedTransport::text(
                "{\"goal\":\"ship\",\"completed\":[\"old milestones\"]}",
            )]),
            "deepseek-flash".into(),
            Arc::new(HookRegistry::new()),
            sid,
            db.clone(),
        );
        let compacted = compactor
            .compact_response_items(None, &items, CompactionTrigger::ContextOverflow)
            .await
            .unwrap()
            .unwrap();
        let live = compacted.response_items.unwrap();
        let events = store.load_session(sid).unwrap();
        let saved_cut = events.iter().rev().find_map(|event| match &event.payload {
            EventPayload::ContextCompacted {
                first_kept_sequence,
                ..
            } => *first_kept_sequence,
            _ => None,
        });
        let replay = crate::input_runtime::response_items_from_events(&events);
        eprintln!(
            "audit native compaction cut: expected={:?}, saved={saved_cut:?}, original_items={}, live_items={}, replay_items={}",
            retained_event.sequence, items.len(), live.len(), replay.len()
        );
        assert!(
            replay == live,
            "recovery must preserve the compacted surface even when assistant text repeats"
        );
    }

    fn tool_call(
        id: &str,
        name: &str,
        args: serde_json::Value,
    ) -> deepagent_core::message::ToolCall {
        deepagent_core::message::ToolCall {
            id: id.to_string(),
            name: name.to_string(),
            arguments: args,
        }
    }

    fn assistant_with_calls(calls: Vec<deepagent_core::message::ToolCall>) -> Message {
        Message {
            role: deepagent_core::message::Role::Assistant,
            content: String::new(),
            reasoning_content: None,
            tool_calls: calls,
            tool_call_id: None,
            attachments: Vec::new(),
        }
    }

    #[test]
    fn micro_compact_clears_only_old_large_tool_results() {
        let big = "x".repeat(1_000);
        let messages = vec![
            Message::system("sys"),
            Message::user("task"),
            assistant_with_calls(vec![tool_call("c1", "read_file", serde_json::json!({}))]),
            Message::tool_result("c1", big.clone()),
            Message::assistant("progress"),
            Message::tool_result("c2", big.clone()), // inside retained tail
        ];
        // system_end=1, split=3 -> zone is indices [1..4)
        let (out, cleared) = micro_compact_tool_results(&messages, 1, 3).unwrap();
        assert_eq!(cleared, 1);
        assert!(out[3].content.contains("\"surface\":\"execution_receipt\""));
        assert_eq!(out[3].tool_call_id.as_deref(), Some("c1"));
        // Retained-tail tool result untouched.
        assert_eq!(out[5].content, big);
        // Small/short results and non-tool roles untouched.
        assert_eq!(out[1].content, "task");
    }

    #[test]
    fn micro_compact_returns_none_when_nothing_to_clear() {
        let messages = vec![
            Message::system("sys"),
            Message::user("task"),
            Message::assistant("answer"),
        ];
        assert!(micro_compact_tool_results(&messages, 1, 2).is_none());
    }

    #[test]
    fn reinjection_block_carries_files_failures_and_skills() {
        let zone = vec![
            assistant_with_calls(vec![
                tool_call(
                    "c1",
                    "write_file",
                    serde_json::json!({"path": "src/lib.rs"}),
                ),
                tool_call("c2", "skill", serde_json::json!({"id": "docx"})),
                tool_call("c3", "bash", serde_json::json!({"command": "cargo test"})),
            ]),
            Message::tool_result("c1", r#"{"status":"ok"}"#.to_string()),
            Message::tool_result(
                "c3",
                r#"{"status":"error","error":"2 tests failed"}"#.to_string(),
            ),
        ];
        let block = compaction_reinjection_block(&zone).unwrap();
        assert!(block.contains("src/lib.rs"));
        assert!(block.contains("docx"));
        assert!(block.contains("bash"));
        assert!(block.contains("2 tests failed"));
    }

    #[test]
    fn reinjection_block_empty_zone_returns_none() {
        assert!(compaction_reinjection_block(&[Message::user("hello")]).is_none());
    }

    #[test]
    fn invoked_skill_body_uses_paired_wire_output_and_recovers_after_compaction() {
        let body = "Use the document workflow.\nRead the \"format\" examples.";
        let output = serde_json::json!({"id":"docx", "body":body});
        let records = [invoked_skill_record_from_output("docx", &output).unwrap()];
        let call = ResponseInputItem::FunctionCall {
            call_id: "skill-call".into(),
            name: "skill".into(),
            arguments: r#"{"id":"docx"}"#.into(),
        };
        let result = ResponseInputItem::FunctionCallOutput {
            call_id: "skill-call".into(),
            output: serde_json::json!({"status":"ok", "result":output})
                .to_string()
                .into(),
        };
        assert!(invoked_skills_still_needed(&records, &[call.clone(), result.clone()]).is_empty());
        assert_eq!(
            invoked_skills_still_needed(&records, &[result]),
            vec![&records[0]]
        );
        let cleared = ResponseInputItem::FunctionCallOutput {
            call_id: "skill-call".into(),
            output: r#"{"status":"cleared"}"#.into(),
        };
        let needed = invoked_skills_still_needed(&records, &[call, cleared]);
        assert!(invoked_skills_reminder(needed).unwrap().contains(body));
    }

    /// Phase 2 — the boundary has to be durable on the overflow route too. A
    /// summary only adopted in memory leaves the NEXT run replaying the whole
    /// transcript the previous run already paid to compress.
    #[tokio::test]
    async fn a_reactive_boundary_is_durable_and_the_next_run_replays_from_it() {
        use crate::session_memory::testing::{scripted_client, ScriptedTransport};
        use deepagent_core::event::EventPayload;

        let db = Arc::new(deepagent_persistence::Database::open_in_memory().unwrap());
        let clock = deepagent_core::clock::SystemClock;
        let mut session =
            deepagent_session::Session::create(&db, &clock, Some("reactive-boundary")).unwrap();
        // ~910 tokens per turn (the heuristic counts 4 chars/token), so 24 turns
        // sit near 22k: past the 10k tail floor with a real prefix left to fold.
        // A smaller transcript cannot cut anything and would prove nothing here.
        let filler = "detail ".repeat(520);
        for turn in 0..24 {
            session
                .append(EventPayload::MessageAppended {
                    message: Message::user(format!("turn {turn} {filler}")),
                })
                .unwrap();
        }
        let session_id = session.id();
        let store = deepagent_persistence::event_store::EventStore::new(&db);
        let history = crate::input_runtime::model_history_from_events(
            &store.load_session(session_id).unwrap(),
        );
        assert_eq!(history.len(), 24, "precondition: nothing compacted yet");

        let compactor = HookedReactiveContextCompactor::new(
            scripted_client(vec![ScriptedTransport::text(
                "{\"goal\":\"ship\",\"completed\":[\"wrote code\"]}",
            )]),
            "deepseek-chat".to_string(),
            Arc::new(HookRegistry::new()),
            session_id,
            db.clone(),
        );
        let adopted = compactor
            .compact(&history, CompactionTrigger::ContextOverflow)
            .await
            .unwrap()
            .expect("the overflow pass summarizes the prefix");
        assert!(
            adopted.tokens_after < adopted.tokens_before,
            "{} -> {}",
            adopted.tokens_before,
            adopted.tokens_after
        );

        let reloaded = store.load_session(session_id).unwrap();
        let written = reloaded.iter().find_map(|event| match &event.payload {
            EventPayload::ContextCompacted {
                strategy,
                summary,
                first_kept_sequence,
                ..
            } => Some((strategy.as_str(), summary.clone(), *first_kept_sequence)),
            _ => None,
        });
        let (strategy, summary, cut) = written.expect("the reactive pass wrote a durable boundary");
        assert_eq!(
            strategy,
            deepagent_core::compaction_strategy::REACTIVE_MODEL
        );
        let summary = summary.expect("the boundary carries the summary the model reads");
        assert!(
            summary.contains(&session.transcript_dir().display().to_string()),
            "the durable summary lost the transcript pointer"
        );
        let cut = cut.expect("the boundary names the surviving tail");

        // What the next run rebuilds: the summary standing in for the prefix, and
        // the verbatim tail it kept — never the folded prefix again.
        let view = crate::input_runtime::model_history_from_events(&reloaded);
        assert!(
            view[0]
                .content
                .starts_with(crate::input_runtime::COMPACTED_SUMMARY_HEADER),
            "{:?}",
            view[0].content
        );
        assert!(
            view.len() < history.len(),
            "the boundary did not shorten what the next run replays: {} -> {}",
            history.len(),
            view.len()
        );
        assert_eq!(
            view.last().map(|message| message.content.as_str()),
            history.last().map(|message| message.content.as_str()),
            "the compaction's verbatim tail must survive the replay"
        );
        assert!(
            !view
                .iter()
                .any(|message| message.content == history[0].content),
            "the folded prefix is still in the model view"
        );
        assert!(cut > 0, "the cut point must skip the folded prefix: {cut}");
    }

    /// A boundary is recorded in the session the compactor belongs to, never in
    /// whichever log happens to hold matching text. This is the property that keeps
    /// a sub-agent's compaction from cutting the parent's transcript (the sub-agent
    /// runs on its own session id, and its seeded history is not in that log at all).
    #[tokio::test]
    async fn a_boundary_lands_only_in_the_compactor_own_session() {
        use crate::session_memory::testing::{scripted_client, ScriptedTransport};
        use deepagent_core::event::EventPayload;

        let db = Arc::new(deepagent_persistence::Database::open_in_memory().unwrap());
        let clock = deepagent_core::clock::SystemClock;
        let filler = "detail ".repeat(520);
        let mut donor =
            deepagent_session::Session::create(&db, &clock, Some("matching-log")).unwrap();
        let seeded: Vec<Message> = (0..24)
            .map(|turn| Message::user(format!("turn {turn} {filler}")))
            .collect();
        for message in &seeded {
            donor
                .append(EventPayload::MessageAppended {
                    message: message.clone(),
                })
                .unwrap();
        }
        // The compactor's own session is empty: the text it must match does not
        // exist in its log.
        let own =
            deepagent_session::Session::create(&db, &clock, Some("compactor-session")).unwrap();
        let store = deepagent_persistence::event_store::EventStore::new(&db);

        let compactor = HookedReactiveContextCompactor::new(
            scripted_client(vec![ScriptedTransport::text(
                "{\"goal\":\"ship\",\"completed\":[\"wrote code\"]}",
            )]),
            "deepseek-chat".to_string(),
            Arc::new(HookRegistry::new()),
            own.id(),
            db.clone(),
        );
        let donor_events = store.load_session(donor.id()).unwrap();
        let adopted = compactor
            .compact(
                &crate::input_runtime::model_history_from_events(&donor_events),
                CompactionTrigger::ContextOverflow,
            )
            .await
            .unwrap();
        assert!(adopted.is_some(), "precondition: the pass still summarized");

        for (label, id) in [("compactor", own.id()), ("donor", donor.id())] {
            let events = store.load_session(id).unwrap();
            assert!(
                !events
                    .iter()
                    .any(|event| matches!(event.payload, EventPayload::ContextCompacted { .. })),
                "{label} gained a boundary it should not have"
            );
        }
    }

    #[test]
    fn the_cut_grows_to_both_floors_and_stops_at_the_cap() {
        let window = ContextPolicy::KEEP_WINDOW;
        assert_eq!(window.min_tokens, 10_000);
        assert_eq!(window.min_text_block_entries, 5);
        assert_eq!(window.max_tokens, 40_000);

        // One giant recent entry: the cap is reached on the first step, so only
        // it is retained. Keeping the eight-entry "recent window" here is what
        // used to leave the compacted request still over budget.
        let counts = [vec![500; 7], vec![45_000]].concat();
        let text = vec![true; counts.len()];
        assert_eq!(budgeted_tail_split(&counts, &text, window), Some(7));

        // Both minimums gate the cut: ten 1k entries carry enough tokens, but
        // only the last five are prose, so the tail keeps expanding until five
        // text entries and 10k tokens are both inside it.
        let counts = vec![1_000; 12];
        let mut text = vec![false; 7];
        text.extend_from_slice(&[true; 5]);
        let all_text = vec![true; counts.len()];
        assert_eq!(budgeted_tail_split(&counts, &text, window), Some(2));
        // Same tokens, prose all the way back: the token floor alone stops it.
        assert_eq!(budgeted_tail_split(&counts, &all_text, window), Some(2));

        // A body smaller than the floor is not worth compacting: the tail would
        // swallow everything and free nothing.
        let counts = vec![1_000; 4];
        let text = vec![true; 4];
        assert_eq!(budgeted_tail_split(&counts, &text, window), None);
    }

    #[test]
    fn the_cut_never_lands_between_a_tool_request_and_its_result() {
        let items = [
            ResponseInputItem::Message {
                role: "user".into(),
                content: "older".into(),
            },
            ResponseInputItem::FunctionCall {
                call_id: "c1".into(),
                name: "read_file".into(),
                arguments: "{}".into(),
            },
            ResponseInputItem::FunctionCallOutput {
                call_id: "c1".into(),
                output: "result".into(),
            },
            ResponseInputItem::Message {
                role: "user".into(),
                content: "tail".into(),
            },
        ];
        let is_output = |index: usize| is_tool_output_item(&items[index]);

        // A cut on the result (2) must walk back to the request that made it;
        // a cut already on a request (1) or on prose (3) stays put.
        assert_eq!(retain_whole_tool_pair(2, items.len(), is_output), 1);
        assert_eq!(retain_whole_tool_pair(1, items.len(), is_output), 1);
        assert_eq!(retain_whole_tool_pair(3, items.len(), is_output), 3);

        // Tool traffic never counts as prose, so a tail of dumps alone cannot
        // satisfy the text floor.
        assert!(!response_item_carries_text(&items[1]));
        assert!(!response_item_carries_text(&items[2]));
        assert!(response_item_carries_text(&items[3]));
    }

    #[test]
    fn response_item_reinjection_reads_raw_arguments_and_failures() {
        let zone = vec![
            ResponseInputItem::FunctionCall {
                call_id: "c1".into(),
                name: "write_file".into(),
                arguments: r#"{"path":"src/lib.rs"}"#.into(),
            },
            ResponseInputItem::FunctionCall {
                call_id: "c2".into(),
                name: "skill".into(),
                arguments: r#"{"id":"docx"}"#.into(),
            },
            ResponseInputItem::FunctionCall {
                call_id: "c3".into(),
                name: "bash".into(),
                arguments: r#"{"command":"cargo test"}"#.into(),
            },
            ResponseInputItem::FunctionCallOutput {
                call_id: "c3".into(),
                output: r#"{"status":"error","error":"2 tests failed"}"#.into(),
            },
        ];

        let block = compaction_reinjection_block_from_items(&zone).unwrap();

        assert!(block.contains("src/lib.rs"));
        assert!(block.contains("docx"));
        assert!(block.contains("bash"));
        assert!(block.contains("2 tests failed"));
    }

    #[test]
    fn compaction_breaker_cooldown_and_trip() {
        let mut breaker = CompactionBreaker::default();
        assert!(breaker.admit());
        // Immediately after: cooldown rejects.
        assert!(!breaker.admit());
        breaker.record_ineffective();
        breaker.record_ineffective();
        // Two ineffective attempts: not yet tripped (CC threshold is 3).
        breaker.last_attempt = None;
        assert!(breaker.admit());
        breaker.record_ineffective();
        // Tripped after the third: rejected regardless of time.
        breaker.last_attempt = None;
        assert!(!breaker.admit());
    }

    fn style_entry(
        name: &str,
        description: &str,
        prompt: &str,
        force_for_plugin: Option<bool>,
    ) -> PluginOutputStyleEntry {
        PluginOutputStyleEntry {
            plugin_id: "writer@personal".to_string(),
            plugin_name: "writer".to_string(),
            name: name.to_string(),
            description: description.to_string(),
            prompt: prompt.to_string(),
            force_for_plugin,
            source_path: None,
        }
    }

    #[test]
    fn plugin_output_styles_prompt_uses_forced_style() {
        let block = plugin_output_styles_prompt(&[
            style_entry(
                "writer:plain",
                "Plain style",
                "Use plain language.",
                Some(false),
            ),
            style_entry(
                "writer:release",
                "Release style",
                "Write crisp release notes.",
                Some(true),
            ),
        ])
        .unwrap();

        assert!(block.contains("writer:release"));
        assert!(block.contains("forced for this run"));
        assert!(block.contains("Write crisp release notes."));
        assert!(!block.contains("Use plain language."));
    }

    #[test]
    fn plugin_output_styles_prompt_lists_optional_styles() {
        let block = plugin_output_styles_prompt(&[style_entry(
            "writer:plain",
            "Plain style\nwith whitespace",
            "Use plain language.",
            None,
        )])
        .unwrap();

        assert!(block.contains("# Plugin output styles"));
        assert!(block.contains("`writer:plain`"));
        assert!(block.contains("Plain style with whitespace"));
        assert!(block.contains("Use plain language."));
    }

    #[test]
    fn compose_prompt_keeps_runtime_reminders_before_user_text() {
        use deepagent_context::{AttachmentLayer, ContextAttachment};
        let remote = ContextAttachment::new(
            "remote_context",
            AttachmentLayer::UserInput,
            130,
            "<system-reminder>\nremote\n</system-reminder>",
        );
        let knowledge = ContextAttachment::new(
            "knowledge_passive",
            AttachmentLayer::UserInput,
            120,
            "<system-reminder>\nknowledge\n</system-reminder>",
        );
        let composed = compose_prompt_with_attachments("delete temp", &[remote, knowledge]);

        assert!(composed.starts_with("<system-reminder>\nremote"));
        assert!(composed.contains("</system-reminder>\n\n<system-reminder>\nknowledge"));
        assert!(composed.ends_with("\n\ndelete temp"));
    }

    #[test]
    fn prefire_fingerprint_stable_and_change_sensitive() {
        // Grok parity: fingerprint is stable for an identical prefix and shifts
        // when the prefix content or length changes (edit / rewind / branch).
        let base = vec![
            Message::system("sys"),
            Message::user("first task"),
            Message::assistant("did first"),
        ];
        assert_eq!(fingerprint_prefix(&base), fingerprint_prefix(&base));

        let edited = vec![
            Message::system("sys"),
            Message::user("FIRST task changed"),
            Message::assistant("did first"),
        ];
        assert_ne!(
            fingerprint_prefix(&base),
            fingerprint_prefix(&edited),
            "an edited prefix must invalidate the cached NOTE₁ fingerprint"
        );

        let longer = {
            let mut v = base.clone();
            v.push(Message::user("second task"));
            v
        };
        assert_ne!(fingerprint_prefix(&base), fingerprint_prefix(&longer));
    }

    /// Real-model end-to-end (no mock): proves proactive auto-compact fires
    /// against a live DeepSeek call and the run continues. Reads the key from
    /// `DEEPSEEK_API_KEY` or the desktop keychain; skips cleanly if absent.
    /// Run with: `cargo test -p deepagent-app-core --features web,runtimes,keychain
    /// -- --ignored real_deepseek_proactive_compaction`.
    #[cfg(feature = "keychain")]
    #[tokio::test]
    #[ignore = "hits the real DeepSeek API; run explicitly with --ignored"]
    async fn real_deepseek_proactive_compaction_fires_and_run_continues() {
        use crate::secret_store::{KeychainStore, SecretStore};
        use deepagent_hooks::HookRegistry;
        use deepagent_models::{ModelClient, ModelConfig, ReqwestTransport};
        use deepagent_runtime::{
            Agent, AgentDecision, ModelAgent, ReactiveContextCompactor, RuntimeEvent,
            RuntimeEventSink,
        };
        use std::sync::Mutex as StdMutex;

        let key = std::env::var("DEEPSEEK_API_KEY")
            .ok()
            .filter(|k| !k.trim().is_empty())
            .or_else(|| {
                KeychainStore::new(crate::secret_store::KEYCHAIN_SERVICE)
                    .get("deepseek_api_key")
                    .ok()
                    .flatten()
            });
        let Some(key) = key else {
            eprintln!("[skip] no DeepSeek key in env or keychain");
            return;
        };
        eprintln!("[real-model] key resolved (len={})", key.len());

        #[derive(Default)]
        struct CollectSink(StdMutex<Vec<RuntimeEvent>>);
        impl RuntimeEventSink for CollectSink {
            fn emit(&self, event: RuntimeEvent) {
                self.0.lock().unwrap().push(event);
            }
        }
        let sink = Arc::new(CollectSink::default());

        let transport = Arc::new(ReqwestTransport::new());
        let client = Arc::new(ModelClient::new(transport, ModelConfig::deepseek(key)));
        let model = "deepseek-chat";
        // A real session log, because the compactor now writes durable
        // boundaries into one: the seeded turns below are persisted first, so the
        // cut point is resolved against events that actually exist.
        let db = Arc::new(deepagent_persistence::Database::open_in_memory().unwrap());
        let mut live_session = deepagent_session::Session::create(
            &db,
            &deepagent_core::clock::SystemClock,
            Some("real-compaction"),
        )
        .expect("create session");
        let compactor: Arc<dyn ReactiveContextCompactor> =
            Arc::new(HookedReactiveContextCompactor::new(
                client.clone(),
                model.to_string(),
                Arc::new(HookRegistry::new()),
                live_session.id(),
                db.clone(),
            ));

        // Long seeded history: every turn is roughly a kilotoken, so the body
        // sits well past the keep-window floor and there is a prefix left to
        // fold once the tail takes its 10k. Under the old eight-entry rule a toy
        // history compacted; under the token budget only a real overflow-sized
        // one does, which is the shape this path exists for.
        let filler = "record the relevant details with file paths and rationale. ".repeat(60usize);
        let history: Vec<Message> = (0..24)
            .map(|i| {
                if i % 2 == 0 {
                    Message::user(format!(
                        "Earlier step {i}: investigate module {i}. {filler}"
                    ))
                } else {
                    Message::assistant(format!("Step {i}: inspected the module. {filler}"))
                }
            })
            .collect();
        let seeded = history.len();
        for message in &history {
            live_session
                .append(EventPayload::MessageAppended {
                    message: message.clone(),
                })
                .expect("seed the session log");
        }

        let mut agent = ModelAgent::new(
            client,
            model,
            "You are a helpful engineering assistant.",
            "Summarize the current status in one sentence.",
            vec![],
        )
        .with_history(history)
        .with_reactive_compactor(compactor)
        .with_proactive_compaction(200)
        .with_events(sink.clone());

        let decision = agent
            .think(0, &[])
            .await
            .expect("real DeepSeek think should succeed after proactive compaction");

        let events = sink.0.lock().unwrap();
        let compacted = events.iter().find_map(|event| match event {
            RuntimeEvent::ContextCompacted {
                tokens_before,
                tokens_after,
                strategy,
                ..
            } if strategy == "proactive_threshold" || strategy == "prefire_pass2" => {
                Some((*tokens_before, *tokens_after))
            }
            _ => None,
        });
        let (tokens_before, tokens_after) = compacted.unwrap_or_else(|| {
            panic!(
                "expected a proactive ContextCompacted event among {} runtime events",
                events.len()
            )
        });
        // The budget promise, measured on the provider's own numbers: the run
        // kept at least the floor of recent thread, and it did free context.
        assert!(
            tokens_after >= deepagent_context::ContextPolicy::KEEP_WINDOW.min_tokens as u64,
            "the retained tail fell under the floor: {tokens_before} -> {tokens_after}"
        );
        assert!(
            tokens_after < tokens_before,
            "compaction freed nothing: {tokens_before} -> {tokens_after}"
        );
        assert!(matches!(
            decision,
            AgentDecision::Continue
                | AgentDecision::Complete(_)
                | AgentDecision::CompleteMessage(_)
                | AgentDecision::CompleteItems { .. }
                | AgentDecision::CallTool(_)
                | AgentDecision::CallTools(_)
        ));
        // The part that only a real run can show: the summary the provider wrote
        // is in the session log as a boundary, and the next run rebuilds a shorter
        // view from it instead of replaying all 24 seeded turns.
        let reloaded = deepagent_persistence::event_store::EventStore::new(&db)
            .load_session(live_session.id())
            .expect("reload the session log");
        let durable = reloaded.iter().find_map(|event| match &event.payload {
            EventPayload::ContextCompacted {
                summary,
                first_kept_sequence,
                ..
            } => Some((summary.clone(), *first_kept_sequence)),
            _ => None,
        });
        let (summary, cut) = durable.expect("the real compaction wrote a durable boundary");
        let summary = summary.expect("with the summary the next run reads");
        assert!(
            summary.contains(&live_session.transcript_dir().display().to_string()),
            "the real boundary summary lost the transcript pointer"
        );
        assert!(cut.is_some(), "the real boundary names no surviving tail");
        let view = crate::input_runtime::model_history_from_events(&reloaded);
        assert!(
            view.len() < seeded,
            "the next run still replays the whole transcript: {} vs {seeded}",
            view.len()
        );
        eprintln!(
            "[real-model] durable boundary replays {seeded} -> {} entries",
            view.len()
        );
        eprintln!("[real-model] proactive compaction fired and the run continued OK");
        eprintln!("[real-model] tokens {tokens_before} -> {tokens_after}");
    }

    /// Real-model end-to-end (no mock): validates the DeepSeek contract the
    /// max-tokens recovery logic depends on — a tiny `max_tokens` yields
    /// `finish_reason = Length`, and appending the partial output plus the
    /// continue prompt resumes the answer. Reads the key from
    /// `DEEPSEEK_API_KEY` or the desktop keychain; skips cleanly if absent.
    /// Run with: `cargo test -p deepagent-app-core --features web,runtimes,keychain
    /// -- --ignored real_deepseek_max_tokens --nocapture`.
    #[cfg(feature = "keychain")]
    #[tokio::test]
    #[ignore = "hits the real DeepSeek API; run explicitly with --ignored"]
    async fn real_deepseek_max_tokens_truncation_then_continue_resumes() {
        use crate::secret_store::{KeychainStore, SecretStore};
        use deepagent_models::chat::{FinishReason, ResponseRequest};
        use deepagent_models::{ModelClient, ModelConfig, ReqwestTransport};

        let key = std::env::var("DEEPSEEK_API_KEY")
            .ok()
            .filter(|k| !k.trim().is_empty())
            .or_else(|| {
                KeychainStore::new(crate::secret_store::KEYCHAIN_SERVICE)
                    .get("deepseek_api_key")
                    .ok()
                    .flatten()
            });
        let Some(key) = key else {
            eprintln!("[skip] no DeepSeek key in env or keychain");
            return;
        };
        eprintln!("[real-model] key resolved (len={})", key.len());

        let client = ModelClient::new(
            Arc::new(ReqwestTransport::new()),
            ModelConfig::deepseek(key),
        );
        let model = "deepseek-chat";
        let system = "You are a helpful assistant. Answer directly.";
        let user = "List the numbers from 1 to 40, one per line, as \"N. <english word>\" \
             (e.g. \"1. one\"). Output only the list.";

        // Tiny max_tokens forces truncation → finish_reason = Length.
        let truncated = client
            .stream_response(
                ResponseRequest::with_instructions_and_user_input(model.to_string(), system, user)
                    .with_max_output_tokens(48),
            )
            .await
            .expect("first (truncated) call");
        let truncated_text = truncated.output_text_projection();
        eprintln!(
            "[real-model] first finish_reason={:?}, content_len={}",
            truncated.finish_reason,
            truncated_text.len()
        );
        assert_eq!(
            truncated.finish_reason,
            Some(FinishReason::Length),
            "tiny max_tokens must truncate the answer"
        );
        assert!(!truncated_text.trim().is_empty());

        // Continuation: partial output + the exact recovery prompt the runtime
        // injects, at a larger budget — the model must resume, not restart.
        let mut continuation_input = vec![
            deepagent_core::response_item::ResponseInputItem::Message {
                role: "user".to_string(),
                content: user.to_string(),
            },
            deepagent_core::response_item::ResponseInputItem::Message {
                role: "assistant".to_string(),
                content: truncated_text,
            },
        ];
        for item in truncated.output_items.iter() {
            if let deepagent_core::response_item::ResponseOutputItem::Reasoning { .. } = item {
                continuation_input.push(item.clone());
            }
        }
        continuation_input.push(deepagent_core::response_item::ResponseInputItem::Message {
            role: "user".to_string(),
            content: "Output token limit hit. Resume directly — no apology, no recap of \
                      what you were doing. Pick up mid-thought if that is where the cut \
                      happened. Break remaining work into smaller pieces."
                .to_string(),
        });
        let resumed = client
            .stream_response(
                ResponseRequest::from_response_items(
                    model.to_string(),
                    Some(system.to_string()),
                    continuation_input,
                )
                .with_max_output_tokens(512),
            )
            .await
            .expect("continuation call");
        let resumed_text = resumed.output_text_projection();
        eprintln!(
            "[real-model] continuation finish_reason={:?}, content_len={}",
            resumed.finish_reason,
            resumed_text.len()
        );
        // The continuation produced further output (the run resumed rather than
        // dead-ending on the truncation).
        assert!(
            !resumed_text.trim().is_empty(),
            "continuation must produce further output"
        );
        eprintln!("[real-model] max-tokens truncation + continue resumed OK");
    }

    /// Real-model end-to-end (no mock): a seeded knowledge entry is
    /// background-prefetched and injected into a live DeepSeek run as a
    /// `relevant_memories` reminder, and a `RelevantMemoriesInjected` event
    /// fires (§3.2 acceptance: non-blocking prefetch + visible in run_events).
    /// Run with: `cargo test -p deepagent-app-core --features
    /// web,runtimes,keychain -- --ignored real_deepseek_relevant_memory --nocapture`.
    #[cfg(feature = "keychain")]
    #[tokio::test]
    #[ignore = "hits the real DeepSeek API; run explicitly with --ignored"]
    async fn real_deepseek_relevant_memory_prefetch_injects_and_emits_event() {
        use crate::knowledge_service::{
            KnowledgeDraftDto, KnowledgeMemoryProvider, KnowledgeService,
        };
        use crate::secret_store::{KeychainStore, SecretStore};
        use deepagent_models::{ModelClient, ModelConfig, ReqwestTransport};
        use deepagent_runtime::{Agent, ModelAgent, RuntimeEvent, RuntimeEventSink};
        use std::sync::Mutex as StdMutex;

        let key = std::env::var("DEEPSEEK_API_KEY")
            .ok()
            .filter(|k| !k.trim().is_empty())
            .or_else(|| {
                KeychainStore::new(crate::secret_store::KEYCHAIN_SERVICE)
                    .get("deepseek_api_key")
                    .ok()
                    .flatten()
            });
        let Some(key) = key else {
            eprintln!("[skip] no DeepSeek key in env or keychain");
            return;
        };
        eprintln!("[real-model] key resolved (len={})", key.len());

        // Seed a knowledge entry relevant to the run's goal.
        let tmp = tempfile::tempdir().unwrap();
        let knowledge = Arc::new(
            KnowledgeService::open(&tmp.path().join("proj"), &tmp.path().join("glob")).unwrap(),
        );
        knowledge
            .save(KnowledgeDraftDto {
                title: "Windows sandbox stdout relay fix".to_string(),
                body: "Windows MXC must relay sandboxed stdout. Use the workspace \
                       redirect readback fix; never revert it, or the model loses tool output."
                    .to_string(),
                kind: Some("pitfall".to_string()),
                tags: vec!["sandbox".into()],
                scope: Some("project".to_string()),
                source_session: None,
                tier: None,
                importance: None,
            })
            .unwrap();

        #[derive(Default)]
        struct CollectSink(StdMutex<Vec<RuntimeEvent>>);
        impl RuntimeEventSink for CollectSink {
            fn emit(&self, event: RuntimeEvent) {
                self.0.lock().unwrap().push(event);
            }
        }
        let sink = Arc::new(CollectSink::default());

        let client = Arc::new(ModelClient::new(
            Arc::new(ReqwestTransport::new()),
            ModelConfig::deepseek(key),
        ));
        let provider = Arc::new(KnowledgeMemoryProvider::new(knowledge));
        let mut agent = ModelAgent::new(
            client,
            "deepseek-chat",
            "You are a helpful engineering assistant.",
            "My Windows MXC sandboxed command shows no stdout output on Windows — what is the fix?",
            vec![],
        )
        .with_relevant_memory_provider(provider)
        .with_events(sink.clone());

        // Turn 0: schedules the background prefetch, hits live DeepSeek.
        let _ = agent.think(0, &[]).await.expect("first real turn");
        // Let the (offline, fast) retrieval settle before the next turn polls it.
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        // Turn 1: collects the settled prefetch and injects it before the request.
        let _ = agent.think(1, &[]).await.expect("second real turn");

        let injected = agent
            .conversation()
            .iter()
            .any(|m| m.content.contains("相关记忆") && m.content.contains("Windows MXC"));
        assert!(
            injected,
            "the seeded memory must be injected into the live run's context"
        );
        let events = sink.0.lock().unwrap();
        assert!(
            events.iter().any(
                |e| matches!(e, RuntimeEvent::RelevantMemoriesInjected { count, .. } if *count > 0)
            ),
            "a RelevantMemoriesInjected event must fire (run_events visibility)"
        );
        eprintln!("[real-model] relevant-memory prefetch injected + event emitted OK");
    }

    /// Real-model end-to-end (no mock): after a stretch of todo inactivity the
    /// periodic todo reminder (§3.1) surfaces in a *live* DeepSeek run and the
    /// run keeps working with it in context. Run with: `cargo test -p
    /// deepagent-app-core --features web,runtimes,keychain -- --ignored
    /// real_deepseek_todo_reminder --nocapture`.
    #[cfg(feature = "keychain")]
    #[tokio::test]
    #[ignore = "hits the real DeepSeek API; run explicitly with --ignored"]
    async fn real_deepseek_periodic_todo_reminder_surfaces_in_live_run() {
        use crate::secret_store::{KeychainStore, SecretStore};
        use crate::todo_snapshot_reminder::TodoReminderAdapter;
        use deepagent_builtins::{TodoItem, TodoStatus, TodoStore};
        use deepagent_models::{ModelClient, ModelConfig, ReqwestTransport};
        use deepagent_runtime::{Agent, ModelAgent};

        let key = std::env::var("DEEPSEEK_API_KEY")
            .ok()
            .filter(|k| !k.trim().is_empty())
            .or_else(|| {
                KeychainStore::new(crate::secret_store::KEYCHAIN_SERVICE)
                    .get("deepseek_api_key")
                    .ok()
                    .flatten()
            });
        let Some(key) = key else {
            eprintln!("[skip] no DeepSeek key in env or keychain");
            return;
        };
        eprintln!("[real-model] key resolved (len={})", key.len());

        // Seed a todo list so the reminder carries the current plan.
        let store = TodoStore::new();
        store.replace(vec![
            TodoItem {
                content: "Investigate the flaky test".to_string(),
                status: TodoStatus::InProgress,
                active_form: "Investigating the flaky test".to_string(),
            },
            TodoItem {
                content: "Write the regression test".to_string(),
                status: TodoStatus::Pending,
                active_form: "Writing the regression test".to_string(),
            },
        ]);

        let client = Arc::new(ModelClient::new(
            Arc::new(ReqwestTransport::new()),
            ModelConfig::deepseek(key),
        ));
        let mut agent = ModelAgent::new(
            client,
            "deepseek-chat",
            "You are a concise engineering assistant. Answer in one short sentence.",
            "Briefly acknowledge you are working on the debugging task.",
            vec![],
        )
        .with_todo_reminder_source(Arc::new(TodoReminderAdapter::new(store)));

        // Drive live turns until the periodic reminder fires (bounded). The
        // model never calls todo_write here (no tools), so the inactivity
        // counter climbs each turn until the threshold.
        let mut injected = false;
        for step in 0..12 {
            let _ = agent.think(step, &[]).await.expect("live turn");
            if agent
                .conversation()
                .iter()
                .any(|m| m.content.contains("todo-tracking tool hasn't been used"))
            {
                injected = true;
                break;
            }
        }
        assert!(
            injected,
            "the periodic todo reminder must surface within the inactivity window in a live run"
        );
        // The reminder carried the seeded plan (pending item renders by
        // content; the in-progress item renders by its active form).
        assert!(agent
            .conversation()
            .iter()
            .any(|m| m.content.contains("Write the regression test")));
        eprintln!("[real-model] periodic todo reminder surfaced in a live run OK");
    }

    fn mcp_event(sid: deepagent_core::id::SessionId, seq: u64, payload: EventPayload) -> Event {
        Event {
            id: deepagent_core::id::EventId::new(),
            session_id: sid,
            sequence: seq,
            timestamp: deepagent_core::clock::Timestamp::from_millis(seq as i64),
            payload,
        }
    }

    /// The current ready snapshot is rendered in full on the first turn.
    #[test]
    fn mcp_instructions_renders_full_block_before_any_announcement() {
        let entries: Vec<(String, String)> = vec![
            ("alpha".into(), "do X".into()),
            ("beta".into(), "do Y".into()),
        ];
        let block = mcp_instructions_block_for_run(None, Some(&entries), &[]).unwrap();
        assert!(block.contains("## alpha"));
        assert!(block.contains("## beta"));
        assert!(block.contains("do X"));
        assert!(block.contains("do Y"));
    }

    /// A continuation is stateless with respect to the previous system header,
    /// so an earlier announcement must not suppress the current snapshot.
    #[test]
    fn mcp_instructions_renders_current_snapshot_after_prior_announcement() {
        let sid = deepagent_core::id::SessionId::nil();
        let entries: Vec<(String, String)> = vec![
            ("alpha".into(), "do X".into()),
            ("beta".into(), "do Y".into()),
        ];
        let prior = vec![mcp_event(
            sid,
            0,
            EventPayload::McpInstructionsDelta {
                added: vec!["alpha".into()],
                removed: vec![],
            },
        )];
        let block = mcp_instructions_block_for_run(None, Some(&entries), &prior).unwrap();
        assert!(block.contains("## alpha"), "alpha must be retained");
        assert!(block.contains("do X"));
        assert!(block.contains("## beta"));
        assert!(block.contains("do Y"));

        let announced = crate::input_runtime::collect_announced_mcp_servers_from_events(&prior);
        let (added, removed) = crate::input_runtime::mcp_instructions_delta(&entries, &announced);
        assert_eq!(added, vec!["beta".to_string()]);
        assert!(removed.is_empty(), "no server should be retracted here");
    }

    /// A disconnected server is omitted from the current snapshot, while the
    /// lifecycle delta still reports its retraction for persistence.
    #[test]
    fn mcp_instructions_retracts_disconnected_server() {
        let sid = deepagent_core::id::SessionId::nil();
        // Previously announced both; `beta` is gone from the current connection.
        let prior = vec![mcp_event(
            sid,
            0,
            EventPayload::McpInstructionsDelta {
                added: vec!["alpha".into(), "beta".into()],
                removed: vec![],
            },
        )];
        let entries: Vec<(String, String)> = vec![("alpha".into(), "do X".into())];
        let block = mcp_instructions_block_for_run(None, Some(&entries), &prior);
        let block = block.expect("the connected current snapshot remains visible");
        assert!(block.contains("## alpha"));
        assert!(block.contains("do X"));

        let announced = crate::input_runtime::collect_announced_mcp_servers_from_events(&prior);
        let (added, removed) = crate::input_runtime::mcp_instructions_delta(&entries, &announced);
        assert!(added.is_empty());
        assert_eq!(removed, vec!["beta".to_string()]);
    }

    /// Reconnecting a previously-announced server still renders its current
    /// instructions, and the full-block entry path is preserved for callers
    /// without entries.
    #[test]
    fn mcp_instructions_resume_reports_no_duplicate_announcement() {
        let sid = deepagent_core::id::SessionId::nil();
        let prior = vec![mcp_event(
            sid,
            0,
            EventPayload::McpInstructionsDelta {
                added: vec!["alpha".into()],
                removed: vec![],
            },
        )];
        // Same entries as turn one; the content must still be present.
        let entries: Vec<(String, String)> = vec![("alpha".into(), "do X".into())];
        let block = mcp_instructions_block_for_run(None, Some(&entries), &prior);
        assert!(block.unwrap().contains("do X"));

        // Full-block fallback: entries = None keeps the old behavior verbatim.
        let full = mcp_instructions_block_for_run(Some("full block"), None, &prior);
        assert_eq!(full.as_deref(), Some("full block"));
    }

    /// The current ready snapshot is deliberately re-injected on every turn;
    /// this is the chosen H-57 trade-off that keeps stateless continuations
    /// correct instead of treating a prior event-only announcement as model
    /// content.
    #[test]
    fn mcp_instructions_reinjects_current_snapshot() {
        let counter = HeuristicTokenizer::new();
        let make_server = |n: usize| -> (String, String) {
            (
                format!("server-{n}"),
                format!("Use the tools from server-{n} to inspect and modify state. ").repeat(12),
            )
        };
        let entries: Vec<(String, String)> = (0..5).map(make_server).collect();

        let full = crate::mcp_runtime::render_mcp_instruction_entries(&entries)
            .expect("full block renders");
        let full_tokens = counter.count(&full);
        assert!(
            full_tokens > 300,
            "full block over 5 verbose servers is sizable (got {full_tokens})"
        );

        // Prior announcements do not remove content from the current request.
        let sid = deepagent_core::id::SessionId::nil();
        let announced = vec![mcp_event(
            sid,
            0,
            EventPayload::McpInstructionsDelta {
                added: vec!["server-0".into(), "server-1".into(), "server-2".into()],
                removed: vec![],
            },
        )];
        let current_block = mcp_instructions_block_for_run(None, Some(&entries), &announced)
            .expect("current snapshot renders");
        let current_tokens = counter.count(&current_block);
        assert!(
            current_tokens >= full_tokens,
            "current snapshot must retain all instruction content (current {current_tokens} vs full {full_tokens})"
        );

        // Fully-announced history still does not suppress the current block.
        let rest = [mcp_event(
            sid,
            1,
            EventPayload::McpInstructionsDelta {
                added: vec!["server-3".into(), "server-4".into()],
                removed: vec![],
            },
        )];
        let combined = [announced[0].clone(), rest[0].clone()];
        let converged = mcp_instructions_block_for_run(None, Some(&entries), &combined);
        let converged = converged.expect("fully-announced history still needs content");
        assert!(converged.contains("server-0"));
        assert!(converged.contains("server-4"));
    }
}
