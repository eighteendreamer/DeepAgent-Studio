//! # deepagent-runtime
//!
//! The Agent Runtime Kernel (开发提示词.md §22; 开发计划.md Phase 2 §1).
//!
//! This crate models the canonical runtime loop:
//!
//! ```text
//! LOAD SESSION -> BUILD CONTEXT -> PLAN -> THINK -> SELECT TOOLS
//!   -> EXECUTE -> OBSERVE -> VERIFY -> REFLECT -> COMPACT -> SAVE -> LOOP
//! ```
//!
//! The loop here is the *control structure*: it drives a pluggable
//! [`agent::Agent`] (the "brain", which in production wraps a DeepSeek model)
//! through discrete steps, persisting every decision to the append-only event
//! store via [`deepagent_session`]. Because all state changes go through the
//! event log, a run can be stopped and resumed/replayed at any step.
//!
//! Model providers, planners, verification and reflection engines are layered
//! in over later phases behind the traits defined in [`agent`].

#[cfg(test)]
#[path = "../../deepagent-models/tests/support/sequence.rs"]
pub mod test_sequence;

#[cfg(test)]
#[path = "../../deepagent-models/tests/support/sdk_capture.rs"]
mod test_sdk;

#[cfg(test)]
#[allow(dead_code)]
#[path = "../../deepagent-models/tests/support/sse_http_fixture.rs"]
mod test_http;

pub mod adversarial;
pub mod agent;
pub mod approval;
pub mod cancellation;
pub mod checkpoint;
pub mod completion;
pub mod empty_stub;
pub mod events;
pub mod input;
pub mod kernel;
pub mod loop_engine;
pub mod model_agent;
pub mod phase;
pub mod redaction;
pub mod schedule;
pub mod snip;
pub mod stall_detector;
pub mod tool_budget;
pub mod tool_pipeline;
pub mod tool_result_decorator;
pub mod usage;
pub mod workflow;

pub use adversarial::{AdversarialVerdict, AdversarialVerifier};
pub use agent::{Agent, AgentDecision, Observation, ToolAttemptController};
pub use approval::{
    ApprovalDecision, ApprovalGate, ApprovalRequest, AutoApproveGate, AutoDenyGate,
};
pub use cancellation::CancellationTree;
pub use checkpoint::CheckpointManager;
pub use completion::{CompletionFailure, CompletionPolicy, ToolEffectRecord};
pub use events::{
    tool_ui_metadata, ChannelSink, EditedFile, NullEventSink, RuntimeEvent, RuntimeEventSink,
    ToolUiMetadata,
};
pub use input::{
    InputAttachment, InputEnvelope, InputIngress, InputKind, InputLeaseRegistry, InputMode,
    LeaseDecision,
};
pub use kernel::{AgentKernel, KernelTerminal, RunHandle, RunPhase, RunRequest, TerminalKind};
pub use loop_engine::{PromptDecision, RunOutcome, RuntimeConfig, RuntimeEngine, VerificationPlan};
pub use model_agent::{
    AttachmentDataResolver, CompactionFailure, CompactionOutcome, CompactionTrigger,
    ContextSurfacePersistence, ModelAgent, PrefireNote, ReactiveCompaction,
    ReactiveContextCompactor, RelevantMemory, RelevantMemoryProvider, TodoReminderSnapshot,
    TodoReminderSource,
};
pub use phase::LoopPhase;
pub use schedule::{
    next_local_match, parse_5_field, run_tick_loop, CronFields, CronScheduler, FireOutcome,
    ScheduledTask, ScheduledTaskStore,
};
pub use snip::{
    plan_response_item_snip, plan_snip, snip_response_items, snip_segments,
    tag_response_user_items, ResponseItemSnipPlan, SnipPlan, SNIP_PROTECTED_RECENT_MESSAGES,
};
pub use stall_detector::{
    build_stall_nudge, evaluate_stall, parse_stall_verdict, render_stall_transcript, NoNudgeReason,
    StallCategory, StallClassifier, StallDecision, StallParseError, StallVerdict,
    MAX_STALL_NUDGES_PER_RUN, STALL_CLASSIFIER_PROMPT, STALL_MIN_CONFIDENCE,
};
pub use tool_budget::{
    execution_receipt_text, retire_tool_result_text, ToolExecutionReceipt, ToolResultBudgetConfig,
    ToolResultSurface,
};
pub use tool_pipeline::{
    PreparedToolInvocation, ToolActionPersistence, ToolArtifactPersistence, ToolExecutionPipeline,
    ToolPipelineResult, ToolPipelineStage, ToolPreparation,
};
pub use tool_result_decorator::{ChainDecorator, ToolResultDecorator};
