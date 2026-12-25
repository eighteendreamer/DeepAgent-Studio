//! The Agent Runtime Loop engine.
//!
//! Drives an [`Agent`] through the THINK -> EXECUTE -> OBSERVE cycle, persisting
//! each decision to the append-only event store and updating runtime
//! [`Metrics`]. The loop terminates when the agent completes, requests approval,
//! hits the step limit, or errors.
//!
//! This is the Phase 2 skeleton of the full loop; VERIFY / REFLECT / COMPACT
//! phases are represented as explicit hooks that later phases flesh out.

use deepagent_core::clock::Clock;
use deepagent_core::error::{CoreError, Result};
use deepagent_core::event::EventPayload;
use deepagent_core::id::TaskId;
use deepagent_core::message::{Message, ToolCall};
use deepagent_core::response_item::ResponseOutputItem;
use deepagent_core::task::TaskState;
use deepagent_hooks::{
    CompletionHook, HookContext, HookData, HookOutcome, HookPoint, HookRegistry, StopFailureError,
    ToolBatchItem,
};
use deepagent_session::Session;
use deepagent_tools::permission::PermissionSet;
use deepagent_tools::{ToolExecutionContext, ToolObservationScope, ToolRegistry};
use deepagent_tracing::metrics::{names, Metrics};
use deepagent_verification::reflection::NextAction;
use deepagent_verification::{CommandRunner, ReflectionEngine, VerificationStep, Verifier};
use tokio_util::sync::CancellationToken;

use crate::agent::{Agent, AgentDecision, Observation, ToolAttemptController};
use crate::approval::{ApprovalDecision, ApprovalGate, ApprovalRequest, AutoDenyGate};
use crate::events::{
    tool_ui_metadata, NullEventSink, PreparationObserver, RuntimeEvent, RuntimeEventSink,
};
use crate::tool_budget::ToolResultBudgetConfig;
use crate::tool_pipeline::ToolResultPolicy;
use crate::tool_result_decorator::ToolResultDecorator;

/// Select verification steps for the files changed during a run.
pub type VerificationStepSelector = fn(&[String], &[VerificationStep]) -> Vec<VerificationStep>;

/// An optional post-completion verification plan (开发计划.md Phase 7).
///
/// When attached, the runtime runs these steps after the agent declares
/// completion. On failure (within the reflection engine's retry budget) the
/// agent is given the reflection as an observation and the loop continues, so
/// the agent can self-heal before the run truly completes.
pub struct VerificationPlan {
    /// The build/test/lint steps to run.
    pub steps: Vec<VerificationStep>,
    /// Command runner (real process runner or a mock), behind an Arc.
    pub runner: std::sync::Arc<dyn CommandRunner>,
    /// Max times the same failure may recur before giving up.
    pub max_repeats: u32,
    /// Absolute cap on verification attempts.
    pub max_attempts: u32,
    /// Structural discovery may narrow the suite to actual changed files.
    pub select_steps: Option<VerificationStepSelector>,
}

impl VerificationPlan {
    /// Build a plan from steps and a runner with default loop-detection limits.
    pub fn new(steps: Vec<VerificationStep>, runner: std::sync::Arc<dyn CommandRunner>) -> Self {
        Self {
            steps,
            runner,
            max_repeats: 2,
            max_attempts: 5,
            select_steps: None,
        }
    }
}

/// Why a run stopped.
#[derive(Debug, Clone, PartialEq)]
pub enum RunOutcome {
    /// The agent declared completion with a final message.
    Completed(String),
    /// The agent requested human approval and the loop yielded.
    AwaitingApproval(String),
    /// The configured maximum number of steps was reached.
    StepLimitReached,
    /// The run was cancelled by the user (manual stop).
    Cancelled,
    /// A configured token/cost/task budget was exhausted.
    BudgetExceeded(String),
    /// Factual completion requirements repeatedly failed.
    CompletionFailed(String),
}

fn persist_response_items<C: Clock>(
    session: &mut Session<'_, C>,
    items: Vec<ResponseOutputItem>,
    origin: Option<deepagent_core::event::ModelOrigin>,
) -> Result<bool> {
    if items.is_empty() {
        return Ok(false);
    }
    for item in items {
        session.append_model_response_item(item, origin.clone())?;
    }
    Ok(true)
}

/// The result of the `UserPromptSubmit` gate (复刻规范 P1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PromptDecision {
    /// The prompt is accepted (possibly rewritten by a `Modify` hook). Carries
    /// the effective prompt text to turn into a task.
    Accept(String),
    /// Separate, bounded hook output, to be committed with the source input.
    AcceptWithContext {
        prompt: String,
        contexts: Vec<deepagent_hooks::HookAdditionalContext>,
        truncated: bool,
    },
    /// A hook requested approval before the prompt may proceed.
    NeedsApproval {
        /// The (unmodified) prompt awaiting approval.
        prompt: String,
        /// Why approval is required.
        reason: String,
    },
    /// A hook rejected the prompt outright.
    Rejected {
        /// Why the prompt was rejected.
        reason: String,
    },
}

impl PromptDecision {
    /// The accepted prompt text, if accepted.
    pub fn accepted(&self) -> Option<&str> {
        match self {
            PromptDecision::Accept(p) | PromptDecision::AcceptWithContext { prompt: p, .. } => {
                Some(p)
            }
            _ => None,
        }
    }

    /// Whether the prompt was accepted.
    pub fn is_accepted(&self) -> bool {
        matches!(
            self,
            PromptDecision::Accept(_) | PromptDecision::AcceptWithContext { .. }
        )
    }
}

/// Tuning knobs for a run.
#[derive(Debug, Clone)]
pub struct RuntimeConfig {
    /// Run-owned planning constraint; does not affect approval/security checks.
    pub verification_disabled: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    /// Optional cap on loop iterations. `None` (the default) runs until the task
    /// completes, is cancelled, or the context can no longer be compressed:
    /// long-running work is the point of the loop, so a step counter must never
    /// be what ends it. A cap is for headless/SDK callers that ask for one.
    pub max_steps: Option<usize>,
    /// Wall-clock execution budget for the kernel run, including model, hooks,
    /// approvals, tools and verification. On expiry the kernel cancels the run
    /// and allows a bounded cleanup grace before persisting budget_exceeded.
    /// `None` disables it.
    pub task_timeout: Option<std::time::Duration>,
    /// Maximum cumulative provider-reported tokens for this run: every request's
    /// input plus every response's output, i.e. what the run was billed for.
    /// Checked after each model response and before any requested tool runs.
    /// `None` (the default) sets no spend cap — a long task bills more tokens by
    /// definition, and context pressure is not a spend problem: the loop's own
    /// compaction keeps the window in bounds.
    pub max_total_tokens: Option<u64>,
    /// Explicit final filesystem effects required before accepting an answer.
    /// Successful tool history never adds implicit net-change requirements.
    pub completion_policy: crate::completion::CompletionPolicy,
    /// Number of times completion evidence may be fed back for self-repair.
    pub max_completion_retries: usize,
    /// SessionStart is emitted only for a newly-created session, not every
    /// user turn appended to an existing session.
    pub fire_session_start: bool,
    /// Permissions granted to the agent for this run.
    pub permissions: PermissionSet,
    /// Whether high-risk tools are pre-approved for this run.
    pub auto_approve: bool,
    /// Deadline for one tool invocation. Process-backed tools enforce this
    /// while killing the complete process tree on expiry.
    pub tool_timeout: std::time::Duration,
    /// Incremental file checkpoint for this user turn.
    pub checkpoint: Option<std::sync::Arc<crate::checkpoint::CheckpointManager>>,
    /// Durable index for large tool output artifact files.
    pub artifact_persistence: Option<crate::tool_pipeline::ToolArtifactPersistence>,
    /// Durable action state projection for this kernel run.
    pub action_persistence: Option<crate::tool_pipeline::ToolActionPersistence>,
    /// Tool result truncation and persistence budget.
    pub tool_result_budget: ToolResultBudgetConfig,
    /// Retain original tool JSON in observations for internal structured consumers.
    /// Opt-in data provenance only; does not grant permissions or change events.
    pub retain_raw_tool_output: bool,
    /// Optional decorator that mutates each tool result after invocation.
    /// Higher-level crates (e.g. `deepagent-app-core`) plug in plan-mode
    /// reminders, todo snapshots, and verification annotations through this
    /// extension point. `None` means "no decoration" — keeps zero overhead
    /// for embed contexts that don't need it.
    pub tool_result_decorator: Option<std::sync::Arc<dyn ToolResultDecorator>>,
    /// Advisory adversarial-verification re-entries per run (§2.2). After this
    /// many refuting verdicts the completion is accepted regardless (从宽:
    /// never trap a run). Default 1.
    pub max_adversarial_retries: usize,
    pub continuation: Option<std::sync::Arc<dyn RunContinuation>>,
}

impl Default for RuntimeConfig {
    fn default() -> Self {
        Self {
            verification_disabled: None,
            max_steps: None,
            task_timeout: Some(std::time::Duration::from_secs(30 * 60)),
            max_total_tokens: None,
            completion_policy: crate::completion::CompletionPolicy::default(),
            max_completion_retries: 2,
            fire_session_start: true,
            permissions: PermissionSet::developer(),
            auto_approve: false,
            tool_timeout: ToolExecutionContext::DEFAULT_TIMEOUT,
            checkpoint: None,
            artifact_persistence: None,
            action_persistence: None,
            tool_result_budget: ToolResultBudgetConfig::default(),
            retain_raw_tool_output: false,
            tool_result_decorator: None,
            max_adversarial_retries: 1,
            continuation: None,
        }
    }
}

/// Host-owned work that can require another model step before a successful stop.
/// It runs only after the normal verification and Stop gates accept a response.
pub trait RunContinuation: std::fmt::Debug + Send + Sync {
    fn next(&self, candidate: &str) -> Result<Option<Observation>>;
}

/// The runtime engine. Borrows the collaborators it needs for one run.
pub struct RuntimeEngine<'a, C: Clock> {
    registry: &'a ToolRegistry,
    metrics: Metrics,
    config: RuntimeConfig,
    hooks: Option<&'a HookRegistry>,
    verification: Option<&'a VerificationPlan>,
    adversarial_verifier: Option<std::sync::Arc<dyn crate::adversarial::AdversarialVerifier>>,
    events: std::sync::Arc<dyn RuntimeEventSink>,
    approvals: std::sync::Arc<dyn ApprovalGate>,
    cancel: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    cancel_token: Option<CancellationToken>,
    observations: ToolObservationScope,
    preparation_observer: Option<PreparationObserver>,
    edited_files: std::sync::Arc<
        std::sync::Mutex<std::collections::HashMap<std::path::PathBuf, crate::events::EditedFile>>,
    >,
    _clock: std::marker::PhantomData<&'a C>,
}

/// Attempt-local tool-call cache populated directly from semantic model stream
/// events. Only validation and value normalization happen here. Hooks,
/// permissions, approvals and execution remain in ToolExecutionPipeline after
/// the provider attempt commits.
struct StreamingToolAttempt<'a> {
    registry: &'a ToolRegistry,
    active_attempt: Option<usize>,
    committed_attempt: Option<usize>,
    identity_conflict: bool,
    prepared: std::collections::HashMap<String, StreamPreparedCall>,
}

struct StreamPreparedCall {
    source: deepagent_tools::ToolInvocation,
    invocation: deepagent_tools::ToolInvocation,
}

impl<'a> StreamingToolAttempt<'a> {
    fn new(registry: &'a ToolRegistry) -> Self {
        Self {
            registry,
            active_attempt: None,
            committed_attempt: None,
            identity_conflict: false,
            prepared: std::collections::HashMap::new(),
        }
    }

    fn normalize_decision(&self, decision: AgentDecision) -> Result<AgentDecision> {
        if self.committed_attempt != self.active_attempt {
            return Ok(decision);
        }
        if self.identity_conflict {
            return Err(Self::conflict_error());
        }
        let calls = match &decision {
            AgentDecision::CallTool(call) => std::slice::from_ref(call),
            AgentDecision::CallTools(calls) => calls.as_slice(),
            _ => &[],
        };
        if self
            .prepared
            .keys()
            .any(|id| !calls.iter().any(|call| call.id.as_ref() == Some(id)))
        {
            return Err(Self::conflict_error());
        }
        match decision {
            AgentDecision::CallTool(invocation) => {
                Ok(AgentDecision::CallTool(self.normalized(invocation)?))
            }
            AgentDecision::CallTools(invocations) => Ok(AgentDecision::CallTools(
                invocations
                    .into_iter()
                    .map(|invocation| self.normalized(invocation))
                    .collect::<Result<Vec<_>>>()?,
            )),
            other => Ok(other),
        }
    }

    fn normalized(
        &self,
        invocation: deepagent_tools::ToolInvocation,
    ) -> Result<deepagent_tools::ToolInvocation> {
        let Some(call_id) = invocation.id.as_deref() else {
            return Ok(invocation);
        };
        let Some(prepared) = self.prepared.get(call_id) else {
            return Ok(invocation);
        };
        // Bind the original semantic input before applying tool-specific value
        // normalization. Revalidating only the final input could conceal a
        // changed call or replace an invalid final call with an earlier one.
        if prepared.source != invocation {
            return Err(Self::conflict_error());
        }
        Ok(prepared.invocation.clone())
    }

    fn conflict_error() -> deepagent_core::error::CoreError {
        deepagent_core::error::CoreError::provider(
            None,
            Some("tool_call_identity_conflict".into()),
            "Committed tool call conflicts with its prepared identity",
        )
    }
}

impl ToolAttemptController for StreamingToolAttempt<'_> {
    fn begin(&mut self, attempt: usize) {
        self.active_attempt = Some(attempt);
        self.committed_attempt = None;
        self.identity_conflict = false;
        self.prepared.clear();
    }

    fn prepare(&mut self, invocation: deepagent_tools::ToolInvocation) {
        let Some(call_id) = invocation.id.clone() else {
            return;
        };
        if let Some(previous) = self.prepared.get(&call_id) {
            if previous.source != invocation {
                self.identity_conflict = true;
            }
            return;
        }
        if self.identity_conflict {
            return;
        }
        // Invalid calls intentionally remain uncached. The canonical pipeline
        // will turn them into a paired validation observation after commit.
        let Ok(validated) = self
            .registry
            .validate_invocation(&invocation.name, invocation.arguments.clone())
        else {
            return;
        };
        let normalized = deepagent_tools::ToolInvocation::new(validated.name, validated.arguments)
            .with_id(call_id.clone());
        // Safe/concurrency-safe/read-only capabilities can still update
        // application state or observation evidence. There is no rollback
        // contract here: only the canonical post-commit pipeline may invoke.
        self.prepared.insert(
            call_id,
            StreamPreparedCall {
                source: invocation,
                invocation: normalized,
            },
        );
    }

    fn commit(&mut self, attempt: usize) {
        if self.active_attempt == Some(attempt) {
            self.committed_attempt = Some(attempt);
        }
    }

    fn abort(&mut self, attempt: usize, _reason: &str) {
        if self.active_attempt == Some(attempt) {
            self.prepared.clear();
            self.committed_attempt = None;
            self.identity_conflict = false;
        }
    }
}

impl<'a, C: Clock> RuntimeEngine<'a, C> {
    /// Construct an engine.
    pub fn new(registry: &'a ToolRegistry, metrics: Metrics, config: RuntimeConfig) -> Self {
        Self {
            registry,
            metrics,
            config,
            hooks: None,
            verification: None,
            adversarial_verifier: None,
            events: std::sync::Arc::new(NullEventSink),
            approvals: std::sync::Arc::new(AutoDenyGate),
            cancel: None,
            cancel_token: None,
            observations: ToolObservationScope::default(),
            preparation_observer: None,
            edited_files: std::sync::Arc::new(std::sync::Mutex::new(
                std::collections::HashMap::new(),
            )),
            _clock: std::marker::PhantomData,
        }
    }

    /// Attach the compatibility cancellation flag (builder style). When set to
    /// `true` mid-run, the stream, current tool gate, and loop observe the
    /// stop; [`RunOutcome::Cancelled`] is returned after durable cleanup.
    pub fn with_cancel(mut self, cancel: std::sync::Arc<std::sync::atomic::AtomicBool>) -> Self {
        self.cancel = Some(cancel);
        self
    }

    /// Attach the hierarchical run cancellation token. The legacy flag remains
    /// accepted for process-backed tools and older Agent implementations.
    pub fn with_cancellation_token(mut self, token: CancellationToken) -> Self {
        self.cancel_token = Some(token);
        self
    }

    /// Whether a cancellation has been requested.
    fn is_cancelled(&self) -> bool {
        self.cancel_token
            .as_ref()
            .is_some_and(CancellationToken::is_cancelled)
            || self
                .cancel
                .as_ref()
                .is_some_and(|c| c.load(std::sync::atomic::Ordering::Acquire))
    }

    fn execution_context(&self) -> ToolExecutionContext {
        let legacy = self
            .cancel
            .clone()
            .unwrap_or_else(|| std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)));
        let child_token = self
            .cancel_token
            .as_ref()
            .map(CancellationToken::child_token);
        child_token
            .map_or_else(
                || ToolExecutionContext::new(legacy.clone()),
                |token| ToolExecutionContext::from_token_and_flag(token, legacy.clone()),
            )
            .with_observation(self.observations.capture())
    }

    /// Attach a live event sink (builder style). Events are pushed as the run
    /// progresses, for streaming to a UI. Defaults to a no-op sink.
    pub fn with_events(mut self, events: std::sync::Arc<dyn RuntimeEventSink>) -> Self {
        self.events = events;
        self
    }

    /// Observe content-free runtime setup phases for host performance logs.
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

    /// Attach an approval gate (builder style). When a tool needs approval
    /// (an `Ask` hook outcome, or a high-risk tool without auto-approve), the
    /// runtime awaits the gate's decision. Defaults to deny-all (safe when no
    /// UI is attached).
    pub fn with_approvals(mut self, approvals: std::sync::Arc<dyn ApprovalGate>) -> Self {
        self.approvals = approvals;
        self
    }

    /// Inject session-level edited_files tracking (builder style). When set,
    /// all turns in this run share the same accumulator, so cancelling a later
    /// turn can report files edited by earlier turns.
    pub fn with_edited_files(
        mut self,
        edited_files: std::sync::Arc<
            std::sync::Mutex<
                std::collections::HashMap<std::path::PathBuf, crate::events::EditedFile>,
            >,
        >,
    ) -> Self {
        self.edited_files = edited_files;
        self
    }

    /// Emit a live runtime event (no-op if no sink attached).
    fn emit(&self, event: RuntimeEvent) {
        self.events.emit(event);
    }

    /// Attach a verification plan (builder style). When set, the runtime runs
    /// the plan after the agent completes and drives self-healing.
    pub fn with_verification(mut self, plan: &'a VerificationPlan) -> Self {
        self.verification = Some(plan);
        self
    }

    /// Attach an advisory adversarial goal verifier (§2.2). When set, a
    /// completed run that mutated files is judged once by the skeptic panel;
    /// a refuting verdict feeds its gaps back as an observation (bounded by
    /// [`RuntimeConfig::max_adversarial_retries`]). Advisory only — never
    /// hard-fails a run.
    pub fn with_adversarial_verifier(
        mut self,
        verifier: std::sync::Arc<dyn crate::adversarial::AdversarialVerifier>,
    ) -> Self {
        self.adversarial_verifier = Some(verifier);
        self
    }

    /// Attach a hook registry (builder style). Hooks fire at the lifecycle
    /// points described in [`deepagent_hooks::HookPoint`].
    pub fn with_hooks(mut self, hooks: &'a HookRegistry) -> Self {
        self.hooks = Some(hooks);
        self
    }

    /// Dispatch hooks at `point`, returning the effective outcome. If no
    /// registry is attached, always `Continue`.
    async fn fire_hook(
        &self,
        session_id: deepagent_core::id::SessionId,
        point: HookPoint,
        data: HookData,
    ) -> Result<HookOutcome> {
        self.fire_hook_report(session_id, point, data)
            .await
            .map(|report| report.outcome)
    }

    async fn fire_hook_report(
        &self,
        session_id: deepagent_core::id::SessionId,
        point: HookPoint,
        data: HookData,
    ) -> Result<deepagent_hooks::HookReport> {
        self.events.checkpoint()?;
        match self.hooks {
            Some(reg) => {
                let ctx = HookContext::new(session_id, point, data);
                let cancel = self.cancel.clone().unwrap_or_default();
                let execution = if let Some(token) = &self.cancel_token {
                    ToolExecutionContext::from_token_and_flag(token.child_token(), cancel)
                } else {
                    ToolExecutionContext::new(cancel)
                };
                reg.dispatch_report(&ctx, execution).await
            }
            None => Ok(deepagent_hooks::HookReport::decision(HookOutcome::Continue)),
        }
    }

    /// Record a file edit when a file-editing tool completes successfully.
    /// Line counts come from the tool output (computed inside each file tool).
    fn record_file_edit(
        &self,
        tool_name: &str,
        arguments: &serde_json::Value,
        output: &deepagent_tools::ToolOutput,
    ) {
        if !output.ok {
            return;
        }
        let metadata = tool_ui_metadata(tool_name, arguments, Some(&output.value))
            .with_client_metadata(output.client_metadata.as_ref());
        let is_file_edit = matches!(metadata.tool_kind.as_deref(), Some("file_change"))
            || matches!(tool_name, "write_file" | "edit_file" | "multi_edit");
        let file_path = metadata.file_path.as_deref().unwrap_or_default();
        if !is_file_edit || file_path.is_empty() {
            return;
        }
        let count = |field: &str| output.value[field].as_u64().unwrap_or(0) as usize;
        let lines_added = count("lines_added");
        let lines_removed = count("lines_removed");
        let path = std::path::PathBuf::from(file_path);
        let mut files = self.edited_files.lock().unwrap();

        files
            .entry(path.clone())
            .and_modify(|e| {
                e.lines_added += lines_added;
                e.lines_removed += lines_removed;
            })
            .or_insert_with(|| crate::events::EditedFile {
                path: file_path.to_string(),
                lines_added,
                lines_removed,
            });
    }

    /// Collect all edited files for inclusion in RunCompleted event.
    fn collect_edited_files(&self) -> Vec<crate::events::EditedFile> {
        let files = self.edited_files.lock().unwrap();
        let mut result: Vec<_> = files.values().cloned().collect();
        result.sort_by(|a, b| a.path.cmp(&b.path));
        result
    }

    /// Run `agent` against `task` within `session` until it terminates.
    ///
    /// Every step is recorded to the event log, so the run is fully replayable
    /// and crash-recoverable.
    pub async fn run(
        &self,
        session: &mut Session<'a, C>,
        task: TaskId,
        agent: &mut dyn Agent,
    ) -> Result<RunOutcome> {
        session.require_open()?;
        // Run-local binding, not mutable engine-global state: reusing one
        // engine (even concurrently) must neither inherit nor revoke another
        // model's observations. All original stores/gates/sinks remain shared.
        let run = Self {
            registry: self.registry,
            metrics: self.metrics.clone(),
            config: self.config.clone(),
            hooks: self.hooks,
            verification: self.verification,
            adversarial_verifier: self.adversarial_verifier.clone(),
            events: self.events.clone(),
            approvals: self.approvals.clone(),
            cancel: self.cancel.clone(),
            cancel_token: self.cancel_token.clone(),
            observations: ToolObservationScope::default(),
            preparation_observer: self.preparation_observer.clone(),
            edited_files: self.edited_files.clone(),
            _clock: std::marker::PhantomData,
        };
        run.run_in_context(session, task, agent).await
    }

    async fn run_in_context(
        &self,
        session: &mut Session<'a, C>,
        task: TaskId,
        agent: &mut dyn Agent,
    ) -> Result<RunOutcome> {
        let run_context_started = self.start_preparation_timer();
        let _session_activity = session.acquire_activity()?;
        self.events.checkpoint()?;
        let observations = self.observations.clone();
        agent.set_tool_context_reset(std::sync::Arc::new(move || observations.reset()));
        let session_id = session.id();
        let run_started_at = std::time::Instant::now();
        self.report_preparation("engine_run_context_prepared", run_context_started);

        // The existing flag declares a newly-created session. Continued turns
        // do not become a fabricated "resume" event just to populate metadata.
        let session_start_hook_started = self.start_preparation_timer();
        if self.config.fire_session_start {
            self.fire_hook(
                session_id,
                HookPoint::SessionStart,
                HookData::SessionStart {
                    source: deepagent_hooks::SessionStartSource::Startup,
                },
            )
            .await?;
        }
        self.report_preparation(
            "engine_session_start_hook_dispatched",
            session_start_hook_started,
        );

        self.emit(RuntimeEvent::RunStarted {
            task_id: task.to_string(),
        });

        // Announce the backing session early so a UI can register & navigate to
        // it WHILE it runs (not only on completion). This fixes the case where a
        // user starts a task, switches away, and cannot find the in-flight chat.
        self.emit(RuntimeEvent::SessionRegistered {
            session_id: session_id.to_string(),
            title: session.state().title.clone(),
        });
        let task_created_hook_started = self.start_preparation_timer();
        self.fire_task_hook(session, session_id, task, HookPoint::TaskCreated)
            .await?;
        self.report_preparation(
            "engine_task_created_hook_dispatched",
            task_created_hook_started,
        );

        // Move the task into Running (validated by the session).
        let task_transition_started = self.start_preparation_timer();
        if session.state().task(task).map(|t| t.state) == Some(TaskState::Queued) {
            session.transition_task(task, TaskState::Running)?;
        }
        self.report_preparation(
            "engine_task_transitioned_to_running",
            task_transition_started,
        );

        let mut last_observations: Vec<Observation> = Vec::new();
        let mut outcome = RunOutcome::StepLimitReached;
        let mut finished = false;
        let mut completion_failures = 0usize;
        let mut adversarial_refutes = 0usize;

        // Verification state persists across attempts (tracks loop detection).
        let mut reflection_engine = self
            .verification
            .map(|p| ReflectionEngine::new(p.max_repeats, p.max_attempts));

        let max_steps = self.config.max_steps.unwrap_or(usize::MAX);
        for step in 0..max_steps {
            self.events.checkpoint()?;
            // Honor a manual stop requested from the UI: end cleanly at the
            // step boundary so the partial transcript is preserved.
            if self.is_cancelled() {
                session.transition_task(task, TaskState::Failed)?;
                self.emit(RuntimeEvent::RunCancelled {
                    edited_files: self.collect_edited_files(),
                });
                outcome = RunOutcome::Cancelled;
                finished = true;
                break;
            }
            self.emit(RuntimeEvent::TurnStarted { step });
            // BeforePlan hook (observational unless denied): fires before the
            // model decides its next move for this step. A Deny ends the run
            // cleanly instead of silently continuing — the hook is vetoable.
            let before_plan_hook_started = self.start_preparation_timer();
            let before_plan_outcome = self
                .fire_hook(session_id, HookPoint::BeforePlan, HookData::None)
                .await?;
            self.report_preparation(
                "engine_before_plan_hook_dispatched",
                before_plan_hook_started,
            );
            if let HookOutcome::Deny { reason, .. } = before_plan_outcome {
                session.transition_task(task, TaskState::Failed)?;
                let reason = format!("run blocked by BeforePlan hook: {reason}");
                self.emit(RuntimeEvent::RunFailed {
                    reason: reason.clone(),
                });
                outcome = RunOutcome::CompletionFailed(reason);
                finished = true;
                break;
            }
            self.events.checkpoint()?;
            if step == 0 {
                self.mark_preparation("engine_first_agent_turn_entered");
            }
            let mut streaming_tools = StreamingToolAttempt::new(self.registry);
            let decision = match agent
                .think_streaming_cancelled(
                    step,
                    &last_observations,
                    self.cancel.clone(),
                    Some(&mut streaming_tools),
                )
                .await
            {
                Ok(decision) => streaming_tools.normalize_decision(decision)?,
                Err(e) if self.is_cancelled() => {
                    // 供应商/传输错误可能与取消竞态：吞掉错误会把可诊断的
                    // 供应商故障伪装成 "cancelled by user"。先发布失败原因
                    // （run_failed 事件供 UI 取回），再保持取消终态语义。
                    self.emit(RuntimeEvent::RunFailed {
                        reason: e.to_string(),
                    });
                    session.transition_task(task, TaskState::Failed)?;
                    self.emit(RuntimeEvent::RunCancelled {
                        edited_files: self.collect_edited_files(),
                    });
                    outcome = RunOutcome::Cancelled;
                    finished = true;
                    break;
                }
                Err(e) => {
                    if let CoreError::Provider {
                        status,
                        code,
                        message,
                        retry_after_ms,
                        request_id,
                    } = &e
                    {
                        let error = StopFailureError::Provider {
                            status: *status,
                            code: code.clone(),
                            message: message.clone(),
                            retry_after_ms: *retry_after_ms,
                            request_id: request_id.clone(),
                        };
                        if let Err(hook_error) = self
                            .fire_stop_failure(session_id, "", &e.to_string(), error)
                            .await
                        {
                            tracing::warn!(
                                error = %hook_error,
                                "StopFailure hook failed; preserving the terminal provider error"
                            );
                        }
                    }
                    return Err(e);
                }
            };
            self.events.checkpoint()?;
            if self.is_cancelled() {
                self.record_cancelled_decision(session, decision, false)
                    .await?;
                session.transition_task(task, TaskState::Failed)?;
                self.emit(RuntimeEvent::RunCancelled {
                    edited_files: self.collect_edited_files(),
                });
                outcome = RunOutcome::Cancelled;
                finished = true;
                break;
            }
            // Spend, not context pressure. The loop compacts when the window
            // fills and keeps working (`ModelAgent::maybe_proactive_compact`), so
            // a growing context must never be what ends a run; only a configured
            // ceiling on what the run has been billed for may do that.
            if let Some(limit) = self.config.max_total_tokens {
                let spent = agent.cumulative_usage().map_or(0u64, |usage| {
                    (usage.billed_prompt_tokens + usage.completion_tokens) as u64
                });
                if spent > limit {
                    let reason =
                        format!("run budget exceeded: {spent} tokens billed of a {limit} limit");
                    session.transition_task(task, TaskState::Failed)?;
                    self.emit(RuntimeEvent::RunFailed {
                        reason: reason.clone(),
                    });
                    outcome = RunOutcome::BudgetExceeded(reason);
                    finished = true;
                    break;
                }
            }
            tracing::debug!(step, ?decision, "agent decision");
            let pending_response_items = agent.take_pending_response_items();
            let (decision, response_items) = match decision {
                AgentDecision::CompleteItems { message, items } => {
                    // CompleteItems is the final turn's authoritative output. ModelAgent
                    // also exposes it through the pending drain; persisting both copies
                    // duplicates reasoning in the next Responses request.
                    (AgentDecision::CompleteMessage(message), items)
                }
                other => (other, pending_response_items),
            };
            // If the stop signal arrived while the provider was closing its
            // stream, discard the interrupted assistant surface before it can
            // become a durable answer. Tool calls are handled below so every
            // emitted call still receives a paired cancellation result.
            let provider_items_persisted = if self.is_cancelled() {
                false
            } else {
                persist_response_items(session, response_items, agent.model_origin())?
            };

            // A cancellation may arrive after the provider stream has closed
            // but before the decision is dispatched. Do not start verification,
            // approval or another tool in that gap.
            if self.is_cancelled() {
                self.record_cancelled_decision(session, decision, provider_items_persisted)
                    .await?;
                session.transition_task(task, TaskState::Failed)?;
                self.emit(RuntimeEvent::RunCancelled {
                    edited_files: self.collect_edited_files(),
                });
                outcome = RunOutcome::Cancelled;
                finished = true;
                break;
            }

            match decision {
                AgentDecision::Complete(msg) => {
                    let mut content = msg;
                    // Post-completion verification / self-healing — only when
                    // the run actually mutated files (fact-based gate).
                    if let (Some(plan), Some(engine)) =
                        (self.verification, reflection_engine.as_mut())
                    {
                        if self.automatic_verification_enabled() && self.run_mutated_files() {
                            match self
                                .verify_after_completion(session, session_id, plan, engine)
                                .await?
                            {
                                VerifyStep::Cancelled => {
                                    session.transition_task(task, TaskState::Failed)?;
                                    self.emit(RuntimeEvent::RunCancelled {
                                        edited_files: self.collect_edited_files(),
                                    });
                                    outcome = RunOutcome::Cancelled;
                                    finished = true;
                                    break;
                                }
                                VerifyStep::Passed | VerifyStep::GaveUp => {
                                    // Either clean or exhausted: accept completion.
                                }
                                VerifyStep::Retry(obs) => {
                                    // Hand the reflection back; keep the task running.
                                    last_observations = vec![*obs];
                                    continue;
                                }
                            }
                        }
                    }

                    if let Some(observation) =
                        self.completion_evidence_feedback(&self.config.completion_policy)?
                    {
                        completion_failures += 1;
                        if completion_failures <= self.config.max_completion_retries {
                            last_observations = vec![observation];
                            continue;
                        }
                        // Upstream parity (grok stop_gate.rs: continuation cap
                        // => AllowStop; Claude Code stop hooks never fail the
                        // run): once the retry budget is exhausted, preserve
                        // the existing fail-open semantics and record the unmet
                        // explicit requirement before accepting completion.
                        let reason = completion_failure_reason(&observation);
                        session.append(EventPayload::Note {
                            text: format!(
                                "completion gate failed open after {completion_failures} attempts: {reason}"
                            ),
                        })?;
                        self.emit(RuntimeEvent::Verification {
                            passed: false,
                            detail: format!(
                                "completion gate exhausted its retry budget and failed open: {reason}"
                            ),
                        });
                    }
                    match self.completion_gate(session_id, content).await? {
                        CompletionDecision::Accept(updated) => content = updated,
                        CompletionDecision::Retry(observation) => {
                            last_observations = vec![observation];
                            continue;
                        }
                    }

                    if let Some(observation) = self.next_continuation(&content)? {
                        last_observations = vec![observation];
                        continue;
                    }
                    let message = Message::assistant(&content);
                    if provider_items_persisted {
                        session.append_without_response_projection(
                            EventPayload::MessageAppended { message },
                        )?;
                    } else {
                        session.append(EventPayload::MessageAppended { message })?;
                    }
                    session.transition_task(task, TaskState::Completed)?;
                    self.emit(RuntimeEvent::RunCompleted {
                        message: content.clone(),
                        edited_files: self.collect_edited_files(),
                    });
                    outcome = RunOutcome::Completed(content);
                    finished = true;
                    break;
                }

                AgentDecision::CompleteMessage(message) => {
                    let mut message = message;
                    let mut content = message.content.clone();
                    // Post-completion verification / self-healing — only when
                    // the run actually mutated files (fact-based gate).
                    if let (Some(plan), Some(engine)) =
                        (self.verification, reflection_engine.as_mut())
                    {
                        if self.automatic_verification_enabled() && self.run_mutated_files() {
                            match self
                                .verify_after_completion(session, session_id, plan, engine)
                                .await?
                            {
                                VerifyStep::Cancelled => {
                                    session.transition_task(task, TaskState::Failed)?;
                                    self.emit(RuntimeEvent::RunCancelled {
                                        edited_files: self.collect_edited_files(),
                                    });
                                    outcome = RunOutcome::Cancelled;
                                    finished = true;
                                    break;
                                }
                                VerifyStep::Passed | VerifyStep::GaveUp => {
                                    // Either clean or exhausted: accept completion.
                                }
                                VerifyStep::Retry(obs) => {
                                    // Hand the reflection back; keep the task running.
                                    last_observations = vec![*obs];
                                    continue;
                                }
                            }
                        }
                    }

                    // Advisory adversarial goal verification (§2.2, LLM 辅):
                    // after the fact-gate accepts, an opt-in skeptic panel
                    // judges whether the change actually met the goal. A
                    // refuting verdict feeds its gaps back ONCE per budget
                    // slot; it can never hard-fail the run (从宽 — the
                    // CompletionGate 连环误杀 lesson). Fact-gated on file
                    // mutation, same as verify_after_completion.
                    if let Some(verifier) = self.adversarial_verifier.clone() {
                        if self.automatic_verification_enabled()
                            && self.run_mutated_files()
                            && adversarial_refutes < self.config.max_adversarial_retries
                        {
                            let changed = self.changed_file_paths();
                            let legacy_cancel = self.cancel.clone().unwrap_or_else(|| {
                                std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false))
                            });
                            let cancellation = self
                                .cancel_token
                                .as_ref()
                                .map(CancellationToken::child_token)
                                .unwrap_or_default();
                            self.emit(RuntimeEvent::VerificationStarted {
                                kind: "adversarial".into(),
                            });
                            match verifier
                                .verify_cancelled(&content, &changed, cancellation, legacy_cancel)
                                .await
                            {
                                crate::adversarial::AdversarialVerdict::Accepted => {
                                    self.emit(RuntimeEvent::Verification {
                                        passed: true,
                                        detail: "adversarial panel accepted the completion"
                                            .to_string(),
                                    });
                                }
                                crate::adversarial::AdversarialVerdict::Refuted { gaps } => {
                                    adversarial_refutes += 1;
                                    let detail = if gaps.is_empty() {
                                        "adversarial panel refuted the completion".to_string()
                                    } else {
                                        format!(
                                            "adversarial panel refuted the completion: {}",
                                            gaps.join("; ")
                                        )
                                    };
                                    tracing::warn!(refute = adversarial_refutes, "{detail}");
                                    self.emit(RuntimeEvent::Verification {
                                        passed: false,
                                        detail: detail.clone(),
                                    });
                                    last_observations = vec![Observation::new(
                                        "adversarial_verification",
                                        false,
                                        serde_json::json!({
                                            "advisory": true,
                                            "gaps": gaps,
                                            "guidance": "An independent verification panel could \
                                                not confirm the goal was met (see gaps). Address \
                                                them with concrete tool calls, or if you believe \
                                                the work is complete, restate the completion with \
                                                the specific evidence already in the transcript."
                                        }),
                                    )];
                                    continue;
                                }
                                crate::adversarial::AdversarialVerdict::Cancelled => {
                                    session.transition_task(task, TaskState::Failed)?;
                                    self.emit(RuntimeEvent::RunCancelled {
                                        edited_files: self.collect_edited_files(),
                                    });
                                    outcome = RunOutcome::Cancelled;
                                    finished = true;
                                    break;
                                }
                            }
                        }
                    }

                    if let Some(observation) =
                        self.completion_evidence_feedback(&self.config.completion_policy)?
                    {
                        completion_failures += 1;
                        if completion_failures <= self.config.max_completion_retries {
                            last_observations = vec![observation];
                            continue;
                        }
                        // Same fail-open semantics as the Complete arm above.
                        let reason = completion_failure_reason(&observation);
                        session.append(EventPayload::Note {
                            text: format!(
                                "completion gate failed open after {completion_failures} attempts: {reason}"
                            ),
                        })?;
                        self.emit(RuntimeEvent::Verification {
                            passed: false,
                            detail: format!(
                                "completion gate exhausted its retry budget and failed open: {reason}"
                            ),
                        });
                    }
                    match self.completion_gate(session_id, content).await? {
                        CompletionDecision::Accept(updated) => {
                            content = updated;
                            message.content = content.clone();
                        }
                        CompletionDecision::Retry(observation) => {
                            last_observations = vec![observation];
                            continue;
                        }
                    }

                    if let Some(observation) = self.next_continuation(&content)? {
                        last_observations = vec![observation];
                        continue;
                    }
                    if provider_items_persisted {
                        session.append_without_response_projection(
                            EventPayload::MessageAppended { message },
                        )?;
                    } else {
                        session.append(EventPayload::MessageAppended { message })?;
                    }
                    session.transition_task(task, TaskState::Completed)?;
                    self.emit(RuntimeEvent::RunCompleted {
                        message: content.clone(),
                        edited_files: self.collect_edited_files(),
                    });
                    outcome = RunOutcome::Completed(content);
                    finished = true;
                    break;
                }

                AgentDecision::CompleteItems { .. } => {
                    unreachable!("CompleteItems is normalized before decision dispatch")
                }

                AgentDecision::NeedsApproval(msg) => {
                    session.append(EventPayload::Note {
                        text: format!("approval requested: {msg}"),
                    })?;
                    session.transition_task(task, TaskState::WaitingApproval)?;
                    self.emit(RuntimeEvent::RunAwaitingApproval {
                        message: msg.clone(),
                    });
                    outcome = RunOutcome::AwaitingApproval(msg);
                    finished = true;
                    break;
                }

                AgentDecision::CallTool(mut invocation) => {
                    if let Some(persistence) = self.config.action_persistence.as_ref() {
                        persistence.register_invocations(
                            std::slice::from_mut(&mut invocation),
                            self.registry,
                        )?;
                    }
                    let observation = self
                        .execute_tool(session, session_id, invocation, provider_items_persisted)
                        .await?;
                    last_observations = vec![observation];
                }

                AgentDecision::CallTools(mut invocations) => {
                    if let Some(persistence) = self.config.action_persistence.as_ref() {
                        persistence.register_invocations(&mut invocations, self.registry)?;
                    }
                    last_observations = self
                        .execute_tools(session, session_id, invocations, provider_items_persisted)
                        .await?;
                }
                AgentDecision::Continue => {
                    last_observations = Vec::new();
                }
            }
        }

        if !finished {
            // Only an explicit cap can leave the loop without a completion
            // decision now; the default run has no step bound to run out of.
            session.transition_task(task, TaskState::Failed)?;
            self.emit(RuntimeEvent::RunFailed {
                reason: match self.config.max_steps {
                    Some(limit) => format!("step limit reached ({limit} steps)"),
                    None => "the loop stopped without a completion decision".to_string(),
                },
            });
        }
        // TaskCompleted announces the completed-task transition, not every
        // loop exit. Failed tasks and approval yields must not trigger its
        // external side effects; genuine completion keeps the same error path.
        if matches!(&outcome, RunOutcome::Completed(_)) {
            self.fire_task_hook(session, session_id, task, HookPoint::TaskCompleted)
                .await?;
        }

        // Persist the run's cumulative token usage + wall-clock duration so the
        // UI can show per-turn metrics when the session is reopened later.
        if let Some(u) = agent.cumulative_usage() {
            // Drain only at the persistence boundary. Budget/cancellation can
            // stop before decision dispatch, and an error must leave every
            // earlier call available to the kernel's error finalizer.
            let raw_responses_usage = agent.take_pending_raw_usage();
            let duration_ms = run_started_at.elapsed().as_millis() as u64;
            session.append(EventPayload::UsageRecorded {
                prompt_tokens: u.prompt_tokens,
                completion_tokens: u.completion_tokens,
                reasoning_tokens: u.reasoning_tokens,
                total_tokens: u.total_tokens,
                prompt_cache_hit_tokens: u.prompt_cache_hit_tokens,
                prompt_cache_miss_tokens: u.prompt_cache_miss_tokens,
                duration_ms,
                raw_responses_usage: (!raw_responses_usage.is_empty())
                    .then_some(serde_json::Value::Array(raw_responses_usage)),
                last_request_completion_tokens: u.last_request_completion_tokens,
                last_request_reasoning_tokens: u.last_request_reasoning_tokens,
                turn_total_prompt_tokens: Some(u.billed_prompt_tokens),
                turn_total_prompt_cache_hit_tokens: Some(u.billed_cache_hit_tokens),
                turn_total_prompt_cache_miss_tokens: Some(u.billed_cache_miss_tokens),
            })?;
        }

        // Telemetry deltas remain replayable for UI/audit. Model de-dup is
        // derived from intact native Surface attachments persisted at injection,
        // not these historical IDs (whose bodies may since have been removed).
        for (ids, latency_ms) in agent.drain_memory_injections() {
            let count = ids.len();
            session.append(EventPayload::MemoriesInjected {
                ids,
                count,
                latency_ms,
                trigger: "prefetch".to_string(),
            })?;
        }

        // Full outputs referenced by the event log are durable assets, not
        // turn-local scratch files. Only owner/reference retention may reclaim them;
        // completion, cancellation and error paths must not invalidate history.
        Ok(outcome)
    }

    async fn fire_task_hook(
        &self,
        session: &Session<'a, C>,
        session_id: deepagent_core::id::SessionId,
        task: TaskId,
        point: HookPoint,
    ) -> Result<()> {
        let subject = session
            .state()
            .task(task)
            .map(|task| task.goal.clone())
            .unwrap_or_else(|| task.to_string());
        self.fire_hook(
            session_id,
            point,
            HookData::Task {
                task_id: task.to_string(),
                subject,
            },
        )
        .await?;
        Ok(())
    }

    fn tool_result_policy(&self, session_id: deepagent_core::id::SessionId) -> ToolResultPolicy {
        ToolResultPolicy::new(
            session_id,
            self.config.tool_result_budget.clone(),
            self.config.tool_result_decorator.clone(),
            self.config.artifact_persistence.clone(),
        )
    }

    /// Build the one canonical tool pipeline used by both serial and parallel
    /// dispatch. The scheduler must not recreate any of these controls in its
    /// own branch.
    fn tool_pipeline(
        &self,
        session_id: deepagent_core::id::SessionId,
    ) -> crate::tool_pipeline::ToolExecutionPipeline<'_> {
        let cancel = self
            .cancel
            .clone()
            .unwrap_or_else(|| std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)));
        crate::tool_pipeline::ToolExecutionPipeline::new(
            self.registry,
            session_id,
            self.config.permissions.clone(),
        )
        .with_hooks(self.hooks)
        .with_approvals(self.approvals.clone())
        .with_events(self.events.clone())
        .with_auto_approve(self.config.auto_approve)
        .with_execution_controls(cancel, self.config.tool_timeout)
        .with_execution_token(self.cancel_token.clone())
        .with_observation_scope(self.observations.clone())
        .with_result_policy(
            self.config.tool_result_budget.clone(),
            self.config.tool_result_decorator.clone(),
        )
        .with_checkpoint(self.config.checkpoint.clone())
        .with_artifact_persistence(self.config.artifact_persistence.clone())
        .with_action_persistence(self.config.action_persistence.clone())
        .with_raw_output(self.config.retain_raw_tool_output)
    }

    /// Whether this run actually created or modified files. The build/type
    /// verification plan is gated on this FACT (not on prompt keywords):
    /// aligns with Claude Code running verification only when non-trivial
    /// implementation happened. Tests without a checkpoint keep the old
    /// unconditional behaviour.
    fn run_mutated_files(&self) -> bool {
        match self.config.checkpoint.as_ref() {
            Some(checkpoint) => checkpoint
                .mutation_evidence()
                .map(|mutations| {
                    mutations.iter().any(|m| {
                        matches!(
                            m.kind,
                            crate::checkpoint::MutationKind::Created
                                | crate::checkpoint::MutationKind::Modified
                        )
                    })
                })
                .unwrap_or(false),
            None => true,
        }
    }

    fn automatic_verification_enabled(&self) -> bool {
        !self
            .config
            .verification_disabled
            .as_ref()
            .is_some_and(|disabled| disabled.load(std::sync::atomic::Ordering::Acquire))
    }

    /// Created/modified file paths this run, for the adversarial panel's
    /// mutation evidence (§2.2). Empty when no checkpoint tracks mutations.
    fn changed_file_paths(&self) -> Vec<String> {
        let Some(checkpoint) = self.config.checkpoint.as_ref() else {
            return Vec::new();
        };
        checkpoint
            .mutation_evidence()
            .map(|mutations| {
                mutations
                    .iter()
                    .filter(|m| {
                        matches!(
                            m.kind,
                            crate::checkpoint::MutationKind::Created
                                | crate::checkpoint::MutationKind::Modified
                        )
                    })
                    .map(|m| m.path.display().to_string())
                    .collect()
            })
            .unwrap_or_default()
    }

    fn completion_evidence_feedback(
        &self,
        effective_policy: &crate::completion::CompletionPolicy,
    ) -> Result<Option<Observation>> {
        let mutations = match self.config.checkpoint.as_ref() {
            Some(checkpoint) => checkpoint.mutation_evidence()?,
            None => Vec::new(),
        };
        if self.config.checkpoint.is_some() || !effective_policy.is_empty() {
            self.emit(RuntimeEvent::CompletionEvidence {
                mutations: mutations.clone(),
            });
        }
        match effective_policy.validate(&mutations) {
            Ok(()) => Ok(None),
            Err(failure) => {
                self.emit(RuntimeEvent::Verification {
                    passed: false,
                    detail: failure.reason.clone(),
                });
                Ok(Some(Observation {
                    content: Vec::new(),
                    tool: "completion_gate".to_string(),
                    ok: false,
                    raw_output: None,
                    output: serde_json::json!({
                        "completion_blocked": true,
                        "reason": failure.reason,
                        "required_effects": failure.required_effects,
                        "mutations": mutations,
                        "recovery_hint": "Perform and verify the requested filesystem operation. Prefer write_file/edit_file/delete_path/move_path over shell commands, then provide the final response.",
                    }),
                    call_id: None,
                }))
            }
        }
    }

    /// Run the `UserPromptSubmit` gate for a freshly submitted prompt.
    ///
    /// This is the Prompt Submission layer (复刻规范 P1): before raw input
    /// becomes a task, hooks may **deny** it (reject the prompt), **modify** it
    /// (rewrite/augment the text), or **ask** for approval. The returned
    /// [`PromptDecision`] tells the caller how to proceed.
    ///
    /// If no hook registry is attached, the prompt is accepted unchanged.
    pub async fn submit_prompt(
        &self,
        session_id: deepagent_core::id::SessionId,
        prompt: impl Into<String>,
    ) -> Result<PromptDecision> {
        let prompt = prompt.into();
        let report = self
            .fire_hook_report(
                session_id,
                HookPoint::UserPromptSubmit,
                HookData::prompt(prompt.clone()),
            )
            .await?;

        let decision = match report.outcome {
            HookOutcome::Continue | HookOutcome::AsyncPending { .. } => {
                PromptDecision::Accept(prompt)
            }
            HookOutcome::Modify { updated_input, .. } => {
                // For a prompt, the rewritten text is taken from `updated_input`:
                // either a bare JSON string or an object with a `text` field.
                let rewritten = updated_input
                    .as_str()
                    .map(|s| s.to_string())
                    .or_else(|| {
                        updated_input
                            .get("text")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string())
                    })
                    .unwrap_or(prompt);
                PromptDecision::Accept(rewritten)
            }
            HookOutcome::Ask { reason, .. } => PromptDecision::NeedsApproval { prompt, reason },
            HookOutcome::Deny { reason, .. } => PromptDecision::Rejected { reason },
        };
        Ok(match decision {
            PromptDecision::Accept(prompt) if !report.additional_context.is_empty() => {
                PromptDecision::AcceptWithContext {
                    prompt,
                    contexts: report.additional_context,
                    truncated: report.context_truncated,
                }
            }
            other => other,
        })
    }

    /// Persist a provider tool call that could not be started because the user
    /// cancelled the run. Responses-style providers require every emitted call
    /// to have a following result, even when the result is a cancellation.
    async fn record_cancelled_tool(
        &self,
        session: &mut Session<'a, C>,
        invocation: deepagent_tools::ToolInvocation,
        provider_tool_calls_persisted: bool,
    ) -> Result<Observation> {
        let call_id = invocation
            .id
            .clone()
            .unwrap_or_else(|| format!("call_{}", deepagent_core::id::EventId::new()));
        if !provider_tool_calls_persisted {
            session.append(EventPayload::ToolCallRequested {
                call: ToolCall {
                    id: call_id.clone(),
                    name: invocation.name.clone(),
                    arguments: invocation.arguments.clone(),
                },
            })?;
        }
        let output = serde_json::json!({
            "ok": false,
            "cancelled": true,
            "error_type": "cancelled_by_user",
            "error": "The user cancelled this tool call before it completed. The operation may have run partially; inspect the current state before retrying.",
        });
        self.append_tool_completion(
            session,
            EventPayload::ToolCallCompleted {
                content: Vec::new(),
                call_id: call_id.clone(),
                ok: false,
                output: output.clone(),
                duration_ms: 0,
            },
        )?;
        let metadata = tool_ui_metadata(&invocation.name, &invocation.arguments, Some(&output));
        self.emit(RuntimeEvent::ToolCompleted {
            content: Vec::new(),
            name: invocation.name.clone(),
            call_id: call_id.clone(),
            ok: false,
            output: output.clone(),
            duration_ms: 0,
            tool_kind: metadata.tool_kind,
            file_path: metadata.file_path,
            summary: Some("已由用户停止，结果可能只执行了一部分".to_string()),
            meta: metadata.meta,
        });
        Ok(Observation {
            content: Vec::new(),
            tool: invocation.name,
            ok: false,
            raw_output: None,
            output,
            call_id: Some(call_id),
        })
    }

    /// Complete every tool call in a model decision when cancellation wins the
    /// race between stream completion and the dispatch boundary. The call is
    /// never started, but the durable history still needs a result so the next
    /// provider request cannot contain a dangling tool use.
    async fn record_cancelled_decision(
        &self,
        session: &mut Session<'a, C>,
        decision: AgentDecision,
        provider_tool_calls_persisted: bool,
    ) -> Result<()> {
        match decision {
            AgentDecision::CallTool(invocation) => {
                self.record_cancelled_tool(session, invocation, provider_tool_calls_persisted)
                    .await?;
            }
            AgentDecision::CallTools(invocations) => {
                for invocation in invocations {
                    self.record_cancelled_tool(session, invocation, provider_tool_calls_persisted)
                        .await?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Execute several tool invocations requested in the same model turn.
    ///
    /// Mirrors Claude Code's parallel tool calling. To keep the append-only
    /// event log deterministic, the request/gate/completion **events** are
    /// written sequentially in the model's call order; what runs concurrently is
    /// the underlying tool I/O for **read-only, concurrency-safe** tools (file
    /// reads, glob/grep, web fetch/search). Any non-read-only tool (writes,
    /// edits, bash) and any tool needing approval is run sequentially via
    /// [`RuntimeEngine::execute_tool`] to preserve ordering and safety.
    ///
    /// A single invocation short-circuits to [`RuntimeEngine::execute_tool`].
    async fn execute_tools(
        &self,
        session: &mut Session<'a, C>,
        session_id: deepagent_core::id::SessionId,
        mut invocations: Vec<deepagent_tools::ToolInvocation>,
        provider_tool_calls_persisted: bool,
    ) -> Result<Vec<Observation>> {
        if self.is_cancelled() {
            let mut out = Vec::with_capacity(invocations.len());
            for invocation in invocations {
                out.push(
                    self.record_cancelled_tool(session, invocation, provider_tool_calls_persisted)
                        .await?,
                );
            }
            return Ok(out);
        }
        if invocations.len() <= 1 {
            let mut out = Vec::with_capacity(invocations.len());
            for inv in invocations {
                out.push(
                    self.execute_tool(session, session_id, inv, provider_tool_calls_persisted)
                        .await?,
                );
            }
            return Ok(out);
        }
        // Partition by the original call sequence. A non-parallel-safe tool is
        // an exclusive barrier: it must finish before a later parallel group
        // can be prepared or dispatched. This prevents an unrelated read from
        // overtaking a preceding write while retaining overlap inside each
        // contiguous read-only group.
        let mut batch_inputs = invocations
            .iter()
            .map(|invocation| {
                (
                    invocation.name.clone(),
                    invocation.id.clone(),
                    invocation.arguments.clone(),
                )
            })
            .collect::<Vec<_>>();
        let mut observations = Vec::with_capacity(invocations.len());
        let mut next = 0usize;
        while next < invocations.len() {
            if self.is_cancelled() {
                for invocation in invocations.drain(next..) {
                    observations.push(
                        self.record_cancelled_tool(
                            session,
                            invocation,
                            provider_tool_calls_persisted,
                        )
                        .await?,
                    );
                }
                break;
            }

            if !self.is_parallel_safe(&invocations[next].name, &invocations[next].arguments) {
                let invocation = invocations[next].clone();
                observations.push(
                    self.execute_tool(
                        session,
                        session_id,
                        invocation,
                        provider_tool_calls_persisted,
                    )
                    .await?,
                );
                next += 1;
                continue;
            }

            let group_start = next;
            while next < invocations.len()
                && self.is_parallel_safe(&invocations[next].name, &invocations[next].arguments)
            {
                next += 1;
            }

            let mut prepared = Vec::with_capacity(next - group_start);
            for (index, invocation) in invocations
                .iter_mut()
                .enumerate()
                .skip(group_start)
                .take(next - group_start)
            {
                let preparation = self
                    .tool_pipeline(session_id)
                    .prepare(invocation.clone(), None)
                    .await?;
                if let crate::tool_pipeline::ToolPreparation::Ready(ready) = &preparation {
                    invocation.arguments = ready.arguments.clone();
                    if let Some(input) = batch_inputs.get_mut(index) {
                        input.2 = ready.arguments.clone();
                    }
                }
                prepared.push((index, preparation));
            }

            use futures::stream::{FuturesUnordered, StreamExt};
            let mut results: std::collections::HashMap<
                usize,
                Result<crate::tool_pipeline::ToolPipelineCompletion>,
            > = std::collections::HashMap::new();
            let mut blocked = std::collections::HashMap::new();
            let mut futs = FuturesUnordered::new();
            for (index, preparation) in prepared {
                match preparation {
                    crate::tool_pipeline::ToolPreparation::Ready(ready) => {
                        let pipeline = self.tool_pipeline(session_id);
                        futs.push(async move {
                            let result = pipeline.execute_prepared_deferred(*ready).await;
                            (index, result)
                        });
                    }
                    crate::tool_pipeline::ToolPreparation::Blocked(blocked_result) => {
                        blocked.insert(index, blocked_result);
                    }
                }
            }
            while let Some((index, result)) = futs.next().await {
                results.insert(index, result);
            }

            let mut completions = Vec::with_capacity(next - group_start);
            let mut execution_error = None;
            for (index, _) in invocations
                .iter()
                .enumerate()
                .skip(group_start)
                .take(next - group_start)
            {
                let completion = if let Some(result) = blocked.remove(&index) {
                    crate::tool_pipeline::ToolPipelineCompletion::blocked(*result)
                } else {
                    match results
                        .remove(&index)
                        .expect("parallel group result present")
                    {
                        Ok(completion) => completion,
                        Err(error) => {
                            execution_error.get_or_insert(error);
                            continue;
                        }
                    }
                };
                observations.push(self.record_pipeline_result(
                    session,
                    &completion.result,
                    provider_tool_calls_persisted,
                )?);
                completions.push(completion);
            }
            // Every member has already executed. Commit all available facts in
            // model order before propagating any error or invoking extensions.
            if let Some(error) = execution_error {
                return Err(error);
            }
            for completion in &completions {
                self.finish_pipeline_result(session_id, &completion.result)
                    .await?;
                self.tool_pipeline(session_id)
                    .post_execution(completion)
                    .await?;
            }
        }
        for (index, observation) in observations.iter().enumerate() {
            if let Some(input) = batch_inputs.get_mut(index) {
                input.1 = observation.call_id.clone().or_else(|| input.1.clone());
            }
        }
        if let Some(feedback) = self
            .post_tool_batch_feedback(session_id, &batch_inputs, &observations)
            .await?
        {
            observations.push(feedback);
        }
        Ok(observations)
    }

    async fn post_tool_batch_feedback(
        &self,
        session_id: deepagent_core::id::SessionId,
        inputs: &[(String, Option<String>, serde_json::Value)],
        observations: &[Observation],
    ) -> Result<Option<Observation>> {
        if observations.len() <= 1 {
            return Ok(None);
        }
        let tools = observations
            .iter()
            .enumerate()
            .map(|(index, observation)| {
                let (name, call_id, arguments) = inputs.get(index).cloned().unwrap_or_else(|| {
                    (
                        observation.tool.clone(),
                        observation.call_id.clone(),
                        serde_json::Value::Null,
                    )
                });
                ToolBatchItem {
                    name,
                    call_id: observation.call_id.clone().or(call_id),
                    arguments,
                    ok: observation.ok,
                    output_preview: bounded_hook_output_preview(&observation.output, 4),
                }
            })
            .collect::<Vec<_>>();
        match self
            .fire_hook(
                session_id,
                HookPoint::PostToolBatch,
                HookData::tool_batch(tools.clone()),
            )
            .await?
        {
            HookOutcome::Continue
            | HookOutcome::AsyncPending { .. }
            | HookOutcome::Modify { .. } => Ok(None),
            HookOutcome::Ask { reason, source } => Ok(Some(Observation {
                content: Vec::new(),
                tool: "post_tool_batch".to_string(),
                ok: false,
                raw_output: None,
                output: serde_json::json!({
                    "blocked": true,
                    "needs_approval": true,
                    "reason": reason,
                    "source": source.label(),
                    "tool_count": tools.len(),
                }),
                call_id: None,
            })),
            HookOutcome::Deny { reason, source } => Ok(Some(Observation {
                content: Vec::new(),
                tool: "post_tool_batch".to_string(),
                ok: false,
                raw_output: None,
                output: serde_json::json!({
                    "blocked": true,
                    "needs_approval": false,
                    "reason": reason,
                    "source": source.label(),
                    "tool_count": tools.len(),
                }),
                call_id: None,
            })),
        }
    }

    /// Whether a tool is safe to run concurrently with others. Two cases:
    /// - read-only tools (`RiskLevel::Safe`) like file reads, glob/grep, web
    ///   fetch/search — no side effects, so their I/O can overlap;
    /// - the `task` sub-agent tool: each call runs an isolated nested agent on
    ///   its own ephemeral session, so launching several at once is safe and is
    ///   exactly Claude Code's parallel-Task pattern (the big latency win when
    ///   exploring multiple directories/files at once).
    ///
    /// An unknown tool is treated as not parallel-safe (it'll fail in the normal
    /// path with a clean error).
    fn is_parallel_safe(&self, name: &str, arguments: &serde_json::Value) -> bool {
        if name == "task" {
            return true;
        }
        match self.registry.get(name) {
            Some(spec) => spec.tool.is_concurrency_safe(arguments),
            None => false,
        }
    }

    fn append_tool_completion(
        &self,
        session: &mut Session<'a, C>,
        payload: EventPayload,
    ) -> Result<deepagent_core::event::Event> {
        session.append_tool_completion(payload, &|name| {
            let spec = self.registry.get(name)?;
            self.config
                .permissions
                .grants_all(&spec.descriptor.required_permissions)
                .then(|| {
                    serde_json::json!({
                        "type":"function", "name":spec.descriptor.name,
                        "description":spec.descriptor.description,
                        "parameters":spec.descriptor.parameters,
                    })
                })
        })
    }

    /// Record the durable session projection for a result already finalized by
    /// the canonical [`ToolExecutionPipeline`]. Runtime events, result policy,
    /// action state are owned by that pipeline. All results in an executed
    /// parallel group must be recorded before any fallible post hook runs.
    fn record_pipeline_result(
        &self,
        session: &mut Session<'a, C>,
        result: &crate::tool_pipeline::ToolPipelineResult,
        provider_tool_calls_persisted: bool,
    ) -> Result<Observation> {
        let crate::tool_pipeline::ToolPipelineResult {
            call_id,
            name: tool_name,
            arguments,
            output,
            duration_ms,
            ..
        } = result;
        self.metrics.incr(names::TOOL_CALLS, 1);
        let requested = EventPayload::ToolCallRequested {
            call: ToolCall {
                id: call_id.clone(),
                name: tool_name.clone(),
                arguments: arguments.clone(),
            },
        };
        if provider_tool_calls_persisted {
            session.append_without_response_projection(requested)?;
        } else {
            session.append(requested)?;
        }

        let ok = output.ok;
        let value = &output.value;
        self.record_file_edit(&result.name, &result.arguments, &result.output);
        if !ok {
            self.metrics.incr(names::TOOL_FAILURES, 1);
        }
        self.append_tool_completion(
            session,
            EventPayload::ToolCallCompleted {
                content: output.content.clone(),
                call_id: call_id.clone(),
                ok,
                output: value.clone(),
                duration_ms: *duration_ms,
            },
        )?;
        Ok(Observation {
            content: output.content.clone(),
            tool: tool_name.clone(),
            ok,
            raw_output: result.raw_output.clone(),
            output: value.clone(),
            call_id: Some(call_id.clone()),
        })
    }

    async fn finish_pipeline_result(
        &self,
        session_id: deepagent_core::id::SessionId,
        result: &crate::tool_pipeline::ToolPipelineResult,
    ) -> Result<()> {
        if !result.output.ok && result.stage != crate::tool_pipeline::ToolPipelineStage::Execution {
            self.fire_hook(
                session_id,
                HookPoint::PermissionDenied,
                HookData::PermissionDenied {
                    call_id: result.call_id.clone(),
                    tool: result.name.clone(),
                    arguments: result.arguments.clone(),
                    reason: result.output.value["error"]
                        .as_str()
                        .unwrap_or("tool blocked")
                        .to_string(),
                },
            )
            .await?;
        }
        Ok(())
    }

    /// Execute one tool invocation, recording request + completion events and
    /// returning the [`Observation`] to feed back to the agent.
    async fn execute_tool(
        &self,
        session: &mut Session<'a, C>,
        session_id: deepagent_core::id::SessionId,
        invocation: deepagent_tools::ToolInvocation,
        provider_tool_calls_persisted: bool,
    ) -> Result<Observation> {
        let pipeline = self.tool_pipeline(session_id);

        if self.is_cancelled() {
            return self
                .record_cancelled_tool(session, invocation, provider_tool_calls_persisted)
                .await;
        }

        let prepared = pipeline.prepare(invocation, None).await?;
        let completion = match prepared {
            crate::tool_pipeline::ToolPreparation::Ready(prepared) => {
                let requested = EventPayload::ToolCallRequested {
                    call: ToolCall {
                        id: prepared.call_id.clone(),
                        name: prepared.name.clone(),
                        arguments: prepared.arguments.clone(),
                    },
                };
                if provider_tool_calls_persisted {
                    session.append_without_response_projection(requested)?;
                } else {
                    session.append(requested)?;
                }
                self.metrics.incr(names::TOOL_CALLS, 1);
                pipeline.execute_prepared_deferred(*prepared).await?
            }
            crate::tool_pipeline::ToolPreparation::Blocked(blocked) => {
                let requested = EventPayload::ToolCallRequested {
                    call: ToolCall {
                        id: blocked.call_id.clone(),
                        name: blocked.name.clone(),
                        arguments: blocked.arguments.clone(),
                    },
                };
                if provider_tool_calls_persisted {
                    session.append_without_response_projection(requested)?;
                } else {
                    session.append(requested)?;
                }
                crate::tool_pipeline::ToolPipelineCompletion::blocked(*blocked)
            }
        };

        let result = &completion.result;
        self.record_file_edit(&result.name, &result.arguments, &result.output);
        if !result.output.ok {
            self.metrics.incr(names::TOOL_FAILURES, 1);
        }
        self.append_tool_completion(
            session,
            EventPayload::ToolCallCompleted {
                content: result.output.content.clone(),
                call_id: result.call_id.clone(),
                ok: result.output.ok,
                output: result.output.value.clone(),
                duration_ms: result.duration_ms,
            },
        )?;
        self.finish_pipeline_result(session_id, result).await?;
        pipeline.post_execution(&completion).await?;
        let result = completion.result;
        Ok(Observation {
            content: result.output.content,
            tool: result.name,
            ok: result.output.ok,
            raw_output: result.raw_output,
            output: result.output.value,
            call_id: Some(result.call_id),
        })
    }

    #[allow(dead_code)]
    async fn execute_tool_with_before_legacy(
        &self,
        session: &mut Session<'a, C>,
        session_id: deepagent_core::id::SessionId,
        mut invocation: deepagent_tools::ToolInvocation,
        before_override: Option<HookOutcome>,
    ) -> Result<Observation> {
        // Reuse the model's tool-call id when present so the observation
        // correlates with the exact `tool_calls[].id`; else synthesize one.
        let call_id = invocation
            .id
            .clone()
            .unwrap_or_else(|| format!("call_{}", deepagent_core::id::EventId::new()));
        let tool_name = invocation.name.clone();

        // Claude-compatible boundary: descriptor schema and tool-specific
        // value validation happen before hooks or permission evaluation.
        match self
            .registry
            .validate_invocation(&tool_name, invocation.arguments.clone())
        {
            Ok(validated) => invocation.arguments = validated.arguments,
            Err(error) => {
                let reason = error.to_string();
                self.metrics.incr(names::TOOL_FAILURES, 1);
                self.emit(RuntimeEvent::ToolBlocked {
                    name: tool_name.clone(),
                    reason: reason.clone(),
                    needs_approval: false,
                });
                let value = serde_json::json!({
                    "error": reason,
                    "error_type": "input_validation_error"
                });
                session.append(EventPayload::ToolCallRequested {
                    call: ToolCall {
                        id: call_id.clone(),
                        name: tool_name.clone(),
                        arguments: invocation.arguments,
                    },
                })?;
                self.append_tool_completion(
                    session,
                    EventPayload::ToolCallCompleted {
                        content: Vec::new(),
                        call_id: call_id.clone(),
                        ok: false,
                        output: value.clone(),
                        duration_ms: 0,
                    },
                )?;
                return Ok(Observation {
                    content: Vec::new(),
                    tool: tool_name,
                    ok: false,
                    raw_output: None,
                    output: value,
                    call_id: Some(call_id),
                });
            }
        }

        // BeforeToolUse gate: a hook may allow, rewrite the input (Modify),
        // request approval (Ask), or veto (Deny) the call. A blocked call
        // becomes a failed observation (recorded to the log) so the agent can
        // react, rather than aborting the whole run.
        let before = match before_override {
            Some(outcome) => outcome,
            None => {
                self.fire_hook(
                    session_id,
                    HookPoint::BeforeToolUse,
                    HookData::before_tool_with_id(
                        tool_name.clone(),
                        invocation.arguments.clone(),
                        Some(call_id.clone()),
                    ),
                )
                .await?
            }
        };

        let block_reason: Option<String> = match before {
            HookOutcome::Continue | HookOutcome::AsyncPending { .. } => None,
            HookOutcome::Modify {
                updated_input,
                source,
            } => {
                tracing::info!(
                    tool = %tool_name,
                    source = source.label(),
                    "BeforeToolUse hook rewrote tool arguments"
                );
                match self.registry.validate_invocation(&tool_name, updated_input) {
                    Ok(validated) => {
                        invocation.arguments = validated.arguments;
                        None
                    }
                    Err(error) => Some(format!("hook produced invalid tool input: {error}")),
                }
            }
            HookOutcome::Ask { reason, source } => {
                // `ask` requires explicit approval. With auto-approval on, the
                // call proceeds; otherwise the approval gate is consulted and we
                // await its decision (the desktop dialog, a policy, etc.).
                if self.config.auto_approve {
                    tracing::info!(
                        tool = %tool_name,
                        source = source.label(),
                        "BeforeToolUse hook asked for approval; auto-approved by config"
                    );
                    None
                } else {
                    let permission_hook = self
                        .fire_hook(
                            session_id,
                            HookPoint::PermissionRequest,
                            HookData::Permission {
                                tool: tool_name.clone(),
                                arguments: invocation.arguments.clone(),
                                reason: reason.clone(),
                            },
                        )
                        .await?;
                    if let HookOutcome::Deny {
                        reason: hook_reason,
                        ..
                    } = permission_hook
                    {
                        return self
                            .record_permission_denied(
                                session,
                                session_id,
                                call_id,
                                tool_name,
                                invocation.arguments,
                                hook_reason,
                            )
                            .await;
                    }
                    self.emit(RuntimeEvent::ToolBlocked {
                        name: tool_name.clone(),
                        reason: reason.clone(),
                        needs_approval: true,
                    });
                    let decision = self
                        .approvals
                        .request(ApprovalRequest {
                            call_id: call_id.clone(),
                            tool: tool_name.clone(),
                            reason: reason.clone(),
                            risk: "ask".to_string(),
                            arguments: invocation.arguments.clone(),
                        })
                        .await;
                    match decision {
                        ApprovalDecision::Allow => {
                            tracing::info!(tool = %tool_name, "tool approved by gate");
                            None
                        }
                        ApprovalDecision::Deny => Some(format!("approval denied: {reason}")),
                    }
                }
            }
            HookOutcome::Deny { reason, .. } => Some(format!("blocked by hook: {reason}")),
        };

        if let Some(reason) = block_reason {
            self.metrics.incr(names::TOOL_FAILURES, 1);
            // An approval-pending ToolBlocked was already emitted in the Ask
            // branch; here we emit the terminal block (deny / approval denied).
            self.emit(RuntimeEvent::ToolBlocked {
                name: tool_name.clone(),
                reason: reason.clone(),
                needs_approval: false,
            });
            let err_value = serde_json::json!({ "error": reason });
            session.append(EventPayload::ToolCallRequested {
                call: ToolCall {
                    id: call_id.clone(),
                    name: tool_name.clone(),
                    arguments: invocation.arguments.clone(),
                },
            })?;
            self.append_tool_completion(
                session,
                EventPayload::ToolCallCompleted {
                    content: Vec::new(),
                    call_id: call_id.clone(),
                    ok: false,
                    output: err_value.clone(),
                    duration_ms: 0,
                },
            )?;
            self.fire_hook(
                session_id,
                HookPoint::PermissionDenied,
                HookData::PermissionDenied {
                    call_id: call_id.clone(),
                    tool: tool_name.clone(),
                    arguments: invocation.arguments.clone(),
                    reason: reason.clone(),
                },
            )
            .await?;
            return Ok(Observation {
                content: Vec::new(),
                tool: tool_name,
                ok: false,
                raw_output: None,
                output: err_value,
                call_id: Some(call_id),
            });
        }

        // Record the request (with a synthetic ToolCall for the stream).
        session.append(EventPayload::ToolCallRequested {
            call: ToolCall {
                id: call_id.clone(),
                name: tool_name.clone(),
                arguments: invocation.arguments.clone(),
            },
        })?;
        self.metrics.incr(names::TOOL_CALLS, 1);
        let metadata = tool_ui_metadata(&tool_name, &invocation.arguments, None);
        self.emit(RuntimeEvent::ToolStarted {
            name: tool_name.clone(),
            call_id: call_id.clone(),
            arguments: invocation.arguments.clone(),
            tool_kind: metadata.tool_kind,
            file_path: metadata.file_path,
            summary: metadata.summary,
            meta: metadata.meta,
        });

        let start = std::time::Instant::now();
        let execution_context = self
            .execution_context()
            .with_timeout(self.config.tool_timeout);
        let output = self
            .registry
            .invoke_with_context(
                &tool_name,
                invocation.arguments.clone(),
                &self.config.permissions,
                self.config.auto_approve,
                execution_context,
            )
            .await;
        let duration_ms = start.elapsed().as_millis() as u64;

        let observation = match output {
            Ok(out) => {
                let out = self
                    .tool_result_policy(session_id)
                    .apply(&tool_name, &call_id, out)
                    .await;
                if !out.ok {
                    self.metrics.incr(names::TOOL_FAILURES, 1);
                }
                let metadata =
                    tool_ui_metadata(&tool_name, &invocation.arguments, Some(&out.value))
                        .with_client_metadata(out.client_metadata.as_ref());
                self.emit(RuntimeEvent::ToolCompleted {
                    content: out.content.clone(),
                    name: tool_name.clone(),
                    call_id: call_id.clone(),
                    ok: out.ok,
                    output: out.value.clone(),
                    duration_ms,
                    tool_kind: metadata.tool_kind.clone(),
                    file_path: metadata.file_path.clone(),
                    summary: metadata.summary,
                    meta: metadata.meta,
                });

                self.record_file_edit(&tool_name, &invocation.arguments, &out);

                self.append_tool_completion(
                    session,
                    EventPayload::ToolCallCompleted {
                        content: out.content.clone(),
                        call_id: call_id.clone(),
                        ok: out.ok,
                        output: out.value.clone(),
                        duration_ms,
                    },
                )?;
                Observation {
                    content: out.content,
                    tool: tool_name.clone(),
                    ok: out.ok,
                    raw_output: None,
                    output: out.value,
                    call_id: Some(call_id),
                }
            }
            Err(e) => {
                // Tool was denied or failed to run: surface as a failed
                // observation rather than aborting the whole run, so the agent
                // can reflect / choose an alternative.
                self.metrics.incr(names::TOOL_FAILURES, 1);
                let err_value = serde_json::json!({ "error": e.to_string() });
                let metadata =
                    tool_ui_metadata(&tool_name, &invocation.arguments, Some(&err_value));
                self.emit(RuntimeEvent::ToolCompleted {
                    content: Vec::new(),
                    name: tool_name.clone(),
                    call_id: call_id.clone(),
                    ok: false,
                    output: err_value.clone(),
                    duration_ms,
                    tool_kind: metadata.tool_kind,
                    file_path: metadata.file_path,
                    summary: metadata.summary,
                    meta: metadata.meta,
                });
                self.append_tool_completion(
                    session,
                    EventPayload::ToolCallCompleted {
                        content: Vec::new(),
                        call_id: call_id.clone(),
                        ok: false,
                        output: err_value.clone(),
                        duration_ms,
                    },
                )?;
                Observation {
                    content: Vec::new(),
                    tool: tool_name.clone(),
                    ok: false,
                    raw_output: None,
                    output: err_value,
                    call_id: Some(call_id),
                }
            }
        };

        // Success and failure have distinct Claude-compatible hook events.
        self.fire_hook(
            session_id,
            if observation.ok {
                HookPoint::AfterToolUse
            } else {
                HookPoint::PostToolUseFailure
            },
            HookData::after_tool_with_result(
                tool_name,
                invocation.arguments,
                observation.call_id.clone(),
                observation.ok,
                observation.output.clone(),
            ),
        )
        .await?;

        Ok(observation)
    }

    async fn record_permission_denied(
        &self,
        session: &mut Session<'a, C>,
        session_id: deepagent_core::id::SessionId,
        call_id: String,
        tool_name: String,
        arguments: serde_json::Value,
        reason: String,
    ) -> Result<Observation> {
        let value = serde_json::json!({ "error": reason, "error_type": "permission_denied" });
        session.append(EventPayload::ToolCallRequested {
            call: ToolCall {
                id: call_id.clone(),
                name: tool_name.clone(),
                arguments: arguments.clone(),
            },
        })?;
        self.append_tool_completion(
            session,
            EventPayload::ToolCallCompleted {
                content: Vec::new(),
                call_id: call_id.clone(),
                ok: false,
                output: value.clone(),
                duration_ms: 0,
            },
        )?;
        self.fire_hook(
            session_id,
            HookPoint::PermissionDenied,
            HookData::PermissionDenied {
                call_id: call_id.clone(),
                tool: tool_name.clone(),
                arguments: arguments.clone(),
                reason: value["error"].as_str().unwrap_or_default().to_string(),
            },
        )
        .await?;
        Ok(Observation {
            content: Vec::new(),
            tool: tool_name,
            ok: false,
            raw_output: None,
            output: value,
            call_id: Some(call_id),
        })
    }

    /// Run the verification plan after the agent declared completion, applying
    /// reflection + loop detection. Records events and fires the
    /// `VerificationFailed` hook on failure.
    async fn verify_after_completion(
        &self,
        session: &mut Session<'a, C>,
        session_id: deepagent_core::id::SessionId,
        plan: &VerificationPlan,
        engine: &mut ReflectionEngine,
    ) -> Result<VerifyStep> {
        let selected = plan
            .select_steps
            .map(|select| select(&self.changed_file_paths(), &plan.steps));
        let steps = selected.as_deref().unwrap_or(&plan.steps);
        if steps.is_empty() {
            return Ok(VerifyStep::Passed);
        }
        self.emit(RuntimeEvent::VerificationStarted {
            kind: "commands".into(),
        });
        let verifier = Verifier::new(plan.runner.clone());
        let context = self.execution_context();
        let suite = verifier.run_suite(steps);
        tokio::pin!(suite);
        let report = tokio::select! {
            biased;
            _ = context.cancelled() => {
                // The tool pipeline owns the durable action. Let it publish
                // the cancellation before the kernel writes the run terminal.
                if plan.runner.request_cancel() {
                    suite.await?;
                }
                return Ok(VerifyStep::Cancelled);
            }
            result = &mut suite => result?,
        };
        let reflection = engine.reflect(&report);

        if report.passed {
            session.append(EventPayload::Note {
                text: "verification passed".to_string(),
            })?;
            self.emit(RuntimeEvent::Verification {
                passed: true,
                detail: "verification passed".to_string(),
            });
            return Ok(VerifyStep::Passed);
        }

        // Record the failure and fire the VerificationFailed hook.
        self.metrics.incr(names::RETRIES, 1);
        let first = report.first_failure();
        let command = first.map(|f| f.name.clone()).unwrap_or_default();
        let detail = first.map(|f| f.detail.clone()).unwrap_or_default();
        session.append(EventPayload::Note {
            text: format!("verification failed: {}", reflection.diagnosis),
        })?;
        self.emit(RuntimeEvent::Verification {
            passed: false,
            detail: reflection.diagnosis.clone(),
        });
        self.fire_hook(
            session_id,
            HookPoint::VerificationFailed,
            HookData::Verification {
                command,
                detail: detail.clone(),
            },
        )
        .await?;

        match reflection.action {
            NextAction::Retry => {
                // Feed the diagnosis back to the agent as a failed observation.
                Ok(VerifyStep::Retry(Box::new(Observation {
                    content: Vec::new(),
                    tool: "verification".to_string(),
                    ok: false,
                    raw_output: None,
                    output: serde_json::json!({
                        "verification_failed": true,
                        "diagnosis": reflection.diagnosis,
                        "failure_kind": reflection.failure_kind,
                    }),
                    call_id: None,
                })))
            }
            // Proceed should not occur for a failing report, but treat it as
            // "accept"; GiveUp also accepts completion (best effort reached).
            NextAction::Proceed | NextAction::GiveUp => Ok(VerifyStep::GaveUp),
        }
    }

    fn next_continuation(&self, candidate: &str) -> Result<Option<Observation>> {
        if self.is_cancelled() {
            return Ok(None);
        }
        match &self.config.continuation {
            Some(continuation) => continuation.next(candidate),
            None => Ok(None),
        }
    }

    async fn completion_gate(
        &self,
        session_id: deepagent_core::id::SessionId,
        candidate: String,
    ) -> Result<CompletionDecision> {
        let before_response = self
            .fire_hook(
                session_id,
                HookPoint::BeforeResponse,
                HookData::Response {
                    content: candidate.clone(),
                },
            )
            .await?;
        let candidate = match before_response {
            HookOutcome::Continue | HookOutcome::AsyncPending { .. } => candidate,
            HookOutcome::Modify { updated_input, .. } => updated_input
                .get("content")
                .and_then(serde_json::Value::as_str)
                .unwrap_or(&candidate)
                .to_string(),
            HookOutcome::Ask { reason, .. } | HookOutcome::Deny { reason, .. } => {
                self.fire_stop_failure(
                    session_id,
                    &candidate,
                    &reason,
                    StopFailureError::HookRejection {
                        hook_point: CompletionHook::BeforeResponse,
                        message: reason.clone(),
                    },
                )
                .await?;
                return Ok(CompletionDecision::Retry(completion_feedback(reason)));
            }
        };
        match self
            .fire_hook(
                session_id,
                HookPoint::Stop,
                HookData::Response {
                    content: candidate.clone(),
                },
            )
            .await?
        {
            HookOutcome::Continue
            | HookOutcome::AsyncPending { .. }
            | HookOutcome::Modify { .. } => Ok(CompletionDecision::Accept(candidate)),
            HookOutcome::Ask { reason, .. } | HookOutcome::Deny { reason, .. } => {
                self.fire_stop_failure(
                    session_id,
                    &candidate,
                    &reason,
                    StopFailureError::HookRejection {
                        hook_point: CompletionHook::Stop,
                        message: reason.clone(),
                    },
                )
                .await?;
                Ok(CompletionDecision::Retry(completion_feedback(reason)))
            }
        }
    }

    async fn fire_stop_failure(
        &self,
        session_id: deepagent_core::id::SessionId,
        candidate: &str,
        reason: &str,
        error: StopFailureError,
    ) -> Result<()> {
        let content = if reason.is_empty() {
            candidate.to_string()
        } else {
            format!("{candidate}\n\nStop failure reason: {reason}")
        };
        self.fire_hook(
            session_id,
            HookPoint::StopFailure,
            HookData::StopFailure { content, error },
        )
        .await?;
        Ok(())
    }
}

fn completion_feedback(reason: String) -> Observation {
    Observation {
        content: Vec::new(),
        tool: "stop_hook".into(),
        ok: false,
        raw_output: None,
        output: serde_json::json!({
            "completion_blocked": true,
            "reason": reason,
            "recovery_hint": "Address the stop-hook feedback, then produce a corrected final response."
        }),
        call_id: None,
    }
}

fn completion_failure_reason(observation: &Observation) -> String {
    observation
        .output
        .get("reason")
        .and_then(serde_json::Value::as_str)
        .unwrap_or("completion requirements were not satisfied")
        .to_string()
}

fn bounded_hook_output_preview(value: &serde_json::Value, depth: usize) -> serde_json::Value {
    const MAX_STRING_CHARS: usize = 512;
    const MAX_ARRAY_ITEMS: usize = 20;
    const MAX_OBJECT_KEYS: usize = 40;

    if depth == 0 {
        return serde_json::json!({"truncated": true, "reason": "max_depth"});
    }
    match value {
        serde_json::Value::String(text) => {
            let mut chars = text.chars();
            let preview = chars.by_ref().take(MAX_STRING_CHARS).collect::<String>();
            if chars.next().is_some() {
                serde_json::json!({
                    "preview": preview,
                    "truncated": true,
                    "original_chars_at_least": MAX_STRING_CHARS + 1,
                })
            } else {
                serde_json::Value::String(text.clone())
            }
        }
        serde_json::Value::Array(items) => {
            let truncated = items.len() > MAX_ARRAY_ITEMS;
            let values = items
                .iter()
                .take(MAX_ARRAY_ITEMS)
                .map(|item| bounded_hook_output_preview(item, depth - 1))
                .collect::<Vec<_>>();
            if truncated {
                serde_json::json!({
                    "items": values,
                    "truncated": true,
                    "original_len": items.len(),
                })
            } else {
                serde_json::Value::Array(values)
            }
        }
        serde_json::Value::Object(map) => {
            let mut out = serde_json::Map::new();
            for (key, item) in map.iter().take(MAX_OBJECT_KEYS) {
                out.insert(key.clone(), bounded_hook_output_preview(item, depth - 1));
            }
            if map.len() > MAX_OBJECT_KEYS {
                out.insert("truncated".into(), serde_json::Value::Bool(true));
                out.insert("original_key_count".into(), serde_json::json!(map.len()));
            }
            serde_json::Value::Object(out)
        }
        _ => value.clone(),
    }
}

enum CompletionDecision {
    Accept(String),
    Retry(Observation),
}

/// Result of a post-completion verification pass.
enum VerifyStep {
    Cancelled,
    /// Verification passed; accept completion.
    Passed,
    /// Verification failed but the loop should retry; carry the observation to
    /// feed back to the agent. Boxed because an `Observation` is far larger
    /// than the other two variants, which are unit-like.
    Retry(Box<Observation>),
    /// Verification failed and reflection said to stop retrying.
    GaveUp,
}

#[cfg(test)]
#[path = "post_tool_commit_tests.rs"]
mod post_tool_commit_tests;

#[cfg(test)]
#[path = "edited_files_tests.rs"]
mod edited_files_tests;

#[cfg(test)]
#[path = "completion_policy_tests.rs"]
mod completion_policy_tests;

#[cfg(test)]
#[path = "tool_observation_tests.rs"]
mod tool_observation_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::testing::ScriptedAgent;
    use crate::agent::AgentDecision;
    use async_trait::async_trait;
    use deepagent_core::clock::FixedClock;
    use deepagent_hooks::{
        Hook, HookContext, HookData, HookOutcome, HookPoint, HookRegistry, ToolAllowlistHook,
    };
    use deepagent_persistence::{event_store::EventStore, Database};
    use deepagent_tools::permission::{PermissionSet, RiskLevel};
    use deepagent_tools::{Tool, ToolDescriptor, ToolInvocation, ToolOutput};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Arc;

    struct AddTool;
    struct BigTool;

    struct CountingReadTool {
        calls: Arc<std::sync::atomic::AtomicUsize>,
    }

    struct HangingReadTool {
        started: Arc<AtomicBool>,
        completed: Arc<AtomicBool>,
    }

    struct CancelAfterDecision {
        cancel: Arc<AtomicBool>,
    }

    #[async_trait]
    impl Agent for CancelAfterDecision {
        async fn think(&mut self, _step: usize, _last: &[Observation]) -> Result<AgentDecision> {
            self.cancel.store(true, Ordering::Release);
            Ok(AgentDecision::CallTool(
                ToolInvocation::new("read_file", serde_json::json!({"path": "a.txt"}))
                    .with_id("cancelled-call"),
            ))
        }
    }

    #[async_trait]
    impl Tool for AddTool {
        fn descriptor(&self) -> ToolDescriptor {
            ToolDescriptor {
                name: "add".into(),
                description: "adds a and b".into(),
                parameters: serde_json::json!({"type": "object"}),
                risk: RiskLevel::Safe,
                required_permissions: PermissionSet::read_only(),
            }
        }
        async fn invoke(&self, arguments: serde_json::Value) -> Result<ToolOutput> {
            let a = arguments["a"].as_i64().unwrap_or(0);
            let b = arguments["b"].as_i64().unwrap_or(0);
            Ok(ToolOutput::success(serde_json::json!({ "sum": a + b })))
        }
    }

    #[async_trait]
    impl Tool for BigTool {
        fn descriptor(&self) -> ToolDescriptor {
            ToolDescriptor {
                name: "big".into(),
                description: "returns a large payload".into(),
                parameters: serde_json::json!({"type": "object"}),
                risk: RiskLevel::Safe,
                required_permissions: PermissionSet::read_only(),
            }
        }
        async fn invoke(&self, _arguments: serde_json::Value) -> Result<ToolOutput> {
            Ok(ToolOutput::success(serde_json::json!({
                "content": "x".repeat(200)
            })))
        }
    }

    #[async_trait]
    impl Tool for CountingReadTool {
        fn descriptor(&self) -> ToolDescriptor {
            ToolDescriptor {
                name: "counting_read".into(),
                description: "counts read-only invocations".into(),
                parameters: serde_json::json!({
                    "type": "object",
                    "properties": {"path": {"type": "string"}},
                    "required": ["path"]
                }),
                risk: RiskLevel::Safe,
                required_permissions: PermissionSet::read_only(),
            }
        }

        async fn invoke(&self, arguments: serde_json::Value) -> Result<ToolOutput> {
            self.calls.fetch_add(1, Ordering::AcqRel);
            Ok(ToolOutput::success(serde_json::json!({
                "path": arguments["path"],
                "content": "ready"
            })))
        }
    }

    #[async_trait]
    impl Tool for HangingReadTool {
        fn descriptor(&self) -> ToolDescriptor {
            ToolDescriptor {
                name: "hanging_read".into(),
                description: "read-only cancellation probe".into(),
                parameters: serde_json::json!({"type": "object"}),
                risk: RiskLevel::Safe,
                required_permissions: PermissionSet::read_only(),
            }
        }

        async fn invoke(&self, _arguments: serde_json::Value) -> Result<ToolOutput> {
            self.started.store(true, Ordering::Release);
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            self.completed.store(true, Ordering::Release);
            Ok(ToolOutput::success(serde_json::json!({"done": true})))
        }
    }

    struct StreamingReadAgent {
        calls: Arc<std::sync::atomic::AtomicUsize>,
    }

    struct StreamingBatchReadAgent {
        calls: Arc<std::sync::atomic::AtomicUsize>,
    }

    struct NativeResponseItemAgent {
        items: Vec<ResponseOutputItem>,
        final_items: Vec<ResponseOutputItem>,
    }

    struct RawUsageAgent {
        usage: crate::agent::RunUsage,
        raw_usage: Vec<serde_json::Value>,
        injections: Vec<(Vec<String>, u64)>,
    }

    #[async_trait]
    impl Agent for NativeResponseItemAgent {
        async fn think(&mut self, step: usize, _last: &[Observation]) -> Result<AgentDecision> {
            if step == 0 {
                Ok(AgentDecision::CallTool(
                    ToolInvocation::new("counting_read", serde_json::json!({"path": "native.txt"}))
                        .with_id("native-call"),
                ))
            } else {
                self.items = self.final_items.clone();
                Ok(AgentDecision::CompleteItems {
                    message: Message::assistant("done"),
                    items: std::mem::take(&mut self.final_items),
                })
            }
        }

        fn take_pending_response_items(&mut self) -> Vec<ResponseOutputItem> {
            std::mem::take(&mut self.items)
        }
    }

    #[async_trait]
    impl Agent for RawUsageAgent {
        async fn think(&mut self, _step: usize, _last: &[Observation]) -> Result<AgentDecision> {
            Ok(AgentDecision::Complete("done".into()))
        }

        fn cumulative_usage(&self) -> Option<crate::agent::RunUsage> {
            Some(self.usage)
        }

        fn take_pending_raw_usage(&mut self) -> Vec<serde_json::Value> {
            std::mem::take(&mut self.raw_usage)
        }

        fn drain_memory_injections(&mut self) -> Vec<(Vec<String>, u64)> {
            std::mem::take(&mut self.injections)
        }
    }

    #[async_trait]
    impl Agent for StreamingReadAgent {
        async fn think(&mut self, step: usize, _last: &[Observation]) -> Result<AgentDecision> {
            if step == 0 {
                Ok(AgentDecision::CallTool(
                    ToolInvocation::new(
                        "counting_read",
                        serde_json::json!({"path": "fixture.txt"}),
                    )
                    .with_id("stream-call"),
                ))
            } else {
                Ok(AgentDecision::Complete("done".into()))
            }
        }

        async fn think_streaming_cancelled(
            &mut self,
            step: usize,
            last: &[Observation],
            _cancel: Option<Arc<AtomicBool>>,
            tools: Option<&mut dyn ToolAttemptController>,
        ) -> Result<AgentDecision> {
            if step != 0 {
                assert_eq!(last.len(), 1);
                return Ok(AgentDecision::Complete("done".into()));
            }
            let invocation =
                ToolInvocation::new("counting_read", serde_json::json!({"path": "fixture.txt"}))
                    .with_id("stream-call");
            let tools = tools.expect("runtime supplies streaming tool controller");
            tools.begin(1);
            tools.prepare(invocation.clone());
            for _ in 0..100 {
                tokio::task::yield_now().await;
            }
            assert_eq!(
                self.calls.load(Ordering::Acquire),
                0,
                "preparation must not execute even a Safe tool"
            );
            tools.commit(1);
            assert_eq!(self.calls.load(Ordering::Acquire), 0);
            Ok(AgentDecision::CallTool(invocation))
        }
    }

    #[async_trait]
    impl Agent for StreamingBatchReadAgent {
        async fn think(&mut self, _step: usize, _last: &[Observation]) -> Result<AgentDecision> {
            Ok(AgentDecision::Complete("unused".into()))
        }

        async fn think_streaming_cancelled(
            &mut self,
            step: usize,
            last: &[Observation],
            _cancel: Option<Arc<AtomicBool>>,
            tools: Option<&mut dyn ToolAttemptController>,
        ) -> Result<AgentDecision> {
            if step != 0 {
                assert_eq!(last.len(), 2);
                return Ok(AgentDecision::Complete("batch done".into()));
            }
            let invocations = vec![
                ToolInvocation::new("counting_read", serde_json::json!({"path": "one.txt"}))
                    .with_id("stream-one"),
                ToolInvocation::new("counting_read", serde_json::json!({"path": "two.txt"}))
                    .with_id("stream-two"),
            ];
            let tools = tools.expect("runtime supplies streaming tool controller");
            tools.begin(1);
            for invocation in &invocations {
                tools.prepare(invocation.clone());
            }
            for _ in 0..100 {
                tokio::task::yield_now().await;
            }
            assert_eq!(self.calls.load(Ordering::Acquire), 0);
            tools.commit(1);
            assert_eq!(self.calls.load(Ordering::Acquire), 0);
            Ok(AgentDecision::CallTools(invocations))
        }
    }

    fn registry() -> ToolRegistry {
        let mut r = ToolRegistry::new();
        r.register(Arc::new(AddTool)).unwrap();
        r
    }

    fn registry_with_big() -> ToolRegistry {
        let mut r = registry();
        r.register(Arc::new(BigTool)).unwrap();
        r
    }

    #[tokio::test]
    async fn loop_runs_tool_then_completes() {
        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1);
        let mut session = Session::create(&db, &clock, Some("run")).unwrap();
        let task = session.create_task("add numbers").unwrap();

        let mut agent = ScriptedAgent::new([
            AgentDecision::CallTool(ToolInvocation::new(
                "add",
                serde_json::json!({"a": 2, "b": 3}),
            )),
            AgentDecision::Complete("the sum is 5".into()),
        ]);

        let reg = registry();
        let metrics = Metrics::new();
        let engine = RuntimeEngine::new(&reg, metrics.clone(), RuntimeConfig::default());

        let outcome = engine.run(&mut session, task, &mut agent).await.unwrap();
        assert_eq!(outcome, RunOutcome::Completed("the sum is 5".into()));

        // Task ended Completed.
        assert_eq!(
            session.state().task(task).unwrap().state,
            TaskState::Completed
        );
        // The agent saw the tool observation.
        assert_eq!(agent.observations.len(), 1);
        assert_eq!(agent.observations[0].output["sum"], 5);
        // Metrics recorded the call.
        assert_eq!(metrics.get(names::TOOL_CALLS), 1);
        assert_eq!(metrics.get(names::TOOL_FAILURES), 0);
    }

    #[tokio::test]
    async fn preparation_observer_marks_hooks_before_the_first_agent_turn() {
        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1);
        let mut session = Session::create(&db, &clock, Some("observer-run")).unwrap();
        let task = session.create_task("complete task").unwrap();
        let mut agent = ScriptedAgent::new([AgentDecision::Complete("done".into())]);
        let registry = registry();
        let phases = Arc::new(std::sync::Mutex::new(Vec::<&'static str>::new()));
        let observed = phases.clone();
        let engine = RuntimeEngine::new(&registry, Metrics::new(), RuntimeConfig::default())
            .with_preparation_observer(Arc::new(move |phase, _elapsed_ms| {
                observed.lock().unwrap().push(phase);
            }));

        assert_eq!(
            engine.run(&mut session, task, &mut agent).await.unwrap(),
            RunOutcome::Completed("done".into())
        );

        let phases = phases.lock().unwrap();
        let expected = [
            "engine_session_start_hook_dispatched",
            "engine_task_created_hook_dispatched",
            "engine_before_plan_hook_dispatched",
            "engine_first_agent_turn_entered",
        ];
        let mut cursor = 0;
        for phase in phases.iter() {
            if *phase == expected[cursor] {
                cursor += 1;
                if cursor == expected.len() {
                    break;
                }
            }
        }
        assert_eq!(cursor, expected.len(), "observed phases: {phases:?}");
    }

    // --- §2.2 advisory adversarial verification wiring ----------------------

    struct ScriptedVerifier {
        verdicts:
            std::sync::Mutex<std::collections::VecDeque<crate::adversarial::AdversarialVerdict>>,
        calls: Arc<std::sync::atomic::AtomicUsize>,
    }

    #[async_trait]
    impl crate::adversarial::AdversarialVerifier for ScriptedVerifier {
        async fn verify(
            &self,
            _final_answer: &str,
            _changed_files: &[String],
        ) -> crate::adversarial::AdversarialVerdict {
            self.calls.fetch_add(1, Ordering::AcqRel);
            self.verdicts
                .lock()
                .unwrap()
                .pop_front()
                .unwrap_or(crate::adversarial::AdversarialVerdict::Accepted)
        }
    }

    fn scripted_verifier(
        verdicts: impl IntoIterator<Item = crate::adversarial::AdversarialVerdict>,
        calls: Arc<std::sync::atomic::AtomicUsize>,
    ) -> Arc<ScriptedVerifier> {
        Arc::new(ScriptedVerifier {
            verdicts: std::sync::Mutex::new(verdicts.into_iter().collect()),
            calls,
        })
    }

    #[tokio::test]
    async fn adversarial_refute_feeds_gaps_back_then_accepts_within_budget() {
        use crate::adversarial::AdversarialVerdict;
        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1);
        let mut session = Session::create(&db, &clock, Some("run")).unwrap();
        let task = session.create_task("do the work").unwrap();

        // First completion refuted → re-entry; second completion accepted
        // (budget=1: the panel is not consulted again, it passes through).
        let mut agent = ScriptedAgent::new([
            AgentDecision::CompleteMessage(Message::assistant("done v1")),
            AgentDecision::CompleteMessage(Message::assistant("done v2")),
        ]);
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let verifier = scripted_verifier(
            [AdversarialVerdict::Refuted {
                gaps: vec!["skeptic 0: tests look mocked out".to_string()],
            }],
            calls.clone(),
        );
        let reg = registry();
        // Default config: no checkpoint → run_mutated_files() == true.
        let engine = RuntimeEngine::new(&reg, Metrics::new(), RuntimeConfig::default())
            .with_adversarial_verifier(verifier);
        let outcome = engine.run(&mut session, task, &mut agent).await.unwrap();
        assert_eq!(outcome, RunOutcome::Completed("done v2".into()));
        // Panel consulted exactly once (budget=1); the agent saw the advisory.
        assert_eq!(calls.load(Ordering::Acquire), 1);
        let saw_advisory = agent.observations.iter().any(|o| {
            o.tool == "adversarial_verification"
                && o.output["advisory"] == true
                && o.output["gaps"][0]
                    .as_str()
                    .is_some_and(|g| g.contains("mocked out"))
        });
        assert!(
            saw_advisory,
            "agent must receive the advisory gaps observation"
        );
    }

    #[tokio::test]
    async fn adversarial_accept_completes_without_reentry() {
        use crate::adversarial::AdversarialVerdict;
        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1);
        let mut session = Session::create(&db, &clock, Some("run")).unwrap();
        let task = session.create_task("do the work").unwrap();
        let mut agent =
            ScriptedAgent::new([AgentDecision::CompleteMessage(Message::assistant("done"))]);
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let verifier = scripted_verifier([AdversarialVerdict::Accepted], calls.clone());
        let reg = registry();
        let engine = RuntimeEngine::new(&reg, Metrics::new(), RuntimeConfig::default())
            .with_adversarial_verifier(verifier);
        let outcome = engine.run(&mut session, task, &mut agent).await.unwrap();
        assert_eq!(outcome, RunOutcome::Completed("done".into()));
        assert_eq!(calls.load(Ordering::Acquire), 1);
        // No advisory observation was fed back.
        assert!(agent
            .observations
            .iter()
            .all(|o| o.tool != "adversarial_verification"));
    }

    #[tokio::test]
    async fn explicit_run_constraint_skips_host_commands_and_adversarial_calls() {
        use deepagent_verification::{Command, CommandOutput, VerificationStep};
        struct CountRunner(Arc<std::sync::atomic::AtomicUsize>);
        #[async_trait]
        impl CommandRunner for CountRunner {
            async fn run(&self, _: &Command) -> Result<CommandOutput> {
                self.0.fetch_add(1, Ordering::AcqRel);
                Ok(CommandOutput {
                    exit_code: Some(0),
                    stdout: String::new(),
                    stderr: String::new(),
                })
            }
        }
        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1);
        let mut session = Session::create(&db, &clock, None).unwrap();
        let task = session
            .create_task("deliver without automatic checks")
            .unwrap();
        let command_calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let model_calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let plan = VerificationPlan::new(
            vec![VerificationStep::build(Command::parse("cargo check"))],
            Arc::new(CountRunner(command_calls.clone())),
        );
        let verifier = scripted_verifier(
            [crate::adversarial::AdversarialVerdict::Accepted],
            model_calls.clone(),
        );
        let config = RuntimeConfig {
            verification_disabled: Some(Arc::new(AtomicBool::new(true))),
            ..Default::default()
        };
        let reg = registry();
        let engine = RuntimeEngine::new(&reg, Metrics::new(), config)
            .with_verification(&plan)
            .with_adversarial_verifier(verifier);
        let mut agent = ScriptedAgent::new([AgentDecision::CompleteMessage(Message::assistant(
            "delivered",
        ))]);
        assert_eq!(
            engine.run(&mut session, task, &mut agent).await.unwrap(),
            RunOutcome::Completed("delivered".into())
        );
        assert_eq!(command_calls.load(Ordering::Acquire), 0);
        assert_eq!(model_calls.load(Ordering::Acquire), 0);
    }

    #[tokio::test]
    async fn adversarial_cap_prevents_infinite_reentry() {
        use crate::adversarial::AdversarialVerdict;
        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1);
        let mut session = Session::create(&db, &clock, Some("run")).unwrap();
        let task = session.create_task("do the work").unwrap();
        // Panel ALWAYS refutes; run must still terminate at budget=1.
        let mut agent = ScriptedAgent::new([
            AgentDecision::CompleteMessage(Message::assistant("v1")),
            AgentDecision::CompleteMessage(Message::assistant("v2")),
        ]);
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let verifier = scripted_verifier(
            [
                AdversarialVerdict::Refuted {
                    gaps: vec!["skeptic 0: unmet".to_string()],
                },
                AdversarialVerdict::Refuted {
                    gaps: vec!["skeptic 0: still unmet".to_string()],
                },
            ],
            calls.clone(),
        );
        let reg = registry();
        let engine = RuntimeEngine::new(&reg, Metrics::new(), RuntimeConfig::default())
            .with_adversarial_verifier(verifier);
        let outcome = engine.run(&mut session, task, &mut agent).await.unwrap();
        // Second completion accepted despite a refuting panel (budget spent).
        assert_eq!(outcome, RunOutcome::Completed("v2".into()));
        // Panel consulted exactly once (cap short-circuits the second check).
        assert_eq!(calls.load(Ordering::Acquire), 1);
    }

    #[tokio::test]
    async fn committed_streaming_read_executes_after_acceptance_only_once() {
        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1);
        let mut session = Session::create(&db, &clock, Some("streaming read")).unwrap();
        let task = session.create_task("read fixture").unwrap();
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut registry = ToolRegistry::new();
        registry
            .register(Arc::new(CountingReadTool {
                calls: calls.clone(),
            }))
            .unwrap();
        let mut agent = StreamingReadAgent {
            calls: calls.clone(),
        };
        let (sink, mut events) = crate::events::ChannelSink::new();
        let engine = RuntimeEngine::new(&registry, Metrics::new(), RuntimeConfig::default())
            .with_events(Arc::new(sink));

        let outcome = engine.run(&mut session, task, &mut agent).await.unwrap();

        assert_eq!(outcome, RunOutcome::Completed("done".into()));
        assert_eq!(calls.load(Ordering::Acquire), 1);
        let completed = std::iter::from_fn(|| events.try_recv().ok())
            .filter(|event| matches!(event, RuntimeEvent::ToolCompleted { .. }))
            .count();
        assert_eq!(
            completed, 1,
            "commit must publish exactly one paired result"
        );
    }

    #[tokio::test]
    async fn responses_dual_completion_keeps_tool_execution_and_gates_consistent() {
        use crate::model_agent::ModelAgent;
        use deepagent_models::transport::{EventSink, HttpTransport, TransportRequest};
        use deepagent_models::{ModelClient, ModelConfig, ToolSchema};

        struct SemanticTransport {
            requests: Arc<std::sync::Mutex<Vec<serde_json::Value>>>,
            calls: Arc<std::sync::atomic::AtomicUsize>,
            conflict: bool,
        }

        #[async_trait]
        impl HttpTransport for SemanticTransport {
            fn sdk_runtime(&self) -> Result<deepagent_models::sdk::SdkRuntime> {
                use futures::StreamExt;
                let captured = self.requests.clone();
                let calls = self.calls.clone();
                let conflict = self.conflict;
                crate::test_sdk::routed_response(
                    move |request| {
                        let index = {
                            let mut requests = captured.lock().unwrap();
                            requests.push(crate::test_sdk::body(request));
                            requests.len() - 1
                        };
                        let mut events = Vec::new();
                        let mut output = Vec::new();
                        if index == 0 {
                            let arguments = r#"{"path":"fixture.txt"}"#;
                            let item = serde_json::json!({"type":"function_call",
                                "id":"stream-item","call_id":"stream-call",
                                "name":"counting_read","arguments":arguments});
                            let mut added = item.clone();
                            added["arguments"] = "".into();
                            let mut completed = item;
                            if conflict {
                                completed["arguments"] =
                                    serde_json::json!(r#"{"path":"changed.txt"}"#);
                            }
                            output.push(completed.clone());
                            events.extend([
                                serde_json::json!({"type":"response.output_item.added","item":added}).to_string(),
                                serde_json::json!({"type":"response.function_call_arguments.delta","item_id":"stream-item","delta":arguments}).to_string(),
                                serde_json::json!({"type":"response.function_call_arguments.done","item_id":"stream-item","arguments":arguments}).to_string(),
                                serde_json::json!({"type":"response.output_item.done","item":completed}).to_string(),
                            ]);
                        } else {
                            assert_eq!(index, 1, "only one tool round and one final response");
                            events.push(serde_json::json!({"type":"response.output_text.delta","delta":"done"}).to_string());
                        }
                        events.push(
                            serde_json::json!({"type":"response.completed","response":{
                            "id":"fixture-response","object":"response","created_at":1,
                            "model":"deepseek-flash","output":output,"status":"completed"}})
                            .to_string(),
                        );
                        let calls = calls.clone();
                        let body = reqwest_sdk::Body::wrap_stream(
                            futures::stream::iter(crate::test_sequence::numbered(events)).then(
                                move |event| {
                                    let calls = calls.clone();
                                    async move {
                                        tokio::task::yield_now().await;
                                        if index == 0 {
                                            assert_eq!(calls.load(Ordering::Acquire), 0,
                                            "no tool before the matching terminal reaches the SDK");
                                        }
                                        Ok::<_, std::io::Error>(format!("data: {event}\n\n"))
                                    }
                                },
                            ),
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
                panic!("semantic fixture must use SDK HTTP")
            }
        }

        for (label, deny_hook, permissions, expected_calls, conflict) in [
            ("eligible", false, PermissionSet::read_only(), 1, false),
            ("hook-denied", true, PermissionSet::read_only(), 0, false),
            ("permission-denied", false, PermissionSet::empty(), 0, false),
            (
                "conflict-no-hooks",
                false,
                PermissionSet::read_only(),
                0,
                true,
            ),
            (
                "conflict-with-hooks",
                true,
                PermissionSet::read_only(),
                0,
                true,
            ),
        ] {
            let db = Database::open_in_memory().unwrap();
            let clock = FixedClock::new(1);
            let mut session = Session::create(&db, &clock, Some(label)).unwrap();
            let session_id = session.id();
            let task = session.create_task("read fixture").unwrap();
            let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let mut registry = ToolRegistry::new();
            registry
                .register(Arc::new(CountingReadTool {
                    calls: calls.clone(),
                }))
                .unwrap();
            let transport = Arc::new(SemanticTransport {
                requests: Arc::new(std::sync::Mutex::new(Vec::new())),
                calls: calls.clone(),
                conflict,
            });
            let mut agent = ModelAgent::new(
                Arc::new(ModelClient::new(
                    transport.clone(),
                    ModelConfig::deepseek("offline-placeholder"),
                )),
                "deepseek-flash",
                "system",
                "read fixture",
                vec![ToolSchema::function(
                    "counting_read",
                    "offline read counter",
                    registry
                        .get("counting_read")
                        .unwrap()
                        .descriptor
                        .parameters
                        .clone(),
                )],
            );
            let mut hooks = HookRegistry::new();
            hooks.register(
                HookPoint::BeforeToolUse,
                Arc::new(ToolAllowlistHook::new(["other_tool".to_string()])),
            );
            let mut engine = RuntimeEngine::new(
                &registry,
                Metrics::new(),
                RuntimeConfig {
                    permissions,
                    auto_approve: true,
                    ..RuntimeConfig::default()
                },
            );
            if deny_hook {
                engine = engine.with_hooks(&hooks);
            }
            let result = engine.run(&mut session, task, &mut agent).await;
            if conflict {
                assert!(
                    matches!(result, Err(deepagent_core::error::CoreError::Provider {
                    code: Some(ref code), ..
                    }) if code == "response_item_identity_conflict"),
                    "{result:?}"
                );
                assert_eq!(calls.load(Ordering::Acquire), 0, "{label}");
                let history = EventStore::new(&db).load_session(session_id).unwrap();
                assert!(!history.iter().any(|event| matches!(
                    event.payload,
                    EventPayload::ToolCallRequested { .. }
                        | EventPayload::ToolCallCompleted { .. }
                        | EventPayload::ResponseItemAppended { .. }
                )));
                assert_eq!(transport.requests.lock().unwrap().len(), 1);
                continue;
            }
            let outcome = result.unwrap();
            assert_eq!(outcome, RunOutcome::Completed("done".into()));
            assert_eq!(calls.load(Ordering::Acquire), expected_calls, "{label}");
            let events = EventStore::new(&db).load_session(session_id).unwrap();
            let results = events
                .iter()
                .filter_map(|event| match &event.payload {
                    EventPayload::ToolCallCompleted { call_id, ok, .. }
                        if call_id == "stream-call" =>
                    {
                        Some(*ok)
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            assert_eq!(results, vec![expected_calls == 1], "{label}");
            let requests = transport.requests.lock().unwrap();
            assert_eq!(requests.len(), 2);
            let items = requests[1]["input"].as_array().unwrap();
            for kind in ["function_call", "function_call_output"] {
                assert_eq!(
                    items
                        .iter()
                        .filter(|item| item["type"] == kind && item["call_id"] == "stream-call")
                        .count(),
                    1,
                    "{label}: {kind}"
                );
            }
            eprintln!("dual-completion result: case={label} calls={expected_calls} paired_results={} requests={}", results.len(), requests.len());
        }
    }

    #[tokio::test]
    async fn native_response_items_suppress_synthetic_assistant_projection() {
        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1);
        let mut session = Session::create(&db, &clock, Some("native items")).unwrap();
        let task = session.create_task("read fixture").unwrap();
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut registry = ToolRegistry::new();
        registry
            .register(Arc::new(CountingReadTool {
                calls: calls.clone(),
            }))
            .unwrap();
        let mut agent = NativeResponseItemAgent {
            items: vec![
                ResponseOutputItem::Reasoning {
                    id: Some("rs_1".into()),
                    content: "checking".into(),
                    signature: None,
                    responses_replay: None,
                },
                ResponseOutputItem::FunctionCall {
                    call_id: "native-call".into(),
                    name: "counting_read".into(),
                    arguments: r#"{"path":"native.txt"}"#.into(),
                },
            ],
            final_items: vec![
                ResponseOutputItem::Reasoning {
                    id: Some("rs_final".into()),
                    content: "final check".into(),
                    signature: None,
                    responses_replay: None,
                },
                ResponseOutputItem::Message {
                    role: "assistant".into(),
                    content: "done".into(),
                },
            ],
        };
        let engine = RuntimeEngine::new(&registry, Metrics::new(), RuntimeConfig::default());

        let outcome = engine.run(&mut session, task, &mut agent).await.unwrap();

        assert_eq!(outcome, RunOutcome::Completed("done".into()));
        let response_items: Vec<_> = EventStore::new(&db)
            .load_session(session.id())
            .unwrap()
            .into_iter()
            .filter_map(|event| match event.payload {
                EventPayload::ResponseItemAppended { item, .. } => Some(item),
                _ => None,
            })
            .collect();
        assert_eq!(
            response_items
                .iter()
                .filter(|item| matches!(
                    item,
                    ResponseOutputItem::FunctionCall { call_id, .. } if call_id == "native-call"
                ))
                .count(),
            1,
            "provider function_call must not be duplicated by ToolCallRequested projection"
        );
        assert!(response_items.iter().any(|item| matches!(
            item,
            ResponseOutputItem::FunctionCallOutput { call_id, .. } if call_id == "native-call"
        )));
        assert_eq!(
            response_items
                .iter()
                .filter(|item| matches!(
                    item,
                    ResponseOutputItem::Reasoning { id: Some(id), .. } if id == "rs_final"
                ))
                .count(),
            1,
            "final reasoning must be persisted once even when both agent channels expose it"
        );
        assert_eq!(
            response_items
                .iter()
                .filter(|item| matches!(
                    item,
                    ResponseOutputItem::Message { role, content }
                        if role == "assistant" && content == "done"
                ))
                .count(),
            1,
            "final assistant response must be persisted once"
        );
    }

    #[tokio::test]
    async fn usage_recorded_persists_raw_responses_usage() {
        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1);
        let mut session = Session::create(&db, &clock, Some("usage")).unwrap();
        let task = session.create_task("finish").unwrap();
        let mut agent = RawUsageAgent {
            usage: crate::agent::RunUsage::from(deepagent_models::Usage {
                prompt_tokens: 4,
                completion_tokens: 5,
                reasoning_tokens: 3,
                total_tokens: 9,
                prompt_cache_hit_tokens: 2,
                prompt_cache_miss_tokens: 0,
            }),
            raw_usage: vec![serde_json::json!({
                "input_tokens": 4,
                "input_tokens_details": {"cached_tokens": 2},
                "output_tokens": 5,
                "output_tokens_details": {"reasoning_tokens": 3},
                "total_tokens": 9
            })],
            injections: Vec::new(),
        };
        let registry = registry();
        let engine = RuntimeEngine::new(&registry, Metrics::new(), RuntimeConfig::default());

        engine.run(&mut session, task, &mut agent).await.unwrap();

        let usage = EventStore::new(&db)
            .load_session(session.id())
            .unwrap()
            .into_iter()
            .find_map(|event| match event.payload {
                EventPayload::UsageRecorded {
                    raw_responses_usage,
                    ..
                } => raw_responses_usage,
                _ => None,
            })
            .expect("raw usage persisted");
        assert_eq!(usage[0]["input_tokens"], 4);
        assert_eq!(usage[0]["output_tokens_details"]["reasoning_tokens"], 3);
    }

    #[tokio::test]
    async fn memory_injections_persist_as_replayable_deltas() {
        // Scenario: a run surfaced two memory entries in the background. The
        // loop must record that as a durable MemoriesInjected delta so the next
        // run of the same session can rebuild the already-surfaced set from the
        // event stream instead of re-injecting them.
        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1);
        let mut session = Session::create(&db, &clock, Some("memory")).unwrap();
        let task = session.create_task("finish").unwrap();
        let mut agent = RawUsageAgent {
            usage: crate::agent::RunUsage::from(deepagent_models::Usage {
                prompt_tokens: 1,
                completion_tokens: 1,
                reasoning_tokens: 0,
                total_tokens: 2,
                prompt_cache_hit_tokens: 0,
                prompt_cache_miss_tokens: 0,
            }),
            raw_usage: Vec::new(),
            injections: vec![(
                vec![
                    "project:build-fix".to_string(),
                    "global:cargo-j1".to_string(),
                ],
                42,
            )],
        };
        let registry = registry();
        let engine = RuntimeEngine::new(&registry, Metrics::new(), RuntimeConfig::default());

        engine.run(&mut session, task, &mut agent).await.unwrap();

        let events = EventStore::new(&db).load_session(session.id()).unwrap();
        let injected: Vec<(Vec<String>, usize, u64, String)> = events
            .iter()
            .filter_map(|event| match &event.payload {
                EventPayload::MemoriesInjected {
                    ids,
                    count,
                    latency_ms,
                    trigger,
                } => Some((ids.clone(), *count, *latency_ms, trigger.clone())),
                _ => None,
            })
            .collect();
        assert_eq!(injected.len(), 1, "one durable injection");
        assert_eq!(
            injected[0].0,
            vec![
                "project:build-fix".to_string(),
                "global:cargo-j1".to_string()
            ]
        );
        assert_eq!(injected[0].1, 2);
        assert_eq!(injected[0].2, 42);
        assert_eq!(injected[0].3, "prefetch");
        // Draining left the agent clean: nothing to persist twice.
        assert!(agent.drain_memory_injections().is_empty());
    }

    #[tokio::test]
    async fn h259_prepared_cache_cannot_replace_a_committed_call_or_batch() {
        struct ConflictingAgent {
            first: bool,
            batch: bool,
            conflict: bool,
        }
        struct IdentityGate(Arc<std::sync::Mutex<Vec<ApprovalRequest>>>);
        #[async_trait]
        impl ApprovalGate for IdentityGate {
            async fn request(&self, request: ApprovalRequest) -> ApprovalDecision {
                self.0.lock().unwrap().push(request);
                ApprovalDecision::Allow
            }
        }
        #[async_trait]
        impl Agent for ConflictingAgent {
            async fn think(
                &mut self,
                _step: usize,
                _last: &[Observation],
            ) -> Result<AgentDecision> {
                Ok(AgentDecision::Complete("done".into()))
            }
            async fn think_streaming_cancelled(
                &mut self,
                step: usize,
                last: &[Observation],
                _cancel: Option<Arc<AtomicBool>>,
                tools: Option<&mut dyn ToolAttemptController>,
            ) -> Result<AgentDecision> {
                if !self.first {
                    return self.think(step, last).await;
                }
                self.first = false;
                let tools = tools.unwrap();
                tools.begin(1);
                tools.prepare(
                    ToolInvocation::new("add", serde_json::json!({"a":1})).with_id("call"),
                );
                tools.commit(1);
                let final_call = ToolInvocation::new(
                    "add",
                    serde_json::json!({"a":if self.conflict {2} else {1}}),
                )
                .with_id("call");
                Ok(if self.batch {
                    AgentDecision::CallTools(vec![
                        ToolInvocation::new("add", serde_json::json!({"a":3})).with_id("sibling"),
                        final_call,
                    ])
                } else {
                    AgentDecision::CallTool(final_call)
                })
            }
        }
        for (batch, conflict) in [(false, false), (false, true), (true, false), (true, true)] {
            let db = Database::open_in_memory().unwrap();
            let clock = FixedClock::new(1);
            let mut session = Session::create(&db, &clock, Some("identity")).unwrap();
            let task = session.create_task("do not replace call identity").unwrap();
            let registry = registry();
            let mut hooks = HookRegistry::new();
            hooks.register(HookPoint::BeforeToolUse, Arc::new(AskHook));
            let approvals = Arc::new(std::sync::Mutex::new(Vec::new()));
            let engine = RuntimeEngine::new(&registry, Metrics::new(), RuntimeConfig::default())
                .with_hooks(&hooks)
                .with_approvals(Arc::new(IdentityGate(approvals.clone())));
            let mut agent = ConflictingAgent {
                first: true,
                batch,
                conflict,
            };
            let result = engine.run(&mut session, task, &mut agent).await;
            let events = EventStore::new(&db).load_session(session.id()).unwrap();
            if conflict {
                let error = result
                    .expect_err("a stale prepared call must not overwrite the final decision");
                assert!(
                    matches!(error, deepagent_core::error::CoreError::Provider {code: Some(ref code), ..}
                    if code == "tool_call_identity_conflict")
                );
                assert!(approvals.lock().unwrap().is_empty());
                assert!(!events.iter().any(|event| matches!(
                    event.payload,
                    EventPayload::ToolCallRequested { .. } | EventPayload::ToolCallCompleted { .. }
                )));
            } else {
                assert_eq!(result.unwrap(), RunOutcome::Completed("done".into()));
                let approved = approvals.lock().unwrap();
                let calls: Vec<_> = events
                    .iter()
                    .filter_map(|event| match &event.payload {
                        EventPayload::ToolCallRequested { call, .. } => Some(call),
                        _ => None,
                    })
                    .collect();
                assert_eq!(calls.len(), if batch { 2 } else { 1 });
                assert_eq!(approved.len(), calls.len());
                for (request, call) in approved.iter().zip(calls) {
                    assert_eq!(request.call_id, call.id);
                    assert_eq!(request.tool, call.name);
                    assert_eq!(request.arguments, call.arguments);
                }
            }
        }
    }

    #[test]
    fn h259_cache_binds_original_input_and_deduplicates_preparation() {
        let registry = registry();
        let mut attempt = StreamingToolAttempt::new(&registry);
        let call = ToolInvocation::new("add", serde_json::json!({"a":1})).with_id("call");
        attempt.begin(1);
        attempt.prepare(call.clone());
        attempt.prepare(call.clone());
        attempt.commit(1);
        assert_eq!(attempt.prepared.len(), 1);
        assert_eq!(
            attempt
                .normalize_decision(AgentDecision::CallTool(call.clone()))
                .unwrap(),
            AgentDecision::CallTool(call.clone())
        );
        for changed in [
            ToolInvocation::new("other", call.arguments.clone()).with_id("call"),
            ToolInvocation::new("add", serde_json::json!({"a":"invalid"})).with_id("call"),
            ToolInvocation::new("add", call.arguments.clone()).with_id("different-id"),
        ] {
            assert!(attempt
                .normalize_decision(AgentDecision::CallTool(changed))
                .is_err());
        }
        assert!(attempt
            .normalize_decision(AgentDecision::Complete("done".into()))
            .is_err());
        attempt.prepare(ToolInvocation::new("add", serde_json::json!({"a":2})).with_id("call"));
        assert!(attempt
            .normalize_decision(AgentDecision::CallTool(call.clone()))
            .is_err());
        attempt.abort(1, "conflicting identity");
        attempt.begin(2);
        attempt.prepare(call.clone());
        attempt.commit(2);
        assert!(attempt
            .normalize_decision(AgentDecision::CallTool(call))
            .is_ok());
    }

    #[tokio::test]
    async fn aborted_model_attempt_never_starts_a_native_read() {
        let started = Arc::new(AtomicBool::new(false));
        let completed = Arc::new(AtomicBool::new(false));
        let mut registry = ToolRegistry::new();
        registry
            .register(Arc::new(HangingReadTool {
                started: started.clone(),
                completed: completed.clone(),
            }))
            .unwrap();
        let mut attempt = StreamingToolAttempt::new(&registry);

        attempt.begin(1);
        attempt.prepare(
            ToolInvocation::new("hanging_read", serde_json::json!({})).with_id("stale-call"),
        );
        for _ in 0..100 {
            tokio::task::yield_now().await;
        }
        assert!(!started.load(Ordering::Acquire));

        attempt.abort(1, "provider stream failed");
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        assert!(!completed.load(Ordering::Acquire));
        assert!(attempt.prepared.is_empty());
        assert_eq!(attempt.committed_attempt, None);
    }

    #[tokio::test]
    #[ignore = "audit: parallel tool dispatch must enforce the same deadline as serial dispatch"]
    async fn audit_parallel_tools_preserve_serial_deadline_and_cancellation() {
        struct GatedRead {
            started: Arc<std::sync::atomic::AtomicUsize>,
            release: Arc<AtomicBool>,
        }

        #[async_trait]
        impl Tool for GatedRead {
            fn descriptor(&self) -> ToolDescriptor {
                ToolDescriptor {
                    name: "audit_pending_read".into(),
                    description: "offline read-only deadline probe".into(),
                    parameters: serde_json::json!({"type": "object"}),
                    risk: RiskLevel::Safe,
                    required_permissions: PermissionSet::read_only(),
                }
            }

            async fn invoke(&self, _arguments: serde_json::Value) -> Result<ToolOutput> {
                self.started.fetch_add(1, Ordering::AcqRel);
                while !self.release.load(Ordering::Acquire) {
                    tokio::time::sleep(std::time::Duration::from_millis(5)).await;
                }
                Ok(ToolOutput::success(serde_json::json!({"released": true})))
            }
        }

        let mut observations = Vec::new();
        for count in [1, 2] {
            let db = Database::open_in_memory().unwrap();
            let clock = FixedClock::new(1);
            let mut session = Session::create(&db, &clock, Some("audit deadline")).unwrap();
            let session_id = session.id();
            let task = session.create_task("read without side effects").unwrap();
            let started = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let release = Arc::new(AtomicBool::new(false));
            let cancel = Arc::new(AtomicBool::new(false));
            let mut registry = ToolRegistry::new();
            registry
                .register(Arc::new(GatedRead {
                    started: started.clone(),
                    release: release.clone(),
                }))
                .unwrap();
            let calls = (0..count)
                .map(|index| {
                    ToolInvocation::new("audit_pending_read", serde_json::json!({}))
                        .with_id(format!("audit-call-{index}"))
                })
                .collect();
            let mut agent = ScriptedAgent::new([
                AgentDecision::CallTools(calls),
                AgentDecision::Complete("done".into()),
            ]);
            let engine = RuntimeEngine::new(
                &registry,
                Metrics::new(),
                RuntimeConfig {
                    tool_timeout: std::time::Duration::from_millis(80),
                    ..RuntimeConfig::default()
                },
            )
            .with_cancel(cancel.clone());
            let run = engine.run(&mut session, task, &mut agent);
            tokio::pin!(run);
            let deadline_result =
                tokio::time::timeout(std::time::Duration::from_millis(400), run.as_mut()).await;
            let finished_by_deadline = deadline_result.is_ok();
            let mut stopped_after_cancel = finished_by_deadline;
            if let Ok(result) = deadline_result {
                result.unwrap();
            } else {
                cancel.store(true, Ordering::Release);
                let cancelled_result =
                    tokio::time::timeout(std::time::Duration::from_millis(200), run.as_mut()).await;
                stopped_after_cancel = cancelled_result.is_ok();
                if let Ok(result) = cancelled_result {
                    result.unwrap();
                } else {
                    release.store(true, Ordering::Release);
                    tokio::time::timeout(std::time::Duration::from_secs(1), run.as_mut())
                        .await
                        .expect("release must drain the probe")
                        .unwrap();
                }
            }
            let events = EventStore::new(&db).load_session(session_id).unwrap();
            let budget_errors = events
                .iter()
                .filter(|event| {
                    matches!(&event.payload,
                        EventPayload::ToolCallCompleted { ok: false, output, .. }
                            if output.to_string().contains("exceeded its 80 ms budget"))
                })
                .count();
            eprintln!(
                "count={count} started={} finished_by_deadline={finished_by_deadline} stopped_after_cancel={stopped_after_cancel} budget_errors={budget_errors}",
                started.load(Ordering::Acquire)
            );
            observations.push((finished_by_deadline, stopped_after_cancel, budget_errors));
        }
        assert_eq!(observations[0], (true, true, 1), "single-call control");
        assert!(
            observations[1].0 && observations[1].2 == 2,
            "parallel dispatch must preserve the tool deadline and paired timeout results"
        );
    }

    #[tokio::test]
    async fn cancellation_before_tool_dispatch_persists_a_paired_result() {
        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1);
        let mut session = Session::create(&db, &clock, Some("cancelled dispatch")).unwrap();
        let task = session.create_task("read fixture").unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let mut agent = CancelAfterDecision {
            cancel: cancel.clone(),
        };
        let registry = registry();
        let engine = RuntimeEngine::new(&registry, Metrics::new(), RuntimeConfig::default())
            .with_cancel(cancel);

        assert_eq!(
            engine.run(&mut session, task, &mut agent).await.unwrap(),
            RunOutcome::Cancelled
        );
        let events = EventStore::new(&db).load_session(session.id()).unwrap();
        let requested = events.iter().any(|event| {
            matches!(
                &event.payload,
                EventPayload::ToolCallRequested { call } if call.id == "cancelled-call"
            )
        });
        let completed = events.iter().any(|event| {
            matches!(
                &event.payload,
                EventPayload::ToolCallCompleted { call_id, ok: false, output, .. }
                    if call_id == "cancelled-call"
                        && output.get("cancelled").and_then(serde_json::Value::as_bool) == Some(true)
            )
        });
        assert!(
            requested,
            "the interrupted tool call must remain in the log"
        );
        assert!(
            completed,
            "the interrupted tool call must have a paired result"
        );
    }

    #[tokio::test]
    async fn committed_streaming_batch_dispatches_each_read_once_after_acceptance() {
        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1);
        let mut session = Session::create(&db, &clock, Some("streaming batch")).unwrap();
        let task = session.create_task("read two fixtures").unwrap();
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut registry = ToolRegistry::new();
        registry
            .register(Arc::new(CountingReadTool {
                calls: calls.clone(),
            }))
            .unwrap();
        let mut agent = StreamingBatchReadAgent {
            calls: calls.clone(),
        };
        let (sink, mut events) = crate::events::ChannelSink::new();
        let engine = RuntimeEngine::new(&registry, Metrics::new(), RuntimeConfig::default())
            .with_events(Arc::new(sink));

        let outcome = engine.run(&mut session, task, &mut agent).await.unwrap();

        assert_eq!(outcome, RunOutcome::Completed("batch done".into()));
        assert_eq!(calls.load(Ordering::Acquire), 2);
        let completed = std::iter::from_fn(|| events.try_recv().ok())
            .filter(|event| matches!(event, RuntimeEvent::ToolCompleted { .. }))
            .count();
        assert_eq!(completed, 2);
    }

    #[tokio::test]
    async fn complete_message_persists_final_reasoning() {
        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1);
        let mut session = Session::create(&db, &clock, Some("run")).unwrap();
        let session_id = session.id();
        let task = session.create_task("explain screenshot").unwrap();
        let final_message =
            Message::assistant("final answer").with_reasoning("reasoning visible after refresh");
        let mut agent = ScriptedAgent::new([AgentDecision::CompleteMessage(final_message)]);

        let reg = registry();
        let engine = RuntimeEngine::new(&reg, Metrics::new(), RuntimeConfig::default());
        let outcome = engine.run(&mut session, task, &mut agent).await.unwrap();
        assert_eq!(outcome, RunOutcome::Completed("final answer".into()));

        let events = deepagent_persistence::event_store::EventStore::new(&db)
            .load_session(session_id)
            .unwrap();
        let assistant = events
            .iter()
            .find_map(|ev| match &ev.payload {
                EventPayload::MessageAppended { message }
                    if message.role == deepagent_core::message::Role::Assistant =>
                {
                    Some(message)
                }
                _ => None,
            })
            .expect("assistant message event");
        assert_eq!(
            assistant.reasoning_content.as_deref(),
            Some("reasoning visible after refresh")
        );
    }

    struct WaitingAgent {
        entered: Arc<tokio::sync::Notify>,
    }

    #[async_trait]
    impl Agent for WaitingAgent {
        async fn think(&mut self, _step: usize, _last: &[Observation]) -> Result<AgentDecision> {
            std::future::pending().await
        }

        async fn think_cancelled(
            &mut self,
            _step: usize,
            _last: &[Observation],
            cancel: Option<Arc<AtomicBool>>,
        ) -> Result<AgentDecision> {
            self.entered.notify_waiters();
            loop {
                if cancel
                    .as_ref()
                    .map(|flag| flag.load(Ordering::Relaxed))
                    .unwrap_or(false)
                {
                    return Err(deepagent_core::error::CoreError::other("request cancelled"));
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        }
    }

    #[tokio::test]
    async fn cancellation_interrupts_agent_think() {
        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1);
        let mut session = Session::create(&db, &clock, Some("run")).unwrap();
        let task = session.create_task("wait").unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        let entered = Arc::new(tokio::sync::Notify::new());
        let mut agent = WaitingAgent {
            entered: entered.clone(),
        };
        let reg = registry();
        let engine = RuntimeEngine::new(&reg, Metrics::new(), RuntimeConfig::default())
            .with_cancel(cancel.clone());

        let outcome = {
            let run = engine.run(&mut session, task, &mut agent);
            tokio::pin!(run);
            tokio::select! {
                result = &mut run => {
                    panic!("run completed before cancellation: {result:?}");
                }
                _ = entered.notified() => {}
                _ = tokio::time::sleep(std::time::Duration::from_secs(1)) => {
                    panic!("agent did not enter think_cancelled");
                }
            }
            cancel.store(true, Ordering::Relaxed);

            tokio::time::timeout(std::time::Duration::from_secs(1), run)
                .await
                .expect("run should stop promptly")
                .unwrap()
        };
        assert_eq!(outcome, RunOutcome::Cancelled);
        assert_eq!(session.state().task(task).unwrap().state, TaskState::Failed);
    }

    #[tokio::test]
    async fn oversized_tool_result_is_truncated_and_persisted() {
        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1);
        let mut session = Session::create(&db, &clock, Some("budget")).unwrap();
        let task = session.create_task("big output").unwrap();
        let temp = tempfile::tempdir().unwrap();

        let mut agent = ScriptedAgent::new([
            AgentDecision::CallTool(ToolInvocation::new("big", serde_json::json!({}))),
            AgentDecision::Complete("done".into()),
        ]);

        let reg = registry_with_big();
        let config = RuntimeConfig {
            tool_result_budget: ToolResultBudgetConfig {
                max_tokens: 10,
                preview_tokens: 4,
                output_dir: temp.path().to_path_buf(),
                ..Default::default()
            },
            ..Default::default()
        };
        let engine = RuntimeEngine::new(&reg, Metrics::new(), config);

        let outcome = engine.run(&mut session, task, &mut agent).await.unwrap();
        assert_eq!(outcome, RunOutcome::Completed("done".into()));

        let observation = &agent.observations[0];
        assert!(observation.output["truncated"].as_bool().unwrap());
        assert!(observation.output["message"]
            .as_str()
            .unwrap()
            .contains("output truncated"));
        let saved = std::path::PathBuf::from(observation.output["saved_path"].as_str().unwrap());
        assert!(saved.exists());
        let full = tokio::fs::read_to_string(saved).await.unwrap();
        assert!(full.contains(&"x".repeat(200)));

        let events = deepagent_persistence::event_store::EventStore::new(&db)
            .load_session(session.id())
            .unwrap();
        let completed = events
            .iter()
            .find_map(|ev| match &ev.payload {
                EventPayload::ToolCallCompleted { output, .. } => Some(output),
                _ => None,
            })
            .expect("tool completion event");
        assert_eq!(completed["truncated"], true);
    }

    #[tokio::test]
    async fn saved_tool_results_survive_cancellation_and_later_agent_error() {
        struct StopAfterResult {
            cancel: Arc<AtomicBool>,
            should_cancel: bool,
        }
        #[async_trait]
        impl Agent for StopAfterResult {
            async fn think(&mut self, step: usize, last: &[Observation]) -> Result<AgentDecision> {
                if step == 0 {
                    return Ok(AgentDecision::CallTool(ToolInvocation::new(
                        "big",
                        serde_json::json!({}),
                    )));
                }
                assert_eq!(last.len(), 1);
                assert!(last[0].output["saved_path"].is_string());
                if self.should_cancel {
                    self.cancel.store(true, Ordering::Release);
                    Ok(AgentDecision::Continue)
                } else {
                    Err(deepagent_core::error::CoreError::other(
                        "fixture: agent failed after tool completion",
                    ))
                }
            }
        }
        for should_cancel in [false, true] {
            let db = Database::open_in_memory().unwrap();
            let clock = FixedClock::new(1);
            let mut session = Session::create(&db, &clock, None).unwrap();
            let task = session.create_task("durable result").unwrap();
            let dir = tempfile::tempdir().unwrap();
            let cancel = Arc::new(AtomicBool::new(false));
            let mut agent = StopAfterResult {
                cancel: cancel.clone(),
                should_cancel,
            };
            let registry = registry_with_big();
            let engine = RuntimeEngine::new(
                &registry,
                Metrics::new(),
                RuntimeConfig {
                    tool_result_budget: ToolResultBudgetConfig {
                        output_dir: dir.path().to_owned(),
                        max_tokens: 1,
                        preview_tokens: 1,
                        ..Default::default()
                    },
                    ..Default::default()
                },
            )
            .with_cancel(cancel);
            let outcome = engine.run(&mut session, task, &mut agent).await;
            if should_cancel {
                assert_eq!(outcome.unwrap(), RunOutcome::Cancelled);
            } else {
                assert!(outcome
                    .unwrap_err()
                    .to_string()
                    .contains("agent failed after tool completion"));
            }
            let events = EventStore::new(&db).load_session(session.id()).unwrap();
            let output = events
                .iter()
                .find_map(|event| match &event.payload {
                    EventPayload::ToolCallCompleted { output, .. } => Some(output),
                    _ => None,
                })
                .unwrap();
            let full = std::fs::read_to_string(output["saved_path"].as_str().unwrap()).unwrap();
            assert!(full.contains(&"x".repeat(200)));
        }
    }

    #[tokio::test]
    async fn run_is_recoverable_via_event_log() {
        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1);
        let sid;
        let task;
        {
            let mut session = Session::create(&db, &clock, Some("run")).unwrap();
            sid = session.id();
            task = session.create_task("add").unwrap();
            let mut agent = ScriptedAgent::new([
                AgentDecision::CallTool(ToolInvocation::new(
                    "add",
                    serde_json::json!({"a": 1, "b": 1}),
                )),
                AgentDecision::Complete("done".into()),
            ]);
            let reg = registry();
            let engine = RuntimeEngine::new(&reg, Metrics::new(), RuntimeConfig::default());
            engine.run(&mut session, task, &mut agent).await.unwrap();
        }

        // Recover and confirm the completed task is reconstructed from events.
        let recovered = Session::recover(&db, &clock, sid).unwrap();
        assert_eq!(
            recovered.state().task(task).unwrap().state,
            TaskState::Completed
        );
        assert_eq!(recovered.state().tool_calls_completed, 1);
    }

    #[tokio::test]
    async fn unknown_tool_yields_failed_observation_not_abort() {
        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1);
        let mut session = Session::create(&db, &clock, None).unwrap();
        let task = session.create_task("x").unwrap();

        let mut agent = ScriptedAgent::new([
            AgentDecision::CallTool(ToolInvocation::new("nonexistent", serde_json::json!({}))),
            AgentDecision::Complete("recovered".into()),
        ]);
        let reg = registry();
        let metrics = Metrics::new();
        let engine = RuntimeEngine::new(&reg, metrics.clone(), RuntimeConfig::default());

        let outcome = engine.run(&mut session, task, &mut agent).await.unwrap();
        assert_eq!(outcome, RunOutcome::Completed("recovered".into()));
        // The agent got a failed observation it could react to.
        assert!(!agent.observations[0].ok);
        assert_eq!(metrics.get(names::TOOL_FAILURES), 1);
    }

    #[tokio::test]
    async fn parallel_tools_run_and_feed_back_all_observations() {
        // A model turn with several read-only (Safe) tool calls runs them all
        // and feeds every observation back, each correlated to its call id.
        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1);
        let mut session = Session::create(&db, &clock, None).unwrap();
        let task = session.create_task("parallel").unwrap();

        let mut agent = ScriptedAgent::new([
            AgentDecision::CallTools(vec![
                ToolInvocation::new("add", serde_json::json!({"a": 1, "b": 2})).with_id("c1"),
                ToolInvocation::new("add", serde_json::json!({"a": 3, "b": 4})).with_id("c2"),
                ToolInvocation::new("add", serde_json::json!({"a": 5, "b": 6})).with_id("c3"),
            ]),
            AgentDecision::Complete("done".into()),
        ]);
        let reg = registry();
        let metrics = Metrics::new();
        let engine = RuntimeEngine::new(&reg, metrics.clone(), RuntimeConfig::default());
        let outcome = engine.run(&mut session, task, &mut agent).await.unwrap();
        assert_eq!(outcome, RunOutcome::Completed("done".into()));

        // All three observations were fed back on the next think, in order,
        // each tagged with its originating call id.
        assert_eq!(agent.observations.len(), 3);
        assert_eq!(agent.observations[0].call_id.as_deref(), Some("c1"));
        assert_eq!(agent.observations[1].call_id.as_deref(), Some("c2"));
        assert_eq!(agent.observations[2].call_id.as_deref(), Some("c3"));
        assert!(agent.observations.iter().all(|o| o.ok));
        assert_eq!(metrics.get(names::TOOL_CALLS), 3);
        // Three request + three completion events recorded for the session.
        assert_eq!(session.state().tool_calls_completed, 3);
    }

    struct PostToolBatchRecorder {
        batches: Arc<std::sync::Mutex<Vec<Vec<String>>>>,
        deny: bool,
    }

    #[async_trait]
    impl Hook for PostToolBatchRecorder {
        fn name(&self) -> &str {
            "post_tool_batch_recorder"
        }

        async fn run(&self, ctx: &HookContext) -> Result<HookOutcome> {
            if ctx.point != HookPoint::PostToolBatch {
                return Ok(HookOutcome::Continue);
            }
            let HookData::ToolBatch { tools } = &ctx.data else {
                panic!("PostToolBatch must carry ToolBatch payload");
            };
            self.batches
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .push(tools.iter().map(|tool| tool.name.clone()).collect());
            assert_eq!(tools[0].call_id.as_deref(), Some("c1"));
            assert_eq!(tools[1].call_id.as_deref(), Some("c2"));
            assert_eq!(tools[0].output_preview["sum"], 3);
            if self.deny {
                Ok(HookOutcome::deny("batch result requires model repair"))
            } else {
                Ok(HookOutcome::Continue)
            }
        }
    }

    #[tokio::test]
    async fn post_tool_batch_hook_receives_ordered_results() {
        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1);
        let mut session = Session::create(&db, &clock, None).unwrap();
        let task = session.create_task("parallel hook").unwrap();
        let batches = Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut hooks = HookRegistry::new();
        hooks.register(
            HookPoint::PostToolBatch,
            Arc::new(PostToolBatchRecorder {
                batches: batches.clone(),
                deny: false,
            }),
        );

        let mut agent = ScriptedAgent::new([
            AgentDecision::CallTools(vec![
                ToolInvocation::new("add", serde_json::json!({"a": 1, "b": 2})).with_id("c1"),
                ToolInvocation::new("add", serde_json::json!({"a": 3, "b": 4})).with_id("c2"),
            ]),
            AgentDecision::Complete("done".into()),
        ]);
        let reg = registry();
        let engine =
            RuntimeEngine::new(&reg, Metrics::new(), RuntimeConfig::default()).with_hooks(&hooks);

        let outcome = engine.run(&mut session, task, &mut agent).await.unwrap();

        assert_eq!(outcome, RunOutcome::Completed("done".into()));
        assert_eq!(
            batches.lock().unwrap().as_slice(),
            &[vec!["add".to_string(), "add".to_string()]]
        );
        assert_eq!(agent.observations.len(), 2);
    }

    #[tokio::test]
    async fn post_tool_batch_deny_is_returned_as_structured_feedback() {
        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1);
        let mut session = Session::create(&db, &clock, None).unwrap();
        let task = session.create_task("parallel hook deny").unwrap();
        let batches = Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut hooks = HookRegistry::new();
        hooks.register(
            HookPoint::PostToolBatch,
            Arc::new(PostToolBatchRecorder {
                batches,
                deny: true,
            }),
        );

        let mut agent = ScriptedAgent::new([
            AgentDecision::CallTools(vec![
                ToolInvocation::new("add", serde_json::json!({"a": 1, "b": 2})).with_id("c1"),
                ToolInvocation::new("add", serde_json::json!({"a": 3, "b": 4})).with_id("c2"),
            ]),
            AgentDecision::Complete("handled batch feedback".into()),
        ]);
        let reg = registry();
        let engine =
            RuntimeEngine::new(&reg, Metrics::new(), RuntimeConfig::default()).with_hooks(&hooks);

        let outcome = engine.run(&mut session, task, &mut agent).await.unwrap();

        assert_eq!(
            outcome,
            RunOutcome::Completed("handled batch feedback".into())
        );
        assert_eq!(agent.observations.len(), 3);
        let feedback = agent.observations.last().unwrap();
        assert_eq!(feedback.tool, "post_tool_batch");
        assert!(!feedback.ok);
        assert_eq!(feedback.output["blocked"], true);
        assert_eq!(
            feedback.output["reason"],
            "batch result requires model repair"
        );
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn audit_permission_denied_hook_includes_tool_call_id() {
        use deepagent_hooks::{HookDefinitions, SystemHookRunner};

        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1);
        let mut session = Session::create(&db, &clock, Some("permission hook audit")).unwrap();
        let task = session.create_task("audit permission denied hook").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("permission-denied.json");
        let quoted_marker = marker.to_string_lossy().replace('\'', "''");
        let definitions = HookDefinitions::parse(
            &serde_json::json!({ "hooks": { "PermissionDenied": [{
                "matcher": "counting_read",
                "hooks": [{
                    "type": "command", "shell": "powershell", "timeout": 5,
                    "command": format!(
                        "$payload = [Console]::In.ReadToEnd(); [System.IO.File]::WriteAllText('{quoted_marker}', $payload)"
                    )
                }]
            }]}})
            .to_string(),
        )
        .unwrap();
        let mut hooks = HookRegistry::new();
        assert_eq!(
            definitions.register_into(&mut hooks, Arc::new(SystemHookRunner)),
            1
        );

        let call_id = "audit-permission-denied-call";
        let arguments = serde_json::json!({ "path": "audit.txt" });
        let mut agent = ScriptedAgent::new([
            AgentDecision::CallTool(
                ToolInvocation::new("counting_read", arguments.clone()).with_id(call_id),
            ),
            AgentDecision::Complete("permission denial recorded".into()),
        ]);
        let config = RuntimeConfig {
            permissions: PermissionSet::empty(),
            ..Default::default()
        };
        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut reg = ToolRegistry::new();
        reg.register(Arc::new(CountingReadTool {
            calls: calls.clone(),
        }))
        .unwrap();
        let engine = RuntimeEngine::new(&reg, Metrics::new(), config).with_hooks(&hooks);

        let outcome = engine.run(&mut session, task, &mut agent).await.unwrap();
        assert_eq!(
            outcome,
            RunOutcome::Completed("permission denial recorded".into())
        );
        assert_eq!(calls.load(Ordering::Acquire), 0);
        assert_eq!(agent.observations.len(), 1);
        let observation = &agent.observations[0];
        assert!(!observation.ok);
        assert_eq!(observation.call_id.as_deref(), Some(call_id));
        assert_eq!(observation.output["error_type"], "permission_denied");
        let events = EventStore::new(&db).load_session(session.id()).unwrap();
        assert_eq!(
            events
                .iter()
                .filter(|event| matches!(
                    &event.payload,
                    EventPayload::ToolCallCompleted { call_id: id, ok: false, .. }
                        if id == call_id
                ))
                .count(),
            1
        );

        let payload: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(marker).unwrap()).unwrap();
        eprintln!("PermissionDenied payload: {payload}");
        assert_eq!(payload["tool_name"], "counting_read");
        assert_eq!(payload["tool_input"], arguments);
        assert_eq!(payload["reason"], observation.output["error"]);
        assert_eq!(payload["hook_event_name"], "PermissionDenied");
        assert_eq!(
            payload["tool_use_id"].as_str(),
            Some(call_id),
            "PermissionDenied payload must retain the recorded tool call identity: {payload}"
        );
    }

    #[tokio::test]
    async fn step_limit_marks_failed() {
        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1);
        let mut session = Session::create(&db, &clock, None).unwrap();
        let task = session.create_task("loop forever").unwrap();

        // Agent that never completes: always calls the tool.
        struct Forever;
        #[async_trait]
        impl Agent for Forever {
            async fn think(
                &mut self,
                _step: usize,
                _last: &[Observation],
            ) -> Result<AgentDecision> {
                Ok(AgentDecision::CallTool(ToolInvocation::new(
                    "add",
                    serde_json::json!({"a": 0, "b": 0}),
                )))
            }
        }

        let reg = registry();
        let config = RuntimeConfig {
            max_steps: Some(3),
            ..Default::default()
        };
        let engine = RuntimeEngine::new(&reg, Metrics::new(), config);
        let mut agent = Forever;
        let outcome = engine.run(&mut session, task, &mut agent).await.unwrap();
        assert_eq!(outcome, RunOutcome::StepLimitReached);
        assert_eq!(session.state().task(task).unwrap().state, TaskState::Failed);
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn audit_failed_task_does_not_fire_task_completed_hook() {
        use deepagent_hooks::{HookDefinitions, SystemHookRunner};

        let mut unexpected = Vec::new();
        for (label, decision, expected_outcome, expected_state) in [
            (
                "completed-control",
                AgentDecision::Complete("done".into()),
                RunOutcome::Completed("done".into()),
                TaskState::Completed,
            ),
            (
                "step-limit",
                AgentDecision::Continue,
                RunOutcome::StepLimitReached,
                TaskState::Failed,
            ),
        ] {
            let db = Database::open_in_memory().unwrap();
            let clock = FixedClock::new(1);
            let mut session = Session::create(&db, &clock, Some(label)).unwrap();
            let task = session.create_task(label).unwrap();
            let dir = tempfile::tempdir().unwrap();
            let marker = dir.path().join("task-completed.json");
            let quoted_marker = marker.to_string_lossy().replace('\'', "''");
            let definitions = HookDefinitions::parse(
                &serde_json::json!({ "hooks": { "TaskCompleted": [{ "hooks": [{
                    "type": "command", "shell": "powershell", "timeout": 5,
                    "command": format!(
                        "$payload = [Console]::In.ReadToEnd(); [System.IO.File]::WriteAllText('{quoted_marker}', $payload)"
                    )
                }] }] }})
                .to_string(),
            )
            .unwrap();
            let mut hooks = HookRegistry::new();
            assert_eq!(
                definitions.register_into(&mut hooks, Arc::new(SystemHookRunner)),
                1
            );
            let reg = registry();
            let config = RuntimeConfig {
                max_steps: Some(1),
                ..Default::default()
            };
            let engine = RuntimeEngine::new(&reg, Metrics::new(), config).with_hooks(&hooks);
            let mut agent = ScriptedAgent::new([decision]);
            let outcome = engine.run(&mut session, task, &mut agent).await.unwrap();
            assert_eq!(outcome, expected_outcome);
            assert_eq!(session.state().task(task).unwrap().state, expected_state);

            let fired = marker.exists();
            if fired {
                let payload: serde_json::Value =
                    serde_json::from_str(&std::fs::read_to_string(&marker).unwrap()).unwrap();
                eprintln!(
                    "case={label}, state={expected_state:?}, TaskCompleted payload={payload}"
                );
                assert_eq!(payload["hook_event_name"], "TaskCompleted");
                assert_eq!(payload["task_id"], task.to_string());
            }
            if expected_state == TaskState::Completed {
                assert!(
                    fired,
                    "successful control must prove command hook execution"
                );
            } else if fired {
                unexpected.push(label);
            }
        }
        assert!(
            unexpected.is_empty(),
            "TaskCompleted was dispatched for tasks that did not complete: {unexpected:?}"
        );
    }

    #[tokio::test]
    async fn the_default_run_is_not_bounded_by_a_step_count() {
        // Long work is the point of the loop. The previous default of 64 steps
        // failed a task that was simply still working, so the bound must not
        // come back as a behaviour.
        struct UntilSeventy(usize);
        #[async_trait]
        impl Agent for UntilSeventy {
            async fn think(
                &mut self,
                _step: usize,
                _last: &[Observation],
            ) -> Result<AgentDecision> {
                self.0 += 1;
                if self.0 >= 70 {
                    return Ok(AgentDecision::Complete("finished".into()));
                }
                Ok(AgentDecision::CallTool(ToolInvocation::new(
                    "add",
                    serde_json::json!({"a": 0, "b": 0}),
                )))
            }
        }

        assert_eq!(
            RuntimeConfig::default().max_steps,
            None,
            "the default config carries no step bound"
        );
        assert_eq!(
            RuntimeConfig::default().max_total_tokens,
            None,
            "and no spend ceiling: context growth is what compaction is for"
        );
        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1);
        let mut session = Session::create(&db, &clock, None).unwrap();
        let task = session.create_task("long job").unwrap();
        let reg = registry();
        let engine = RuntimeEngine::new(&reg, Metrics::new(), RuntimeConfig::default());
        let mut agent = UntilSeventy(0);

        let outcome = engine.run(&mut session, task, &mut agent).await.unwrap();

        assert_eq!(
            outcome,
            RunOutcome::Completed("finished".to_string()),
            "70 steps must run to completion, not hit a ceiling at 64"
        );
        assert_eq!(agent.0, 70);
    }

    #[tokio::test]
    async fn before_tool_use_hook_can_deny_call() {
        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1);
        let mut session = Session::create(&db, &clock, None).unwrap();
        let task = session.create_task("blocked").unwrap();

        // Allow-list that does NOT include "add", so the call is vetoed.
        let mut hooks = HookRegistry::new();
        hooks.register(
            HookPoint::BeforeToolUse,
            Arc::new(ToolAllowlistHook::new(["read_file".to_string()])),
        );

        let mut agent = ScriptedAgent::new([
            AgentDecision::CallTool(ToolInvocation::new("add", serde_json::json!({"a":1,"b":1}))),
            AgentDecision::Complete("done anyway".into()),
        ]);
        let reg = registry();
        let metrics = Metrics::new();
        let engine =
            RuntimeEngine::new(&reg, metrics.clone(), RuntimeConfig::default()).with_hooks(&hooks);

        let outcome = engine.run(&mut session, task, &mut agent).await.unwrap();
        assert_eq!(outcome, RunOutcome::Completed("done anyway".into()));
        // The tool was blocked: failed observation, and the real tool never ran
        // (TOOL_CALLS not incremented, only TOOL_FAILURES).
        assert!(!agent.observations[0].ok);
        assert!(agent.observations[0].output["error"]
            .as_str()
            .unwrap()
            .contains("blocked by hook"));
        assert_eq!(metrics.get(names::TOOL_CALLS), 0);
        assert_eq!(metrics.get(names::TOOL_FAILURES), 1);
    }

    #[tokio::test]
    async fn allowed_tool_passes_hook_gate() {
        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1);
        let mut session = Session::create(&db, &clock, None).unwrap();
        let task = session.create_task("ok").unwrap();

        let mut hooks = HookRegistry::new();
        hooks.register(
            HookPoint::BeforeToolUse,
            Arc::new(ToolAllowlistHook::new(["add".to_string()])),
        );

        let mut agent = ScriptedAgent::new([
            AgentDecision::CallTool(ToolInvocation::new("add", serde_json::json!({"a":2,"b":2}))),
            AgentDecision::Complete("4".into()),
        ]);
        let reg = registry();
        let metrics = Metrics::new();
        let engine =
            RuntimeEngine::new(&reg, metrics.clone(), RuntimeConfig::default()).with_hooks(&hooks);

        engine.run(&mut session, task, &mut agent).await.unwrap();
        assert!(agent.observations[0].ok);
        assert_eq!(agent.observations[0].output["sum"], 4);
        assert_eq!(metrics.get(names::TOOL_CALLS), 1);
    }

    #[tokio::test]
    async fn verification_passes_accepts_completion() {
        use deepagent_verification::{Command, MockRunner, VerificationStep};

        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1);
        let mut session = Session::create(&db, &clock, None).unwrap();
        let task = session.create_task("ship it").unwrap();

        let runner = Arc::new(MockRunner::new().with_success("cargo build"));
        let plan = VerificationPlan::new(
            vec![VerificationStep::build(Command::parse("cargo build"))],
            runner,
        );

        let mut agent = ScriptedAgent::new([AgentDecision::Complete("done".into())]);
        let reg = registry();
        let engine = RuntimeEngine::new(&reg, Metrics::new(), RuntimeConfig::default())
            .with_verification(&plan);

        let outcome = engine.run(&mut session, task, &mut agent).await.unwrap();
        assert_eq!(outcome, RunOutcome::Completed("done".into()));
        assert_eq!(
            session.state().task(task).unwrap().state,
            TaskState::Completed
        );
    }

    #[tokio::test]
    async fn verification_failure_feeds_reflection_then_heals() {
        use deepagent_verification::{Command, CommandOutput, CommandRunner, VerificationStep};
        use std::sync::atomic::{AtomicUsize, Ordering};

        // Runner that fails the first verification, passes the second.
        struct HealRunner {
            calls: AtomicUsize,
        }
        #[async_trait]
        impl CommandRunner for HealRunner {
            async fn run(&self, _c: &Command) -> Result<CommandOutput> {
                let n = self.calls.fetch_add(1, Ordering::SeqCst);
                Ok(if n == 0 {
                    CommandOutput {
                        exit_code: Some(1),
                        stdout: String::new(),
                        stderr: "error[E0001]: broken".into(),
                    }
                } else {
                    CommandOutput {
                        exit_code: Some(0),
                        stdout: String::new(),
                        stderr: String::new(),
                    }
                })
            }
        }

        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1);
        let mut session = Session::create(&db, &clock, None).unwrap();
        let task = session.create_task("fix and ship").unwrap();

        let plan = VerificationPlan::new(
            vec![VerificationStep::build(Command::parse("cargo build"))],
            Arc::new(HealRunner {
                calls: AtomicUsize::new(0),
            }),
        );

        // Agent completes, gets a verification-failed observation, "fixes", and
        // completes again (second verification passes).
        let mut agent = ScriptedAgent::new([
            AgentDecision::Complete("first attempt".into()),
            AgentDecision::Complete("fixed it".into()),
        ]);
        let reg = registry();
        let metrics = Metrics::new();
        let engine = RuntimeEngine::new(&reg, metrics.clone(), RuntimeConfig::default())
            .with_verification(&plan);

        let outcome = engine.run(&mut session, task, &mut agent).await.unwrap();
        assert_eq!(outcome, RunOutcome::Completed("fixed it".into()));
        // The agent saw the verification failure as an observation.
        assert_eq!(agent.observations.len(), 1);
        assert!(!agent.observations[0].ok);
        assert_eq!(agent.observations[0].output["verification_failed"], true);
        // A retry was recorded.
        assert_eq!(metrics.get(names::RETRIES), 1);
    }

    #[tokio::test]
    async fn verification_loop_detection_stops_retrying() {
        use deepagent_verification::{Command, MockRunner, VerificationStep};

        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1);
        let mut session = Session::create(&db, &clock, None).unwrap();
        let task = session.create_task("never passes").unwrap();

        // Always fails with the same signature.
        let runner =
            Arc::new(MockRunner::new().with_failure("cargo build", "error[E0001]: same failure"));
        let mut plan = VerificationPlan::new(
            vec![VerificationStep::build(Command::parse("cargo build"))],
            runner,
        );
        plan.max_repeats = 1; // give up quickly

        // Agent keeps "completing"; verification keeps failing.
        let mut agent = ScriptedAgent::new([
            AgentDecision::Complete("try 1".into()),
            AgentDecision::Complete("try 2".into()),
            AgentDecision::Complete("try 3".into()),
            AgentDecision::Complete("try 4".into()),
        ]);
        let reg = registry();
        let engine = RuntimeEngine::new(&reg, Metrics::new(), RuntimeConfig::default())
            .with_verification(&plan);

        let outcome = engine.run(&mut session, task, &mut agent).await.unwrap();
        // Eventually loop detection makes it accept completion (GaveUp path)
        // rather than spinning forever.
        assert!(matches!(outcome, RunOutcome::Completed(_)));
        assert_eq!(
            session.state().task(task).unwrap().state,
            TaskState::Completed
        );
    }

    struct StopFailureRecorder {
        stop_calls: std::sync::atomic::AtomicUsize,
        gate: HookPoint,
        ask: bool,
        failures: Arc<std::sync::Mutex<Vec<HookData>>>,
    }

    #[async_trait]
    impl deepagent_hooks::Hook for StopFailureRecorder {
        fn name(&self) -> &str {
            "stop_failure_recorder"
        }

        async fn run(&self, ctx: &HookContext) -> Result<HookOutcome> {
            match ctx.point {
                point if point == self.gate => {
                    if self
                        .stop_calls
                        .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
                        == 0
                    {
                        Ok(if self.ask {
                            HookOutcome::ask("revise final answer")
                        } else {
                            HookOutcome::deny("revise final answer")
                        })
                    } else {
                        Ok(HookOutcome::Continue)
                    }
                }
                HookPoint::StopFailure => {
                    self.failures
                        .lock()
                        .unwrap_or_else(|p| p.into_inner())
                        .push(ctx.data.clone());
                    Ok(HookOutcome::Continue)
                }
                _ => Ok(HookOutcome::Continue),
            }
        }
    }

    #[tokio::test]
    async fn stop_failure_hook_fires_when_stop_blocks_completion() {
        assert_rejected_completion(HookPoint::Stop, CompletionHook::Stop, false).await;
    }

    #[tokio::test]
    async fn h106_rejected_gates_keep_their_origin_for_deny_and_ask() {
        for ask in [false, true] {
            assert_rejected_completion(
                HookPoint::BeforeResponse,
                CompletionHook::BeforeResponse,
                ask,
            )
            .await;
            assert_rejected_completion(HookPoint::Stop, CompletionHook::Stop, ask).await;
        }
    }

    async fn assert_rejected_completion(gate: HookPoint, origin: CompletionHook, ask: bool) {
        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1);
        let mut session = Session::create(&db, &clock, None).unwrap();
        let task = session.create_task("answer with stop feedback").unwrap();
        let failures = Arc::new(std::sync::Mutex::new(Vec::new()));
        let hook = Arc::new(StopFailureRecorder {
            stop_calls: std::sync::atomic::AtomicUsize::new(0),
            gate,
            ask,
            failures: failures.clone(),
        });
        let mut hooks = HookRegistry::new();
        hooks.register(gate, hook.clone());
        hooks.register(HookPoint::StopFailure, hook);

        let reg = registry();
        let engine =
            RuntimeEngine::new(&reg, Metrics::new(), RuntimeConfig::default()).with_hooks(&hooks);
        let mut agent = ScriptedAgent::new([
            AgentDecision::Complete("draft".into()),
            AgentDecision::Complete("revised".into()),
        ]);

        let outcome = engine.run(&mut session, task, &mut agent).await.unwrap();
        assert_eq!(outcome, RunOutcome::Completed("revised".into()));
        let recorded = failures.lock().unwrap().clone();
        assert_eq!(
            recorded,
            [HookData::StopFailure {
                content: "draft\n\nStop failure reason: revise final answer".into(),
                error: StopFailureError::HookRejection {
                    hook_point: origin,
                    message: "revise final answer".into(),
                },
            }]
        );
    }

    // --- UserPromptSubmit gate (Prompt Submission layer) ---

    /// A hook that rewrites any prompt to a fixed string (Modify), or denies /
    /// asks based on a sentinel substring.
    struct PromptHook;

    #[async_trait]
    impl deepagent_hooks::Hook for PromptHook {
        fn name(&self) -> &str {
            "prompt_hook"
        }
        async fn run(&self, ctx: &HookContext) -> Result<HookOutcome> {
            if let HookData::Prompt { text } = &ctx.data {
                if text.contains("BLOCK") {
                    return Ok(HookOutcome::deny("prompt contains blocked content"));
                }
                if text.contains("CONFIRM") {
                    return Ok(HookOutcome::ask("please confirm this prompt"));
                }
                if text.contains("AUGMENT") {
                    return Ok(HookOutcome::modify(serde_json::json!({
                        "text": format!("{text}\n\n[context added by hook]")
                    })));
                }
            }
            Ok(HookOutcome::Continue)
        }
    }

    fn prompt_engine<'a>(
        reg: &'a ToolRegistry,
        hooks: &'a HookRegistry,
    ) -> RuntimeEngine<'a, FixedClock> {
        RuntimeEngine::new(reg, Metrics::new(), RuntimeConfig::default()).with_hooks(hooks)
    }

    #[tokio::test]
    async fn submit_prompt_accepts_when_no_hooks() {
        let reg = registry();
        let engine =
            RuntimeEngine::<FixedClock>::new(&reg, Metrics::new(), RuntimeConfig::default());
        let decision = engine
            .submit_prompt(deepagent_core::id::SessionId::nil(), "hello")
            .await
            .unwrap();
        assert_eq!(decision, PromptDecision::Accept("hello".into()));
    }

    #[tokio::test]
    async fn submit_prompt_denied_by_hook() {
        let reg = registry();
        let mut hooks = HookRegistry::new();
        hooks.register(HookPoint::UserPromptSubmit, Arc::new(PromptHook));
        let engine = prompt_engine(&reg, &hooks);
        let decision = engine
            .submit_prompt(deepagent_core::id::SessionId::nil(), "please BLOCK this")
            .await
            .unwrap();
        assert!(matches!(decision, PromptDecision::Rejected { .. }));
    }

    #[tokio::test]
    async fn submit_prompt_modified_by_hook() {
        let reg = registry();
        let mut hooks = HookRegistry::new();
        hooks.register(HookPoint::UserPromptSubmit, Arc::new(PromptHook));
        let engine = prompt_engine(&reg, &hooks);
        let decision = engine
            .submit_prompt(deepagent_core::id::SessionId::nil(), "AUGMENT my prompt")
            .await
            .unwrap();
        let prompt = decision.accepted().expect("accepted");
        assert!(prompt.contains("[context added by hook]"));
    }

    #[tokio::test]
    async fn submit_prompt_asks_for_approval() {
        let reg = registry();
        let mut hooks = HookRegistry::new();
        hooks.register(HookPoint::UserPromptSubmit, Arc::new(PromptHook));
        let engine = prompt_engine(&reg, &hooks);
        let decision = engine
            .submit_prompt(deepagent_core::id::SessionId::nil(), "CONFIRM please")
            .await
            .unwrap();
        assert!(matches!(decision, PromptDecision::NeedsApproval { .. }));
    }

    // --- Live event stream (P1-C) ---

    #[tokio::test]
    async fn run_emits_live_event_stream() {
        use crate::events::{ChannelSink, RuntimeEvent};

        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1);
        let mut session = Session::create(&db, &clock, Some("run")).unwrap();
        let task = session.create_task("add numbers").unwrap();

        let mut agent = ScriptedAgent::new([
            AgentDecision::CallTool(ToolInvocation::new(
                "add",
                serde_json::json!({"a": 2, "b": 3}),
            )),
            AgentDecision::Complete("the sum is 5".into()),
        ]);

        let reg = registry();
        let (sink, mut rx) = ChannelSink::new();
        let engine = RuntimeEngine::new(&reg, Metrics::new(), RuntimeConfig::default())
            .with_events(Arc::new(sink));

        engine.run(&mut session, task, &mut agent).await.unwrap();

        // Drain the stream and assert the phase sequence.
        let mut labels = Vec::new();
        let mut tool_started_args = None;
        let mut final_msg = None;
        while let Ok(ev) = rx.try_recv() {
            labels.push(ev.label().to_string());
            match ev {
                RuntimeEvent::ToolStarted {
                    name, arguments, ..
                } => {
                    assert_eq!(name, "add");
                    tool_started_args = Some(arguments);
                }
                RuntimeEvent::ToolCompleted { ok, output, .. } => {
                    assert!(ok);
                    assert_eq!(output["sum"], 5);
                }
                RuntimeEvent::RunCompleted { message, .. } => final_msg = Some(message),
                _ => {}
            }
        }

        assert_eq!(labels.first().map(String::as_str), Some("run_started"));
        assert_eq!(labels.last().map(String::as_str), Some("run_completed"));
        assert!(labels.iter().any(|l| l == "turn_started"));
        assert!(labels.iter().any(|l| l == "tool_started"));
        assert!(labels.iter().any(|l| l == "tool_completed"));
        assert_eq!(tool_started_args, Some(serde_json::json!({"a": 2, "b": 3})));
        assert_eq!(final_msg.as_deref(), Some("the sum is 5"));
    }

    #[tokio::test]
    async fn blocked_tool_emits_tool_blocked_event() {
        use crate::events::{ChannelSink, RuntimeEvent};

        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1);
        let mut session = Session::create(&db, &clock, None).unwrap();
        let task = session.create_task("blocked").unwrap();

        let mut hooks = HookRegistry::new();
        hooks.register(
            HookPoint::BeforeToolUse,
            Arc::new(ToolAllowlistHook::new(["read_file".to_string()])),
        );

        let mut agent = ScriptedAgent::new([
            AgentDecision::CallTool(ToolInvocation::new("add", serde_json::json!({"a":1,"b":1}))),
            AgentDecision::Complete("done".into()),
        ]);
        let reg = registry();
        let (sink, mut rx) = ChannelSink::new();
        let engine = RuntimeEngine::new(&reg, Metrics::new(), RuntimeConfig::default())
            .with_hooks(&hooks)
            .with_events(Arc::new(sink));

        engine.run(&mut session, task, &mut agent).await.unwrap();

        let mut saw_blocked = false;
        while let Ok(ev) = rx.try_recv() {
            if let RuntimeEvent::ToolBlocked {
                name,
                needs_approval,
                ..
            } = ev
            {
                assert_eq!(name, "add");
                assert!(!needs_approval); // a hard deny, not an ask
                saw_blocked = true;
            }
        }
        assert!(saw_blocked, "expected a ToolBlocked event");
    }

    // --- Approval gate (Phase A-3 human-in-the-loop) ---

    /// A hook that asks for approval on the `add` tool.
    struct AskHook;
    #[async_trait]
    impl deepagent_hooks::Hook for AskHook {
        fn name(&self) -> &str {
            "ask_hook"
        }
        async fn run(&self, ctx: &HookContext) -> Result<HookOutcome> {
            if let HookData::Tool { name, .. } = &ctx.data {
                if name == "add" {
                    return Ok(HookOutcome::ask("needs human approval"));
                }
            }
            Ok(HookOutcome::Continue)
        }
    }

    /// A gate returning a fixed decision and recording the tools it saw.
    struct FixedGate {
        decision: crate::approval::ApprovalDecision,
        seen: Arc<std::sync::Mutex<Vec<String>>>,
    }
    #[async_trait]
    impl crate::approval::ApprovalGate for FixedGate {
        async fn request(
            &self,
            req: crate::approval::ApprovalRequest,
        ) -> crate::approval::ApprovalDecision {
            self.seen.lock().unwrap().push(req.tool.clone());
            self.decision
        }
    }

    #[tokio::test]
    async fn ask_hook_consults_gate_and_allows() {
        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1);
        let mut session = Session::create(&db, &clock, None).unwrap();
        let task = session.create_task("ask").unwrap();

        let mut hooks = HookRegistry::new();
        hooks.register(HookPoint::BeforeToolUse, Arc::new(AskHook));

        let mut agent = ScriptedAgent::new([
            AgentDecision::CallTool(ToolInvocation::new("add", serde_json::json!({"a":2,"b":2}))),
            AgentDecision::Complete("4".into()),
        ]);
        let reg = registry();
        let metrics = Metrics::new();
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let gate = Arc::new(FixedGate {
            decision: crate::approval::ApprovalDecision::Allow,
            seen: seen.clone(),
        });
        let engine = RuntimeEngine::new(&reg, metrics.clone(), RuntimeConfig::default())
            .with_hooks(&hooks)
            .with_approvals(gate);

        engine.run(&mut session, task, &mut agent).await.unwrap();
        // Gate was consulted for "add", and the call then ran successfully.
        assert_eq!(*seen.lock().unwrap(), vec!["add".to_string()]);
        assert!(agent.observations[0].ok);
        assert_eq!(metrics.get(names::TOOL_CALLS), 1);
    }

    #[tokio::test]
    async fn ask_hook_gate_denies_blocks_call() {
        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1);
        let mut session = Session::create(&db, &clock, None).unwrap();
        let task = session.create_task("ask").unwrap();

        let mut hooks = HookRegistry::new();
        hooks.register(HookPoint::BeforeToolUse, Arc::new(AskHook));

        let mut agent = ScriptedAgent::new([
            AgentDecision::CallTool(ToolInvocation::new("add", serde_json::json!({"a":2,"b":2}))),
            AgentDecision::Complete("done anyway".into()),
        ]);
        let reg = registry();
        let metrics = Metrics::new();
        let gate = Arc::new(FixedGate {
            decision: crate::approval::ApprovalDecision::Deny,
            seen: Arc::new(std::sync::Mutex::new(Vec::new())),
        });
        let engine = RuntimeEngine::new(&reg, metrics.clone(), RuntimeConfig::default())
            .with_hooks(&hooks)
            .with_approvals(gate);

        engine.run(&mut session, task, &mut agent).await.unwrap();
        // Denied: failed observation, real tool never ran.
        assert!(!agent.observations[0].ok);
        assert!(agent.observations[0].output["error"]
            .as_str()
            .unwrap()
            .contains("approval denied"));
        assert_eq!(metrics.get(names::TOOL_CALLS), 0);
    }
}
