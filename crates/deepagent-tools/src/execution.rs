//! Invocation-scoped Harness policy. The result stays separate from the tool's
//! business payload. Recovery never grants permissions or replays an invocation.
use crate::recovery::{classify, RecoveryAction};
use crate::{Tool, ToolOutput};
use deepagent_core::error::{CoreError, Result};
use serde::Serialize;

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Plan,
    Execute,
    Verify,
    Recover,
}

#[derive(Debug, Clone, Serialize)]
pub struct ExecutionReceipt {
    pub intent: String,
    pub phases: Vec<Phase>,
    pub repairs: Vec<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failed_phase: Option<Phase>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cause: Option<&'static str>,
    /// Host-internal classification. It is deliberately excluded from tool
    /// results because selecting a next action belongs to the model.
    #[serde(skip)]
    pub next_action: Option<RecoveryAction>,
}

impl ExecutionReceipt {
    /// Preserve successful payloads, including scalars and strict schemas.
    /// Failures carry host advice after budgeting, never copied from tool JSON.
    pub fn annotate_failure(&self, output: &mut ToolOutput) {
        if !output.ok {
            if let Some(fields) = output.value.as_object_mut() {
                fields.insert("harness_execution".into(), serde_json::json!(self));
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct ExecutionPlan {
    intent: String,
    phases: Vec<Phase>,
    repairs: Vec<&'static str>,
}

impl ExecutionPlan {
    pub fn new(intent: impl Into<String>) -> Self {
        Self {
            intent: intent.into(),
            phases: vec![Phase::Plan],
            repairs: vec![],
        }
    }

    pub fn execute(&mut self) -> Result<()> {
        if self.phases.last() != Some(&Phase::Plan) {
            return Err(CoreError::other("execution already dispatched"));
        }
        self.phases.push(Phase::Execute);
        Ok(())
    }

    pub fn verify(&mut self) {
        debug_assert_eq!(self.phases.last(), Some(&Phase::Execute));
        self.phases.push(Phase::Verify);
    }

    /// Only capability code can request a bounded read-only repair. No replay
    /// transition exists from Execute, even for tools labelled safe.
    pub fn repair(&mut self, action: &'static str, resume: Phase) -> Result<()> {
        if !matches!(resume, Phase::Plan | Phase::Verify)
            || self.phases.last() != Some(&resume)
            || self.repairs.contains(&action)
        {
            return Err(CoreError::other("recovery budget exhausted"));
        }
        self.repairs.push(action);
        self.phases.extend([Phase::Recover, resume]);
        Ok(())
    }

    /// Validate the tool's own success contract before budgeting, publication,
    /// hooks or persistence can turn an invalid result into a successful action.
    pub fn verify_result(&mut self, tool: &dyn Tool, output: &mut ToolOutput) {
        self.verify();
        if output.ok {
            if let Err(error) = tool.verify_output(output) {
                *output = ToolOutput::failure(deepagent_core::redaction::scrub_secret_literals(
                    &error.to_string(),
                ));
                output.value["error_type"] = "verification_failed".into();
            }
        }
    }

    pub fn finish(mut self, output: &ToolOutput, cancelled: bool) -> ExecutionReceipt {
        let failure = (!output.ok).then(|| classify(&output.value, cancelled));
        let failed_phase = failure.and_then(|_| self.phases.last().copied());
        if failure.is_some() {
            self.phases.push(Phase::Recover);
        }
        ExecutionReceipt {
            intent: self.intent,
            phases: self.phases,
            repairs: self.repairs,
            failed_phase,
            cause: failure.map(|(cause, _)| cause),
            next_action: failure.map(|(_, action)| action),
        }
    }
}
