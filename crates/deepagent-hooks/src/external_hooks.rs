//! Declarative external hooks (Phase B — `hooks.json`).
//!
//! Mirrors Claude Code's `hooks.json`: instead of compiling a Rust [`Hook`] per
//! policy, a user/plugin declares hooks as JSON and an external command (or, in
//! the future, an MCP tool) runs at a lifecycle point. The classic example is a
//! `PreToolUse` validator that inspects a `Bash` command and **blocks** it.
//!
//! ## Schema (Claude-Code-compatible)
//!
//! ```json
//! {
//!   "hooks": {
//!     "PreToolUse": [
//!       {
//!         "matcher": "Edit|Write|MultiEdit",
//!         "hooks": [
//!           { "type": "command", "command": "python3 validate.py", "timeout": 10 }
//!         ]
//!       }
//!     ],
//!     "UserPromptSubmit": [
//!       { "hooks": [ { "type": "command", "command": "./gate.sh" } ] }
//!     ]
//!   }
//! }
//! ```
//!
//! ## Events → lifecycle points
//!
//! | hooks.json event   | [`HookPoint`]                |
//! | ------------------ | ---------------------------- |
//! | `PreToolUse`       | [`HookPoint::BeforeToolUse`] |
//! | `PostToolUse`      | [`HookPoint::AfterToolUse`]  |
//! | `UserPromptSubmit` | [`HookPoint::UserPromptSubmit`] |
//! | `Stop`             | [`HookPoint::Stop`]          |
//! | `SubagentStop`     | [`HookPoint::SubagentStop`]  |
//! | `SessionEnd`       | [`HookPoint::SessionEnd`]    |
//! | … (every [`HookEvent`] variant maps 1:1 — see [`HookEvent::point`]) | |
//!
//! ## Command protocol (Claude-Code-compatible)
//!
//! The external command receives a JSON payload on **stdin**:
//! `{ "session_id", "hook_event_name", "tool_name?", "tool_input?", "tool_use_id?",
//! "tool_response?", "error?", "prompt?" }`, and signals its decision via **exit code**:
//! - `0` — allow. stdout *may* carry a structured decision (see below).
//! - `2` — **block**: at a vetoable point this becomes [`HookOutcome::Deny`]
//!   with the command's stderr as the reason (fed back to the model).
//! - other non-zero — a non-blocking error: logged, treated as `Continue`.
//!
//! A `0`-exit command may also emit structured JSON on stdout to ask/deny:
//! `{ "decision": "block", "reason": "…" }` or
//! `{ "permissionDecision": "allow|deny|ask", "permissionDecisionReason": "…" }`
//! or the event-scoped Claude form
//! `{ "hookSpecificOutput": { "hookEventName": "PreToolUse",
//! "permissionDecision": "allow|deny|ask", "permissionDecisionReason": "…" } }`
//! or `{ "continue": false, "stopReason": "…" }`.
//!
//! AppCore supplies `cwd`, `transcript_path` and `transcript_format` to every
//! backend. `deepagent.events.v1` denotes a read-only, non-authoritative JSON
//! array of native Events, NOT Claude message JSONL. The path is leased only
//! during the callback: copy needed data before returning, not in a detached
//! process. Custom registries without a real history may omit this host input.
//!
//! ## Matcher
//!
//! `matcher` filters by **tool name** for `PreToolUse`/`PostToolUse` (ignored
//! for prompt/stop events). To keep the kernel dependency-free and offline, the
//! matcher is a *simplified* regex: alternation (`A|B|C`), a `*` / `.*` / empty
//! wildcard (match all), and case-insensitive tool-name equality with the same
//! Claude-Code aliases as [`crate::permission_rules`] (`Bash`↔`shell`,
//! `Read`↔`read_file`, …). Full PCRE is intentionally out of scope.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use deepagent_core::error::{CoreError, Result};
use deepagent_tools::ToolExecutionContext;

use crate::hook::{DecisionSource, Hook, HookOutcome, HookReport};
use crate::lifecycle::{HookContext, HookData, HookPoint};
use crate::registry::HookRegistry;

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x08000000;

/// Default command timeout when a hook omits `timeout` (seconds).
pub const DEFAULT_HOOK_TIMEOUT_SECS: u64 = 60;

/// A `hooks.json` lifecycle event (Claude Code naming).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum HookEvent {
    SessionStart,
    InstructionsLoaded,
    /// Before a tool runs (vetoable).
    PreToolUse,
    /// After a tool ran (observational).
    PostToolUse,
    PostToolUseFailure,
    PostToolBatch,
    PermissionRequest,
    PermissionDenied,
    /// When a user prompt is submitted (vetoable).
    UserPromptSubmit,
    /// When the main agent stops.
    Stop,
    StopFailure,
    PreCompact,
    PostCompact,
    SubagentStart,
    /// When a sub-agent stops.
    SubagentStop,
    SessionEnd,
    TaskCreated,
    TaskCompleted,
    WorktreeCreate,
    WorktreeRemove,
    CwdChanged,
    FileChanged,
    Notification,
}

impl HookEvent {
    /// Parse from the `hooks.json` key (e.g. "PreToolUse").
    pub fn parse(s: &str) -> Option<Self> {
        match s.trim() {
            "SessionStart" => Some(Self::SessionStart),
            "InstructionsLoaded" => Some(Self::InstructionsLoaded),
            "PreToolUse" => Some(Self::PreToolUse),
            "PostToolUse" => Some(Self::PostToolUse),
            "PostToolUseFailure" => Some(Self::PostToolUseFailure),
            "PostToolBatch" => Some(Self::PostToolBatch),
            "PermissionRequest" => Some(Self::PermissionRequest),
            "PermissionDenied" => Some(Self::PermissionDenied),
            "UserPromptSubmit" => Some(Self::UserPromptSubmit),
            "Stop" => Some(Self::Stop),
            "StopFailure" => Some(Self::StopFailure),
            "PreCompact" => Some(Self::PreCompact),
            "PostCompact" => Some(Self::PostCompact),
            "SubagentStart" => Some(Self::SubagentStart),
            "SubagentStop" => Some(Self::SubagentStop),
            "SessionEnd" => Some(Self::SessionEnd),
            "TaskCreated" => Some(Self::TaskCreated),
            "TaskCompleted" => Some(Self::TaskCompleted),
            "WorktreeCreate" => Some(Self::WorktreeCreate),
            "WorktreeRemove" => Some(Self::WorktreeRemove),
            "CwdChanged" => Some(Self::CwdChanged),
            "FileChanged" => Some(Self::FileChanged),
            "Notification" => Some(Self::Notification),
            _ => None,
        }
    }

    /// The `hooks.json` key string.
    pub fn label(&self) -> &'static str {
        match self {
            Self::SessionStart => "SessionStart",
            Self::InstructionsLoaded => "InstructionsLoaded",
            Self::PreToolUse => "PreToolUse",
            Self::PostToolUse => "PostToolUse",
            Self::PostToolUseFailure => "PostToolUseFailure",
            Self::PostToolBatch => "PostToolBatch",
            Self::PermissionRequest => "PermissionRequest",
            Self::PermissionDenied => "PermissionDenied",
            Self::UserPromptSubmit => "UserPromptSubmit",
            Self::Stop => "Stop",
            Self::StopFailure => "StopFailure",
            Self::PreCompact => "PreCompact",
            Self::PostCompact => "PostCompact",
            Self::SubagentStart => "SubagentStart",
            Self::SubagentStop => "SubagentStop",
            Self::SessionEnd => "SessionEnd",
            Self::TaskCreated => "TaskCreated",
            Self::TaskCompleted => "TaskCompleted",
            Self::WorktreeCreate => "WorktreeCreate",
            Self::WorktreeRemove => "WorktreeRemove",
            Self::CwdChanged => "CwdChanged",
            Self::FileChanged => "FileChanged",
            Self::Notification => "Notification",
        }
    }

    /// The runtime lifecycle point this event maps to.
    pub fn point(&self) -> HookPoint {
        match self {
            Self::SessionStart => HookPoint::SessionStart,
            Self::InstructionsLoaded => HookPoint::InstructionsLoaded,
            Self::PreToolUse => HookPoint::BeforeToolUse,
            Self::PostToolUse => HookPoint::AfterToolUse,
            Self::PostToolUseFailure => HookPoint::PostToolUseFailure,
            Self::PostToolBatch => HookPoint::PostToolBatch,
            Self::PermissionRequest => HookPoint::PermissionRequest,
            Self::PermissionDenied => HookPoint::PermissionDenied,
            Self::UserPromptSubmit => HookPoint::UserPromptSubmit,
            Self::Stop => HookPoint::Stop,
            Self::StopFailure => HookPoint::StopFailure,
            Self::PreCompact => HookPoint::BeforeCompact,
            Self::PostCompact => HookPoint::PostCompact,
            Self::SubagentStart => HookPoint::SubagentStart,
            Self::SubagentStop => HookPoint::SubagentStop,
            Self::SessionEnd => HookPoint::SessionEnd,
            Self::TaskCreated => HookPoint::TaskCreated,
            Self::TaskCompleted => HookPoint::TaskCompleted,
            Self::WorktreeCreate => HookPoint::WorktreeCreate,
            Self::WorktreeRemove => HookPoint::WorktreeRemove,
            Self::CwdChanged => HookPoint::CwdChanged,
            Self::FileChanged => HookPoint::FileChanged,
            Self::Notification => HookPoint::Notification,
        }
    }

    /// Whether `matcher` filters this event's tool name or load reason.
    pub fn uses_matcher(&self) -> bool {
        matches!(
            self,
            Self::PreToolUse
                | Self::PostToolUse
                | Self::PostToolUseFailure
                | Self::PermissionRequest
                | Self::PermissionDenied
                | Self::InstructionsLoaded
        )
    }
}

/// The action kind a single hook performs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HookActionType {
    /// Run an external command (the only executable type today).
    #[default]
    Command,
    /// POST the lifecycle payload to an HTTP endpoint.
    Http,
    /// Invoke an MCP tool (declared but not yet wired — see module docs).
    McpTool,
    /// Ask a model prompt hook runner for a decision.
    Prompt,
    /// Delegate hook evaluation to an isolated agent.
    Agent,
}

/// The shell environment used to run a command hook.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HookCommandShell {
    /// Pick a platform default.
    #[default]
    Auto,
    /// Windows Command Prompt (`cmd.exe`).
    Cmd,
    /// PowerShell (`pwsh` or Windows PowerShell).
    Powershell,
    /// Windows Subsystem for Linux (`wsl.exe -- bash -lc`).
    Wsl,
    /// POSIX bash login shell.
    Bash,
    /// POSIX sh.
    Sh,
    /// POSIX zsh login shell.
    Zsh,
}

impl HookCommandShell {
    /// Stable label for diagnostics.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Cmd => "cmd",
            Self::Powershell => "powershell",
            Self::Wsl => "wsl",
            Self::Bash => "bash",
            Self::Sh => "sh",
            Self::Zsh => "zsh",
        }
    }

    /// Parse a user/model supplied shell label.
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "" | "auto" | "default" => Some(Self::Auto),
            "cmd" | "command_prompt" | "commandprompt" => Some(Self::Cmd),
            "powershell" | "pwsh" | "ps" => Some(Self::Powershell),
            "wsl" | "wsl2" => Some(Self::Wsl),
            "bash" | "git_bash" | "git-bash" => Some(Self::Bash),
            "sh" => Some(Self::Sh),
            "zsh" => Some(Self::Zsh),
            _ => None,
        }
    }

    fn resolve(self) -> Self {
        match self {
            Self::Auto if cfg!(windows) => Self::Powershell,
            Self::Auto => Self::Sh,
            other => other,
        }
    }

    /// Stable label for the shell selected after resolving `auto`.
    pub fn resolved_label(self) -> &'static str {
        self.resolve().label()
    }
}

/// How an async hook runs in the background.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HookAsyncMode {
    /// Fire-and-forget: spawn and forget the result.
    FireAndForget,
    /// Spawn in background; re-inject result as a synthetic event when done.
    Rewake,
}

/// A single declared hook action (`{ "type", "command", "timeout" }`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HookAction {
    /// Action kind.
    #[serde(rename = "type", default)]
    pub action_type: HookActionType,
    /// The command line for `command` actions (or the MCP tool name).
    #[serde(default)]
    pub command: String,
    /// Prompt template for `prompt` and `agent` actions. The lifecycle payload
    /// replaces `$ARGUMENTS`, or is appended when the placeholder is absent.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub prompt: String,
    /// Optional model override for model-backed hook actions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// Optional isolated agent profile name for `agent` actions.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    /// Static arguments merged with the lifecycle payload for `mcp_tool`.
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    pub arguments: serde_json::Value,
    /// Endpoint for `http` actions.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub url: String,
    /// HTTP method for `http` actions (defaults to POST).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    /// Additional HTTP headers. Authorization values are redacted from logs.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
    /// Per-hook timeout in seconds (defaults to [`DEFAULT_HOOK_TIMEOUT_SECS`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeout: Option<u64>,
    /// Shell used to execute the command. Defaults to platform auto.
    #[serde(default, skip_serializing_if = "is_default_hook_shell")]
    pub shell: HookCommandShell,
    /// Environment variables injected when this command runs.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    /// Custom spinner/status text shown while this hook runs.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "statusMessage"
    )]
    pub status_message: Option<String>,
    /// Run this hook asynchronously in the background.
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "async")]
    pub async_mode: Option<HookAsyncMode>,
    /// Environment variable names allowed for `${{VAR}}` interpolation in HTTP
    /// headers. Empty list means no interpolation.
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        rename = "allowedEnvVars"
    )]
    pub allowed_env_vars: Vec<String>,
}

impl HookAction {
    /// The effective timeout duration.
    pub fn timeout_duration(&self) -> Duration {
        Duration::from_secs(self.timeout.unwrap_or(DEFAULT_HOOK_TIMEOUT_SECS))
    }
}

impl Default for HookAction {
    fn default() -> Self {
        Self {
            action_type: HookActionType::Command,
            command: String::new(),
            prompt: String::new(),
            model: None,
            agent: None,
            arguments: serde_json::Value::Null,
            url: String::new(),
            method: None,
            headers: BTreeMap::new(),
            timeout: None,
            shell: HookCommandShell::Auto,
            env: BTreeMap::new(),
            status_message: None,
            async_mode: None,
            allowed_env_vars: Vec::new(),
        }
    }
}

fn is_default_hook_shell(shell: &HookCommandShell) -> bool {
    *shell == HookCommandShell::Auto
}

/// A matcher group: an optional tool-name `matcher` + the actions to run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HookMatcherGroup {
    /// Tool-name matcher (simplified regex). `None` matches all.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matcher: Option<String>,
    /// The hook actions in this group.
    #[serde(default)]
    pub hooks: Vec<HookAction>,
    /// Permission-rule-style condition filter (e.g. `"Bash(git *)"`).
    /// The hook only fires when the condition matches the current context.
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "if")]
    pub if_condition: Option<String>,
    /// One-shot hook: auto-skips after the first applicable admission.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub once: bool,
}

/// A parsed `hooks.json` document.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct HookDefinitions {
    /// Events → matcher groups.
    #[serde(default)]
    pub hooks: BTreeMap<String, Vec<HookMatcherGroup>>,
}

impl HookDefinitions {
    /// Parse from a `hooks.json` string.
    pub fn parse(json: &str) -> Result<Self> {
        let definitions: Self = serde_json::from_str(json)
            .map_err(|e| CoreError::invalid(format!("invalid hooks.json: {e}")))?;
        definitions.validate()?;
        Ok(definitions)
    }

    pub fn validate(&self) -> Result<()> {
        for (event, groups) in &self.hooks {
            if HookEvent::parse(event).is_none() {
                return Err(CoreError::invalid(format!(
                    "unknown hooks.json event: {event}"
                )));
            }
            for group in groups {
                for action in &group.hooks {
                    match action.action_type {
                        HookActionType::Command => validate_command_action(action)?,
                        HookActionType::Http => validate_http_action(action)?,
                        HookActionType::McpTool => validate_mcp_action(action)?,
                        HookActionType::Prompt | HookActionType::Agent => {
                            validate_model_action(action)?
                        }
                    }
                }
            }
        }
        Ok(())
    }

    /// Whether there are no hooks at all.
    pub fn is_empty(&self) -> bool {
        self.hooks.values().all(|g| g.is_empty())
    }

    /// Total number of declared hook actions across all events/groups.
    pub fn action_count(&self) -> usize {
        self.hooks
            .values()
            .flat_map(|groups| groups.iter())
            .map(|g| g.hooks.len())
            .sum()
    }

    /// Build [`ExternalCommandHook`]s and register them into `registry`, using
    /// `runner` to execute commands. Unknown event keys and non-command actions
    /// are skipped with a warning. Returns the number of hooks registered.
    pub fn register_into(
        &self,
        registry: &mut HookRegistry,
        runner: Arc<dyn HookCommandRunner>,
    ) -> usize {
        let mut registered = 0;
        for (event_key, groups) in &self.hooks {
            let Some(event) = HookEvent::parse(event_key) else {
                tracing::warn!(
                    event = event_key.as_str(),
                    "unknown hooks.json event; skipping"
                );
                continue;
            };
            for group in groups {
                for action in &group.hooks {
                    let hook: Arc<dyn Hook> = if action.action_type == HookActionType::Http {
                        Arc::new(ExternalHttpHook {
                            event,
                            matcher: group.matcher.clone(),
                            if_condition: group.if_condition.clone(),
                            action: action.clone(),
                            client: reqwest::Client::new(),
                        })
                    } else if action.action_type != HookActionType::Command {
                        tracing::warn!(
                            event = event.label(),
                            "hook action ('{:?}') requires a host executor; skipping",
                            action.action_type
                        );
                        continue;
                    } else {
                        Arc::new(ExternalCommandHook {
                            event,
                            matcher: group.matcher.clone(),
                            if_condition: group.if_condition.clone(),
                            action: action.clone(),
                            runner: runner.clone(),
                        })
                    };
                    let hook = if group.once {
                        OnceHook::new(hook)
                    } else {
                        hook
                    };
                    registry.register(event.point(), hook);
                    registered += 1;
                }
            }
        }
        registered
    }

    /// Register every supported action. Model-, agent-, and MCP-backed actions
    /// are delegated to the host so this crate remains provider-neutral.
    pub fn register_into_with_host(
        &self,
        registry: &mut HookRegistry,
        runner: Arc<dyn HookCommandRunner>,
        host: Arc<dyn HookActionExecutor>,
    ) -> usize {
        self.register_into_with_host_wrapped(registry, runner, host, |hook| hook)
    }

    /// Register through the same construction path, letting a host apply a
    /// source authorization wrapper to every action type before dispatch.
    /// The wrapper encloses matcher/once behavior so a skipped untrusted hook
    /// does not consume its one-shot state or launch an external action.
    pub fn register_into_with_host_wrapped(
        &self,
        registry: &mut HookRegistry,
        runner: Arc<dyn HookCommandRunner>,
        host: Arc<dyn HookActionExecutor>,
        wrap: impl Fn(Arc<dyn Hook>) -> Arc<dyn Hook>,
    ) -> usize {
        let mut registered = 0;
        for (event_key, groups) in &self.hooks {
            let Some(event) = HookEvent::parse(event_key) else {
                tracing::warn!(
                    event = event_key.as_str(),
                    "unknown hooks.json event; skipping"
                );
                continue;
            };
            for group in groups {
                for action in &group.hooks {
                    let hook: Arc<dyn Hook> = match action.action_type {
                        HookActionType::Command => Arc::new(ExternalCommandHook {
                            event,
                            matcher: group.matcher.clone(),
                            if_condition: group.if_condition.clone(),
                            action: action.clone(),
                            runner: runner.clone(),
                        }),
                        HookActionType::Http => Arc::new(ExternalHttpHook {
                            event,
                            matcher: group.matcher.clone(),
                            if_condition: group.if_condition.clone(),
                            action: action.clone(),
                            client: reqwest::Client::new(),
                        }),
                        HookActionType::McpTool
                        | HookActionType::Prompt
                        | HookActionType::Agent => Arc::new(ExternalHostHook {
                            event,
                            matcher: group.matcher.clone(),
                            if_condition: group.if_condition.clone(),
                            action: action.clone(),
                            host: host.clone(),
                        }),
                    };
                    let hook = if group.once {
                        OnceHook::new(hook)
                    } else {
                        hook
                    };
                    registry.register(event.point(), wrap(hook));
                    registered += 1;
                }
            }
        }
        registered
    }
}

fn validate_mcp_action(action: &HookAction) -> Result<()> {
    if action.command.trim().is_empty() {
        return Err(CoreError::invalid("MCP hook tool name cannot be empty"));
    }
    if !action.arguments.is_null() && !action.arguments.is_object() {
        return Err(CoreError::invalid(
            "MCP hook arguments must be a JSON object",
        ));
    }
    Ok(())
}

fn validate_model_action(action: &HookAction) -> Result<()> {
    if action.prompt.trim().is_empty() && action.command.trim().is_empty() {
        return Err(CoreError::invalid(
            "prompt/agent hook prompt cannot be empty",
        ));
    }
    Ok(())
}

fn validate_http_action(action: &HookAction) -> Result<()> {
    let url = reqwest::Url::parse(action.url.trim())
        .map_err(|error| CoreError::invalid(format!("invalid HTTP hook URL: {error}")))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(CoreError::invalid("HTTP hook URL must use http or https"));
    }
    let method = action
        .method
        .as_deref()
        .unwrap_or("POST")
        .to_ascii_uppercase();
    if !matches!(method.as_str(), "POST" | "PUT" | "PATCH") {
        return Err(CoreError::invalid(
            "HTTP hook method must be POST, PUT, or PATCH",
        ));
    }
    Ok(())
}

fn validate_command_action(action: &HookAction) -> Result<()> {
    if action.command.trim().is_empty() {
        return Err(CoreError::invalid("hook command cannot be empty"));
    }
    let command = action.command.trim().to_ascii_lowercase();
    if action.shell.resolve() == HookCommandShell::Powershell
        && ["powershell ", "powershell.exe ", "pwsh ", "pwsh.exe "]
            .iter()
            .any(|prefix| command.starts_with(prefix))
    {
        return Err(CoreError::invalid(
            "PowerShell hook command must contain only the script body; choose shell='powershell' instead of nesting powershell -Command",
        ));
    }
    for key in action.env.keys() {
        let upper = key.trim().to_ascii_uppercase();
        if is_reserved_hook_env(&upper) {
            return Err(CoreError::invalid(format!(
                "hook environment cannot override reserved variable: {key}"
            )));
        }
    }
    Ok(())
}

fn is_reserved_hook_env(key: &str) -> bool {
    matches!(
        key,
        "PATH"
            | "PATHEXT"
            | "SYSTEMROOT"
            | "WINDIR"
            | "COMSPEC"
            | "HOME"
            | "USERPROFILE"
            | "SHELL"
            | "TMP"
            | "TEMP"
            | "API_KEY"
            | "OPENAI_API_KEY"
            | "ANTHROPIC_API_KEY"
            | "DEEPSEEK_API_KEY"
    ) || key.starts_with("DEEPAGENT_")
}

/// The captured result of running a hook command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookCommandResult {
    /// Process exit code (or a synthetic non-zero on spawn/timeout failure).
    pub exit_code: i32,
    /// Captured stdout.
    pub stdout: String,
    /// Captured stderr.
    pub stderr: String,
}

/// Runs an external hook command with a JSON stdin payload and a timeout.
///
/// Pluggable so the runtime can sandbox later and tests run offline.
#[async_trait]
pub trait HookCommandRunner: Send + Sync {
    /// Opaque execution identity. Independent custom runners are not assumed
    /// equivalent. Override only when all execution context is represented;
    /// never log this key, which may include private environment values.
    fn dedup_scope(&self) -> String {
        format!("{}:{:p}", std::any::type_name::<Self>(), self)
    }

    /// Run `command`, writing `stdin_json` to its stdin, killing it after
    /// `timeout`. Returns the captured result.
    async fn run(
        &self,
        command: &str,
        stdin_json: &str,
        shell: HookCommandShell,
        env: &BTreeMap<String, String>,
        timeout: Duration,
    ) -> Result<HookCommandResult>;

    /// Process-backed runners retain their existing drop/tree-kill owner.
    async fn run_with_context(
        &self,
        command: &str,
        stdin_json: &str,
        shell: HookCommandShell,
        env: &BTreeMap<String, String>,
        timeout: Duration,
        execution: ToolExecutionContext,
    ) -> Result<HookCommandResult> {
        tokio::select! {
            biased;
            _ = execution.cancelled() => Err(CoreError::other("command hook cancelled by user")),
            result = self.run(command, stdin_json, shell, env, timeout) => result,
        }
    }
}

/// Executes host-owned hook action types without coupling this crate to a
/// model provider, MCP transport, or agent runtime.
#[async_trait]
pub trait HookActionExecutor: Send + Sync {
    /// Default to this executor instance: equal action declarations do not
    /// establish equivalence of two arbitrary hosts and their hidden state.
    fn dedup_scope(&self) -> String {
        format!("{}:{:p}", std::any::type_name::<Self>(), self)
    }

    async fn execute(&self, action: &HookAction, payload: serde_json::Value)
        -> Result<HookOutcome>;

    async fn execute_with_context(
        &self,
        action: &HookAction,
        payload: serde_json::Value,
        _execution: ToolExecutionContext,
    ) -> Result<HookOutcome> {
        self.execute(action, payload).await
    }
}

/// Real OS process runner (spawns via the platform shell, pipes JSON to stdin).
#[derive(Debug, Clone, Default)]
pub struct SystemHookRunner;

#[async_trait]
impl HookCommandRunner for SystemHookRunner {
    fn dedup_scope(&self) -> String {
        // No instance-specific state. Ambient process context is common to
        // every instance during a dispatch; scoped adapters supply their own.
        "system_hook_runner_v1".into()
    }

    async fn run(
        &self,
        command: &str,
        stdin_json: &str,
        shell: HookCommandShell,
        env: &BTreeMap<String, String>,
        timeout: Duration,
    ) -> Result<HookCommandResult> {
        run_hook_process(command, stdin_json, shell, env, timeout, None).await
    }
}

impl SystemHookRunner {
    /// Run a hook command in a specific working directory.
    pub async fn run_in_dir(
        &self,
        command: &str,
        stdin_json: &str,
        shell: HookCommandShell,
        env: &BTreeMap<String, String>,
        timeout: Duration,
        cwd: &Path,
    ) -> Result<HookCommandResult> {
        run_hook_process(command, stdin_json, shell, env, timeout, Some(cwd)).await
    }
}

async fn run_hook_process(
    command: &str,
    stdin_json: &str,
    shell: HookCommandShell,
    env: &BTreeMap<String, String>,
    timeout: Duration,
    cwd: Option<&Path>,
) -> Result<HookCommandResult> {
    use tokio::io::AsyncWriteExt;

    let (mut cmd, _script_guard) = prepare_hook_command(shell, command)?;
    if let Some(cwd) = cwd {
        cmd.current_dir(cwd);
    }
    cmd.stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    cmd.envs(env);
    cmd.env("PYTHONIOENCODING", "utf-8")
        .env("PYTHONUTF8", "1")
        .env("POWERSHELL_TELEMETRY_OPTOUT", "1");
    cmd.kill_on_drop(true);
    #[cfg(windows)]
    {
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.as_std_mut().process_group(0);
    }

    let mut child = cmd
        .spawn()
        .map_err(|e| CoreError::other(format!("hook spawn failed: {e}")))?;
    let pid = child.id().unwrap_or_default();
    let mut process_tree = ProcessTreeGuard::new(pid);

    if let Some(mut stdin) = child.stdin.take() {
        let payload = stdin_json.as_bytes().to_vec();
        // Best-effort: ignore broken-pipe if the child closed stdin early.
        let _ = stdin.write_all(&payload).await;
        let _ = stdin.shutdown().await;
    }

    let output = match tokio::time::timeout(timeout, child.wait_with_output()).await {
        Ok(res) => {
            let output = res.map_err(|e| CoreError::other(format!("hook wait failed: {e}")))?;
            process_tree.disarm();
            output
        }
        Err(_) => {
            return Ok(HookCommandResult {
                exit_code: 124, // conventional timeout code
                stdout: String::new(),
                stderr: format!("hook timed out after {timeout:?}"),
            });
        }
    };

    Ok(HookCommandResult {
        exit_code: output.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    })
}

fn prepare_hook_command(
    shell: HookCommandShell,
    command: &str,
) -> Result<(tokio::process::Command, Option<tempfile::TempPath>)> {
    let needs_script = match shell.resolve() {
        HookCommandShell::Powershell => encode_powershell_command(command).len() > 24_000,
        HookCommandShell::Cmd => command.encode_utf16().count() > 7_000,
        HookCommandShell::Bash | HookCommandShell::Sh | HookCommandShell::Zsh => {
            command.len() > 100_000
        }
        HookCommandShell::Wsl | HookCommandShell::Auto => false,
    };
    if !needs_script {
        return Ok((build_hook_command(shell, command), None));
    }
    let suffix = match shell.resolve() {
        HookCommandShell::Powershell => ".ps1",
        HookCommandShell::Cmd => ".cmd",
        _ => ".sh",
    };
    let mut file = tempfile::Builder::new()
        .prefix("deepagent-hook-")
        .suffix(suffix)
        .tempfile()
        .map_err(|error| CoreError::other(format!("hook temp script failed: {error}")))?;
    let body = if shell.resolve() == HookCommandShell::Powershell {
        wrap_powershell_command(command)
    } else {
        command.to_string()
    };
    file.write_all(body.as_bytes())
        .map_err(|error| CoreError::other(format!("hook temp script write failed: {error}")))?;
    file.flush()
        .map_err(|error| CoreError::other(format!("hook temp script flush failed: {error}")))?;
    let path = file.into_temp_path();
    let path_text = path.to_string_lossy().to_string();
    let command = match shell.resolve() {
        HookCommandShell::Powershell => {
            let mut command = tokio::process::Command::new(powershell_executable());
            command.args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-File",
                path_text.as_str(),
            ]);
            command
        }
        HookCommandShell::Cmd => {
            let mut command = tokio::process::Command::new("cmd.exe");
            command.args(["/D", "/S", "/C", path_text.as_str()]);
            command
        }
        HookCommandShell::Bash => {
            let mut command = tokio::process::Command::new("bash");
            command.arg(path_text);
            command
        }
        HookCommandShell::Zsh => {
            let mut command = tokio::process::Command::new("zsh");
            command.arg(path_text);
            command
        }
        HookCommandShell::Sh | HookCommandShell::Auto => {
            let mut command = tokio::process::Command::new("sh");
            command.arg(path_text);
            command
        }
        HookCommandShell::Wsl => unreachable!("WSL hook does not use a host temp script"),
    };
    Ok((command, Some(path)))
}

fn build_hook_command(shell: HookCommandShell, command: &str) -> tokio::process::Command {
    match shell.resolve() {
        HookCommandShell::Cmd => {
            let mut c = tokio::process::Command::new("cmd.exe");
            configure_cmd_args(&mut c, command);
            c
        }
        HookCommandShell::Powershell => {
            let mut c = tokio::process::Command::new(powershell_executable());
            let encoded = encode_powershell_command(command);
            c.args([
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-EncodedCommand",
                encoded.as_str(),
            ]);
            c
        }
        HookCommandShell::Wsl => {
            let mut c = if cfg!(windows) {
                tokio::process::Command::new("wsl.exe")
            } else {
                tokio::process::Command::new("sh")
            };
            if cfg!(windows) {
                c.args(["--", "bash", "-lc", command]);
            } else {
                c.args(["-c", command]);
            }
            c
        }
        HookCommandShell::Bash => {
            let mut c = tokio::process::Command::new("bash");
            c.args(["-lc", command]);
            c
        }
        HookCommandShell::Zsh => {
            let mut c = tokio::process::Command::new("zsh");
            c.args(["-lc", command]);
            c
        }
        HookCommandShell::Sh | HookCommandShell::Auto => {
            let mut c = if cfg!(windows) {
                tokio::process::Command::new("cmd.exe")
            } else {
                tokio::process::Command::new("sh")
            };
            if cfg!(windows) {
                configure_cmd_args(&mut c, command);
            } else {
                c.args(["-c", command]);
            }
            c
        }
    }
}

fn powershell_executable() -> &'static str {
    if cfg!(windows) {
        if command_available("pwsh.exe") {
            "pwsh.exe"
        } else {
            "powershell.exe"
        }
    } else if command_available("pwsh") {
        "pwsh"
    } else {
        "powershell"
    }
}

struct ProcessTreeGuard {
    pid: u32,
    armed: bool,
    #[cfg(windows)]
    job: Option<WindowsJob>,
}

impl ProcessTreeGuard {
    fn new(pid: u32) -> Self {
        Self {
            pid,
            armed: true,
            #[cfg(windows)]
            job: WindowsJob::attach(pid).ok(),
        }
    }

    fn disarm(&mut self) {
        self.armed = false;
        #[cfg(windows)]
        if let Some(job) = self.job.as_mut() {
            job.disarm();
        }
    }
}

impl Drop for ProcessTreeGuard {
    fn drop(&mut self) {
        if self.armed && self.pid != 0 {
            #[cfg(unix)]
            unsafe {
                libc::kill(-(self.pid as i32), libc::SIGKILL);
            }
        }
    }
}

#[cfg(windows)]
struct WindowsJob {
    handle: windows_sys::Win32::Foundation::HANDLE,
    armed: bool,
}

#[cfg(windows)]
unsafe impl Send for WindowsJob {}

#[cfg(windows)]
impl WindowsJob {
    fn attach(pid: u32) -> std::io::Result<Self> {
        use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
        use windows_sys::Win32::System::JobObjects::{
            AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
            SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        };
        use windows_sys::Win32::System::Threading::{
            OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA, PROCESS_TERMINATE,
        };
        unsafe {
            let handle = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if handle.is_null() {
                return Err(std::io::Error::last_os_error());
            }
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(
                handle,
                JobObjectExtendedLimitInformation,
                &info as *const _ as *const _,
                std::mem::size_of_val(&info) as u32,
            ) == 0
            {
                CloseHandle(handle);
                return Err(std::io::Error::last_os_error());
            }
            let process = OpenProcess(
                PROCESS_SET_QUOTA | PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION,
                0,
                pid,
            );
            if process.is_null() || process == INVALID_HANDLE_VALUE {
                CloseHandle(handle);
                return Err(std::io::Error::last_os_error());
            }
            let assigned = AssignProcessToJobObject(handle, process);
            CloseHandle(process);
            if assigned == 0 {
                CloseHandle(handle);
                return Err(std::io::Error::last_os_error());
            }
            Ok(Self {
                handle,
                armed: true,
            })
        }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

#[cfg(windows)]
impl Drop for WindowsJob {
    fn drop(&mut self) {
        unsafe {
            if self.armed {
                windows_sys::Win32::System::JobObjects::TerminateJobObject(self.handle, 1);
            }
            windows_sys::Win32::Foundation::CloseHandle(self.handle);
        }
    }
}

fn configure_cmd_args(cmd: &mut tokio::process::Command, command: &str) {
    let command = format!("chcp 65001 >NUL && {command}");
    cmd.arg("/D").arg("/S").arg("/C");
    #[cfg(windows)]
    {
        cmd.raw_arg(command);
    }
    #[cfg(not(windows))]
    {
        cmd.arg(command);
    }
}

fn command_available(bin: &str) -> bool {
    let mut cmd = std::process::Command::new(bin);
    cmd.arg("--version");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.output()
        .map(|out| out.status.success())
        .unwrap_or(false)
}

fn encode_powershell_command(command: &str) -> String {
    let command = wrap_powershell_command(command);
    let mut utf16le = Vec::with_capacity(command.len() * 2);
    for unit in command.encode_utf16() {
        utf16le.extend_from_slice(&unit.to_le_bytes());
    }
    base64_encode(&utf16le)
}

fn wrap_powershell_command(command: &str) -> String {
    format!(
        "{command}; if ($null -ne $global:LASTEXITCODE) {{ exit $global:LASTEXITCODE }} elseif ($?) {{ exit 0 }} else {{ exit 1 }}"
    )
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0];
        let b1 = *chunk.get(1).unwrap_or(&0);
        let b2 = *chunk.get(2).unwrap_or(&0);
        out.push(TABLE[(b0 >> 2) as usize] as char);
        out.push(TABLE[(((b0 & 0b0000_0011) << 4) | (b1 >> 4)) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[(((b1 & 0b0000_1111) << 2) | (b2 >> 6)) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(b2 & 0b0011_1111) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Admit at most one applicable invocation per wrapper instance. Cloned
/// registries share its state; registering definitions again creates new state.
/// Admission consumes the opportunity even if execution later denies, fails,
/// times out, is cancelled or is dropped: external effects cannot be rolled back.
pub struct OnceHook {
    inner: Arc<dyn Hook>,
    fired: std::sync::atomic::AtomicBool,
}

impl OnceHook {
    pub fn new(inner: Arc<dyn Hook>) -> Arc<Self> {
        Arc::new(Self {
            inner,
            fired: std::sync::atomic::AtomicBool::new(false),
        })
    }
}

#[async_trait]
impl Hook for OnceHook {
    fn name(&self) -> &str {
        self.inner.name()
    }

    fn dedup_key(&self) -> String {
        serde_json::json!(["once_hook", self.inner.dedup_key()]).to_string()
    }

    fn applies(&self, ctx: &HookContext) -> bool {
        self.inner.applies(ctx)
    }

    async fn run(&self, ctx: &HookContext) -> Result<HookOutcome> {
        self.run_with_context(ctx, ToolExecutionContext::default())
            .await
    }

    async fn run_with_context(
        &self,
        ctx: &HookContext,
        execution: ToolExecutionContext,
    ) -> Result<HookOutcome> {
        self.run_report(ctx, execution)
            .await
            .map(|report| report.outcome)
    }

    async fn run_report(
        &self,
        ctx: &HookContext,
        execution: ToolExecutionContext,
    ) -> Result<HookReport> {
        if !self.applies(ctx) {
            return Ok(HookReport::decision(HookOutcome::Continue));
        }
        if execution.is_cancelled() {
            return Err(CoreError::other("one-shot hook cancelled before admission"));
        }
        if self.fired.swap(true, std::sync::atomic::Ordering::SeqCst) {
            return Ok(HookReport::decision(HookOutcome::Continue));
        }
        self.inner.run_report(ctx, execution).await
    }
}

/// A [`Hook`] backed by an external command from `hooks.json`.
pub struct ExternalCommandHook {
    event: HookEvent,
    matcher: Option<String>,
    if_condition: Option<String>,
    action: HookAction,
    runner: Arc<dyn HookCommandRunner>,
}

// Keep the full declaration in one structured identity, rather than maintaining
// a partial field list for each backend. Expand only defaults whose equivalence
// is established by execution here. Other distinct declarations stay distinct.
// This transient key can contain private prompt/header/env values: never log it.
fn external_hook_dedup_key(
    event: HookEvent,
    matcher: Option<&str>,
    condition: Option<&str>,
    action: &HookAction,
    execution_scope: Option<String>,
) -> String {
    let mut action = action.clone();
    action.timeout = Some(action.timeout_duration().as_secs());
    match action.action_type {
        HookActionType::Command => action.shell = action.shell.resolve(),
        HookActionType::Http => {
            action.method = Some(action.method.take().unwrap_or_else(|| "POST".into()));
            action.url = action.url.trim().into();
        }
        _ => {}
    }
    let matcher = matcher.map(str::trim).unwrap_or("*");
    let matcher = if matches!(matcher, "" | ".*") {
        "*"
    } else {
        matcher
    };
    let condition = condition
        .map(str::trim)
        .filter(|value| !matches!(*value, "" | "*"));
    let mut identity = serde_json::json!({
        "kind": "external_hook",
        "version": 1,
        "event": event,
        "matcher": matcher,
        "condition": condition,
        "action": action,
        "execution_scope": execution_scope,
    });
    // Also canonicalize nested MCP arguments when preserve_order is enabled by
    // another workspace consumer; JSON object insertion order is not behavior.
    identity.sort_all_objects();
    identity.to_string()
}

// One declarative filter for direct execution and one-shot admission across
// command, HTTP and host-owned actions. It performs no I/O or state mutation.
fn external_hook_applies(
    event: HookEvent,
    matcher: Option<&str>,
    condition: Option<&str>,
    ctx: &HookContext,
) -> bool {
    if condition.is_some_and(|condition| !evaluate_condition(condition, ctx)) {
        return false;
    }
    match (event.uses_matcher(), matcher, &ctx.data) {
        (true, Some(matcher), HookData::Tool { name, .. }) => matcher_matches(matcher, name),
        (true, Some(matcher), HookData::InstructionsLoaded { load_reason, .. }) => {
            matcher_matches(matcher, load_reason.label())
        }
        _ => true,
    }
}

#[async_trait]
impl Hook for ExternalCommandHook {
    fn name(&self) -> &str {
        "external_command_hook"
    }

    fn applies(&self, ctx: &HookContext) -> bool {
        external_hook_applies(
            self.event,
            self.matcher.as_deref(),
            self.if_condition.as_deref(),
            ctx,
        )
    }

    fn dedup_key(&self) -> String {
        external_hook_dedup_key(
            self.event,
            self.matcher.as_deref(),
            self.if_condition.as_deref(),
            &self.action,
            Some(self.runner.dedup_scope()),
        )
    }

    async fn run(&self, ctx: &HookContext) -> Result<HookOutcome> {
        self.run_with_context(ctx, ToolExecutionContext::default())
            .await
    }

    async fn run_with_context(
        &self,
        ctx: &HookContext,
        execution: ToolExecutionContext,
    ) -> Result<HookOutcome> {
        self.run_report(ctx, execution)
            .await
            .map(|report| report.outcome)
    }

    async fn run_report(
        &self,
        ctx: &HookContext,
        execution: ToolExecutionContext,
    ) -> Result<HookReport> {
        if !self.applies(ctx) {
            return Ok(HookReport::decision(HookOutcome::Continue));
        }

        let payload = build_hook_payload(self.event, ctx);
        let stdin_json = serde_json::to_string(&payload)?;
        let result = self
            .runner
            .run_with_context(
                &self.action.command,
                &stdin_json,
                self.action.shell,
                &self.action.env,
                self.action.timeout_duration(),
                execution,
            )
            .await?;

        Ok(interpret_report_for_event(&result, self.event))
    }
}

/// A lifecycle hook whose execution is owned by the embedding application.
pub struct ExternalHostHook {
    event: HookEvent,
    matcher: Option<String>,
    if_condition: Option<String>,
    action: HookAction,
    host: Arc<dyn HookActionExecutor>,
}

#[async_trait]
impl Hook for ExternalHostHook {
    fn applies(&self, ctx: &HookContext) -> bool {
        external_hook_applies(
            self.event,
            self.matcher.as_deref(),
            self.if_condition.as_deref(),
            ctx,
        )
    }

    fn name(&self) -> &str {
        match self.action.action_type {
            HookActionType::McpTool => "external_mcp_hook",
            HookActionType::Prompt => "external_prompt_hook",
            HookActionType::Agent => "external_agent_hook",
            HookActionType::Command | HookActionType::Http => "external_host_hook",
        }
    }

    fn dedup_key(&self) -> String {
        external_hook_dedup_key(
            self.event,
            self.matcher.as_deref(),
            self.if_condition.as_deref(),
            &self.action,
            Some(self.host.dedup_scope()),
        )
    }

    async fn run(&self, ctx: &HookContext) -> Result<HookOutcome> {
        self.run_with_context(ctx, ToolExecutionContext::default())
            .await
    }

    async fn run_with_context(
        &self,
        ctx: &HookContext,
        execution: ToolExecutionContext,
    ) -> Result<HookOutcome> {
        if !self.applies(ctx) {
            return Ok(HookOutcome::Continue);
        }
        let child = execution
            .child()
            .with_timeout(self.action.timeout_duration());
        crate::execution::run_controlled(
            &execution,
            &child,
            Some(self.action.timeout_duration()),
            self.host.execute_with_context(
                &self.action,
                build_hook_payload(self.event, ctx),
                child.clone(),
            ),
        )
        .await
    }
}

/// A lifecycle hook delivered as a JSON HTTP request.
pub struct ExternalHttpHook {
    event: HookEvent,
    matcher: Option<String>,
    if_condition: Option<String>,
    action: HookAction,
    client: reqwest::Client,
}

#[async_trait]
impl Hook for ExternalHttpHook {
    fn name(&self) -> &str {
        "external_http_hook"
    }

    fn applies(&self, ctx: &HookContext) -> bool {
        external_hook_applies(
            self.event,
            self.matcher.as_deref(),
            self.if_condition.as_deref(),
            ctx,
        )
    }

    fn dedup_key(&self) -> String {
        external_hook_dedup_key(
            self.event,
            self.matcher.as_deref(),
            self.if_condition.as_deref(),
            &self.action,
            None,
        )
    }

    async fn run_with_context(
        &self,
        ctx: &HookContext,
        execution: ToolExecutionContext,
    ) -> Result<HookOutcome> {
        // Dropping reqwest's in-flight request/body stops the local HTTP wait;
        // this does not promise rollback of a remote side effect.
        tokio::select! {
            biased;
            _ = execution.cancelled() => Err(CoreError::other("HTTP hook cancelled by user")),
            result = self.run(ctx) => result,
        }
    }

    async fn run(&self, ctx: &HookContext) -> Result<HookOutcome> {
        if !self.applies(ctx) {
            return Ok(HookOutcome::Continue);
        }
        let method = self
            .action
            .method
            .as_deref()
            .unwrap_or("POST")
            .parse::<reqwest::Method>()
            .map_err(|error| CoreError::invalid(format!("invalid HTTP hook method: {error}")))?;
        let mut request = self
            .client
            .request(method, self.action.url.trim())
            .timeout(self.action.timeout_duration())
            .header(reqwest::header::CONTENT_TYPE, "application/json")
            .body(serde_json::to_vec(&build_hook_payload(self.event, ctx))?);
        for (name, value) in &self.action.headers {
            let resolved = interpolate_env_vars(value, &self.action.allowed_env_vars);
            request = request.header(name, resolved);
        }
        let response = request
            .send()
            .await
            .map_err(|error| CoreError::other(format!("HTTP hook request failed: {error}")))?;
        let status = response.status();
        let body = response
            .text()
            .await
            .map_err(|error| CoreError::other(format!("HTTP hook response failed: {error}")))?;
        let result = if status.is_success() {
            HookCommandResult {
                exit_code: 0,
                stdout: body,
                stderr: String::new(),
            }
        } else if status == reqwest::StatusCode::FORBIDDEN {
            HookCommandResult {
                exit_code: 2,
                stdout: String::new(),
                stderr: if body.trim().is_empty() {
                    "blocked by HTTP hook".to_string()
                } else {
                    body
                },
            }
        } else {
            HookCommandResult {
                exit_code: status.as_u16() as i32,
                stdout: String::new(),
                stderr: body,
            }
        };
        Ok(interpret_result_for_event(&result, Some(self.event)))
    }
}

/// Map checkpoint mutation labels to the stable Claude-compatible event enum.
fn file_change_event(kind: &str) -> Option<&'static str> {
    match kind {
        "created" => Some("add"),
        "modified" => Some("change"),
        "deleted" => Some("unlink"),
        _ => None,
    }
}

/// Map internal compaction reasons to the stable Claude-compatible trigger.
/// The detailed reason remains in runtime events; hook consumers only receive
/// the protocol's manual/automatic distinction.
fn compact_hook_trigger(trigger: &str) -> &'static str {
    if trigger == "manual" {
        "manual"
    } else {
        "auto"
    }
}

// One wire projection for command stdin, HTTP body and host-owned actions.
fn build_hook_payload(event: HookEvent, ctx: &HookContext) -> serde_json::Value {
    let mut payload = serde_json::Map::new();
    payload.insert(
        "session_id".into(),
        serde_json::json!(ctx.session_id.to_string()),
    );
    payload.insert("hook_event_name".into(), serde_json::json!(event.label()));
    if event == HookEvent::Stop {
        // The current completion gate does not recursively invoke Stop hooks;
        // expose that stable state instead of omitting Claude's required flag.
        payload.insert("stop_hook_active".into(), serde_json::json!(false));
    }
    if let Some(base) = &ctx.base_input {
        payload.insert("cwd".into(), serde_json::json!(base.cwd));
        payload.insert(
            "transcript_path".into(),
            serde_json::json!(base.transcript_path),
        );
        payload.insert(
            "transcript_format".into(),
            serde_json::json!(base.transcript_format),
        );
    }
    match &ctx.data {
        HookData::SessionStart { source }
            if event == HookEvent::SessionStart && ctx.point == event.point() =>
        {
            payload.insert("source".into(), serde_json::json!(source));
        }
        HookData::SessionEnd { reason }
            if event == HookEvent::SessionEnd && ctx.point == event.point() =>
        {
            payload.insert("reason".into(), serde_json::json!(reason));
        }
        // Mismatched/legacy custom contexts cannot manufacture lifecycle data
        // for an unrelated event; only the real owner supplies these fields.
        HookData::SessionStart { .. } | HookData::SessionEnd { .. } => {}
        HookData::Tool {
            name,
            arguments,
            ok,
            call_id,
            result,
            error,
        } => {
            payload.insert("tool_name".into(), serde_json::json!(name));
            payload.insert("tool_input".into(), arguments.clone());
            match (event, ctx.point) {
                (HookEvent::PreToolUse, HookPoint::BeforeToolUse) => {
                    if let Some(call_id) = call_id {
                        payload.insert("tool_use_id".into(), serde_json::json!(call_id));
                    }
                }
                (HookEvent::PostToolUse, HookPoint::AfterToolUse) if *ok == Some(true) => {
                    if let Some(call_id) = call_id {
                        payload.insert("tool_use_id".into(), serde_json::json!(call_id));
                    }
                    if let Some(result) = result {
                        payload.insert("tool_response".into(), result.clone());
                    }
                }
                (HookEvent::PostToolUseFailure, HookPoint::PostToolUseFailure)
                    if *ok == Some(false) =>
                {
                    if let Some(call_id) = call_id {
                        payload.insert("tool_use_id".into(), serde_json::json!(call_id));
                    }
                    if let Some(error) = error {
                        payload.insert("error".into(), serde_json::json!(error));
                    }
                }
                _ => {}
            }
        }
        HookData::ToolBatch { tools } => {
            payload.insert("tool_calls".into(), serde_json::json!(tools));
            payload.insert("tool_batch".into(), serde_json::json!(tools));
            payload.insert("tool_count".into(), serde_json::json!(tools.len()));
        }
        HookData::Prompt { text } => {
            payload.insert("prompt".into(), serde_json::json!(text));
        }
        HookData::Verification { command, detail } => {
            payload.insert("command".into(), serde_json::json!(command));
            payload.insert("detail".into(), serde_json::json!(detail));
        }
        HookData::Response { content } => {
            payload.insert("content".into(), serde_json::json!(content));
        }
        HookData::StopFailure { content, error }
            if event == HookEvent::StopFailure && ctx.point == HookPoint::StopFailure =>
        {
            payload.insert("content".into(), serde_json::json!(content));
            payload.insert(
                "error_format".into(),
                serde_json::json!("deepagent.stop_failure.v1"),
            );
            payload.insert("error".into(), serde_json::json!(error));
        }
        HookData::StopFailure { .. } => {}
        HookData::Instructions { paths } => {
            payload.insert("paths".into(), serde_json::json!(paths));
        }
        HookData::InstructionsLoaded {
            file_path,
            memory_type,
            load_reason,
        } if event == HookEvent::InstructionsLoaded && ctx.point == event.point() => {
            payload.insert("file_path".into(), serde_json::json!(file_path));
            payload.insert("memory_type".into(), serde_json::json!(memory_type.label()));
            payload.insert("load_reason".into(), serde_json::json!(load_reason.label()));
            payload.insert("paths".into(), serde_json::json!([file_path]));
        }
        HookData::InstructionsLoaded { .. } => {}
        HookData::Permission {
            tool,
            arguments,
            reason,
        } => {
            payload.insert("tool_name".into(), serde_json::json!(tool));
            payload.insert("tool_input".into(), arguments.clone());
            payload.insert("reason".into(), serde_json::json!(reason));
        }
        HookData::PermissionDenied {
            call_id,
            tool,
            arguments,
            reason,
        } if event == HookEvent::PermissionDenied && ctx.point == event.point() => {
            payload.insert("tool_use_id".into(), serde_json::json!(call_id));
            payload.insert("tool_name".into(), serde_json::json!(tool));
            payload.insert("tool_input".into(), arguments.clone());
            payload.insert("reason".into(), serde_json::json!(reason));
        }
        HookData::PermissionDenied { .. } => {}
        HookData::Compact {
            trigger,
            summary: _,
        } if event == HookEvent::PreCompact && ctx.point == HookPoint::BeforeCompact => {
            // `custom_instructions` is nullable until an explicit manual
            // compaction API supplies one.
            payload.insert(
                "trigger".into(),
                serde_json::json!(compact_hook_trigger(trigger)),
            );
            payload.insert("custom_instructions".into(), serde_json::Value::Null);
        }
        HookData::Compact { trigger, summary }
            if event == HookEvent::PostCompact && ctx.point == HookPoint::PostCompact =>
        {
            payload.insert(
                "trigger".into(),
                serde_json::json!(compact_hook_trigger(trigger)),
            );
            if let Some(summary) = summary {
                payload.insert("compact_summary".into(), serde_json::json!(summary));
            }
        }
        HookData::Compact { .. } => {}
        HookData::Subagent {
            agent_id,
            agent_type,
            summary,
        } => {
            payload.insert("agent_id".into(), serde_json::json!(agent_id));
            payload.insert("agent_type".into(), serde_json::json!(agent_type));
            payload.insert("last_assistant_message".into(), serde_json::json!(summary));
        }
        HookData::SubagentStop {
            agent_id,
            agent_type,
            summary,
            stop_hook_active,
            agent_transcript_path,
        } if event == HookEvent::SubagentStop && ctx.point == event.point() => {
            payload.insert("agent_id".into(), serde_json::json!(agent_id));
            payload.insert("agent_type".into(), serde_json::json!(agent_type));
            payload.insert("last_assistant_message".into(), serde_json::json!(summary));
            payload.insert(
                "stop_hook_active".into(),
                serde_json::json!(stop_hook_active),
            );
            payload.insert(
                "agent_transcript_path".into(),
                serde_json::json!(agent_transcript_path),
            );
        }
        HookData::SubagentStop { .. } => {}
        HookData::Task { task_id, subject } => {
            payload.insert("task_id".into(), serde_json::json!(task_id));
            payload.insert("task_subject".into(), serde_json::json!(subject));
        }
        HookData::FileChange { path, kind }
            if event == HookEvent::FileChanged && ctx.point == HookPoint::FileChanged =>
        {
            if let Some(file_event) = file_change_event(kind) {
                payload.insert("file_path".into(), serde_json::json!(path));
                payload.insert("event".into(), serde_json::json!(file_event));
            }
        }
        HookData::FileChange { .. } => {}
        HookData::WorktreeCreate { name, path }
            if event == HookEvent::WorktreeCreate && ctx.point == HookPoint::WorktreeCreate =>
        {
            payload.insert("name".into(), serde_json::json!(name));
            payload.insert("path".into(), serde_json::json!(path));
        }
        HookData::WorktreeRemove { worktree_path }
            if event == HookEvent::WorktreeRemove && ctx.point == HookPoint::WorktreeRemove =>
        {
            payload.insert("worktree_path".into(), serde_json::json!(worktree_path));
            payload.insert("path".into(), serde_json::json!(worktree_path));
        }
        HookData::CwdChanged { old_cwd, new_cwd }
            if event == HookEvent::CwdChanged && ctx.point == HookPoint::CwdChanged =>
        {
            payload.insert("old_cwd".into(), serde_json::json!(old_cwd));
            payload.insert("new_cwd".into(), serde_json::json!(new_cwd));
            payload.insert("path".into(), serde_json::json!(new_cwd));
        }
        HookData::WorktreeCreate { .. }
        | HookData::WorktreeRemove { .. }
        | HookData::CwdChanged { .. } => {}
        HookData::Path { path } => {
            payload.insert("path".into(), serde_json::json!(path));
        }
        HookData::Notification {
            message,
            notification_type,
        } => {
            payload.insert("message".into(), serde_json::json!(message));
            payload.insert(
                "notification_type".into(),
                serde_json::json!(notification_type.label()),
            );
        }
        HookData::None => {}
    }
    serde_json::Value::Object(payload)
}

/// Map a command result to a [`HookOutcome`] (exit code + structured stdout).
#[cfg(test)]
fn interpret_result(result: &HookCommandResult) -> HookOutcome {
    interpret_result_for_event(result, None)
}

/// Map a command/HTTP result while retaining the configured lifecycle event.
/// Event-scoped Claude hook output must not be applied to a different event.
fn interpret_result_for_event(
    result: &HookCommandResult,
    expected_event: Option<HookEvent>,
) -> HookOutcome {
    // Async response protocol takes highest precedence.
    if let Some(timeout) = parse_async_response_protocol(&result.stdout) {
        return HookOutcome::AsyncPending { timeout };
    }
    // A structured stdout decision takes precedence when present.
    if let Some(outcome) = parse_structured_hook_output_for_event(&result.stdout, expected_event) {
        return outcome;
    }
    match result.exit_code {
        0 => HookOutcome::Continue,
        2 => {
            let reason = if result.stderr.trim().is_empty() {
                "blocked by external hook".to_string()
            } else {
                result.stderr.trim().to_string()
            };
            HookOutcome::deny_from(reason, DecisionSource::Policy)
        }
        other => {
            tracing::warn!(
                exit_code = other,
                stderr = result.stderr.trim(),
                "external hook exited non-blocking (non-zero); treating as continue"
            );
            HookOutcome::Continue
        }
    }
}

/// Context is an admitted result channel, never arbitrary diagnostic stdout.
/// Reuse the existing decision parser so allow/ask/deny semantics cannot fork.
fn interpret_report_for_event(result: &HookCommandResult, event: HookEvent) -> HookReport {
    let outcome = interpret_result_for_event(result, Some(event));
    if result.exit_code != 0
        || !matches!(event, HookEvent::UserPromptSubmit | HookEvent::PreCompact)
        || matches!(outcome, HookOutcome::AsyncPending { .. })
    {
        return HookReport::decision(outcome);
    }
    let text = result.stdout.trim();
    match serde_json::from_str::<serde_json::Value>(text) {
        Ok(value) => {
            let context = value
                .get("hookSpecificOutput")
                .filter(|specific| {
                    specific.get("hookEventName").and_then(|v| v.as_str()) == Some(event.label())
                })
                .and_then(|specific| specific.get("additionalContext"))
                .and_then(|v| v.as_str());
            context.map_or_else(
                || HookReport::decision(outcome.clone()),
                |text| HookReport::with_context(outcome.clone(), text),
            )
        }
        // JSON-shaped but malformed protocol data is not model context. Nor
        // are valid JSON scalars/arrays/unknown diagnostic objects above.
        Err(_) if text.starts_with('{') || text.starts_with('[') => HookReport::decision(outcome),
        Err(_) => HookReport::with_context(outcome, text),
    }
}

#[cfg(test)]
#[path = "external_hooks/external_context_tests.rs"]
mod external_context_tests;

#[cfg(test)]
#[path = "external_hooks/external_lifecycle_tests.rs"]
mod external_lifecycle_tests;

#[cfg(test)]
#[path = "external_hooks/external_stop_failure_tests.rs"]
mod external_stop_failure_tests;

#[cfg(test)]
#[path = "external_hooks/external_subagent_stop_tests.rs"]
mod external_subagent_stop_tests;

/// Parse a structured decision from a hook's stdout, if any.
/// Parse the common structured decision protocol used by command, MCP,
/// prompt, and agent hooks.
pub fn parse_structured_hook_output(stdout: &str) -> Option<HookOutcome> {
    parse_structured_hook_output_for_event(stdout, None)
}

/// Parse a structured decision and, when supplied, require an event-scoped
/// `hookSpecificOutput.hookEventName` to match the hook currently running.
///
/// The no-event public wrapper remains useful for generic prompt/agent hooks;
/// command and HTTP hooks pass their configured event through
/// [`interpret_result_for_event`].
pub fn parse_structured_hook_output_for_event(
    stdout: &str,
    expected_event: Option<HookEvent>,
) -> Option<HookOutcome> {
    let trimmed = stdout.trim();
    if !trimmed.starts_with('{') {
        return None;
    }
    let value: serde_json::Value = serde_json::from_str(trimmed).ok()?;

    // Claude prompt/agent hook protocol: `{ "ok": boolean, "reason"?: string }`.
    if let Some(ok) = value.get("ok").and_then(|value| value.as_bool()) {
        if ok {
            return Some(HookOutcome::Continue);
        }
        let reason = value
            .get("reason")
            .and_then(|value| value.as_str())
            .map(str::trim)
            .filter(|reason| !reason.is_empty())
            .unwrap_or("denied by model-backed hook");
        return Some(HookOutcome::deny_from(reason, DecisionSource::Coordinator));
    }

    // `{"decision": "block", "reason": "..."}`
    if let Some(decision) = value.get("decision").and_then(|v| v.as_str()) {
        if decision.eq_ignore_ascii_case("block") {
            let reason = value
                .get("reason")
                .and_then(|v| v.as_str())
                .unwrap_or("blocked by external hook")
                .to_string();
            return Some(HookOutcome::deny_from(reason, DecisionSource::Policy));
        }
    }

    // Claude's event-scoped PreToolUse protocol.  Validate the event before
    // consuming its permission decision so a response intended for another
    // lifecycle point cannot silently gate this tool call.
    if let Some(specific) = value
        .get("hookSpecificOutput")
        .and_then(|value| value.as_object())
    {
        let event_name = specific.get("hookEventName").and_then(|v| v.as_str())?;
        let Some(event) = HookEvent::parse(event_name) else {
            tracing::warn!(
                event_name,
                "external hook returned unknown hookSpecificOutput event"
            );
            return None;
        };
        if expected_event.is_some_and(|expected| expected != event) {
            tracing::warn!(
                expected = expected_event.map(|event| event.label()),
                actual = event.label(),
                "external hook returned a decision for a different lifecycle event"
            );
            return None;
        }
        if event == HookEvent::PreToolUse {
            if let Some(pd) = specific.get("permissionDecision").and_then(|v| v.as_str()) {
                let reason = specific
                    .get("permissionDecisionReason")
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                return match pd.to_ascii_lowercase().as_str() {
                    "deny" => Some(HookOutcome::deny_from(
                        if reason.is_empty() {
                            "denied by external hook".into()
                        } else {
                            reason.to_string()
                        },
                        DecisionSource::Policy,
                    )),
                    "ask" => Some(HookOutcome::ask_from(
                        if reason.is_empty() {
                            "approval required by external hook".into()
                        } else {
                            reason.to_string()
                        },
                        DecisionSource::Policy,
                    )),
                    "allow" => Some(HookOutcome::Continue),
                    _ => None,
                };
            }
        }
    }

    // `{"permissionDecision": "allow|deny|ask", "permissionDecisionReason": "..."}`
    if let Some(pd) = value.get("permissionDecision").and_then(|v| v.as_str()) {
        let reason = value
            .get("permissionDecisionReason")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        return match pd.to_ascii_lowercase().as_str() {
            "deny" => Some(HookOutcome::deny_from(
                if reason.is_empty() {
                    "denied by external hook".into()
                } else {
                    reason
                },
                DecisionSource::Policy,
            )),
            "ask" => Some(HookOutcome::ask_from(
                if reason.is_empty() {
                    "approval required by external hook".into()
                } else {
                    reason
                },
                DecisionSource::Policy,
            )),
            "allow" => Some(HookOutcome::Continue),
            _ => None,
        };
    }

    // `{"continue": false, "stopReason": "..."}`
    if value.get("continue").and_then(|v| v.as_bool()) == Some(false) {
        let reason = value
            .get("stopReason")
            .and_then(|v| v.as_str())
            .unwrap_or("stopped by external hook")
            .to_string();
        return Some(HookOutcome::deny_from(reason, DecisionSource::Policy));
    }

    None
}

/// Simplified matcher: alternation (`A|B`), wildcard (`*`/`.*`/empty), and
/// case-insensitive tool-name equality with Claude-Code aliases.
fn matcher_matches(matcher: &str, tool: &str) -> bool {
    let matcher = matcher.trim();
    if matcher.is_empty() || matcher == "*" || matcher == ".*" {
        return true;
    }
    matcher
        .split('|')
        .map(str::trim)
        .any(|alt| alt_matches(alt, tool))
}

/// One alternative of a matcher against the tool name.
fn alt_matches(alt: &str, tool: &str) -> bool {
    if alt.is_empty() || alt == "*" || alt == ".*" {
        return true;
    }
    let norm = |s: &str| s.to_lowercase().replace(['_', '-'], "");
    let a = norm(alt);
    let t = norm(tool);
    if a == t {
        return true;
    }
    // Claude-Code name → our snake_case tool name aliases.
    matches!(
        (a.as_str(), t.as_str()),
        ("bash", "shell")
            | ("shell", "bash")
            | ("edit", "editfile")
            | ("write", "writefile")
            | ("read", "readfile")
            | ("ls", "listdir")
    )
}

/// Evaluate an `if` condition against a hook context.
///
/// Supports the same simplified syntax as Claude Code:
/// - Bare tool name: `"Bash"` → matches when the tool name equals `Bash`
///   (with the same alias normalization as [`matcher_matches`]).
/// - Tool + argument glob: `"Bash(git *)"` → matches tool name AND the
///   first string argument (or the `command` field) starts with `git `.
/// - Empty / `"*"` → always matches.
///
/// For non-tool events the condition is ignored (returns `true`).
pub fn evaluate_condition(condition: &str, ctx: &HookContext) -> bool {
    let condition = condition.trim();
    if condition.is_empty() || condition == "*" {
        return true;
    }
    let (tool_pattern, arg_glob) = match condition.find('(') {
        Some(open) => {
            let tool = &condition[..open];
            let rest = &condition[open + 1..];
            let glob = rest.strip_suffix(')').unwrap_or(rest);
            (tool.trim(), Some(glob.trim()))
        }
        None => (condition, None),
    };

    let HookData::Tool {
        name, arguments, ..
    } = &ctx.data
    else {
        return true;
    };

    if !matcher_matches(tool_pattern, name) {
        return false;
    }

    if let Some(glob) = arg_glob {
        let arg_text = extract_first_string_arg(arguments);
        if !glob_pattern_matches(glob, &arg_text) {
            return false;
        }
    }

    true
}

fn extract_first_string_arg(arguments: &serde_json::Value) -> String {
    if let Some(cmd) = arguments.get("command").and_then(|v| v.as_str()) {
        return cmd.to_string();
    }
    if let Some(path) = arguments.get("path").and_then(|v| v.as_str()) {
        return path.to_string();
    }
    if let Some(s) = arguments.as_str() {
        return s.to_string();
    }
    String::new()
}

fn glob_pattern_matches(glob: &str, text: &str) -> bool {
    let glob = glob.trim();
    if glob.is_empty() || glob == "*" {
        return true;
    }
    if let Some(prefix) = glob.strip_suffix('*') {
        let prefix = prefix.trim();
        return text
            .split_whitespace()
            .next()
            .is_some_and(|first| first.eq_ignore_ascii_case(prefix));
    }
    text.eq_ignore_ascii_case(glob)
}

/// Check whether an IP address falls within a private/reserved range
/// (RFC 1918, RFC 4193, loopback, link-local).
pub fn is_private_ip(addr: &std::net::IpAddr) -> bool {
    match addr {
        std::net::IpAddr::V4(v4) => {
            let octets = v4.octets();
            // 10.0.0.0/8
            octets[0] == 10
            // 172.16.0.0/12
            || (octets[0] == 172 && (16..=31).contains(&octets[1]))
            // 192.168.0.0/16
            || (octets[0] == 192 && octets[1] == 168)
            // 127.0.0.0/8
            || octets[0] == 127
            // 169.254.0.0/16 (link-local)
            || (octets[0] == 169 && octets[1] == 254)
            // 0.0.0.0
            || octets == [0, 0, 0, 0]
        }
        std::net::IpAddr::V6(v6) => {
            let segments = v6.segments();
            // fc00::/7 (ULA)
            (segments[0] & 0xfe00) == 0xfc00
            // ::1 (loopback)
            || v6.is_loopback()
            // fe80::/10 (link-local)
            || (segments[0] & 0xffc0) == 0xfe80
        }
    }
}

/// Interpolate `${{VAR}}` placeholders in HTTP header values using process
/// environment variables. Only variables listed in `allowed` are expanded;
/// unknown or unapproved variables are left as-is.
pub fn interpolate_env_vars(value: &str, allowed: &[String]) -> String {
    if allowed.is_empty() || !value.contains("${{") {
        return value.to_string();
    }
    let mut result = String::with_capacity(value.len());
    let mut remaining = value;
    while let Some(start) = remaining.find("${{") {
        result.push_str(&remaining[..start]);
        let after = &remaining[start + 3..];
        if let Some(end) = after.find("}}") {
            let var_name = after[..end].trim();
            if allowed.iter().any(|a| a.eq_ignore_ascii_case(var_name)) {
                match std::env::var(var_name) {
                    Ok(val) => result.push_str(&val),
                    Err(_) => result.push_str(&remaining[start..start + 3 + end + 2]),
                }
            } else {
                result.push_str(&remaining[start..start + 3 + end + 2]);
            }
            remaining = &after[end + 2..];
        } else {
            result.push_str(&remaining[start..]);
            remaining = "";
        }
    }
    result.push_str(remaining);
    result
}

/// Parse the async response protocol from a command's structured stdout.
/// Returns `Some(timeout)` when the command signals `{"async": true}`.
fn parse_async_response_protocol(stdout: &str) -> Option<Duration> {
    let trimmed = stdout.trim();
    if !trimmed.starts_with('{') {
        return None;
    }
    let value: serde_json::Value = serde_json::from_str(trimmed).ok()?;
    if value.get("async").and_then(|v| v.as_bool()) == Some(true) {
        let timeout_secs = value
            .get("asyncTimeout")
            .and_then(|v| v.as_u64())
            .unwrap_or(DEFAULT_HOOK_TIMEOUT_SECS);
        Some(Duration::from_secs(timeout_secs))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deepagent_core::id::SessionId;
    use std::sync::Mutex;

    #[test]
    fn instructions_loaded_projects_one_known_file_and_rejects_mismatched_context() {
        let context = HookContext::new(
            SessionId::nil(),
            HookPoint::InstructionsLoaded,
            HookData::InstructionsLoaded {
                file_path: "C:/workspace/CLAUDE.md".to_string(),
                memory_type: crate::InstructionMemoryType::Project,
                load_reason: crate::InstructionLoadReason::NestedTraversal,
            },
        );
        let payload = build_hook_payload(HookEvent::InstructionsLoaded, &context);
        assert_eq!(payload["file_path"], "C:/workspace/CLAUDE.md");
        assert_eq!(payload["memory_type"], "Project");
        assert_eq!(payload["load_reason"], "nested_traversal");
        assert_eq!(
            payload["paths"],
            serde_json::json!(["C:/workspace/CLAUDE.md"])
        );

        let mismatched = build_hook_payload(HookEvent::SessionStart, &context);
        assert!(mismatched.get("file_path").is_none());
        assert!(mismatched.get("memory_type").is_none());
        assert!(mismatched.get("load_reason").is_none());
    }

    #[test]
    fn instructions_loaded_matcher_filters_by_load_reason() {
        let context = HookContext::new(
            SessionId::nil(),
            HookPoint::InstructionsLoaded,
            HookData::InstructionsLoaded {
                file_path: "C:/workspace/src/CLAUDE.md".to_string(),
                memory_type: crate::InstructionMemoryType::Project,
                load_reason: crate::InstructionLoadReason::NestedTraversal,
            },
        );
        assert!(external_hook_applies(
            HookEvent::InstructionsLoaded,
            Some("nested_traversal"),
            None,
            &context
        ));
        assert!(!external_hook_applies(
            HookEvent::InstructionsLoaded,
            Some("session_start"),
            None,
            &context
        ));
    }

    /// A runner that returns a canned result and records the stdin it saw.
    struct MockRunner {
        result: HookCommandResult,
        last_stdin: Mutex<Option<String>>,
        last_env: Mutex<Option<BTreeMap<String, String>>>,
    }

    impl MockRunner {
        fn new(exit_code: i32, stdout: &str, stderr: &str) -> Self {
            Self {
                result: HookCommandResult {
                    exit_code,
                    stdout: stdout.to_string(),
                    stderr: stderr.to_string(),
                },
                last_stdin: Mutex::new(None),
                last_env: Mutex::new(None),
            }
        }
    }

    #[async_trait]
    impl HookCommandRunner for MockRunner {
        async fn run(
            &self,
            _command: &str,
            stdin_json: &str,
            _shell: HookCommandShell,
            env: &BTreeMap<String, String>,
            _timeout: Duration,
        ) -> Result<HookCommandResult> {
            *self.last_stdin.lock().unwrap() = Some(stdin_json.to_string());
            *self.last_env.lock().unwrap() = Some(env.clone());
            Ok(self.result.clone())
        }
    }

    struct MockHost {
        outcome: HookOutcome,
        payload: Mutex<Option<serde_json::Value>>,
    }

    #[async_trait]
    impl HookActionExecutor for MockHost {
        async fn execute(
            &self,
            _action: &HookAction,
            payload: serde_json::Value,
        ) -> Result<HookOutcome> {
            *self.payload.lock().unwrap() = Some(payload);
            Ok(self.outcome.clone())
        }
    }

    const SAMPLE: &str = r#"{
        "hooks": {
            "PreToolUse": [
                {
                    "matcher": "Edit|Write|MultiEdit",
                    "hooks": [
                        { "type": "command", "command": "python3 validate.py", "timeout": 10 }
                    ]
                }
            ],
            "UserPromptSubmit": [
                { "hooks": [ { "type": "command", "command": "./gate.sh" } ] }
            ]
        }
    }"#;

    #[test]
    fn parses_claude_code_schema() {
        let defs = HookDefinitions::parse(SAMPLE).unwrap();
        assert!(!defs.is_empty());
        assert_eq!(defs.action_count(), 2);
        let pre = &defs.hooks["PreToolUse"][0];
        assert_eq!(pre.matcher.as_deref(), Some("Edit|Write|MultiEdit"));
        assert_eq!(pre.hooks[0].timeout, Some(10));
        assert_eq!(pre.hooks[0].action_type, HookActionType::Command);
    }

    #[test]
    fn event_mapping_and_parse() {
        assert_eq!(HookEvent::parse("PreToolUse"), Some(HookEvent::PreToolUse));
        assert_eq!(HookEvent::parse("nope"), None);
        assert_eq!(HookEvent::PreToolUse.point(), HookPoint::BeforeToolUse);
        assert_eq!(HookEvent::PostToolUse.point(), HookPoint::AfterToolUse);
        assert_eq!(HookEvent::Stop.point(), HookPoint::Stop);
        assert!(HookEvent::PreToolUse.uses_matcher());
        assert!(!HookEvent::UserPromptSubmit.uses_matcher());
    }

    #[test]
    fn matcher_alternation_and_wildcard() {
        // "Edit|Write|MultiEdit" does NOT match read_file.
        assert!(!matcher_matches("Edit|Write|MultiEdit", "read_file"));
        // Alias: Write → write_file.
        assert!(matcher_matches("Write", "write_file"));
        assert!(matcher_matches("Edit|Bash", "shell"));
        assert!(matcher_matches("*", "anything"));
        assert!(matcher_matches(".*", "anything"));
        assert!(!matcher_matches("Read", "write_file"));
    }

    #[test]
    fn default_timeout_applies() {
        let action = HookAction {
            action_type: HookActionType::Command,
            command: "x".into(),
            timeout: None,
            shell: HookCommandShell::Auto,
            env: BTreeMap::new(),
            ..HookAction::default()
        };
        assert_eq!(
            action.timeout_duration(),
            Duration::from_secs(DEFAULT_HOOK_TIMEOUT_SECS)
        );
    }

    #[test]
    fn interpret_exit_codes() {
        assert_eq!(
            interpret_result(&HookCommandResult {
                exit_code: 0,
                stdout: String::new(),
                stderr: String::new()
            }),
            HookOutcome::Continue
        );
        let denied = interpret_result(&HookCommandResult {
            exit_code: 2,
            stdout: String::new(),
            stderr: "use rg instead of grep".into(),
        });
        assert!(denied.is_deny());
        assert_eq!(denied.deny_reason(), Some("use rg instead of grep"));
        // Non-2 non-zero → non-blocking continue.
        assert_eq!(
            interpret_result(&HookCommandResult {
                exit_code: 1,
                stdout: String::new(),
                stderr: "warn".into()
            }),
            HookOutcome::Continue
        );
    }

    #[test]
    fn interpret_structured_stdout() {
        let block = interpret_result(&HookCommandResult {
            exit_code: 0,
            stdout: r#"{"decision":"block","reason":"nope"}"#.into(),
            stderr: String::new(),
        });
        assert_eq!(block.deny_reason(), Some("nope"));

        let ask = interpret_result(&HookCommandResult {
            exit_code: 0,
            stdout: r#"{"permissionDecision":"ask","permissionDecisionReason":"confirm"}"#.into(),
            stderr: String::new(),
        });
        assert!(ask.is_ask());

        let stop = interpret_result(&HookCommandResult {
            exit_code: 0,
            stdout: r#"{"continue":false,"stopReason":"halt"}"#.into(),
            stderr: String::new(),
        });
        assert_eq!(stop.deny_reason(), Some("halt"));
    }

    #[tokio::test]
    async fn hook_blocks_via_exit_2_and_sees_payload() {
        let runner = Arc::new(MockRunner::new(2, "", "blocked: dangerous"));
        let hook = ExternalCommandHook {
            event: HookEvent::PreToolUse,
            matcher: Some("Bash".into()),
            if_condition: None,
            action: HookAction {
                action_type: HookActionType::Command,
                command: "validate".into(),
                timeout: None,
                shell: HookCommandShell::Auto,
                env: BTreeMap::new(),
                ..HookAction::default()
            },
            runner: runner.clone(),
        };
        let ctx = HookContext::new(
            SessionId::nil(),
            HookPoint::BeforeToolUse,
            HookData::before_tool("shell", serde_json::json!({"command": "rm -rf /"})),
        );
        let out = hook.run(&ctx).await.unwrap();
        assert!(out.is_deny());
        assert_eq!(out.deny_reason(), Some("blocked: dangerous"));

        // The command saw the Claude-Code stdin payload.
        let stdin = runner.last_stdin.lock().unwrap().clone().unwrap();
        let payload: serde_json::Value = serde_json::from_str(&stdin).unwrap();
        assert_eq!(payload["hook_event_name"], "PreToolUse");
        assert_eq!(payload["tool_name"], "shell");
        assert_eq!(payload["tool_input"]["command"], "rm -rf /");
    }

    #[tokio::test]
    async fn post_tool_batch_hook_sees_batch_payload() {
        let runner = Arc::new(MockRunner::new(0, "", ""));
        let hook = ExternalCommandHook {
            event: HookEvent::PostToolBatch,
            matcher: None,
            if_condition: None,
            action: HookAction {
                action_type: HookActionType::Command,
                command: "observe-batch".into(),
                timeout: None,
                shell: HookCommandShell::Auto,
                env: BTreeMap::new(),
                ..HookAction::default()
            },
            runner: runner.clone(),
        };
        let ctx = HookContext::new(
            SessionId::nil(),
            HookPoint::PostToolBatch,
            HookData::tool_batch(vec![
                crate::lifecycle::ToolBatchItem {
                    name: "read_file".into(),
                    call_id: Some("c1".into()),
                    arguments: serde_json::json!({"path": "one.txt"}),
                    ok: true,
                    output_preview: serde_json::json!({"content": "one"}),
                },
                crate::lifecycle::ToolBatchItem {
                    name: "grep".into(),
                    call_id: Some("c2".into()),
                    arguments: serde_json::json!({"pattern": "fn"}),
                    ok: false,
                    output_preview: serde_json::json!({"error": "not found"}),
                },
            ]),
        );

        assert_eq!(hook.run(&ctx).await.unwrap(), HookOutcome::Continue);
        let stdin = runner.last_stdin.lock().unwrap().clone().unwrap();
        let payload: serde_json::Value = serde_json::from_str(&stdin).unwrap();
        assert_eq!(payload["hook_event_name"], "PostToolBatch");
        assert_eq!(payload["tool_count"], 2);
        assert_eq!(
            payload["tool_calls"][0]["tool_name"],
            serde_json::Value::Null
        );
        assert_eq!(payload["tool_calls"][0]["name"], "read_file");
        assert_eq!(payload["tool_calls"][0]["call_id"], "c1");
        assert_eq!(payload["tool_calls"][1]["ok"], false);
        assert_eq!(payload["tool_batch"], payload["tool_calls"]);
    }

    #[tokio::test]
    async fn file_changed_hook_uses_schema_field_names_and_event_values() {
        let runner = Arc::new(MockRunner::new(0, "", ""));
        let hook = ExternalCommandHook {
            event: HookEvent::FileChanged,
            matcher: None,
            if_condition: None,
            action: HookAction {
                action_type: HookActionType::Command,
                command: "observe-file".into(),
                timeout: None,
                shell: HookCommandShell::Auto,
                env: BTreeMap::new(),
                ..HookAction::default()
            },
            runner: runner.clone(),
        };
        let ctx = HookContext::new(
            SessionId::nil(),
            HookPoint::FileChanged,
            HookData::FileChange {
                path: "src/main.rs".to_string(),
                kind: "modified".to_string(),
            },
        );

        assert_eq!(hook.run(&ctx).await.unwrap(), HookOutcome::Continue);
        let stdin = runner.last_stdin.lock().unwrap().clone().unwrap();
        let payload: serde_json::Value = serde_json::from_str(&stdin).unwrap();
        assert_eq!(payload["hook_event_name"], "FileChanged");
        assert_eq!(payload["file_path"], "src/main.rs");
        assert_eq!(payload["event"], "change");
    }

    #[tokio::test]
    async fn hook_forwards_action_env_to_runner() {
        let runner = Arc::new(MockRunner::new(0, "", ""));
        let mut env = BTreeMap::new();
        env.insert(
            "DEEPAGENT_PLUGIN_ID".to_string(),
            "demo@personal".to_string(),
        );
        env.insert("CUSTOM".to_string(), "value".to_string());
        let hook = ExternalCommandHook {
            event: HookEvent::UserPromptSubmit,
            matcher: None,
            if_condition: None,
            action: HookAction {
                action_type: HookActionType::Command,
                command: "validate".into(),
                timeout: None,
                shell: HookCommandShell::Powershell,
                env: env.clone(),
                ..HookAction::default()
            },
            runner: runner.clone(),
        };
        let ctx = HookContext::new(
            SessionId::nil(),
            HookPoint::UserPromptSubmit,
            HookData::Prompt {
                text: "hello".to_string(),
            },
        );

        assert_eq!(hook.run(&ctx).await.unwrap(), HookOutcome::Continue);
        assert_eq!(*runner.last_env.lock().unwrap(), Some(env));
    }

    #[tokio::test]
    async fn hook_skips_when_matcher_excludes_tool() {
        let runner = Arc::new(MockRunner::new(2, "", "would block"));
        let hook = ExternalCommandHook {
            event: HookEvent::PreToolUse,
            matcher: Some("Edit|Write".into()),
            if_condition: None,
            action: HookAction {
                action_type: HookActionType::Command,
                command: "validate".into(),
                timeout: None,
                shell: HookCommandShell::Auto,
                env: BTreeMap::new(),
                ..HookAction::default()
            },
            runner,
        };
        // read_file is not in the matcher → hook is skipped → Continue.
        let ctx = HookContext::new(
            SessionId::nil(),
            HookPoint::BeforeToolUse,
            HookData::before_tool("read_file", serde_json::json!({"path": "x"})),
        );
        assert_eq!(hook.run(&ctx).await.unwrap(), HookOutcome::Continue);
    }

    #[tokio::test]
    async fn register_into_wires_hooks() {
        let defs = HookDefinitions::parse(SAMPLE).unwrap();
        let runner: Arc<dyn HookCommandRunner> = Arc::new(MockRunner::new(0, "", ""));
        let mut registry = HookRegistry::new();
        let n = defs.register_into(&mut registry, runner);
        assert_eq!(n, 2);
        assert_eq!(registry.count_at(HookPoint::BeforeToolUse), 1);
        assert_eq!(registry.count_at(HookPoint::UserPromptSubmit), 1);
    }

    #[test]
    fn non_command_action_is_skipped() {
        let json = r#"{
            "hooks": {
                "PreToolUse": [
                    { "hooks": [ { "type": "mcp_tool", "command": "some_tool" } ] }
                ]
            }
        }"#;
        let defs = HookDefinitions::parse(json).unwrap();
        let runner: Arc<dyn HookCommandRunner> = Arc::new(MockRunner::new(0, "", ""));
        let mut registry = HookRegistry::new();
        let n = defs.register_into(&mut registry, runner);
        assert_eq!(n, 0);
    }

    #[tokio::test]
    async fn register_with_host_executes_mcp_prompt_and_agent_actions() {
        let defs = HookDefinitions::parse(
            r#"{
                "hooks": {
                    "UserPromptSubmit": [{"hooks": [
                        {"type":"mcp_tool","command":"policy__check"},
                        {"type":"prompt","prompt":"Decide: $ARGUMENTS"},
                        {"type":"agent","prompt":"Investigate: $ARGUMENTS"}
                    ]}]
                }
            }"#,
        )
        .unwrap();
        let host = Arc::new(MockHost {
            outcome: HookOutcome::Continue,
            payload: Mutex::new(None),
        });
        let mut registry = HookRegistry::new();
        let count = defs.register_into_with_host(
            &mut registry,
            Arc::new(MockRunner::new(0, "", "")),
            host.clone(),
        );
        assert_eq!(count, 3);
        let outcome = registry
            .dispatch(&HookContext::new(
                SessionId::nil(),
                HookPoint::UserPromptSubmit,
                HookData::prompt("hello"),
            ))
            .await
            .unwrap();
        assert_eq!(outcome, HookOutcome::Continue);
        let payload = host.payload.lock().unwrap().clone().unwrap();
        assert_eq!(payload["hook_event_name"], "UserPromptSubmit");
        assert_eq!(payload["prompt"], "hello");
    }

    #[test]
    fn model_hook_actions_require_a_prompt() {
        let error = HookDefinitions::parse(r#"{"hooks":{"Stop":[{"hooks":[{"type":"prompt"}]}]}}"#)
            .unwrap_err()
            .to_string();
        assert!(error.contains("prompt cannot be empty"), "{error}");
    }

    #[tokio::test]
    async fn registration_wrapper_encloses_all_action_types() {
        struct SkipAction(Arc<dyn Hook>);
        #[async_trait]
        impl Hook for SkipAction {
            fn name(&self) -> &str {
                self.0.name()
            }
            fn dedup_key(&self) -> String {
                self.0.dedup_key()
            }
            async fn run(&self, _: &HookContext) -> Result<HookOutcome> {
                Ok(HookOutcome::Continue)
            }
        }
        let defs = HookDefinitions::parse(
            r#"{"hooks":{"SessionStart":[{"once":true,"hooks":[
            {"type":"command","command":"must not run"},
            {"type":"http","url":"http://127.0.0.1:1/not-contacted"},
            {"type":"prompt","prompt":"must not query"},
            {"type":"agent","prompt":"must not spawn"},
            {"type":"mcp_tool","command":"must_not_call"}
        ]}]}}"#,
        )
        .unwrap();
        let runner = Arc::new(MockRunner::new(2, "", "not called"));
        let host = Arc::new(MockHost {
            outcome: HookOutcome::deny("not called"),
            payload: Mutex::new(None),
        });
        let wrapped = std::sync::atomic::AtomicUsize::new(0);
        let mut registry = HookRegistry::new();
        let count = defs.register_into_with_host_wrapped(
            &mut registry,
            runner.clone(),
            host.clone(),
            |hook| {
                wrapped.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Arc::new(SkipAction(hook))
            },
        );
        assert_eq!(count, 5);
        assert_eq!(wrapped.load(std::sync::atomic::Ordering::SeqCst), 5);
        registry
            .dispatch(&HookContext::new(
                SessionId::nil(),
                HookPoint::SessionStart,
                HookData::None,
            ))
            .await
            .unwrap();
        assert!(runner.last_stdin.lock().unwrap().is_none());
        assert!(host.payload.lock().unwrap().is_none());
    }

    #[test]
    fn parses_ok_reason_protocol() {
        assert_eq!(
            parse_structured_hook_output(r#"{"ok":true}"#),
            Some(HookOutcome::Continue)
        );
        let denied = parse_structured_hook_output(r#"{"ok":false,"reason":"unsafe"}"#)
            .expect("structured decision");
        assert_eq!(denied.deny_reason(), Some("unsafe"));
        assert_eq!(denied.source(), Some(DecisionSource::Coordinator));
    }

    #[test]
    fn parses_event_scoped_pre_tool_decision_and_rejects_wrong_event() {
        let stdout = r#"{"hookSpecificOutput":{"hookEventName":"PreToolUse","permissionDecision":"deny","permissionDecisionReason":"blocked by policy"}}"#;
        let denied = parse_structured_hook_output_for_event(stdout, Some(HookEvent::PreToolUse))
            .expect("event-scoped decision");
        assert_eq!(denied.deny_reason(), Some("blocked by policy"));
        assert!(
            parse_structured_hook_output_for_event(stdout, Some(HookEvent::PostToolUse)).is_none()
        );
    }

    #[test]
    fn parses_action_shell() {
        let json = r#"{
            "hooks": {
                "UserPromptSubmit": [
                    { "hooks": [ { "type": "command", "command": "Write-Output ok", "shell": "powershell" } ] }
                ]
            }
        }"#;
        let defs = HookDefinitions::parse(json).unwrap();
        assert_eq!(
            defs.hooks["UserPromptSubmit"][0].hooks[0].shell,
            HookCommandShell::Powershell
        );
    }

    #[test]
    fn base64_encoder_matches_known_vectors() {
        assert_eq!(base64_encode(b""), "");
        assert_eq!(base64_encode(b"f"), "Zg==");
        assert_eq!(base64_encode(b"foo"), "Zm9v");
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn system_runner_powershell_reads_stdin_json_with_unicode() {
        let runner = SystemHookRunner;
        let env = BTreeMap::new();
        let result = runner
            .run(
                "$j=[Console]::In.ReadToEnd() | ConvertFrom-Json; Write-Output $j.prompt",
                r#"{"hook_event_name":"UserPromptSubmit","prompt":"删除中文目录"}"#,
                HookCommandShell::Powershell,
                &env,
                Duration::from_secs(10),
            )
            .await
            .unwrap();

        assert_eq!(result.exit_code, 0, "stderr: {}", result.stderr);
        assert!(result.stdout.contains("删除中文目录"));
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn system_runner_uses_temp_file_for_long_powershell_hook() {
        let runner = SystemHookRunner;
        let payload = "x".repeat(20_000);
        let command = format!("$value='{payload}'; Write-Output $value.Length");
        let result = runner
            .run(
                &command,
                "{}",
                HookCommandShell::Powershell,
                &BTreeMap::new(),
                Duration::from_secs(10),
            )
            .await
            .unwrap();
        assert_eq!(result.exit_code, 0, "stderr: {}", result.stderr);
        assert_eq!(result.stdout.trim(), "20000");
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn system_runner_timeout_terminates_process_tree_promptly() {
        let started = std::time::Instant::now();
        let result = SystemHookRunner
            .run(
                "Start-Sleep -Seconds 30",
                "{}",
                HookCommandShell::Powershell,
                &BTreeMap::new(),
                Duration::from_millis(100),
            )
            .await
            .unwrap();
        assert_eq!(result.exit_code, 124);
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[cfg(windows)]
    #[tokio::test]
    async fn system_runner_deadline_handles_large_stdin_payload() {
        let input = serde_json::json!({ "prompt": "x".repeat(1024 * 1024) }).to_string();
        let started = std::time::Instant::now();
        let result = tokio::time::timeout(
            Duration::from_secs(8),
            SystemHookRunner.run(
                "ping -n 4 127.0.0.1 >NUL",
                &input,
                HookCommandShell::Cmd,
                &BTreeMap::new(),
                Duration::from_millis(100),
            ),
        )
        .await
        .expect("audit outer bound exceeded")
        .unwrap();
        eprintln!(
            "configured_timeout_ms=100, elapsed_ms={}, exit_code={}, stdout={:?}",
            started.elapsed().as_millis(),
            result.exit_code,
            result.stdout.trim()
        );
        assert!(
            result.exit_code == 124 && started.elapsed() < Duration::from_secs(2),
            "large hook input must not prevent the command deadline from firing"
        );
    }

    #[test]
    fn rejects_nested_powershell_launcher() {
        let error = HookDefinitions::parse(
            r#"{"hooks":{"PreToolUse":[{"hooks":[{"type":"command","shell":"powershell","command":"powershell -NoProfile -Command '$x=1'"}]}]}}"#,
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("nesting powershell"), "{error}");
    }

    #[test]
    fn rejects_reserved_hook_environment() {
        let error = HookDefinitions::parse(
            r#"{"hooks":{"PreToolUse":[{"hooks":[{"type":"command","command":"echo ok","env":{"PATH":"C:\\unsafe"}}]}]}}"#,
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("reserved variable"), "{error}");
    }

    #[tokio::test]
    async fn http_hook_posts_payload_and_honors_structured_decision() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = vec![0u8; 4096];
            let read = socket.read(&mut request).await.unwrap();
            let request = String::from_utf8_lossy(&request[..read]);
            assert!(request.contains("UserPromptSubmit"));
            assert!(request.contains("check this"));
            let body =
                r#"{"permissionDecision":"ask","permissionDecisionReason":"review HTTP policy"}"#;
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            socket.write_all(response.as_bytes()).await.unwrap();
        });
        let hook = ExternalHttpHook {
            event: HookEvent::UserPromptSubmit,
            matcher: None,
            if_condition: None,
            action: HookAction {
                action_type: HookActionType::Http,
                url: format!("http://{address}/hook"),
                timeout: Some(5),
                ..HookAction::default()
            },
            client: reqwest::Client::new(),
        };
        let outcome = hook
            .run(&HookContext::new(
                SessionId::nil(),
                HookPoint::UserPromptSubmit,
                HookData::prompt("check this"),
            ))
            .await
            .unwrap();
        assert!(outcome.is_ask());
        server.await.unwrap();
    }

    #[test]
    fn evaluate_condition_bare_tool_name() {
        let ctx = HookContext::new(
            SessionId::nil(),
            HookPoint::BeforeToolUse,
            HookData::Tool {
                name: "shell".into(),
                arguments: serde_json::json!({"command": "git status"}),
                ok: None,
                call_id: None,
                result: None,
                error: None,
            },
        );
        assert!(evaluate_condition("Bash", &ctx));
        assert!(evaluate_condition("Shell", &ctx));
        assert!(!evaluate_condition("Edit", &ctx));
        assert!(evaluate_condition("*", &ctx));
        assert!(evaluate_condition("", &ctx));
    }

    #[test]
    fn evaluate_condition_with_argument_glob() {
        let ctx = HookContext::new(
            SessionId::nil(),
            HookPoint::BeforeToolUse,
            HookData::Tool {
                name: "shell".into(),
                arguments: serde_json::json!({"command": "git status"}),
                ok: None,
                call_id: None,
                result: None,
                error: None,
            },
        );
        assert!(evaluate_condition("Bash(git *)", &ctx));
        assert!(!evaluate_condition("Bash(cargo *)", &ctx));
    }

    #[test]
    fn evaluate_condition_non_tool_event_always_passes() {
        let ctx = HookContext::new(
            SessionId::nil(),
            HookPoint::UserPromptSubmit,
            HookData::Prompt {
                text: "hello".into(),
            },
        );
        assert!(evaluate_condition("Bash(git *)", &ctx));
    }

    #[test]
    fn private_ip_detection() {
        use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
        assert!(is_private_ip(&IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1))));
        assert!(is_private_ip(&IpAddr::V4(Ipv4Addr::new(172, 16, 0, 1))));
        assert!(is_private_ip(&IpAddr::V4(Ipv4Addr::new(172, 31, 255, 255))));
        assert!(is_private_ip(&IpAddr::V4(Ipv4Addr::new(192, 168, 1, 1))));
        assert!(is_private_ip(&IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1))));
        assert!(is_private_ip(&IpAddr::V4(Ipv4Addr::new(169, 254, 0, 1))));
        assert!(!is_private_ip(&IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8))));
        assert!(!is_private_ip(&IpAddr::V4(Ipv4Addr::new(172, 32, 0, 1))));
        assert!(is_private_ip(&IpAddr::V6(Ipv6Addr::LOCALHOST)));
        assert!(is_private_ip(&IpAddr::V6(Ipv6Addr::new(
            0xfc00, 0, 0, 0, 0, 0, 0, 1
        ))));
    }

    #[test]
    fn interpolate_env_vars_expands_allowed_vars() {
        std::env::set_var("DEEPAGENT_TEST_TOKEN", "secret123");
        let result = interpolate_env_vars(
            "Bearer ${{DEEPAGENT_TEST_TOKEN}}",
            &["DEEPAGENT_TEST_TOKEN".into()],
        );
        assert_eq!(result, "Bearer secret123");
        std::env::remove_var("DEEPAGENT_TEST_TOKEN");
    }

    #[test]
    fn interpolate_env_vars_ignores_unapproved_vars() {
        std::env::set_var("DEEPAGENT_SECRET", "hidden");
        let result = interpolate_env_vars("Bearer ${{DEEPAGENT_SECRET}}", &[]);
        assert_eq!(result, "Bearer ${{DEEPAGENT_SECRET}}");
        std::env::remove_var("DEEPAGENT_SECRET");
    }

    #[tokio::test]
    async fn once_hook_fires_only_once() {
        struct CountHook {
            calls: Arc<std::sync::atomic::AtomicUsize>,
        }
        #[async_trait]
        impl Hook for CountHook {
            fn name(&self) -> &str {
                "counter"
            }
            async fn run(&self, _ctx: &HookContext) -> Result<HookOutcome> {
                self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                Ok(HookOutcome::Continue)
            }
        }

        let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let inner = Arc::new(CountHook {
            calls: calls.clone(),
        });
        let once = OnceHook::new(inner);

        let ctx = HookContext::new(SessionId::nil(), HookPoint::SessionStart, HookData::None);
        once.run(&ctx).await.unwrap();
        once.run(&ctx).await.unwrap();
        once.run(&ctx).await.unwrap();

        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[test]
    fn async_response_protocol_parsed() {
        let result = HookCommandResult {
            exit_code: 0,
            stdout: r#"{"async": true, "asyncTimeout": 120}"#.into(),
            stderr: String::new(),
        };
        let outcome = interpret_result(&result);
        match outcome {
            HookOutcome::AsyncPending { timeout } => {
                assert_eq!(timeout.as_secs(), 120);
            }
            other => panic!("expected AsyncPending, got {other:?}"),
        }
    }

    #[test]
    fn hook_definitions_parse_new_fields() {
        let json = r#"{
            "hooks": {
                "PreToolUse": [{
                    "matcher": "Bash",
                    "if": "Bash(git *)",
                    "once": true,
                    "hooks": [{
                        "type": "command",
                        "command": "check.sh",
                        "statusMessage": "Checking...",
                        "allowedEnvVars": ["CI_TOKEN"]
                    }]
                }]
            }
        }"#;
        let defs = HookDefinitions::parse(json).unwrap();
        let group = &defs.hooks["PreToolUse"][0];
        assert_eq!(group.if_condition.as_deref(), Some("Bash(git *)"));
        assert!(group.once);
        let action = &group.hooks[0];
        assert_eq!(action.status_message.as_deref(), Some("Checking..."));
        assert_eq!(action.allowed_env_vars, vec!["CI_TOKEN"]);
    }
}
