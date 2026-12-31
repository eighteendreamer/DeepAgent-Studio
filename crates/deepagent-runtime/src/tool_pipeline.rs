//! Canonical tool execution pipeline shared by the query loop and tests.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
#[cfg(test)]
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio_util::sync::CancellationToken;

use deepagent_core::error::Result;
use deepagent_core::id::SessionId;
use deepagent_hooks::{HookContext, HookData, HookOutcome, HookPoint, HookRegistry};
use deepagent_persistence::artifact_store::{ArtifactKind, ArtifactRecord, ArtifactStore};
use deepagent_persistence::run_control::{
    NewRunAction, NewRunApproval, RunActionState, RunControlStore,
};
use deepagent_persistence::run_store::RunStore;
use deepagent_persistence::Database;
use deepagent_tools::execution::{ExecutionPlan, ExecutionReceipt};
use deepagent_tools::permission::PermissionSet;
use deepagent_tools::{
    ToolExecutionContext, ToolInvocation, ToolObservationScope, ToolOutput, ToolRegistry,
};
use sha2::{Digest, Sha256};

use crate::approval::{ApprovalDecision, ApprovalGate, ApprovalRequest, AutoDenyGate};
use crate::checkpoint::{CheckpointManager, MutationKind};
use crate::empty_stub::ensure_non_empty_output;
use crate::events::{tool_ui_metadata, NullEventSink, RuntimeEvent, RuntimeEventSink};
use crate::tool_budget::{
    budget_tool_result, cleanup_tool_result_paths, SavedToolResult, ToolResultBudgetConfig,
};
use crate::tool_result_decorator::ToolResultDecorator;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolPipelineStage {
    Validation,
    PreToolUse,
    Permission,
    Execution,
}

#[derive(Debug, Clone)]
pub struct PreparedToolInvocation {
    plan: ExecutionPlan,
    approval_binding: Option<String>,
    pub call_id: String,
    pub name: String,
    pub arguments: serde_json::Value,
}

#[derive(Debug, Clone)]
pub struct ToolPipelineResult {
    pub execution: ExecutionReceipt,
    pub call_id: String,
    pub name: String,
    pub arguments: serde_json::Value,
    pub output: ToolOutput,
    /// Original tool value, retained only for opted-in internal consumers.
    /// Events and persistence continue to use the budgeted/decorated `output`.
    pub raw_output: Option<serde_json::Value>,
    pub duration_ms: u64,
    pub stage: ToolPipelineStage,
}

/// Execution facts awaiting observational hooks. The loop commits the result
/// to its Session before consuming this boundary; standalone callers already
/// have the normal runtime event and action projections.
pub(crate) struct ToolPipelineCompletion {
    pub result: ToolPipelineResult,
    mutation_targets: Vec<std::path::PathBuf>,
}

impl ToolPipelineCompletion {
    pub(crate) fn blocked(result: ToolPipelineResult) -> Self {
        Self {
            result,
            mutation_targets: Vec::new(),
        }
    }
}

pub enum ToolPreparation {
    /// Boxed: a prepared invocation carries a `serde_json::Value` argument
    /// payload, so it dwarfs the blocked variant that only carries a result.
    Ready(Box<PreparedToolInvocation>),
    /// Boxed for the same reason in the other direction: a pipeline result
    /// carries arguments, output and an optional raw value.
    Blocked(Box<ToolPipelineResult>),
}

impl ToolPreparation {
    /// Every blocked path goes through here so the `Blocked` payload stays boxed.
    fn blocked(result: ToolPipelineResult) -> Self {
        Self::Blocked(Box::new(result))
    }
}

#[derive(Clone)]
pub struct ToolArtifactPersistence {
    db: Arc<Database>,
    run_id: String,
}

/// Durable action projection attached to one kernel run. Registration happens
/// before any parallel execution so sequence follows model call order.
#[derive(Clone)]
pub struct ToolActionPersistence {
    db: Arc<Database>,
    run_id: String,
    turn_id: String,
    next_sequence: Arc<std::sync::atomic::AtomicU64>,
}

impl std::fmt::Debug for ToolActionPersistence {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ToolActionPersistence")
            .field("run_id", &self.run_id)
            .field("turn_id", &self.turn_id)
            .finish()
    }
}

impl ToolActionPersistence {
    pub fn new(
        db: Arc<Database>,
        run_id: impl Into<String>,
        turn_id: impl Into<String>,
    ) -> Result<Self> {
        let run_id = run_id.into();
        let next = RunControlStore::new(&db).next_action_sequence(&run_id)?;
        Ok(Self {
            db,
            run_id,
            turn_id: turn_id.into(),
            next_sequence: Arc::new(std::sync::atomic::AtomicU64::new(next)),
        })
    }

    pub(crate) fn register_invocations(
        &self,
        invocations: &mut [ToolInvocation],
        registry: &ToolRegistry,
    ) -> Result<()> {
        for invocation in invocations {
            let call_id = invocation
                .id
                .get_or_insert_with(|| format!("call_{}", deepagent_core::id::EventId::new()))
                .clone();
            let arguments = serde_json::to_vec(&invocation.arguments)?;
            let arguments_hash = format!("sha256:{:x}", Sha256::digest(arguments));
            let controls = RunControlStore::new(&self.db);
            if let Some(existing) = controls.get_action(&self.run_id, &call_id)? {
                if existing.turn_id == self.turn_id
                    && existing.tool_name == invocation.name
                    && existing.arguments_hash == arguments_hash
                {
                    continue;
                }
                return Err(deepagent_core::error::CoreError::invalid(format!(
                    "idempotency conflict for action {}/{}",
                    self.run_id, call_id
                )));
            }
            // Allocate only after the idempotency lookup. Provider retries may
            // repeat an already-recorded call id and must not create gaps in
            // the model-order sequence for later calls.
            let sequence = self
                .next_sequence
                .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let risk = registry
                .get(&invocation.name)
                .map(|spec| format!("{:?}", spec.descriptor.risk).to_ascii_lowercase())
                .unwrap_or_else(|| "unknown".to_string());
            controls.create_action(&NewRunAction {
                run_id: &self.run_id,
                turn_id: &self.turn_id,
                call_id: &call_id,
                sequence,
                tool_name: &invocation.name,
                arguments_hash: &arguments_hash,
                risk: &risk,
                parent_action_id: None,
                now: now_millis(),
            })?;
        }
        Ok(())
    }

    pub(crate) fn transition(
        &self,
        call_id: &str,
        state: RunActionState,
        blocked_reason: Option<&str>,
        result_ref: Option<&str>,
    ) -> Result<()> {
        RunControlStore::new(&self.db).transition_action(
            &self.run_id,
            call_id,
            state,
            now_millis(),
            blocked_reason,
            result_ref,
        )?;
        Ok(())
    }

    pub(crate) fn fail(&self, call_id: &str, reason: &str) -> Result<()> {
        let store = RunControlStore::new(&self.db);
        if store
            .get_action(&self.run_id, call_id)?
            .is_some_and(|action| action.state.is_terminal())
        {
            return Ok(());
        }
        self.transition(call_id, RunActionState::Failed, Some(reason), None)
    }

    /// The run has stopped at a rejected durability barrier. Preserve completed
    /// effects, but settle calls registered for a batch that could not continue.
    pub(crate) fn fail_unfinished(&self, reason: &str) -> Result<()> {
        for action in RunControlStore::new(&self.db).list_actions(&self.run_id)? {
            if !action.state.is_terminal() {
                self.fail(&action.call_id, reason)?;
            }
        }
        Ok(())
    }

    pub(crate) fn cancel(&self, call_id: &str, reason: &str) -> Result<()> {
        let store = RunControlStore::new(&self.db);
        if store
            .get_action(&self.run_id, call_id)?
            .is_some_and(|action| action.state.is_terminal())
        {
            return Ok(());
        }
        self.transition(call_id, RunActionState::Cancelled, Some(reason), None)
    }

    /// Stable approval identity for this run/action pair. The provider call id
    /// remains the action identity and is recorded in the approval row, but it
    /// must not be used as the database-wide approval primary key.
    fn approval_id(&self, call_id: &str) -> String {
        format!(
            "approval:v1:{}:{}:{}:{}",
            self.run_id.len(),
            self.run_id,
            call_id.len(),
            call_id
        )
    }

    pub(crate) fn request_approval(
        &self,
        call_id: &str,
        risk: &str,
        reason: &str,
    ) -> Result<String> {
        let approval_id = self.approval_id(call_id);
        RunControlStore::new(&self.db).request_approval(&NewRunApproval {
            approval_id: &approval_id,
            run_id: &self.run_id,
            call_id,
            scope: "single_call",
            risk,
            reason: Some(reason),
            policy_snapshot: None,
            expires_at: None,
            now: now_millis(),
        })?;
        Ok(approval_id)
    }

    pub(crate) fn approve(&self, approval_id: &str) -> Result<()> {
        RunControlStore::new(&self.db).respond_approval(
            approval_id,
            true,
            "approval_gate",
            now_millis(),
        )?;
        Ok(())
    }

    pub(crate) fn deny(&self, approval_id: &str) -> Result<()> {
        RunControlStore::new(&self.db).respond_approval(
            approval_id,
            false,
            "approval_gate",
            now_millis(),
        )?;
        Ok(())
    }
}

impl std::fmt::Debug for ToolArtifactPersistence {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ToolArtifactPersistence")
            .field("run_id", &self.run_id)
            .finish()
    }
}

impl ToolArtifactPersistence {
    pub fn new(db: Arc<Database>, run_id: impl Into<String>) -> Self {
        Self {
            db,
            run_id: run_id.into(),
        }
    }

    fn record(&self, call_id: &str, saved: &SavedToolResult) -> Result<()> {
        // Legacy RuntimeEngine runs do not own a v2 `runs` row. Keep the
        // compatibility path functional without creating orphan metadata.
        if RunStore::new(&self.db).get(&self.run_id)?.is_none() {
            return Ok(());
        }
        ArtifactStore::new(&self.db).put_new(&ArtifactRecord {
            id: saved.id.clone(),
            kind: ArtifactKind::ToolResult,
            run_id: Some(self.run_id.clone()),
            call_id: Some(call_id.to_string()),
            workspace_id: None,
            path: saved.path.to_string_lossy().to_string(),
            media_type: Some("application/json".to_string()),
            byte_size: saved.byte_size,
            digest: Some(saved.digest.clone()),
            created_at: now_millis(),
        })
    }
}

/// One post-execution contract for serial, speculative and parallel tools.
/// Only the budget publisher can supply artifact provenance; decorations and
/// tool-provided paths cannot register arbitrary files as host-owned results.
#[derive(Clone)]
pub(crate) struct ToolResultPolicy {
    session_id: SessionId,
    budget: ToolResultBudgetConfig,
    decorator: Option<Arc<dyn ToolResultDecorator>>,
    persistence: Option<ToolArtifactPersistence>,
}

impl ToolResultPolicy {
    pub(crate) fn new(
        session_id: SessionId,
        budget: ToolResultBudgetConfig,
        decorator: Option<Arc<dyn ToolResultDecorator>>,
        persistence: Option<ToolArtifactPersistence>,
    ) -> Self {
        Self {
            session_id,
            budget,
            decorator,
            persistence,
        }
    }

    pub(crate) async fn apply(&self, name: &str, call_id: &str, output: ToolOutput) -> ToolOutput {
        let mut budgeted = budget_tool_result(
            &self.budget,
            &self.session_id.to_string(),
            name,
            call_id,
            output,
        )
        .await;
        if let (Some(saved), Some(persistence)) = (&budgeted.saved, &self.persistence) {
            if let Err(error) = persistence.record(call_id, saved) {
                tracing::warn!(call_id, %error, "full tool result indexing failed before publication");
                cleanup_tool_result_paths(vec![saved.path.clone()]).await;
                budgeted.persistence_failed(&error.to_string());
            }
        }
        ensure_non_empty_output(&mut budgeted.output, name);
        if let Some(decorator) = &self.decorator {
            decorator.decorate(name, &mut budgeted.output).await;
        }
        budgeted.output
    }
}

/// Implements the invariant ordering used by Claude-compatible tool calls:
/// schema/value validation -> PreToolUse -> permission/approval -> execute ->
/// output budget -> PostToolUse/PostToolUseFailure.
pub struct ToolExecutionPipeline<'a> {
    registry: &'a ToolRegistry,
    session_id: SessionId,
    permissions: PermissionSet,
    auto_approve: bool,
    hooks: Option<&'a HookRegistry>,
    approvals: Arc<dyn ApprovalGate>,
    events: Arc<dyn RuntimeEventSink>,
    cancel: Arc<AtomicBool>,
    cancel_token: Option<CancellationToken>,
    observations: ToolObservationScope,
    timeout: Duration,
    result_policy: ToolResultPolicy,
    checkpoint: Option<Arc<CheckpointManager>>,
    action_persistence: Option<ToolActionPersistence>,
    retain_raw_output: bool,
}

impl<'a> ToolExecutionPipeline<'a> {
    pub fn new(
        registry: &'a ToolRegistry,
        session_id: SessionId,
        permissions: PermissionSet,
    ) -> Self {
        Self {
            registry,
            session_id,
            permissions,
            auto_approve: false,
            hooks: None,
            approvals: Arc::new(AutoDenyGate),
            events: Arc::new(NullEventSink),
            cancel: Arc::new(AtomicBool::new(false)),
            cancel_token: None,
            observations: ToolObservationScope::default(),
            timeout: ToolExecutionContext::DEFAULT_TIMEOUT,
            result_policy: ToolResultPolicy::new(
                session_id,
                ToolResultBudgetConfig::default(),
                None,
                None,
            ),
            checkpoint: None,
            action_persistence: None,
            retain_raw_output: false,
        }
    }

    pub fn with_hooks(mut self, hooks: Option<&'a HookRegistry>) -> Self {
        self.hooks = hooks;
        self
    }

    pub fn with_approvals(mut self, approvals: Arc<dyn ApprovalGate>) -> Self {
        self.approvals = approvals;
        self
    }

    pub fn with_events(mut self, events: Arc<dyn RuntimeEventSink>) -> Self {
        self.events = events;
        self
    }

    pub fn with_auto_approve(mut self, auto_approve: bool) -> Self {
        self.auto_approve = auto_approve;
        self
    }

    pub fn with_execution_controls(mut self, cancel: Arc<AtomicBool>, timeout: Duration) -> Self {
        self.cancel = cancel;
        self.timeout = timeout;
        self
    }

    pub fn with_execution_token(mut self, token: Option<CancellationToken>) -> Self {
        self.cancel_token = token;
        self
    }

    /// Share the owning model context across every pipeline built for a run.
    /// Standalone pipelines otherwise start with independent read evidence.
    pub fn with_observation_scope(mut self, observations: ToolObservationScope) -> Self {
        self.observations = observations;
        self
    }

    fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Acquire)
            || self
                .cancel_token
                .as_ref()
                .is_some_and(CancellationToken::is_cancelled)
    }

    fn execution_context(&self) -> ToolExecutionContext {
        // Each tool invocation receives a child token. Parent cancellation
        // still propagates into it, while a tool-local cancellation cannot
        // cancel the run or any sibling invocation.
        let token = self
            .cancel_token
            .as_ref()
            .map(CancellationToken::child_token);
        let context = if let Some(token) = token {
            ToolExecutionContext::from_token_and_flag(token, self.cancel.clone())
        } else {
            ToolExecutionContext::new(self.cancel.clone())
        };
        context.with_observation(self.observations.capture())
    }

    pub fn with_result_policy(
        mut self,
        budget: ToolResultBudgetConfig,
        decorator: Option<Arc<dyn ToolResultDecorator>>,
    ) -> Self {
        self.result_policy.budget = budget;
        self.result_policy.decorator = decorator;
        self
    }

    pub fn with_checkpoint(mut self, checkpoint: Option<Arc<CheckpointManager>>) -> Self {
        self.checkpoint = checkpoint;
        self
    }

    pub fn with_artifact_persistence(
        mut self,
        persistence: Option<ToolArtifactPersistence>,
    ) -> Self {
        self.result_policy.persistence = persistence;
        self
    }

    pub fn with_action_persistence(mut self, persistence: Option<ToolActionPersistence>) -> Self {
        self.action_persistence = persistence;
        self
    }

    /// Preserve the original JSON for internal consumers that need exit status
    /// and diagnostics. Events and durable results still use the budgeted value.
    pub fn with_raw_output(mut self, retain: bool) -> Self {
        self.retain_raw_output = retain;
        self
    }

    async fn fire(&self, point: HookPoint, data: HookData) -> Result<HookOutcome> {
        self.events.checkpoint()?;
        match self.hooks {
            Some(hooks) => {
                hooks
                    .dispatch_with_context(
                        &HookContext::new(self.session_id, point, data),
                        self.execution_context(),
                    )
                    .await
            }
            None => Ok(HookOutcome::Continue),
        }
    }

    pub async fn prepare(
        &self,
        mut invocation: ToolInvocation,
        before_override: Option<HookOutcome>,
    ) -> Result<ToolPreparation> {
        let call_id = invocation
            .id
            .clone()
            .unwrap_or_else(|| format!("call_{}", deepagent_core::id::EventId::new()));
        invocation.id = Some(call_id.clone());
        let result = self.prepare_inner(invocation, before_override).await;
        if let Err(error @ deepagent_core::error::CoreError::Persistence(_)) = &result {
            if let Some(persistence) = &self.action_persistence {
                if let Err(finalization) =
                    persistence.fail(&call_id, "tool preparation persistence failed")
                {
                    return Err(deepagent_core::error::CoreError::Persistence(format!(
                        "{error}; action finalization also failed: {finalization}"
                    )));
                }
            }
        }
        result
    }

    async fn prepare_inner(
        &self,
        mut invocation: ToolInvocation,
        before_override: Option<HookOutcome>,
    ) -> Result<ToolPreparation> {
        self.events.checkpoint()?;
        let call_id = invocation
            .id
            .clone()
            .unwrap_or_else(|| format!("call_{}", deepagent_core::id::EventId::new()));
        let name = invocation.name.clone();

        if self.is_cancelled() {
            return Ok(ToolPreparation::blocked(self.blocked(
                call_id,
                name,
                invocation.arguments,
                "tool execution cancelled by user".to_string(),
                "cancelled",
                ToolPipelineStage::Execution,
                false,
            )?));
        }

        // Sentinel from the stream decoder: the provider emitted argument
        // bytes that were not valid JSON. Reject deterministically BEFORE
        // schema validation so no hook, permission check, or process ever
        // sees fabricated arguments — the model receives a paired failure.
        if invocation
            .arguments
            .get("__invalid_tool_arguments__")
            .is_some()
        {
            let parse_error = invocation
                .arguments
                .get("parse_error")
                .and_then(|value| value.as_str())
                .unwrap_or("invalid JSON");
            return Ok(ToolPreparation::blocked(self.blocked(
                call_id,
                name,
                invocation.arguments.clone(),
                format!("model produced invalid tool argument JSON ({parse_error}); the call was not executed — retry with valid JSON arguments"),
                "input_validation_error",
                ToolPipelineStage::Validation,
                false,
            )?));
        }

        let validated = match self
            .registry
            .validate_invocation(&name, invocation.arguments.clone())
        {
            Ok(value) => value,
            Err(error) => {
                return Ok(ToolPreparation::blocked(self.blocked(
                    call_id,
                    name,
                    invocation.arguments,
                    error.to_string(),
                    "input_validation_error",
                    ToolPipelineStage::Validation,
                    false,
                )?));
            }
        };
        invocation.arguments = validated.arguments;
        if let Some(persistence) = self.action_persistence.as_ref() {
            persistence.transition(&call_id, RunActionState::Prepared, None, None)?;
        }

        let before = match before_override {
            Some(outcome) => outcome,
            None => {
                self.fire(
                    HookPoint::BeforeToolUse,
                    HookData::before_tool_with_id(
                        name.clone(),
                        invocation.arguments.clone(),
                        Some(call_id.clone()),
                    ),
                )
                .await?
            }
        };
        if self.is_cancelled() {
            return Ok(ToolPreparation::blocked(self.blocked(
                call_id,
                name,
                invocation.arguments,
                "tool execution cancelled by user".to_string(),
                "cancelled",
                ToolPipelineStage::Execution,
                false,
            )?));
        }
        let mut hook_prompt = None;
        match before {
            HookOutcome::Continue | HookOutcome::AsyncPending { .. } => {}
            HookOutcome::Modify { updated_input, .. } => {
                match self.registry.validate_invocation(&name, updated_input) {
                    Ok(value) => invocation.arguments = value.arguments,
                    Err(error) => {
                        return Ok(ToolPreparation::blocked(self.blocked(
                            call_id,
                            name,
                            invocation.arguments,
                            format!("hook produced invalid tool input: {error}"),
                            "hook_validation_error",
                            ToolPipelineStage::PreToolUse,
                            false,
                        )?));
                    }
                }
            }
            HookOutcome::Deny { reason, .. } => {
                return Ok(ToolPreparation::blocked(self.blocked(
                    call_id,
                    name,
                    invocation.arguments,
                    format!("blocked by hook: {reason}"),
                    "hook_denied",
                    ToolPipelineStage::PreToolUse,
                    false,
                )?));
            }
            HookOutcome::Ask { reason, .. } => {
                hook_prompt = Some(reason);
            }
        }

        // Permission capabilities are checked independently from approval.
        let spec = match self.registry.check(&name, &self.permissions, true) {
            Ok(spec) => spec,
            Err(error) => {
                return Ok(ToolPreparation::blocked(self.blocked(
                    call_id,
                    name,
                    invocation.arguments,
                    error.to_string(),
                    "permission_denied",
                    ToolPipelineStage::Permission,
                    false,
                )?));
            }
        };
        let constraint = match spec.tool.approval_constraint(&invocation.arguments) {
            Ok(value) => value,
            Err(error) => {
                return Ok(ToolPreparation::blocked(self.blocked(
                    call_id,
                    name,
                    invocation.arguments,
                    error.to_string(),
                    "permission_denied",
                    ToolPipelineStage::Permission,
                    false,
                )?))
            }
        };
        let explicit = constraint.as_ref().and_then(|c| c.prompt.as_ref());
        if spec.descriptor.risk.requires_approval() || hook_prompt.is_some() || explicit.is_some() {
            let risk = if hook_prompt.is_some() {
                "hook"
            } else {
                "high"
            };
            let reason = match (hook_prompt, explicit) {
                (Some(hook), Some(prompt)) => format!("{hook} · {prompt}"),
                (Some(hook), None) => hook,
                (None, Some(prompt)) => prompt.clone(),
                (None, None) => format!("high-risk tool '{name}' requires approval"),
            };
            if let Some(blocked) = self
                .request_approval(
                    &call_id,
                    &name,
                    &invocation.arguments,
                    reason,
                    risk,
                    constraint.as_ref(),
                )
                .await?
            {
                return Ok(ToolPreparation::blocked(blocked));
            }
        }

        if self.is_cancelled() {
            return Ok(ToolPreparation::blocked(self.blocked(
                call_id,
                name,
                invocation.arguments,
                "tool execution cancelled by user".to_string(),
                "cancelled",
                ToolPipelineStage::Execution,
                false,
            )?));
        }

        Ok(ToolPreparation::Ready(Box::new(PreparedToolInvocation {
            plan: ExecutionPlan::new(&name),
            approval_binding: constraint.map(|c| c.binding),
            call_id,
            name,
            arguments: invocation.arguments,
        })))
    }

    async fn request_approval(
        &self,
        call_id: &str,
        name: &str,
        arguments: &serde_json::Value,
        reason: String,
        risk: &str,
        constraint: Option<&deepagent_tools::ToolApprovalConstraint>,
    ) -> Result<Option<ToolPipelineResult>> {
        let explicit = constraint.is_some_and(|c| c.prompt.is_some());
        let permission_hook = self
            .fire(
                HookPoint::PermissionRequest,
                HookData::Permission {
                    tool: name.to_string(),
                    arguments: arguments.clone(),
                    reason: reason.clone(),
                },
            )
            .await?;
        if let HookOutcome::Deny {
            reason: hook_reason,
            ..
        } = permission_hook
        {
            return Ok(Some(self.blocked(
                call_id.to_string(),
                name.to_string(),
                arguments.clone(),
                hook_reason,
                "permission_hook_denied",
                ToolPipelineStage::Permission,
                false,
            )?));
        }
        if self.auto_approve && !explicit {
            return Ok(None);
        }
        self.events.emit(RuntimeEvent::ToolBlocked {
            name: name.to_string(),
            reason: reason.clone(),
            needs_approval: true,
        });
        let approval_id = self
            .action_persistence
            .as_ref()
            .map(|persistence| persistence.request_approval(call_id, risk, &reason))
            .transpose()?
            .unwrap_or_else(|| call_id.to_string());
        let cancellation_wait = self.execution_context();
        let request = ApprovalRequest {
            call_id: approval_id.clone(),
            tool: name.to_string(),
            reason: reason.clone(),
            risk: risk.to_string(),
            arguments: arguments.clone(),
        };
        let response = if explicit {
            self.approvals.request_explicit(request)
        } else {
            self.approvals.request(request)
        };
        let revoked = async {
            match constraint {
                Some(c) => c.revoked.cancelled().await,
                None => std::future::pending::<()>().await,
            }
        };
        let decision = tokio::select! {
            biased;
            _ = revoked => {
                if let Some(persistence) = self.action_persistence.as_ref() {
                    persistence.deny(&approval_id)?;
                }
                return Ok(Some(self.blocked(
                    call_id.to_string(),
                    name.to_string(),
                    arguments.clone(),
                    "Tool approval revoked because permissions or target changed".to_string(),
                    "approval_revoked",
                    ToolPipelineStage::Permission,
                    false,
                )?));
            }
            decision = response => decision,
            _ = cancellation_wait.cancelled() => {
                return Ok(Some(self.blocked(
                    call_id.to_string(),
                    name.to_string(),
                    arguments.clone(),
                    "tool approval cancelled by user".to_string(),
                    "cancelled",
                    ToolPipelineStage::Execution,
                    false,
                )?));
            }
        };
        Ok(match decision {
            ApprovalDecision::Allow => {
                if let Some(persistence) = self.action_persistence.as_ref() {
                    persistence.approve(&approval_id)?;
                }
                None
            }
            ApprovalDecision::Deny => {
                if let Some(persistence) = self.action_persistence.as_ref() {
                    persistence.deny(&approval_id)?;
                }
                Some(self.blocked(
                    call_id.to_string(),
                    name.to_string(),
                    arguments.clone(),
                    format!("approval denied: {reason}"),
                    "approval_denied",
                    ToolPipelineStage::Permission,
                    false,
                )?)
            }
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn blocked(
        &self,
        call_id: String,
        name: String,
        arguments: serde_json::Value,
        reason: String,
        error_type: &str,
        stage: ToolPipelineStage,
        needs_approval: bool,
    ) -> Result<ToolPipelineResult> {
        if let Some(persistence) = self.action_persistence.as_ref() {
            if error_type == "cancelled" {
                persistence.cancel(&call_id, &reason)?;
            } else {
                persistence.fail(&call_id, &reason)?;
            }
        }
        self.events.emit(RuntimeEvent::ToolBlocked {
            name: name.clone(),
            reason: reason.clone(),
            needs_approval,
        });
        let mut output = ToolOutput::failure(reason).with_error_type(error_type);
        let execution = ExecutionPlan::new(&name).finish(&output, self.is_cancelled());
        execution.annotate_failure(&mut output);
        Ok(ToolPipelineResult {
            execution,
            call_id,
            name,
            arguments,
            output,
            raw_output: None,
            duration_ms: 0,
            stage,
        })
    }

    pub async fn execute_prepared(
        &self,
        prepared: PreparedToolInvocation,
    ) -> Result<ToolPipelineResult> {
        let completion = self.execute_prepared_deferred(prepared).await?;
        self.post_execution(&completion).await?;
        Ok(completion.result)
    }

    /// Execute and finalize the action without entering fallible post hooks.
    /// Session owners must record `result` before calling `post_execution`.
    pub(crate) async fn execute_prepared_deferred(
        &self,
        mut prepared: PreparedToolInvocation,
    ) -> Result<ToolPipelineCompletion> {
        if let Err(error) = self.events.checkpoint() {
            return self
                .complete_prepared_inner(prepared, Err(error), 0, false, Vec::new())
                .await;
        }
        if let Some(persistence) = self.action_persistence.as_ref() {
            persistence.transition(&prepared.call_id, RunActionState::Running, None, None)?;
        }
        let mut mutation_targets = Vec::new();
        if let Some(checkpoint) = self.checkpoint.as_ref() {
            for path in mutation_paths(&prepared.name, &prepared.arguments) {
                let target = checkpoint.normalize_target(&path)?;
                // A batch can only create a new directory. Never back up an
                // existing tree (or follow its links) on a rejected collision.
                if prepared.name == "artifact_task"
                    && !matches!(std::fs::symlink_metadata(&target), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
                {
                    continue;
                }
                mutation_targets.push(target);
                checkpoint.capture_before(path)?;
            }
        }
        let metadata = tool_ui_metadata(&prepared.name, &prepared.arguments, None);
        self.events.emit(RuntimeEvent::ToolStarted {
            name: prepared.name.clone(),
            call_id: prepared.call_id.clone(),
            arguments: prepared.arguments.clone(),
            tool_kind: metadata.tool_kind,
            file_path: metadata.file_path,
            summary: metadata.summary,
            meta: metadata.meta,
        });
        if let Err(error) = self.events.checkpoint() {
            return self
                .complete_prepared_inner(prepared, Err(error), 0, false, mutation_targets)
                .await;
        }
        let started = Instant::now();
        // The budget reaches a tool as data, which means a tool is free to ignore
        // it; this is the only place that can actually enforce it. Without it one
        // stuck tool holds the run open forever and the UI row spins.
        let enforce_budget = self
            .registry
            .get(&prepared.name)
            .is_none_or(|spec| spec.tool.bounded_by_run_timeout());
        let invocation = self.registry.invoke_with_plan(
            &prepared.name,
            prepared.arguments.clone(),
            &self.permissions,
            true,
            Some(
                self.execution_context()
                    .with_timeout(self.timeout)
                    .with_approval_binding(prepared.approval_binding.clone()),
            ),
            &mut prepared.plan,
        );
        let result = if enforce_budget {
            match tokio::time::timeout(self.timeout, invocation).await {
                Ok(result) => result,
                Err(_elapsed) => {
                    let mut output = ToolOutput::failure(format!(
                    "tool '{}' exceeded its {} ms budget and was abandoned; its work may still \
                     be finishing in the background",
                    prepared.name,
                    self.timeout.as_millis()
                    ));
                    output.value["timed_out"] = true.into();
                    Ok(output)
                }
            }
        } else {
            invocation.await
        };
        let duration_ms = started.elapsed().as_millis() as u64;
        self.complete_prepared_inner(prepared, result, duration_ms, false, mutation_targets)
            .await
    }

    /// Commit an attempt-local read-only execution after the provider stream
    /// succeeds. The invocation has already passed `prepare`; this method makes
    /// the previously private result visible through the normal budget,
    /// decorator, event and PostToolUse stages.
    pub async fn complete_prepared(
        &self,
        prepared: PreparedToolInvocation,
        result: Result<ToolOutput>,
        duration_ms: u64,
    ) -> Result<ToolPipelineResult> {
        let completion = self
            .complete_prepared_deferred(prepared, result, duration_ms)
            .await?;
        self.post_execution(&completion).await?;
        Ok(completion.result)
    }

    pub(crate) async fn complete_prepared_deferred(
        &self,
        mut prepared: PreparedToolInvocation,
        mut result: Result<ToolOutput>,
        duration_ms: u64,
    ) -> Result<ToolPipelineCompletion> {
        let speculative_safe = self.registry.get(&prepared.name).is_some_and(|spec| {
            spec.descriptor.risk == deepagent_tools::permission::RiskLevel::Safe
                && spec.tool.is_concurrency_safe(&prepared.arguments)
        });
        if !speculative_safe {
            return Err(deepagent_core::error::CoreError::invalid(format!(
                "tool '{}' is not eligible for speculative completion",
                prepared.name
            )));
        }
        prepared.plan.execute()?;
        if let (Some(spec), Ok(output)) = (self.registry.get(&prepared.name), &mut result) {
            prepared.plan.verify_result(spec.tool.as_ref(), output);
        }
        self.complete_prepared_inner(prepared, result, duration_ms, true, Vec::new())
            .await
    }

    async fn complete_prepared_inner(
        &self,
        prepared: PreparedToolInvocation,
        result: Result<ToolOutput>,
        duration_ms: u64,
        emit_started: bool,
        mutation_targets: Vec<std::path::PathBuf>,
    ) -> Result<ToolPipelineCompletion> {
        if emit_started {
            if let Some(persistence) = self.action_persistence.as_ref() {
                persistence.transition(&prepared.call_id, RunActionState::Running, None, None)?;
            }
            let metadata = tool_ui_metadata(&prepared.name, &prepared.arguments, None);
            self.events.emit(RuntimeEvent::ToolStarted {
                name: prepared.name.clone(),
                call_id: prepared.call_id.clone(),
                arguments: prepared.arguments.clone(),
                tool_kind: metadata.tool_kind,
                file_path: metadata.file_path,
                summary: metadata.summary,
                meta: metadata.meta,
            });
        }
        let mut output = match result {
            Ok(output) => output,
            Err(error) => ToolOutput::failure(error.to_string()),
        };
        let raw_output = self.retain_raw_output.then(|| output.value.clone());
        let execution = prepared.plan.finish(&output, self.is_cancelled());
        if let Some(checkpoint) = self
            .checkpoint
            .as_ref()
            .filter(|_| !mutation_targets.is_empty())
        {
            let checkpoint = Arc::clone(checkpoint);
            let targets = mutation_targets.clone();
            match tokio::task::spawn_blocking(move || checkpoint.capture_after(&targets)).await {
                Ok(Ok(())) => {}
                Ok(Err(error)) => tracing::warn!(%error, "failed to persist turn change review"),
                Err(error) => tracing::warn!(%error, "turn change review worker failed"),
            }
        }
        output = self
            .result_policy
            .apply(&prepared.name, &prepared.call_id, output)
            .await;
        execution.annotate_failure(&mut output);
        if matches!(prepared.name.as_str(), "bash" | "shell" | "exec_command")
            || output
                .value
                .get("truncated")
                .and_then(serde_json::Value::as_bool)
                == Some(true)
        {
            let output_bytes = output
                .value
                .get("output_bytes")
                .and_then(serde_json::Value::as_u64)
                .map_or_else(
                    || serde_json::to_vec(&output.value).map_or(0, |bytes| bytes.len()),
                    |bytes| bytes as usize,
                );
            if let Some(object) = output.value.as_object_mut() {
                object.insert("duration_ms".to_string(), serde_json::json!(duration_ms));
                object.insert("output_bytes".to_string(), serde_json::json!(output_bytes));
            }
        }

        let mut metadata =
            tool_ui_metadata(&prepared.name, &prepared.arguments, Some(&output.value))
                .with_client_metadata(output.client_metadata.as_ref());
        metadata.meta.get_or_insert_with(|| serde_json::json!({}))["harness_execution"] =
            serde_json::json!(&execution);
        self.events.emit(RuntimeEvent::ToolCompleted {
            content: output.content.clone(),
            name: prepared.name.clone(),
            call_id: prepared.call_id.clone(),
            ok: output.ok,
            output: output.value.clone(),
            duration_ms,
            tool_kind: metadata.tool_kind,
            file_path: metadata.file_path,
            summary: metadata.summary,
            meta: metadata.meta,
        });
        if let Some(persistence) = self.action_persistence.as_ref() {
            if output.ok {
                persistence.transition(&prepared.call_id, RunActionState::Completed, None, None)?;
            } else if self.is_cancelled() {
                persistence.cancel(&prepared.call_id, "tool execution observed cancellation")?;
            } else {
                persistence.fail(&prepared.call_id, "tool execution failed")?;
            }
        }

        Ok(ToolPipelineCompletion {
            result: ToolPipelineResult {
                execution,
                call_id: prepared.call_id,
                name: prepared.name,
                arguments: prepared.arguments,
                output,
                raw_output,
                duration_ms,
                stage: ToolPipelineStage::Execution,
            },
            mutation_targets,
        })
    }

    /// Hook failure stops further use, not an execution that already happened.
    /// Do not rewrite its action or replace its real result with a hook error.
    pub(crate) async fn post_execution(&self, completion: &ToolPipelineCompletion) -> Result<()> {
        self.events.checkpoint()?;
        let result = &completion.result;
        if result.stage != ToolPipelineStage::Execution {
            return Ok(());
        }
        self.fire(
            if result.output.ok {
                HookPoint::AfterToolUse
            } else {
                HookPoint::PostToolUseFailure
            },
            HookData::after_tool_with_result(
                result.name.clone(),
                result.arguments.clone(),
                Some(result.call_id.clone()),
                result.output.ok,
                result.output.value.clone(),
            ),
        )
        .await?;
        if result.output.ok {
            self.fire_file_changed_hooks(&completion.mutation_targets)
                .await?;
        }
        Ok(())
    }

    async fn fire_file_changed_hooks(&self, mutation_targets: &[std::path::PathBuf]) -> Result<()> {
        let Some(checkpoint) = self.checkpoint.as_ref() else {
            return Ok(());
        };
        if mutation_targets.is_empty() {
            return Ok(());
        }
        let target_set = mutation_targets.iter().cloned().collect::<HashSet<_>>();
        for evidence in checkpoint.mutation_evidence()? {
            if target_set.contains(&evidence.path) && evidence.kind != MutationKind::Unchanged {
                self.fire(
                    HookPoint::FileChanged,
                    HookData::FileChange {
                        path: evidence.path.to_string_lossy().to_string(),
                        kind: mutation_kind_label(evidence.kind).to_string(),
                    },
                )
                .await?;
            }
        }
        Ok(())
    }

    pub async fn execute(&self, invocation: ToolInvocation) -> Result<ToolPipelineResult> {
        match self.prepare(invocation, None).await? {
            ToolPreparation::Ready(prepared) => self.execute_prepared(*prepared).await,
            ToolPreparation::Blocked(result) => Ok(*result),
        }
    }

    /// Execute a host-generated invocation through the same durable action
    /// projection and policy pipeline as model-generated calls. Cloning the
    /// run's persistence shares its sequence allocator; no second ledger is made.
    pub async fn execute_registered(
        &self,
        mut invocation: ToolInvocation,
    ) -> Result<ToolPipelineResult> {
        if let Some(persistence) = &self.action_persistence {
            persistence
                .register_invocations(std::slice::from_mut(&mut invocation), self.registry)?;
        }
        self.execute(invocation).await
    }
}

fn now_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

fn mutation_paths(name: &str, arguments: &serde_json::Value) -> Vec<std::path::PathBuf> {
    match name {
        "write_file" | "edit_file" | "multi_edit" | "apply_patch" | "delete_path" => arguments
            .get("path")
            .and_then(|value| value.as_str())
            .map(std::path::PathBuf::from)
            .into_iter()
            .collect(),
        "artifact_task" => arguments
            .get("output_root")
            .and_then(serde_json::Value::as_str)
            .map(std::path::PathBuf::from)
            .into_iter()
            .collect(),
        "move_path" => ["source", "destination"]
            .into_iter()
            .filter_map(|key| arguments.get(key).and_then(serde_json::Value::as_str))
            .map(std::path::PathBuf::from)
            .collect(),
        _ => Vec::new(),
    }
}

fn mutation_kind_label(kind: MutationKind) -> &'static str {
    match kind {
        MutationKind::Created => "created",
        MutationKind::Modified => "modified",
        MutationKind::Deleted => "deleted",
        MutationKind::Unchanged => "unchanged",
    }
}

trait ToolOutputErrorType {
    fn with_error_type(self, error_type: &str) -> Self;
}

impl ToolOutputErrorType for ToolOutput {
    fn with_error_type(mut self, error_type: &str) -> Self {
        if let Some(object) = self.value.as_object_mut() {
            object.insert("error_type".to_string(), serde_json::json!(error_type));
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use deepagent_core::clock::Timestamp;
    use deepagent_hooks::{Hook, HookContext};
    use deepagent_persistence::event_store::EventStore;
    use deepagent_persistence::run_control::{ApprovalState, RunActionState, RunControlStore};
    use deepagent_persistence::run_store::RunStore;
    use deepagent_tools::{PermissionSet, RiskLevel, Tool, ToolDescriptor};
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[test]
    fn artifact_task_checkpoints_only_its_new_project_output() {
        let mut args = serde_json::json!({"input_root":"external","operation":"inventory"});
        assert!(mutation_paths("artifact_task", &args).is_empty());
        args["output_root"] = "reports".into();
        assert_eq!(
            mutation_paths("artifact_task", &args),
            [std::path::PathBuf::from("reports")]
        );
    }

    struct CountingTool {
        calls: Arc<AtomicUsize>,
        risk: RiskLevel,
    }

    struct WriteFileProbeTool;

    struct DelayedTool {
        completions: Arc<Mutex<Vec<String>>>,
    }

    struct CancellationAwareTool;

    struct WaitForCancellationTool {
        started: Arc<tokio::sync::Notify>,
    }

    #[async_trait]
    impl Tool for CountingTool {
        fn descriptor(&self) -> ToolDescriptor {
            ToolDescriptor {
                name: "counting".into(),
                description: "test".into(),
                parameters: serde_json::json!({
                    "type": "object",
                    "required": ["value"],
                    "properties": { "value": { "type": "string" } },
                    "additionalProperties": false
                }),
                risk: self.risk,
                required_permissions: PermissionSet::read_only(),
            }
        }

        async fn invoke(&self, arguments: serde_json::Value) -> Result<ToolOutput> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            Ok(ToolOutput::success(arguments))
        }
    }

    #[async_trait]
    impl Tool for WriteFileProbeTool {
        fn descriptor(&self) -> ToolDescriptor {
            ToolDescriptor {
                name: "write_file".into(),
                description: "writes a file for pipeline tests".into(),
                parameters: serde_json::json!({
                    "type": "object",
                    "required": ["path", "content"],
                    "properties": {
                        "path": { "type": "string" },
                        "content": { "type": "string" }
                    },
                    "additionalProperties": false
                }),
                risk: RiskLevel::Medium,
                required_permissions: PermissionSet::developer(),
            }
        }

        async fn invoke(&self, arguments: serde_json::Value) -> Result<ToolOutput> {
            let path = arguments["path"].as_str().unwrap();
            let content = arguments["content"].as_str().unwrap();
            if let Some(parent) = std::path::Path::new(path).parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            std::fs::write(path, content).unwrap();
            Ok(ToolOutput::success(serde_json::json!({ "path": path })))
        }
    }

    #[async_trait]
    impl Tool for DelayedTool {
        fn descriptor(&self) -> ToolDescriptor {
            ToolDescriptor {
                name: "delayed".into(),
                description: "records completion order".into(),
                parameters: serde_json::json!({
                    "type": "object",
                    "required": ["label", "delay_ms"],
                    "properties": {
                        "label": { "type": "string" },
                        "delay_ms": { "type": "integer", "minimum": 0 }
                    },
                    "additionalProperties": false
                }),
                risk: RiskLevel::Safe,
                required_permissions: PermissionSet::read_only(),
            }
        }

        async fn invoke(&self, arguments: serde_json::Value) -> Result<ToolOutput> {
            let delay = arguments["delay_ms"].as_u64().unwrap();
            let label = arguments["label"].as_str().unwrap().to_string();
            tokio::time::sleep(Duration::from_millis(delay)).await;
            self.completions
                .lock()
                .unwrap_or_else(|poison| poison.into_inner())
                .push(label.clone());
            Ok(ToolOutput::success(serde_json::json!({ "label": label })))
        }
    }

    #[async_trait]
    impl Tool for CancellationAwareTool {
        fn descriptor(&self) -> ToolDescriptor {
            ToolDescriptor {
                name: "cancellation_aware".into(),
                description: "observes the execution cancellation flag".into(),
                parameters: serde_json::json!({ "type": "object" }),
                risk: RiskLevel::Safe,
                required_permissions: PermissionSet::read_only(),
            }
        }

        async fn invoke(&self, _arguments: serde_json::Value) -> Result<ToolOutput> {
            unreachable!("the context-aware implementation must be used")
        }

        async fn invoke_with_context(
            &self,
            _arguments: serde_json::Value,
            context: ToolExecutionContext,
        ) -> Result<ToolOutput> {
            assert!(context.is_cancelled());
            Ok(ToolOutput::failure("cancelled before side effect"))
        }
    }

    #[async_trait]
    impl Tool for WaitForCancellationTool {
        fn descriptor(&self) -> ToolDescriptor {
            ToolDescriptor {
                name: "wait_for_cancellation".into(),
                description: "waits until the run is cancelled".into(),
                parameters: serde_json::json!({"type": "object"}),
                risk: RiskLevel::Safe,
                required_permissions: PermissionSet::read_only(),
            }
        }

        async fn invoke(&self, _arguments: serde_json::Value) -> Result<ToolOutput> {
            unreachable!("the context-aware implementation must be used")
        }

        async fn invoke_with_context(
            &self,
            _arguments: serde_json::Value,
            context: ToolExecutionContext,
        ) -> Result<ToolOutput> {
            self.started.notify_one();
            context.cancelled().await;
            Err(deepagent_core::error::CoreError::other(
                "tool cancelled by run",
            ))
        }
    }

    struct CountingHook(Arc<AtomicUsize>);

    struct FileChangeHook(Arc<Mutex<Vec<(String, String)>>>);

    #[async_trait]
    impl Hook for CountingHook {
        fn name(&self) -> &str {
            "counting-hook"
        }

        async fn run(&self, _ctx: &HookContext) -> Result<HookOutcome> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(HookOutcome::Continue)
        }
    }

    #[async_trait]
    impl Hook for FileChangeHook {
        fn name(&self) -> &str {
            "file-change-hook"
        }

        async fn run(&self, ctx: &HookContext) -> Result<HookOutcome> {
            if let HookData::FileChange { path, kind } = &ctx.data {
                self.0
                    .lock()
                    .unwrap_or_else(|p| p.into_inner())
                    .push((path.clone(), kind.clone()));
            }
            Ok(HookOutcome::Continue)
        }
    }

    struct CountingApproval(Arc<AtomicUsize>);

    struct PersistingApproval {
        db: Arc<Database>,
        approved: bool,
    }

    #[async_trait]
    impl ApprovalGate for CountingApproval {
        async fn request(&self, _request: ApprovalRequest) -> ApprovalDecision {
            self.0.fetch_add(1, Ordering::SeqCst);
            ApprovalDecision::Allow
        }
    }

    #[async_trait]
    impl ApprovalGate for PersistingApproval {
        async fn request(&self, request: ApprovalRequest) -> ApprovalDecision {
            RunControlStore::new(&self.db)
                .respond_approval(
                    &request.call_id,
                    self.approved,
                    "test_external_client",
                    now_millis(),
                )
                .unwrap();
            if self.approved {
                ApprovalDecision::Allow
            } else {
                ApprovalDecision::Deny
            }
        }
    }

    fn registry(risk: RiskLevel, calls: Arc<AtomicUsize>) -> ToolRegistry {
        let mut registry = ToolRegistry::new();
        registry
            .register(Arc::new(CountingTool { calls, risk }))
            .unwrap();
        registry
    }

    fn action_fixture(registry: &ToolRegistry) -> (Arc<Database>, ToolActionPersistence) {
        let db = Arc::new(Database::open_in_memory().unwrap());
        let session_id = SessionId::new();
        EventStore::new(&db)
            .create_session(session_id, None, Timestamp::from_millis(1))
            .unwrap();
        RunStore::new(&db)
            .create(
                "run-action-test",
                &session_id.to_string(),
                Some("turn-1"),
                1,
            )
            .unwrap();
        let persistence =
            ToolActionPersistence::new(db.clone(), "run-action-test", "turn-1").unwrap();
        assert!(
            registry.get("counting").is_some()
                || registry.get("delayed").is_some()
                || registry.get("cancellation_aware").is_some()
                || registry.get("wait_for_cancellation").is_some()
        );
        (db, persistence)
    }

    fn result_policy_fixture(dir: &std::path::Path) -> (Arc<Database>, ToolResultPolicy) {
        let db = Arc::new(Database::open_in_memory().unwrap());
        let session_id = SessionId::new();
        EventStore::new(&db)
            .create_session(session_id, None, Timestamp::from_millis(1))
            .unwrap();
        RunStore::new(&db)
            .create("result-run", &session_id.to_string(), None, 1)
            .unwrap();
        let policy = ToolResultPolicy::new(
            session_id,
            ToolResultBudgetConfig {
                output_dir: dir.to_owned(),
                max_tokens: 1,
                preview_tokens: 1,
                ..Default::default()
            },
            None,
            Some(ToolArtifactPersistence::new(db.clone(), "result-run")),
        );
        (db, policy)
    }

    #[tokio::test]
    async fn result_policy_indexes_immutable_bytes_and_preserves_repeated_call_id_outputs() {
        let dir = tempfile::tempdir().unwrap();
        let (db, policy) = result_policy_fixture(dir.path());
        let mut outputs = Vec::new();
        for marker in ["FIRST_RESULT", "SECOND_RESULT"] {
            outputs.push(
                policy
                    .apply(
                        "test",
                        "same-call",
                        ToolOutput::success(serde_json::json!({"marker":marker})),
                    )
                    .await,
            );
        }
        let records = ArtifactStore::new(&db).list_for_run("result-run").unwrap();
        assert_eq!(records.len(), 2);
        assert_ne!(records[0].path, records[1].path);
        assert_ne!(records[0].id, records[1].id);
        for (output, marker) in outputs.iter().zip(["FIRST_RESULT", "SECOND_RESULT"]) {
            let path = output.value["saved_path"].as_str().unwrap();
            let record = records.iter().find(|record| record.path == path).unwrap();
            let bytes = std::fs::read(path).unwrap();
            assert!(String::from_utf8_lossy(&bytes).contains(marker));
            assert_eq!(record.byte_size, bytes.len() as i64);
            assert_eq!(
                record.digest.as_deref(),
                Some(format!("sha256:{:x}", Sha256::digest(&bytes)).as_str())
            );
            assert_eq!(record.call_id.as_deref(), Some("same-call"));
            assert_eq!(
                record.id,
                std::path::Path::new(path)
                    .file_stem()
                    .unwrap()
                    .to_str()
                    .unwrap()
            );
        }
    }

    #[tokio::test]
    async fn result_policy_index_failure_does_not_publish_a_stale_reference() {
        let dir = tempfile::tempdir().unwrap();
        let (db, policy) = result_policy_fixture(dir.path());
        db.with_conn(|connection| {
            connection
                .execute_batch(
                    "CREATE TRIGGER reject_result_index BEFORE INSERT ON artifacts
                 BEGIN SELECT RAISE(ABORT, 'fixture: result index unavailable'); END;",
                )
                .map_err(|error| deepagent_core::error::CoreError::other(error.to_string()))?;
            Ok(())
        })
        .unwrap();
        let output = policy
            .apply(
                "test",
                "call",
                ToolOutput::success(serde_json::json!({"content":"full output"})),
            )
            .await;
        assert!(output.ok);
        assert!(output.truncated);
        assert!(output.value["saved_path"].is_null());
        assert!(output.value["persistence_error"]
            .as_str()
            .unwrap()
            .contains("result index unavailable"));
        assert!(!output.value.to_string().contains("full output saved"));
        assert!(ArtifactStore::new(&db)
            .list_for_run("result-run")
            .unwrap()
            .is_empty());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[tokio::test]
    async fn result_policy_never_indexes_or_removes_tool_provided_saved_paths() {
        let dir = tempfile::tempdir().unwrap();
        let foreign = dir.path().join("foreign.txt");
        std::fs::write(&foreign, "foreign bytes").unwrap();
        let (db, policy) = result_policy_fixture(&dir.path().join("host-results"));
        let mut output =
            ToolOutput::success(serde_json::json!({"saved_path":foreign,"truncated":true}));
        output.truncated = true;
        policy.apply("test", "call", output).await;
        assert_eq!(std::fs::read_to_string(foreign).unwrap(), "foreign bytes");
        assert!(ArtifactStore::new(&db)
            .list_for_run("result-run")
            .unwrap()
            .is_empty());
        assert!(!dir.path().join("host-results").exists());
    }

    #[test]
    fn audit_distinct_runs_can_approve_the_same_provider_call_id_independently() {
        let registry = registry(RiskLevel::High, Arc::new(AtomicUsize::new(0)));
        let (db, first) = action_fixture(&registry);
        let second_session = SessionId::new();
        EventStore::new(&db)
            .create_session(second_session, None, Timestamp::from_millis(2))
            .unwrap();
        RunStore::new(&db)
            .create(
                "run-action-second",
                &second_session.to_string(),
                Some("turn-2"),
                2,
            )
            .unwrap();
        let second = ToolActionPersistence::new(db.clone(), "run-action-second", "turn-2").unwrap();
        let invocation = ToolInvocation::new("counting", serde_json::json!({"value":"audit"}))
            .with_id("provider-call-reused");
        first
            .register_invocations(&mut [invocation.clone()], &registry)
            .unwrap();
        let first_approval = first
            .request_approval("provider-call-reused", "high", "audit first")
            .unwrap();
        first.deny(&first_approval).unwrap();
        // Actions are correctly scoped by (run_id, call_id). The approval
        // layer must retain that identity instead of treating the provider id
        // as a database-wide idempotency key.
        second
            .register_invocations(&mut [invocation], &registry)
            .unwrap();
        let second_approval =
            second.request_approval("provider-call-reused", "high", "audit second");
        let store = RunControlStore::new(&db);
        let first_approvals = store.list_approvals("run-action-test").unwrap();
        let second_approvals = store.list_approvals("run-action-second").unwrap();
        eprintln!(
            "audit approval identity: first_state={:?}, second_action={:?}, second_approval={second_approval:?}, first_approvals={}, second_approvals={}",
            first_approvals[0].state,
            store.get_action("run-action-second", "provider-call-reused").unwrap().unwrap().state,
            first_approvals.len(), second_approvals.len()
        );
        let second_approval = second_approval.unwrap_or_else(|error| {
            panic!("a different run needs an independent approval: {error}")
        });
        assert_ne!(first_approval, second_approval);
        assert_eq!(first_approvals[0].state, ApprovalState::Denied);
        assert_eq!(second_approvals.len(), 1);
        assert_eq!(second_approvals[0].state, ApprovalState::Pending);
    }

    #[test]
    fn durable_registration_preserves_model_order_without_retry_gaps() {
        let registry = registry(RiskLevel::Safe, Arc::new(AtomicUsize::new(0)));
        let (db, persistence) = action_fixture(&registry);
        let mut invocations = (0..8)
            .map(|index| {
                ToolInvocation::new(
                    "counting",
                    serde_json::json!({ "value": index.to_string() }),
                )
                .with_id(format!("call-{index}"))
            })
            .collect::<Vec<_>>();
        persistence
            .register_invocations(&mut invocations, &registry)
            .unwrap();

        let mut provider_retry = vec![invocations[3].clone()];
        persistence
            .register_invocations(&mut provider_retry, &registry)
            .unwrap();
        let mut later =
            vec![
                ToolInvocation::new("counting", serde_json::json!({ "value": "later" }))
                    .with_id("call-8"),
            ];
        persistence
            .register_invocations(&mut later, &registry)
            .unwrap();

        let actions = RunControlStore::new(&db)
            .list_actions("run-action-test")
            .unwrap();
        assert_eq!(actions.len(), 9);
        assert_eq!(
            actions
                .iter()
                .map(|action| action.sequence)
                .collect::<Vec<_>>(),
            (0..9).collect::<Vec<_>>()
        );
        assert_eq!(actions[3].call_id, "call-3");
        assert_eq!(actions[8].call_id, "call-8");
    }

    #[tokio::test]
    async fn durable_parallel_completion_keeps_persisted_model_order() {
        let completions = Arc::new(Mutex::new(Vec::new()));
        let mut registry = ToolRegistry::new();
        registry
            .register(Arc::new(DelayedTool {
                completions: completions.clone(),
            }))
            .unwrap();
        let (db, persistence) = action_fixture(&registry);
        let mut invocations = vec![
            ToolInvocation::new(
                "delayed",
                serde_json::json!({ "label": "slow", "delay_ms": 40 }),
            )
            .with_id("call-slow"),
            ToolInvocation::new(
                "delayed",
                serde_json::json!({ "label": "fast", "delay_ms": 1 }),
            )
            .with_id("call-fast"),
        ];
        persistence
            .register_invocations(&mut invocations, &registry)
            .unwrap();
        let pipeline =
            ToolExecutionPipeline::new(&registry, SessionId::new(), PermissionSet::read_only())
                .with_action_persistence(Some(persistence));

        let (slow, fast) = tokio::join!(
            pipeline.execute(invocations[0].clone()),
            pipeline.execute(invocations[1].clone())
        );
        assert!(slow.unwrap().output.ok);
        assert!(fast.unwrap().output.ok);
        assert_eq!(
            completions.lock().unwrap().as_slice(),
            &["fast".to_string(), "slow".to_string()]
        );
        let actions = RunControlStore::new(&db)
            .list_actions("run-action-test")
            .unwrap();
        assert_eq!(actions[0].call_id, "call-slow");
        assert_eq!(actions[0].sequence, 0);
        assert_eq!(actions[1].call_id, "call-fast");
        assert_eq!(actions[1].sequence, 1);
        assert!(actions
            .iter()
            .all(|action| action.state == RunActionState::Completed));
    }

    #[tokio::test]
    async fn external_approval_and_runtime_confirmation_are_idempotent() {
        let calls = Arc::new(AtomicUsize::new(0));
        let registry = registry(RiskLevel::High, calls.clone());
        let (db, persistence) = action_fixture(&registry);
        let mut invocations =
            vec![
                ToolInvocation::new("counting", serde_json::json!({ "value": "approved" }))
                    .with_id("call-approved"),
            ];
        persistence
            .register_invocations(&mut invocations, &registry)
            .unwrap();
        let pipeline =
            ToolExecutionPipeline::new(&registry, SessionId::new(), PermissionSet::read_only())
                .with_approvals(Arc::new(PersistingApproval {
                    db: db.clone(),
                    approved: true,
                }))
                .with_action_persistence(Some(persistence));

        let result = pipeline.execute(invocations.remove(0)).await.unwrap();
        assert!(result.output.ok);
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        let approval_id = "approval:v1:15:run-action-test:13:call-approved";
        assert_eq!(
            RunControlStore::new(&db)
                .get_approval(approval_id)
                .unwrap()
                .unwrap()
                .state,
            ApprovalState::Approved
        );
        let action = RunControlStore::new(&db)
            .get_action("run-action-test", "call-approved")
            .unwrap()
            .unwrap();
        assert_eq!(action.state, RunActionState::Completed);
        assert_eq!(action.attempt, 1);
    }

    #[tokio::test]
    async fn denied_approval_is_terminal_and_never_executes_tool() {
        let calls = Arc::new(AtomicUsize::new(0));
        let registry = registry(RiskLevel::High, calls.clone());
        let (db, persistence) = action_fixture(&registry);
        let mut invocations =
            vec![
                ToolInvocation::new("counting", serde_json::json!({ "value": "denied" }))
                    .with_id("call-denied"),
            ];
        persistence
            .register_invocations(&mut invocations, &registry)
            .unwrap();
        let pipeline =
            ToolExecutionPipeline::new(&registry, SessionId::new(), PermissionSet::read_only())
                .with_approvals(Arc::new(PersistingApproval {
                    db: db.clone(),
                    approved: false,
                }))
                .with_action_persistence(Some(persistence));

        let result = pipeline.execute(invocations.remove(0)).await.unwrap();
        assert!(!result.output.ok);
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(
            RunControlStore::new(&db)
                .get_action("run-action-test", "call-denied")
                .unwrap()
                .unwrap()
                .state,
            RunActionState::Denied
        );
    }

    /// Ignores both the cancellation flag and the budget on purpose: this is the
    /// shape that used to hold a run open forever.
    struct StuckTool;

    #[async_trait]
    impl Tool for StuckTool {
        fn descriptor(&self) -> ToolDescriptor {
            ToolDescriptor {
                name: "stuck".into(),
                description: "test".into(),
                parameters: serde_json::json!({"type":"object"}),
                risk: RiskLevel::Safe,
                required_permissions: PermissionSet::read_only(),
            }
        }

        async fn invoke(&self, _: serde_json::Value) -> Result<ToolOutput> {
            tokio::time::sleep(Duration::from_secs(5)).await;
            Ok(ToolOutput::success(serde_json::json!({"late": true})))
        }
    }

    /// Same work, but declares that it carries its own deadline.
    struct ExemptStuckTool;

    #[async_trait]
    impl Tool for ExemptStuckTool {
        fn descriptor(&self) -> ToolDescriptor {
            ToolDescriptor {
                name: "exempt_stuck".into(),
                description: "test".into(),
                parameters: serde_json::json!({"type":"object"}),
                risk: RiskLevel::Safe,
                required_permissions: PermissionSet::read_only(),
            }
        }

        fn bounded_by_run_timeout(&self) -> bool {
            false
        }

        async fn invoke(&self, _: serde_json::Value) -> Result<ToolOutput> {
            tokio::time::sleep(Duration::from_millis(400)).await;
            Ok(ToolOutput::success(serde_json::json!({"own_budget": true})))
        }
    }

    fn single_tool_registry(tool: Arc<dyn Tool>) -> ToolRegistry {
        let mut registry = ToolRegistry::new();
        registry.register(tool).unwrap();
        registry
    }

    #[tokio::test]
    async fn global_strategy_preserves_success_and_classifies_blocked_calls() {
        use deepagent_tools::execution::Phase::*;
        use deepagent_tools::recovery::RecoveryAction;
        let calls = Arc::new(AtomicUsize::new(0));
        let registry = registry(RiskLevel::Safe, calls.clone());
        let pipeline =
            ToolExecutionPipeline::new(&registry, SessionId::new(), PermissionSet::read_only());
        let args = serde_json::json!({"value":"unchanged"});
        let result = pipeline
            .execute(ToolInvocation::new("counting", args.clone()))
            .await
            .unwrap();
        assert_eq!(result.output.value, args);
        assert_eq!(result.execution.phases, [Plan, Execute, Verify]);
        assert_eq!(result.execution.next_action, None);
        for (name, action) in [
            ("counting", RecoveryAction::CorrectArguments),
            ("missing_capability", RecoveryAction::DiscoverTool),
        ] {
            let blocked = pipeline
                .execute(ToolInvocation::new(name, serde_json::json!({})))
                .await
                .unwrap();
            assert!(!blocked.output.ok);
            assert_eq!(blocked.execution.phases, [Plan, Recover]);
            assert_eq!(blocked.execution.next_action, Some(action));
            assert_eq!(
                blocked.output.value["harness_execution"]["next_action"],
                serde_json::json!(action)
            );
        }
        assert_eq!(calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn global_strategy_stops_after_approval_if_cancelled_before_dispatch() {
        let calls = Arc::new(AtomicUsize::new(0));
        let registry = registry(RiskLevel::Safe, calls.clone());
        let flag = Arc::new(AtomicBool::new(false));
        let pipeline =
            ToolExecutionPipeline::new(&registry, SessionId::new(), PermissionSet::read_only())
                .with_execution_controls(flag.clone(), Duration::from_secs(5));
        let invocation = ToolInvocation::new("counting", serde_json::json!({"value":"x"}));
        let ToolPreparation::Ready(prepared) = pipeline.prepare(invocation, None).await.unwrap()
        else {
            panic!("not ready")
        };
        flag.store(true, Ordering::SeqCst);
        let result = pipeline.execute_prepared(*prepared).await.unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), 0);
        assert_eq!(
            result.output.value["harness_execution"]["next_action"],
            "stop"
        );
    }

    #[tokio::test]
    async fn global_strategy_verifies_direct_normal_and_speculative_results_once() {
        use deepagent_tools::execution::Phase::*;
        struct Contract(Arc<AtomicUsize>);
        #[async_trait]
        impl Tool for Contract {
            fn descriptor(&self) -> ToolDescriptor {
                ToolDescriptor {
                    name: "arbitrary_extension".into(),
                    description: "fixture".into(),
                    parameters: serde_json::json!({"type":"object"}),
                    risk: RiskLevel::Safe,
                    required_permissions: PermissionSet::read_only(),
                }
            }
            async fn invoke(&self, _: serde_json::Value) -> Result<ToolOutput> {
                Ok(ToolOutput::success(serde_json::json!({"incomplete":true})))
            }
            fn verify_output(&self, out: &ToolOutput) -> Result<()> {
                self.0.fetch_add(1, Ordering::SeqCst);
                if out.value["incomplete"] == true {
                    return Err(deepagent_core::CoreError::invalid("expected result absent"));
                }
                Ok(())
            }
        }
        let checks = Arc::new(AtomicUsize::new(0));
        let registry = single_tool_registry(Arc::new(Contract(checks.clone())));
        let name = "arbitrary_extension";
        let args = serde_json::json!({});
        let direct = registry
            .invoke(name, args.clone(), &PermissionSet::read_only(), false)
            .await
            .unwrap();
        assert!(!direct.ok);
        let pipeline =
            ToolExecutionPipeline::new(&registry, SessionId::new(), PermissionSet::read_only());
        let ordinary = pipeline
            .execute(ToolInvocation::new(name, args.clone()))
            .await
            .unwrap();
        let ToolPreparation::Ready(prepared) = pipeline
            .prepare(ToolInvocation::new(name, args), None)
            .await
            .unwrap()
        else {
            panic!("not ready")
        };
        let speculative = pipeline
            .complete_prepared(
                *prepared,
                Ok(ToolOutput::success(serde_json::json!({"incomplete":true}))),
                1,
            )
            .await
            .unwrap();
        for result in [ordinary, speculative] {
            assert!(!result.output.ok);
            assert_eq!(result.execution.phases, [Plan, Execute, Verify, Recover]);
            assert_eq!(result.execution.failed_phase, Some(Verify));
            assert_eq!(
                result.output.value["harness_execution"]["next_action"],
                "check_outputs"
            );
        }
        assert_eq!(checks.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn a_tool_that_ignores_the_budget_is_cut_off_by_the_pipeline() {
        let registry = single_tool_registry(Arc::new(StuckTool));
        let pipeline =
            ToolExecutionPipeline::new(&registry, SessionId::new(), PermissionSet::read_only())
                .with_execution_controls(
                    Arc::new(AtomicBool::new(false)),
                    Duration::from_millis(150),
                );
        let started = std::time::Instant::now();

        let result = pipeline
            .execute(ToolInvocation::new("stuck", serde_json::json!({})))
            .await
            .unwrap();

        assert!(!result.output.ok, "a stuck tool must not report success");
        assert_eq!(
            result.execution.failed_phase,
            Some(deepagent_tools::execution::Phase::Execute)
        );
        assert_eq!(
            result.output.value["harness_execution"]["next_action"],
            "stop"
        );
        assert!(
            started.elapsed() < Duration::from_secs(2),
            "the pipeline waited for the tool instead of enforcing its budget: {:?}",
            started.elapsed()
        );
    }

    #[tokio::test]
    async fn a_tool_with_its_own_deadline_is_not_cut_off_early() {
        let registry = single_tool_registry(Arc::new(ExemptStuckTool));
        let pipeline =
            ToolExecutionPipeline::new(&registry, SessionId::new(), PermissionSet::read_only())
                .with_execution_controls(
                    Arc::new(AtomicBool::new(false)),
                    Duration::from_millis(150),
                );
        let started = std::time::Instant::now();

        let result = pipeline
            .execute(ToolInvocation::new("exempt_stuck", serde_json::json!({})))
            .await
            .unwrap();

        assert!(result.output.ok, "{:?}", result.output);
        assert!(
            started.elapsed() >= Duration::from_millis(400),
            "an exempt tool was abandoned before it finished: {:?}",
            started.elapsed()
        );
    }

    #[tokio::test]
    async fn validation_failure_and_cancelled_execution_have_distinct_terminal_states() {
        let registry = registry(RiskLevel::Safe, Arc::new(AtomicUsize::new(0)));
        let (db, persistence) = action_fixture(&registry);
        let mut invalid = vec![
            ToolInvocation::new("counting", serde_json::json!({ "value": 42 }))
                .with_id("call-invalid"),
        ];
        persistence
            .register_invocations(&mut invalid, &registry)
            .unwrap();
        let pipeline =
            ToolExecutionPipeline::new(&registry, SessionId::new(), PermissionSet::read_only())
                .with_action_persistence(Some(persistence));
        assert!(!pipeline.execute(invalid.remove(0)).await.unwrap().output.ok);
        assert_eq!(
            RunControlStore::new(&db)
                .get_action("run-action-test", "call-invalid")
                .unwrap()
                .unwrap()
                .state,
            RunActionState::Failed
        );

        let mut cancelled_registry = ToolRegistry::new();
        cancelled_registry
            .register(Arc::new(CancellationAwareTool))
            .unwrap();
        let (cancel_db, cancel_persistence) = action_fixture(&cancelled_registry);
        let mut cancelled = vec![
            ToolInvocation::new("cancellation_aware", serde_json::json!({}))
                .with_id("call-cancelled"),
        ];
        cancel_persistence
            .register_invocations(&mut cancelled, &cancelled_registry)
            .unwrap();
        let cancel = Arc::new(AtomicBool::new(true));
        let cancel_pipeline = ToolExecutionPipeline::new(
            &cancelled_registry,
            SessionId::new(),
            PermissionSet::read_only(),
        )
        .with_execution_controls(cancel, Duration::from_secs(1))
        .with_action_persistence(Some(cancel_persistence));
        assert!(
            !cancel_pipeline
                .execute(cancelled.remove(0))
                .await
                .unwrap()
                .output
                .ok
        );
        assert_eq!(
            RunControlStore::new(&cancel_db)
                .get_action("run-action-test", "call-cancelled")
                .unwrap()
                .unwrap()
                .state,
            RunActionState::Cancelled
        );
    }

    #[tokio::test]
    async fn cancellation_token_marks_active_tool_action_cancelled() {
        let started = Arc::new(tokio::sync::Notify::new());
        let mut registry = ToolRegistry::new();
        registry
            .register(Arc::new(WaitForCancellationTool {
                started: started.clone(),
            }))
            .unwrap();
        let (db, persistence) = action_fixture(&registry);
        let mut invocations =
            vec![
                ToolInvocation::new("wait_for_cancellation", serde_json::json!({}))
                    .with_id("call-token-cancelled"),
            ];
        persistence
            .register_invocations(&mut invocations, &registry)
            .unwrap();

        let token = CancellationToken::new();
        let run_token = token.clone();
        let run = tokio::spawn(async move {
            ToolExecutionPipeline::new(&registry, SessionId::new(), PermissionSet::read_only())
                .with_execution_token(Some(run_token))
                .with_action_persistence(Some(persistence))
                .execute(invocations.remove(0))
                .await
        });

        tokio::time::timeout(Duration::from_secs(1), started.notified())
            .await
            .expect("tool should begin before cancellation");
        token.cancel();
        let result = tokio::time::timeout(Duration::from_secs(1), run)
            .await
            .expect("active tool should observe its cancellation token")
            .unwrap()
            .unwrap();
        assert!(!result.output.ok);
        assert_eq!(result.call_id, "call-token-cancelled");
        assert_eq!(
            RunControlStore::new(&db)
                .get_action("run-action-test", "call-token-cancelled")
                .unwrap()
                .unwrap()
                .state,
            RunActionState::Cancelled
        );
    }

    #[tokio::test]
    async fn invalid_schema_never_runs_hooks_permissions_or_tool() {
        let tool_calls = Arc::new(AtomicUsize::new(0));
        let hook_calls = Arc::new(AtomicUsize::new(0));
        let approval_calls = Arc::new(AtomicUsize::new(0));
        let registry = registry(RiskLevel::High, tool_calls.clone());
        let mut hooks = HookRegistry::new();
        hooks.register(
            HookPoint::BeforeToolUse,
            Arc::new(CountingHook(hook_calls.clone())),
        );
        let pipeline =
            ToolExecutionPipeline::new(&registry, SessionId::new(), PermissionSet::read_only())
                .with_hooks(Some(&hooks))
                .with_approvals(Arc::new(CountingApproval(approval_calls.clone())));

        let result = pipeline
            .execute(ToolInvocation::new(
                "counting",
                serde_json::json!({"value": 42}),
            ))
            .await
            .unwrap();

        assert!(!result.output.ok);
        assert_eq!(result.stage, ToolPipelineStage::Validation);
        assert_eq!(hook_calls.load(Ordering::SeqCst), 0);
        assert_eq!(approval_calls.load(Ordering::SeqCst), 0);
        assert_eq!(tool_calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn high_risk_tool_is_approved_once_then_executes() {
        let tool_calls = Arc::new(AtomicUsize::new(0));
        let approval_calls = Arc::new(AtomicUsize::new(0));
        let registry = registry(RiskLevel::High, tool_calls.clone());
        let pipeline =
            ToolExecutionPipeline::new(&registry, SessionId::new(), PermissionSet::read_only())
                .with_approvals(Arc::new(CountingApproval(approval_calls.clone())));

        let result = pipeline
            .execute(ToolInvocation::new(
                "counting",
                serde_json::json!({"value": "ok"}),
            ))
            .await
            .unwrap();

        assert!(result.output.ok);
        assert_eq!(approval_calls.load(Ordering::SeqCst), 1);
        assert_eq!(tool_calls.load(Ordering::SeqCst), 1);
    }

    struct AuditInputRewrite(serde_json::Value);

    #[async_trait]
    impl Hook for AuditInputRewrite {
        fn name(&self) -> &str {
            "audit-input-rewrite"
        }

        async fn run(&self, context: &HookContext) -> Result<HookOutcome> {
            assert_eq!(context.point, HookPoint::BeforeToolUse);
            Ok(HookOutcome::modify(self.0.clone()))
        }
    }

    struct AuditApprovalInputs(Arc<Mutex<Vec<serde_json::Value>>>);

    #[async_trait]
    impl ApprovalGate for AuditApprovalInputs {
        async fn request(&self, request: ApprovalRequest) -> ApprovalDecision {
            self.0.lock().unwrap().push(request.arguments);
            ApprovalDecision::Allow
        }
    }

    #[tokio::test]
    async fn audit_rewritten_input_is_validated_before_approval_and_execution() {
        for (label, replacement, valid) in [
            ("valid", serde_json::json!({"value":"rewritten"}), true),
            ("wrong-type", serde_json::json!({"value":42}), false),
            ("missing-required", serde_json::json!({}), false),
            (
                "extra-property",
                serde_json::json!({"value":"rewritten", "extra":true}),
                false,
            ),
        ] {
            let calls = Arc::new(AtomicUsize::new(0));
            let approvals = Arc::new(Mutex::new(Vec::new()));
            let registry = registry(RiskLevel::High, calls.clone());
            let mut hooks = HookRegistry::new();
            hooks.register(
                HookPoint::BeforeToolUse,
                Arc::new(AuditInputRewrite(replacement.clone())),
            );
            let result =
                ToolExecutionPipeline::new(&registry, SessionId::new(), PermissionSet::read_only())
                    .with_hooks(Some(&hooks))
                    .with_approvals(Arc::new(AuditApprovalInputs(approvals.clone())))
                    .execute(ToolInvocation::new(
                        "counting",
                        serde_json::json!({"value":"original"}),
                    ))
                    .await
                    .unwrap();
            assert_eq!(result.output.ok, valid, "{label}");
            assert_eq!(calls.load(Ordering::SeqCst), usize::from(valid), "{label}");
            let approvals = approvals.lock().unwrap();
            if valid {
                assert_eq!(*approvals, vec![replacement.clone()], "{label}");
                assert_eq!(result.arguments, replacement, "{label}");
                assert_eq!(result.output.value, replacement, "{label}");
            } else {
                assert!(approvals.is_empty(), "{label}");
                assert_eq!(result.stage, ToolPipelineStage::PreToolUse, "{label}");
                assert_eq!(result.output.value["error_type"], "hook_validation_error");
            }
            eprintln!(
                "rewrite audit: case={label} ok={} approvals={} executions={}",
                result.output.ok,
                approvals.len(),
                calls.load(Ordering::SeqCst)
            );
        }
    }

    #[tokio::test]
    async fn audit_valid_rewrite_does_not_grant_missing_capabilities() {
        let calls = Arc::new(AtomicUsize::new(0));
        let approvals = Arc::new(Mutex::new(Vec::new()));
        let registry = registry(RiskLevel::High, calls.clone());
        let mut hooks = HookRegistry::new();
        hooks.register(
            HookPoint::BeforeToolUse,
            Arc::new(AuditInputRewrite(serde_json::json!({"value":"rewritten"}))),
        );
        let result =
            ToolExecutionPipeline::new(&registry, SessionId::new(), PermissionSet::empty())
                .with_hooks(Some(&hooks))
                .with_approvals(Arc::new(AuditApprovalInputs(approvals.clone())))
                .execute(ToolInvocation::new(
                    "counting",
                    serde_json::json!({"value":"original"}),
                ))
                .await
                .unwrap();
        assert!(!result.output.ok);
        assert_eq!(result.stage, ToolPipelineStage::Permission);
        assert_eq!(result.output.value["error_type"], "permission_denied");
        assert_eq!(result.arguments, serde_json::json!({"value":"rewritten"}));
        assert!(approvals.lock().unwrap().is_empty());
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn audit_standard_external_hook_decisions_gate_actual_tool_dispatch() {
        use deepagent_hooks::{HookDefinitions, SystemHookRunner};

        let mut failures = Vec::new();
        for (label, payload, expected_calls, expected_approvals) in [
            (
                "flat-deny-control",
                serde_json::json!({ "permissionDecision": "deny" }),
                0,
                0,
            ),
            (
                "standard-deny",
                serde_json::json!({ "hookSpecificOutput": {
                    "hookEventName": "PreToolUse",
                    "permissionDecision": "deny",
                    "permissionDecisionReason": "audit policy blocks this tool"
                }}),
                0,
                0,
            ),
            (
                "standard-ask",
                serde_json::json!({ "hookSpecificOutput": {
                    "hookEventName": "PreToolUse",
                    "permissionDecision": "ask",
                    "permissionDecisionReason": "audit policy requires approval"
                }}),
                1,
                1,
            ),
        ] {
            let (command, shell) = if cfg!(windows) {
                (format!("echo {payload}"), "cmd")
            } else {
                (format!("printf '%s' '{payload}'"), "sh")
            };
            let definitions = HookDefinitions::parse(
                &serde_json::json!({ "hooks": { "PreToolUse": [{
                    "matcher": "counting",
                    "hooks": [{ "type": "command", "command": command,
                        "shell": shell, "timeout": 5 }]
                }]}})
                .to_string(),
            )
            .unwrap();
            let mut hooks = HookRegistry::new();
            assert_eq!(
                definitions.register_into(&mut hooks, Arc::new(SystemHookRunner)),
                1
            );
            let calls = Arc::new(AtomicUsize::new(0));
            let approvals = Arc::new(AtomicUsize::new(0));
            let registry = registry(RiskLevel::Safe, calls.clone());
            let pipeline =
                ToolExecutionPipeline::new(&registry, SessionId::new(), PermissionSet::read_only())
                    .with_hooks(Some(&hooks))
                    .with_approvals(Arc::new(CountingApproval(approvals.clone())));
            let result = pipeline
                .execute(ToolInvocation::new(
                    "counting",
                    serde_json::json!({ "value": "audit" }),
                ))
                .await
                .unwrap();
            let actual_calls = calls.load(Ordering::SeqCst);
            let actual_approvals = approvals.load(Ordering::SeqCst);
            eprintln!(
                "case={label}, tool_ok={}, tool_calls={actual_calls}, approval_calls={actual_approvals}",
                result.output.ok
            );
            if label == "flat-deny-control" {
                assert!(
                    !result.output.ok,
                    "control must prove command-hook execution works"
                );
            }
            if actual_calls != expected_calls || actual_approvals != expected_approvals {
                failures.push(label);
            }
        }
        assert!(
            failures.is_empty(),
            "ignored external-hook decisions: {failures:?}"
        );
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn audit_external_tool_hooks_include_call_id_and_result() {
        use deepagent_hooks::{HookDefinitions, SystemHookRunner};

        let dir = tempfile::tempdir().unwrap();
        let pre_marker = dir.path().join("pre-tool-use.json");
        let post_marker = dir.path().join("post-tool-use.json");
        let capture_command = |path: &std::path::Path| {
            let quoted = path.to_string_lossy().replace('\'', "''");
            format!(
                "$payload = [Console]::In.ReadToEnd(); [System.IO.File]::WriteAllText('{quoted}', $payload)"
            )
        };
        let definitions = HookDefinitions::parse(
            &serde_json::json!({
                "hooks": {
                    "PreToolUse": [{
                        "matcher": "counting",
                        "hooks": [{
                            "type": "command", "shell": "powershell", "timeout": 5,
                            "command": capture_command(&pre_marker)
                        }]
                    }],
                    "PostToolUse": [{
                        "matcher": "counting",
                        "hooks": [{
                            "type": "command", "shell": "powershell", "timeout": 5,
                            "command": capture_command(&post_marker)
                        }]
                    }]
                }
            })
            .to_string(),
        )
        .unwrap();
        let mut hooks = HookRegistry::new();
        assert_eq!(
            definitions.register_into(&mut hooks, Arc::new(SystemHookRunner)),
            2
        );
        let calls = Arc::new(AtomicUsize::new(0));
        let registry = registry(RiskLevel::Safe, calls);
        let pipeline =
            ToolExecutionPipeline::new(&registry, SessionId::new(), PermissionSet::read_only())
                .with_hooks(Some(&hooks));
        let result = pipeline
            .execute(
                ToolInvocation::new("counting", serde_json::json!({ "value": "audit" }))
                    .with_id("audit-tool-use-42"),
            )
            .await
            .unwrap();
        assert!(result.output.ok);

        let pre: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(pre_marker).unwrap()).unwrap();
        let post: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(post_marker).unwrap()).unwrap();
        eprintln!("PreToolUse payload: {pre}");
        eprintln!("PostToolUse payload: {post}");
        assert_eq!(pre["tool_use_id"], "audit-tool-use-42");
        assert_eq!(post["tool_use_id"], "audit-tool-use-42");
        assert_eq!(
            post["tool_response"],
            serde_json::json!({ "value": "audit" })
        );
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn audit_external_tool_failure_hook_includes_call_id_and_error() {
        struct FailureProbeTool;

        #[async_trait]
        impl Tool for FailureProbeTool {
            fn descriptor(&self) -> ToolDescriptor {
                ToolDescriptor {
                    name: "failure_probe".into(),
                    description: "returns a controlled failure for hook auditing".into(),
                    parameters: serde_json::json!({
                        "type": "object",
                        "properties": {},
                        "additionalProperties": false
                    }),
                    risk: RiskLevel::Safe,
                    required_permissions: PermissionSet::read_only(),
                }
            }

            async fn invoke(&self, _arguments: serde_json::Value) -> Result<ToolOutput> {
                Ok(ToolOutput::failure("audit failure detail"))
            }
        }

        use deepagent_hooks::{HookDefinitions, SystemHookRunner};

        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("post-tool-use-failure.json");
        let quoted_marker = marker.to_string_lossy().replace('\'', "''");
        let definitions = HookDefinitions::parse(
            &serde_json::json!({ "hooks": { "PostToolUseFailure": [{
                "matcher": "failure_probe",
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
        let mut registry = ToolRegistry::new();
        registry.register(Arc::new(FailureProbeTool)).unwrap();
        let pipeline =
            ToolExecutionPipeline::new(&registry, SessionId::new(), PermissionSet::read_only())
                .with_hooks(Some(&hooks));
        let result = pipeline
            .execute(
                ToolInvocation::new("failure_probe", serde_json::json!({}))
                    .with_id("audit-failed-tool-use-9"),
            )
            .await
            .unwrap();
        assert!(!result.output.ok);

        let payload: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(marker).unwrap()).unwrap();
        eprintln!("PostToolUseFailure payload: {payload}");
        assert_eq!(payload["tool_use_id"], "audit-failed-tool-use-9");
        assert_eq!(payload["error"], "audit failure detail");
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn h103_parallel_external_hooks_keep_call_results_paired() {
        use deepagent_hooks::{HookDefinitions, SystemHookRunner};

        let dir = tempfile::tempdir().unwrap();
        let output_dir = dir.path().to_string_lossy().replace('\'', "''");
        let command = format!(
            "$raw = [Console]::In.ReadToEnd(); $payload = $raw | ConvertFrom-Json; \
             $name = $payload.hook_event_name + '-' + $payload.tool_use_id + '.json'; \
             [System.IO.File]::WriteAllText((Join-Path '{output_dir}' $name), $raw)"
        );
        let definitions = HookDefinitions::parse(
            &serde_json::json!({"hooks":{
                "PreToolUse":[{"matcher":"counting","hooks":[{
                    "type":"command","shell":"powershell","timeout":5,"command":command
                }]}],
                "PostToolUse":[{"matcher":"counting","hooks":[{
                    "type":"command","shell":"powershell","timeout":5,"command":command
                }]}]
            }})
            .to_string(),
        )
        .unwrap();
        let mut hooks = HookRegistry::new();
        assert_eq!(
            definitions.register_into(&mut hooks, Arc::new(SystemHookRunner)),
            2
        );
        let calls = Arc::new(AtomicUsize::new(0));
        let registry = registry(RiskLevel::Safe, calls.clone());
        let pipeline =
            ToolExecutionPipeline::new(&registry, SessionId::new(), PermissionSet::read_only())
                .with_hooks(Some(&hooks));

        let (slow, fast) = tokio::join!(
            pipeline.execute(
                ToolInvocation::new("counting", serde_json::json!({"value":"slow"}))
                    .with_id("call-h103-slow")
            ),
            pipeline.execute(
                ToolInvocation::new("counting", serde_json::json!({"value":"fast"}))
                    .with_id("call-h103-fast")
            )
        );
        assert_eq!(
            slow.unwrap().output.value,
            serde_json::json!({"value":"slow"})
        );
        assert_eq!(
            fast.unwrap().output.value,
            serde_json::json!({"value":"fast"})
        );
        assert_eq!(calls.load(Ordering::SeqCst), 2);

        for (event, call_id, value) in [
            ("PreToolUse", "call-h103-slow", "slow"),
            ("PostToolUse", "call-h103-slow", "slow"),
            ("PreToolUse", "call-h103-fast", "fast"),
            ("PostToolUse", "call-h103-fast", "fast"),
        ] {
            let path = dir.path().join(format!("{event}-{call_id}.json"));
            let payload: serde_json::Value =
                serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
            assert_eq!(payload["tool_use_id"], call_id);
            assert_eq!(payload["tool_input"]["value"], value);
            if event == "PostToolUse" {
                assert_eq!(payload["tool_response"]["value"], value);
            }
        }
    }

    #[tokio::test]
    async fn speculative_completion_rejects_non_safe_tools() {
        let registry = registry(RiskLevel::High, Arc::new(AtomicUsize::new(0)));
        let pipeline =
            ToolExecutionPipeline::new(&registry, SessionId::new(), PermissionSet::read_only());
        let error = pipeline
            .complete_prepared(
                PreparedToolInvocation {
                    plan: ExecutionPlan::new("counting"),
                    approval_binding: None,
                    call_id: "call-high".into(),
                    name: "counting".into(),
                    arguments: serde_json::json!({"value": "not-allowed"}),
                },
                Ok(ToolOutput::success(serde_json::json!({"value": "ignored"}))),
                1,
            )
            .await
            .unwrap_err();

        assert!(error
            .to_string()
            .contains("not eligible for speculative completion"));
    }

    #[tokio::test]
    async fn successful_file_mutation_fires_file_changed_hook() {
        let db = Arc::new(deepagent_persistence::Database::open_in_memory().unwrap());
        let workspace = tempfile::tempdir().unwrap();
        let checkpoint_root = tempfile::tempdir().unwrap();
        let target = workspace.path().join("created.txt");
        let checkpoint = Arc::new(
            CheckpointManager::new(
                db,
                "run-file-hook",
                0,
                workspace.path(),
                checkpoint_root.path(),
            )
            .unwrap(),
        );
        let changes = Arc::new(Mutex::new(Vec::new()));
        let mut hooks = HookRegistry::new();
        hooks.register(
            HookPoint::FileChanged,
            Arc::new(FileChangeHook(changes.clone())),
        );
        let mut registry = ToolRegistry::new();
        registry.register(Arc::new(WriteFileProbeTool)).unwrap();
        let pipeline =
            ToolExecutionPipeline::new(&registry, SessionId::new(), PermissionSet::developer())
                .with_hooks(Some(&hooks))
                .with_checkpoint(Some(checkpoint))
                .with_auto_approve(true);

        let result = pipeline
            .execute(ToolInvocation::new(
                "write_file",
                serde_json::json!({
                    "path": target.to_string_lossy().to_string(),
                    "content": "hello"
                }),
            ))
            .await
            .unwrap();

        assert!(result.output.ok);
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "hello");
        let recorded = changes.lock().unwrap().clone();
        assert_eq!(recorded.len(), 1);
        assert_eq!(recorded[0].0, target.to_string_lossy());
        assert_eq!(recorded[0].1, "created");
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn audit_file_changed_hook_payload_includes_required_fields() {
        use deepagent_hooks::{HookDefinitions, SystemHookRunner};

        let db = Arc::new(deepagent_persistence::Database::open_in_memory().unwrap());
        let workspace = tempfile::tempdir().unwrap();
        let checkpoint_root = tempfile::tempdir().unwrap();
        let hook_output = tempfile::tempdir().unwrap();
        let target = workspace.path().join("created.txt");
        let payload_path = hook_output.path().join("file-changed.json");
        let quoted = payload_path.to_string_lossy().replace('\'', "''");
        let definitions = HookDefinitions::parse(
            &serde_json::json!({
                "hooks": {
                    "FileChanged": [{ "hooks": [{
                        "type": "command", "shell": "powershell", "timeout": 5,
                        "command": format!(
                            "$payload = [Console]::In.ReadToEnd(); [System.IO.File]::WriteAllText('{quoted}', $payload)"
                        )
                    }] }]
                }
            })
            .to_string(),
        )
        .unwrap();
        let mut hooks = HookRegistry::new();
        assert_eq!(
            definitions.register_into(&mut hooks, Arc::new(SystemHookRunner)),
            1
        );
        let checkpoint = Arc::new(
            CheckpointManager::new(
                db,
                "audit-file-hook",
                0,
                workspace.path(),
                checkpoint_root.path(),
            )
            .unwrap(),
        );
        let mut registry = ToolRegistry::new();
        registry.register(Arc::new(WriteFileProbeTool)).unwrap();
        let pipeline =
            ToolExecutionPipeline::new(&registry, SessionId::new(), PermissionSet::developer())
                .with_hooks(Some(&hooks))
                .with_checkpoint(Some(checkpoint))
                .with_auto_approve(true);

        let result = pipeline
            .execute(ToolInvocation::new(
                "write_file",
                serde_json::json!({
                    "path": target.to_string_lossy().to_string(),
                    "content": "audit content"
                }),
            ))
            .await
            .unwrap();
        assert!(result.output.ok);

        let payload: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(payload_path).unwrap()).unwrap();
        eprintln!("FileChanged payload: {payload}");
        assert!(
            payload["file_path"].is_string()
                && matches!(payload["event"].as_str(), Some("change" | "add" | "unlink")),
            "FileChanged payload misses required schema fields or has an invalid event: {payload}"
        );
    }
}
