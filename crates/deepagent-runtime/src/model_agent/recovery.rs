use super::{ModelAgent, Observation};
use deepagent_tools::recovery::{access_denied, RecoveryAction};

impl ModelAgent {
    /// Consult the active schema before recommending a local tool. Never parse
    /// shell text into a second invocation or copy stderr into an instruction.
    pub(super) fn recovery_advice(
        &self,
        obs: &Observation,
        repeated: bool,
    ) -> Option<&'static str> {
        if obs.ok {
            return None;
        }
        let value = &obs.output;
        // A policy decision can end the invocation before a host strategy exists.
        match value["error_type"].as_str() {
            Some("approval_denied" | "cancelled" | "timeout") => {
                return Some(RecoveryAction::Stop.hint())
            }
            Some("permission_denied" | "hook_denied") => {
                return Some(RecoveryAction::RespectBoundary.hint())
            }
            _ => {}
        }
        if matches!(obs.tool.as_str(), "run_process" | "wedecode_unpack") {
            let action: RecoveryAction =
                serde_json::from_value(value.pointer("/execution/next_action")?.clone()).ok()?;
            return Some(action.hint());
        }
        if !matches!(obs.tool.as_str(), "bash" | "shell") {
            return None;
        }
        if value["cancelled"] == true || value["timed_out"] == true {
            return Some(RecoveryAction::Stop.hint());
        }
        let messages = ["error", "stderr"].map(|key| value[key].as_str().unwrap_or_default());
        if messages.iter().any(|s| access_denied(s)) {
            return Some(RecoveryAction::RespectBoundary.hint());
        }
        let lookup_failed = value["exit_code"] == 127
            || messages.iter().any(|s| {
                let s = s.to_ascii_lowercase();
                [
                    "commandnotfoundexception",
                    "command not found",
                    "is not recognized as",
                    "不是内部或外部命令",
                    "识别为 cmdlet",
                ]
                .iter()
                .any(|signal| s.contains(signal))
            });
        if !repeated && lookup_failed && self.tools.iter().any(|s| s.function.name == "run_process")
        {
            return Some("Shell lookup failed. Check partial effects first. For node, npm, python or java, use run_process with intent=check_runtime and args=[] to check the selected backend. Pass literal argv for the intended operation only if it has not already run. Do not replay the shell script.");
        }
        None
    }
}
