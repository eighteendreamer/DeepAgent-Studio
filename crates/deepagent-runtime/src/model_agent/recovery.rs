use super::{ModelAgent, Observation};
use deepagent_tools::recovery::{classify, RecoveryAction};

impl ModelAgent {
    /// Only host-defined actions can produce instructions. No plugin-provided
    /// prose is trusted, and a missing capability is never advertised.
    pub(super) fn recovery_advice(
        &self,
        obs: &Observation,
        repeated: bool,
    ) -> Option<&'static str> {
        if obs.ok {
            return None;
        }
        let value = &obs.output;
        let (_, fallback) = classify(value, false);
        let action = value
            .pointer("/harness_execution/next_action")
            .and_then(|v| serde_json::from_value::<RecoveryAction>(v.clone()).ok())
            .unwrap_or(fallback);
        if matches!(
            fallback,
            RecoveryAction::Stop | RecoveryAction::RespectBoundary
        ) {
            return Some(fallback.hint());
        }
        if matches!(
            action,
            RecoveryAction::Stop | RecoveryAction::RespectBoundary
        ) {
            return Some(action.hint());
        }
        // Keep the loop-wide repeated-failure escalation for every capability.
        if repeated {
            return None;
        }
        let visible = |name: &str| self.tools.iter().any(|s| s.function.name == name);
        if action == RecoveryAction::DiscoverTool && visible("tool_search") {
            return Some("Use tool_search to discover an available capability and its schema before making another call. Do not repeat the unknown name.");
        }
        if action == RecoveryAction::CheckRuntime
            && visible("run_process")
            && obs.tool != "run_process"
        {
            return Some("Check partial effects first. Choose the check appropriate to the project and environment. For commands supporting --version, run_process also offers intent=check_runtime with args=[]. Do not repeat completed operations.");
        }
        if action == RecoveryAction::InspectFailure {
            // Preserve the generic fallback for legacy observations.
            return value.get("harness_execution").map(|_| action.hint());
        }
        Some(action.hint())
    }
}
