//! Closed vocabulary shared by host tools and model observations.
//! Tool stderr is evidence, never text to splice into host instructions.
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecoveryAction {
    CheckRuntime,
    DiscoverTool,
    CorrectArguments,
    CheckService,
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
            Self::DiscoverTool => "Check the current tool catalog and use a permitted capability that is actually available. Do not retry the unknown tool name.",
            Self::CorrectArguments => "Check the active tool schema and retry only with corrected arguments. Do not guess missing user input.",
            Self::CheckService => "Check the service or connection status and any partial effects. Do not repeat writes when their outcome is unknown.",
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

/// Use only closed host decisions. Arbitrary plugin fields (including an
/// "execution" object) cannot supply a recovery instruction.
pub fn classify(value: &serde_json::Value, cancelled: bool) -> (&'static str, RecoveryAction) {
    use RecoveryAction::*;
    let code = value
        .get("error_type")
        .and_then(|v| v.as_str())
        .or_else(|| value.get("code").and_then(|v| v.as_str()))
        .unwrap_or_default();
    let detail = value
        .get("error")
        .and_then(|v| v.as_str())
        .or_else(|| value.get("stderr").and_then(|v| v.as_str()))
        .or_else(|| value.as_str())
        .unwrap_or_default();
    let text = detail
        .chars()
        .take(4096)
        .collect::<String>()
        .to_ascii_lowercase();
    if cancelled
        || matches!(code, "cancelled" | "cancelled_by_user")
        || value["cancelled"] == true
        || text.contains("cancelled")
    {
        ("cancelled", Stop)
    } else if code == "approval_denied" {
        ("approval_denied", Stop)
    } else if code == "timeout" || value["timed_out"] == true || text.contains("timed out") {
        ("timeout", Stop)
    } else if matches!(code, "permission_denied" | "hook_denied" | "access_denied")
        || access_denied(&text)
        || [
            "explicit approval",
            "escapes the workspace",
            "sensitive file",
            "unsupported_policy",
            "traversal",
            "cannot follow a link",
        ]
        .iter()
        .any(|s| text.contains(s))
    {
        ("access_denied", RespectBoundary)
    } else if code == "unknown_tool" || text.contains("unknown tool:") {
        ("unknown_tool", DiscoverTool)
    } else if matches!(code, "input_validation_error" | "hook_validation_error") {
        ("invalid_arguments", CorrectArguments)
    } else if value["exit_code"] == 127
        || [
            "commandnotfoundexception",
            "command not found",
            "is not recognized as",
            "不是内部或外部命令",
            "识别为 cmdlet",
        ]
        .iter()
        .any(|s| text.contains(s))
    {
        ("command_not_found", CheckRuntime)
    } else if matches!(
        code,
        "resolution_failed" | "preflight_failed" | "runtime_missing"
    ) || text.contains("runtime_missing")
        || text.contains("no compatible")
    {
        ("runtime_unavailable", CheckRuntime)
    } else if matches!(
        code,
        "output_mismatch" | "output_missing" | "verification_failed"
    ) {
        ("verification_failed", CheckOutputs)
    } else if code == "output_exists" {
        ("output_exists", ChooseNewOutput)
    } else if matches!(code, "input_missing" | "not_found")
        || [
            "cwd must",
            "wxapkg file",
            "plain, non-empty",
            "no such file",
            "file not found",
            "cannot find the path",
            "系统找不到指定的文件",
        ]
        .iter()
        .any(|s| text.contains(s))
    {
        ("input_missing", CheckInputs)
    } else if text.contains("plugin disabled")
        || text.contains("integrity check")
        || text.contains("dependencies missing")
    {
        ("plugin_unavailable", CheckPlugin)
    } else if matches!(
        code,
        "connection_failed" | "service_unavailable" | "rate_limited"
    ) || [
        "connection refused",
        "connection reset",
        "service unavailable",
        "rate limit",
    ]
    .iter()
    .any(|s| text.contains(s))
    {
        ("service_unavailable", CheckService)
    } else {
        ("tool_failed", InspectFailure)
    }
}
