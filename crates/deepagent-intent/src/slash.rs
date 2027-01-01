//! Executable slash-command framework.
//!
//! The older [`crate::command`] module models prompt-template commands. This
//! module models built-in imperative commands such as `/plan`, `/cost`, and
//! `/compact`: each command resolves to a structured [`SlashAction`] that the
//! application layer can execute without sending the raw slash line to the
//! model.

use std::collections::BTreeMap;
use std::sync::Arc;

use deepagent_core::error::{CoreError, Result};

/// A structured action requested by a slash command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlashAction {
    /// Enter read-only Plan mode.
    EnterPlanMode,
    /// Leave Plan mode and restore normal permissions.
    ExitPlanMode,
    /// Trigger context compaction for the current session.
    Compact,
    /// Page backwards through original conversation items.
    ListPins {
        /// Exclusive upper bound in the session event log.
        before: u64,
    },
    /// Retain or release an original conversation item across compaction.
    Pin {
        /// Original session event sequence.
        sequence: u64,
        /// Release an existing pin.
        remove: bool,
    },
    /// Show cost summary.
    Cost,
    /// Run environment diagnostics.
    Doctor,
    /// Show available slash commands.
    Help,
    /// Show project, model, and runtime status.
    Status,
    /// Show settings summary.
    Settings,
    /// Show permission mode/rules summary.
    Permissions,
    /// Show knowledge/memory status.
    Knowledge,
    /// Show MCP server summary.
    Mcp,
    /// Show opened projects.
    Projects,
    /// Show recent sessions.
    Sessions,
    /// Show or set thinking depth.
    Thinking {
        /// Optional target depth label.
        depth: Option<String>,
    },
    /// Resume another session id.
    Resume {
        /// Target session id.
        session_id: String,
    },
    /// Switch chat model.
    Model {
        /// Target model id.
        model_id: Option<String>,
    },
    /// Clear the current chat surface.
    Clear,
    /// Explicitly end this persistent session, unlike clearing the UI surface.
    End,
    /// Run post-edit verification across the current workspace (Phase 4C).
    Verify,
    /// Export the current conversation transcript to a file.
    Export,
    /// Show how to restore the session to an earlier point (rewind info).
    Rewind,
    /// Rename the current session's title.
    Rename {
        /// Optional new title (rest of the line).
        title: Option<String>,
    },
    /// List installed skills.
    Skills,
    /// Show the plugin management entry point.
    Plugins,
    /// Show hook configuration + permission summary.
    Hooks,
    /// Show the theme / appearance entry point.
    Theme,
    /// List available agent definitions.
    Agents,
    /// Show the current session's context / token usage.
    Context,
    /// Scaffold a project guide document (AGENTS.md).
    Init,
    /// Show usage and cost statistics.
    Usage,
    /// Register an extra working directory as a project.
    AddDir {
        /// Target directory path (rest of the line).
        path: Option<String>,
    },
}

/// Mutable context passed to slash handlers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandContext {
    /// Current session id, if the command was run inside an existing chat.
    pub session_id: Option<String>,
}

/// Result returned by a slash handler.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandResult {
    /// Structured action for the application layer.
    pub action: SlashAction,
    /// A short user-facing acknowledgement or error hint.
    pub message: String,
}

impl CommandResult {
    /// Build a command result.
    pub fn new(action: SlashAction, message: impl Into<String>) -> Self {
        Self {
            action,
            message: message.into(),
        }
    }
}

/// A slash command handler.
pub trait SlashHandler: Send + Sync {
    /// Execute the command over its raw argument string.
    fn execute(&self, args: &str, ctx: &mut CommandContext) -> Result<CommandResult>;
}

/// A slash-command definition.
#[derive(Clone)]
pub struct SlashCommand {
    /// Command name without the leading slash.
    pub name: String,
    /// Short description for UI autocomplete.
    pub description: String,
    /// Command handler.
    pub handler: Arc<dyn SlashHandler>,
}

impl std::fmt::Debug for SlashCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SlashCommand")
            .field("name", &self.name)
            .field("description", &self.description)
            .finish_non_exhaustive()
    }
}

impl SlashCommand {
    /// Build a slash-command definition.
    pub fn new(
        name: impl Into<String>,
        description: impl Into<String>,
        handler: impl SlashHandler + 'static,
    ) -> Self {
        Self {
            name: name.into(),
            description: description.into(),
            handler: Arc::new(handler),
        }
    }
}

/// Registry of slash commands keyed by command name.
#[derive(Debug, Clone, Default)]
pub struct SlashRegistry {
    commands: BTreeMap<String, SlashCommand>,
}

impl SlashRegistry {
    /// New empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Register or replace a command.
    pub fn register_command(&mut self, command: SlashCommand) -> &mut Self {
        self.commands.insert(command.name.clone(), command);
        self
    }

    /// Build the built-in command set.
    pub fn with_builtins() -> Self {
        let mut registry = Self::new();
        registry
            .register_command(SlashCommand::new(
                "compact",
                "压缩当前会话上下文，降低后续请求的上下文体积",
                StaticHandler::new(SlashActionTemplate::Compact),
            ))
            .register_command(SlashCommand::new(
                "pin",
                "列出可固定的消息，或用 /pin <序号> 在压缩时保留原文",
                StaticHandler::new(SlashActionTemplate::Pin),
            ))
            .register_command(SlashCommand::new(
                "unpin",
                "用 /unpin <序号> 取消固定消息",
                StaticHandler::new(SlashActionTemplate::Unpin),
            ))
            .register_command(SlashCommand::new(
                "cost",
                "查看当前会话、当天、本月和累计费用",
                StaticHandler::new(SlashActionTemplate::Cost),
            ))
            .register_command(SlashCommand::new(
                "doctor",
                "运行环境诊断，检查配置、数据库、权限和 API Key",
                StaticHandler::new(SlashActionTemplate::Doctor),
            ))
            .register_command(SlashCommand::new(
                "help",
                "查看可用的 slash 命令列表",
                StaticHandler::new(SlashActionTemplate::Help),
            ))
            .register_command(SlashCommand::new(
                "status",
                "查看当前项目、模型、思考深度和运行状态",
                StaticHandler::new(SlashActionTemplate::Status),
            ))
            .register_command(SlashCommand::new(
                "settings",
                "查看供应商、模型、权限和思考设置",
                StaticHandler::new(SlashActionTemplate::Settings),
            ))
            .register_command(SlashCommand::new(
                "config",
                "/settings 的别名，查看当前配置摘要",
                StaticHandler::new(SlashActionTemplate::Settings),
            ))
            .register_command(SlashCommand::new(
                "permissions",
                "查看当前工具权限策略和 allow/ask/deny 规则",
                StaticHandler::new(SlashActionTemplate::Permissions),
            ))
            .register_command(SlashCommand::new(
                "knowledge",
                "查看项目知识库、草稿、被动注入和自动捕获状态",
                StaticHandler::new(SlashActionTemplate::Knowledge),
            ))
            .register_command(SlashCommand::new(
                "memory",
                "/knowledge 的别名，查看知识库状态",
                StaticHandler::new(SlashActionTemplate::Knowledge),
            ))
            .register_command(SlashCommand::new(
                "mcp",
                "查看已配置的 MCP 服务及启用状态",
                StaticHandler::new(SlashActionTemplate::Mcp),
            ))
            .register_command(SlashCommand::new(
                "projects",
                "查看已打开项目和当前激活项目",
                StaticHandler::new(SlashActionTemplate::Projects),
            ))
            .register_command(SlashCommand::new(
                "sessions",
                "查看最近会话列表",
                StaticHandler::new(SlashActionTemplate::Sessions),
            ))
            .register_command(SlashCommand::new(
                "thinking",
                "查看或设置推理强度：default、none、minimal、low、medium、high、xhigh、max",
                StaticHandler::new(SlashActionTemplate::Thinking),
            ))
            .register_command(SlashCommand::new(
                "effort",
                "/thinking 的别名，查看或设置思考深度",
                StaticHandler::new(SlashActionTemplate::Thinking),
            ))
            .register_command(SlashCommand::new(
                "plan",
                "进入只读 Plan 模式，先规划再执行",
                StaticHandler::new(SlashActionTemplate::EnterPlanMode),
            ))
            .register_command(SlashCommand::new(
                "execute",
                "退出 Plan 模式，恢复正常执行权限",
                StaticHandler::new(SlashActionTemplate::ExitPlanMode),
            ))
            .register_command(SlashCommand::new(
                "resume",
                "按会话 ID 恢复历史会话上下文",
                StaticHandler::new(SlashActionTemplate::Resume),
            ))
            .register_command(SlashCommand::new(
                "model",
                "切换当前聊天模型，用法 /model <model_name>",
                StaticHandler::new(SlashActionTemplate::Model),
            ))
            .register_command(SlashCommand::new(
                "clear",
                "清空当前聊天输入界面提示",
                StaticHandler::new(SlashActionTemplate::Clear),
            ))
            .register_command(SlashCommand::new(
                "end",
                "结束当前会话（只读）；继续请新建或 Fork",
                StaticHandler::new(SlashActionTemplate::End),
            ))
            .register_command(SlashCommand::new(
                "verify",
                "对当前工作区跑一次 post-edit verifier（Rust / TS / Python / JSON）",
                StaticHandler::new(SlashActionTemplate::Verify),
            ))
            .register_command(SlashCommand::new(
                "export",
                "导出当前会话记录到项目内的 Markdown 文件",
                StaticHandler::new(SlashActionTemplate::Export),
            ))
            .register_command(SlashCommand::new(
                "rewind",
                "查看如何将会话回退到较早的检查点",
                StaticHandler::new(SlashActionTemplate::Rewind),
            ))
            .register_command(SlashCommand::new(
                "rename",
                "重命名当前会话标题，例如 /rename 新标题",
                StaticHandler::new(SlashActionTemplate::Rename),
            ))
            .register_command(SlashCommand::new(
                "skills",
                "查看已安装的技能列表",
                StaticHandler::new(SlashActionTemplate::Skills),
            ))
            .register_command(SlashCommand::new(
                "plugin",
                "查看插件管理入口",
                StaticHandler::new(SlashActionTemplate::Plugins),
            ))
            .register_command(SlashCommand::new(
                "plugins",
                "/plugin 的别名，查看插件管理入口",
                StaticHandler::new(SlashActionTemplate::Plugins),
            ))
            .register_command(SlashCommand::new(
                "hooks",
                "查看工具 Hook 配置与权限规则摘要",
                StaticHandler::new(SlashActionTemplate::Hooks),
            ))
            .register_command(SlashCommand::new(
                "theme",
                "查看主题与外观设置入口",
                StaticHandler::new(SlashActionTemplate::Theme),
            ))
            .register_command(SlashCommand::new(
                "agents",
                "查看可用的子代理定义",
                StaticHandler::new(SlashActionTemplate::Agents),
            ))
            .register_command(SlashCommand::new(
                "context",
                "查看当前会话的上下文与 token 占用",
                StaticHandler::new(SlashActionTemplate::Context),
            ))
            .register_command(SlashCommand::new(
                "init",
                "在当前项目生成一个项目说明文档（AGENTS.md）",
                StaticHandler::new(SlashActionTemplate::Init),
            ))
            .register_command(SlashCommand::new(
                "usage",
                "查看用量与费用统计",
                StaticHandler::new(SlashActionTemplate::Usage),
            ))
            .register_command(SlashCommand::new(
                "stats",
                "/usage 的别名，查看用量与费用统计",
                StaticHandler::new(SlashActionTemplate::Usage),
            ))
            .register_command(SlashCommand::new(
                "add-dir",
                "把一个目录添加为工作项目，例如 /add-dir D:/path",
                StaticHandler::new(SlashActionTemplate::AddDir),
            ));
        registry
    }

    /// Look up a command by name.
    pub fn get(&self, name: &str) -> Option<&SlashCommand> {
        self.commands.get(name)
    }

    /// All registered command names.
    pub fn names(&self) -> Vec<String> {
        self.commands.keys().cloned().collect()
    }

    /// Parse and execute a line. Returns `None` when the line is not a slash
    /// command; returns an error for an unknown slash command.
    pub fn execute_line(
        &self,
        line: &str,
        ctx: &mut CommandContext,
    ) -> Option<Result<CommandResult>> {
        let trimmed = line.trim_start();
        let rest = trimmed.strip_prefix('/')?;
        let (name, args) = split_command(rest);
        if name.is_empty() {
            return None;
        }
        let Some(command) = self.get(name) else {
            return Some(Err(CoreError::invalid(format!(
                "unknown slash command: /{name}"
            ))));
        };
        Some(command.handler.execute(args, ctx))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SlashActionTemplate {
    Pin,
    Unpin,
    EnterPlanMode,
    ExitPlanMode,
    Compact,
    Cost,
    Doctor,
    Help,
    Status,
    Settings,
    Permissions,
    Knowledge,
    Mcp,
    Projects,
    Sessions,
    Thinking,
    Resume,
    Model,
    Clear,
    End,
    Verify,
    Export,
    Rewind,
    Rename,
    Skills,
    Plugins,
    Hooks,
    Theme,
    Agents,
    Context,
    Init,
    Usage,
    AddDir,
}

#[derive(Debug, Clone)]
struct StaticHandler {
    action: SlashActionTemplate,
}

impl StaticHandler {
    fn new(action: SlashActionTemplate) -> Self {
        Self { action }
    }
}

impl SlashHandler for StaticHandler {
    fn execute(&self, args: &str, _ctx: &mut CommandContext) -> Result<CommandResult> {
        let args = args.trim();
        let result = match self.action {
            SlashActionTemplate::EnterPlanMode => CommandResult::new(
                SlashAction::EnterPlanMode,
                "Entered Plan mode. Write operations are disabled; use /execute when ready.",
            ),
            SlashActionTemplate::ExitPlanMode => CommandResult::new(
                SlashAction::ExitPlanMode,
                "Exited Plan mode. Normal tool permissions are restored.",
            ),
            SlashActionTemplate::Pin | SlashActionTemplate::Unpin => {
                let remove = self.action == SlashActionTemplate::Unpin;
                let sequence = |s: &str| {
                    s.trim().parse::<u64>().map_err(|_| {
                        CoreError::invalid(
                            "usage: /pin [sequence | before sequence] or /unpin <sequence>",
                        )
                    })
                };
                let action = if !remove && args.is_empty() {
                    SlashAction::ListPins { before: u64::MAX }
                } else if let Some(before) = args.strip_prefix("before ").filter(|_| !remove) {
                    SlashAction::ListPins {
                        before: sequence(before)?,
                    }
                } else {
                    SlashAction::Pin {
                        sequence: sequence(args)?,
                        remove,
                    }
                };
                CommandResult::new(action, "")
            }
            SlashActionTemplate::Compact => {
                CommandResult::new(SlashAction::Compact, "Compacted current session context.")
            }
            SlashActionTemplate::Cost => CommandResult::new(SlashAction::Cost, "Cost summary."),
            SlashActionTemplate::Doctor => {
                CommandResult::new(SlashAction::Doctor, "Environment diagnostics.")
            }
            SlashActionTemplate::Help => {
                CommandResult::new(SlashAction::Help, "Available slash commands.")
            }
            SlashActionTemplate::Status => {
                CommandResult::new(SlashAction::Status, "Runtime status.")
            }
            SlashActionTemplate::Settings => {
                CommandResult::new(SlashAction::Settings, "Settings summary.")
            }
            SlashActionTemplate::Permissions => {
                CommandResult::new(SlashAction::Permissions, "Permission summary.")
            }
            SlashActionTemplate::Knowledge => {
                CommandResult::new(SlashAction::Knowledge, "Knowledge status.")
            }
            SlashActionTemplate::Mcp => CommandResult::new(SlashAction::Mcp, "MCP server summary."),
            SlashActionTemplate::Projects => {
                CommandResult::new(SlashAction::Projects, "Opened projects.")
            }
            SlashActionTemplate::Sessions => {
                CommandResult::new(SlashAction::Sessions, "Recent sessions.")
            }
            SlashActionTemplate::Thinking => CommandResult::new(
                SlashAction::Thinking {
                    depth: if args.is_empty() {
                        None
                    } else {
                        Some(args.to_string())
                    },
                },
                "Thinking depth.",
            ),
            SlashActionTemplate::Resume => {
                if args.is_empty() {
                    return Err(CoreError::invalid("usage: /resume <session_id>"));
                }
                CommandResult::new(
                    SlashAction::Resume {
                        session_id: args.to_string(),
                    },
                    format!("Resumed session {args}."),
                )
            }
            SlashActionTemplate::Model => CommandResult::new(
                SlashAction::Model {
                    model_id: if args.is_empty() {
                        None
                    } else {
                        Some(args.to_string())
                    },
                },
                "Model selection.",
            ),
            SlashActionTemplate::Clear => {
                CommandResult::new(SlashAction::Clear, "Cleared the chat surface.")
            }
            SlashActionTemplate::End => {
                if !args.is_empty() || _ctx.session_id.is_none() {
                    return Err(CoreError::invalid("usage: /end in an existing session"));
                }
                CommandResult::new(SlashAction::End, "会话已结束；继续请新建或 Fork。")
            }
            SlashActionTemplate::Verify => CommandResult::new(
                SlashAction::Verify,
                "Running post-edit verification on the workspace…",
            ),
            SlashActionTemplate::Export => {
                CommandResult::new(SlashAction::Export, "Exporting conversation…")
            }
            SlashActionTemplate::Rewind => CommandResult::new(SlashAction::Rewind, "Rewind info."),
            SlashActionTemplate::Rename => CommandResult::new(
                SlashAction::Rename {
                    title: if args.is_empty() {
                        None
                    } else {
                        Some(args.to_string())
                    },
                },
                "Rename session.",
            ),
            SlashActionTemplate::Skills => {
                CommandResult::new(SlashAction::Skills, "Installed skills.")
            }
            SlashActionTemplate::Plugins => {
                CommandResult::new(SlashAction::Plugins, "Plugin management.")
            }
            SlashActionTemplate::Hooks => CommandResult::new(SlashAction::Hooks, "Hook summary."),
            SlashActionTemplate::Theme => CommandResult::new(SlashAction::Theme, "Theme settings."),
            SlashActionTemplate::Agents => {
                CommandResult::new(SlashAction::Agents, "Agent definitions.")
            }
            SlashActionTemplate::Context => {
                CommandResult::new(SlashAction::Context, "Context usage.")
            }
            SlashActionTemplate::Init => CommandResult::new(SlashAction::Init, "Project guide."),
            SlashActionTemplate::Usage => CommandResult::new(SlashAction::Usage, "Usage summary."),
            SlashActionTemplate::AddDir => CommandResult::new(
                SlashAction::AddDir {
                    path: if args.is_empty() {
                        None
                    } else {
                        Some(args.to_string())
                    },
                },
                "Add working directory.",
            ),
        };
        Ok(result)
    }
}

fn split_command(rest: &str) -> (&str, &str) {
    match rest.find(char::is_whitespace) {
        Some(idx) => (&rest[..idx], rest[idx..].trim()),
        None => (rest, ""),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtins_include_required_commands() {
        let names = SlashRegistry::with_builtins().names();
        for expected in [
            "compact",
            "cost",
            "doctor",
            "help",
            "status",
            "settings",
            "config",
            "permissions",
            "knowledge",
            "memory",
            "mcp",
            "projects",
            "sessions",
            "thinking",
            "effort",
            "plan",
            "execute",
            "resume",
            "model",
            "clear",
            "end",
            "verify",
            "export",
            "rewind",
            "rename",
            "skills",
            "plugin",
            "plugins",
            "hooks",
            "theme",
            "agents",
            "context",
            "init",
            "usage",
            "stats",
            "add-dir",
        ] {
            assert!(names.contains(&expected.to_string()), "missing {expected}");
        }
    }

    #[test]
    fn message_pin_commands_require_a_valid_sequence() {
        let reg = SlashRegistry::with_builtins();
        let run = |s| {
            reg.execute_line(s, &mut CommandContext::default())
                .unwrap()
                .map(|r| r.action)
        };
        assert_eq!(
            run("/pin").unwrap(),
            SlashAction::ListPins { before: u64::MAX }
        );
        assert_eq!(
            run("/unpin 23").unwrap(),
            SlashAction::Pin {
                sequence: 23,
                remove: true
            }
        );
        assert_eq!(
            run("/pin before 42").unwrap(),
            SlashAction::ListPins { before: 42 }
        );
        assert!(run("/unpin").is_err());
        assert!(run("/pin 1 2").is_err());
    }

    #[test]
    fn executes_known_command() {
        let reg = SlashRegistry::with_builtins();
        let mut ctx = CommandContext::default();
        let out = reg.execute_line("/plan", &mut ctx).unwrap().unwrap();
        assert_eq!(out.action, SlashAction::EnterPlanMode);
    }

    #[test]
    fn slash_with_args_maps_to_structured_action() {
        let reg = SlashRegistry::with_builtins();
        let mut ctx = CommandContext::default();
        let out = reg
            .execute_line("/model deepseek-v4-pro", &mut ctx)
            .unwrap()
            .unwrap();
        assert_eq!(
            out.action,
            SlashAction::Model {
                model_id: Some("deepseek-v4-pro".into())
            }
        );
    }

    #[test]
    fn thinking_with_args_maps_to_structured_action() {
        let reg = SlashRegistry::with_builtins();
        let mut ctx = CommandContext::default();
        let out = reg
            .execute_line("/thinking max", &mut ctx)
            .unwrap()
            .unwrap();
        assert_eq!(
            out.action,
            SlashAction::Thinking {
                depth: Some("max".into())
            }
        );
    }

    #[test]
    fn model_without_args_maps_to_selection_action() {
        let reg = SlashRegistry::with_builtins();
        let mut ctx = CommandContext::default();
        let out = reg.execute_line("/model", &mut ctx).unwrap().unwrap();
        assert_eq!(out.action, SlashAction::Model { model_id: None });
    }

    #[test]
    fn unknown_slash_errors_but_plain_chat_is_none() {
        let reg = SlashRegistry::with_builtins();
        let mut ctx = CommandContext::default();
        assert!(reg.execute_line("hello", &mut ctx).is_none());
        assert!(reg.execute_line("/missing", &mut ctx).unwrap().is_err());
    }
}
