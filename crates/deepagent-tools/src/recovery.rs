//! Closed vocabulary shared by host tools and model observations.
//! Tool stderr is evidence, never text to splice into host instructions.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecoveryAction {
    CheckRuntime,
    CheckInputs,
    CheckOutputs,
    ChooseNewOutput,
    CheckPlugin,
    RespectBoundary,
    InspectFailure,
    Stop,
}

impl RecoveryAction {
    pub fn hint(self) -> &'static str {
        match self {
            Self::CheckRuntime => "Check available runtimes and the required version. Use only an installed, authorized runtime. Do not install packages or repeat the same failing launch.",
            Self::CheckInputs => "Verify the input and working directory with permitted file tools. Resolve paths relative to the workspace. Do not invent a missing input.",
            Self::CheckOutputs => "Execution may already have changed files. Inspect the declared outputs and working directory before any further action. Do not repeat the command or claim success.",
            Self::ChooseNewOutput => "Preserve existing files. Choose an unused project output directory within the requested scope.",
            Self::CheckPlugin => "Check plugin enablement, integrity and dependencies. Do not substitute a shell or install dependencies automatically.",
            Self::RespectBoundary => "Respect the current permissions. Use only an approved input or request narrowly scoped access if needed. Do not bypass a denial or switch sandbox.",
            Self::InspectFailure => "Inspect the exit status and any partial effects. Do not replay the action unchanged.",
            Self::Stop => "Stop this operation. Do not retry it or use a different tool to continue it.",
        }
    }
}

/// Match permission signals before command lookup failures, including nested errors.
pub fn access_denied(message: &str) -> bool {
    let text = message.to_ascii_lowercase();
    [
        "permission denied",
        "access denied",
        "access is denied",
        "access_denied",
        "unauthorizedaccessexception",
        "eacces",
        "eperm",
        "拒绝访问",
        "访问被拒绝",
    ]
    .iter()
    .any(|signal| text.contains(signal))
}
