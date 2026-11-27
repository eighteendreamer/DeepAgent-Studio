use crate::backend::{Result, Services};
use deepagent_app_core::{
    ExecutionFeatures, OutputStyle, PermissionPresetVisibility, TerminalShell,
};
use deepagent_hooks::PermissionRules;
use serde::{Deserialize, Serialize};

/// Preferences whose original owner is browser storage or transient React state.
#[derive(Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct UiPreferences {
    pub work_mode: String,
    pub agent_env: String,
    pub language: String,
    pub follow: String,
    pub review: String,
    pub suggestions: bool,
    pub long_text: bool,
    pub no_project: bool,
    pub notification: String,
    pub notify_permission: bool,
    pub notify_issue: bool,
}
impl Default for UiPreferences {
    fn default() -> Self {
        Self {
            work_mode: "code".into(),
            agent_env: "Windows 原生".into(),
            language: "zh".into(),
            follow: "queue".into(),
            review: "inline".into(),
            suggestions: true,
            long_text: false,
            no_project: false,
            notification: "unfocused".into(),
            notify_permission: true,
            notify_issue: true,
        }
    }
}
pub struct Snapshot {
    pub visibility: PermissionPresetVisibility,
    pub features: ExecutionFeatures,
    pub rules: PermissionRules,
    pub style: OutputStyle,
    pub shell: TerminalShell,
    pub trusted: Vec<String>,
    pub target: String,
    pub ui: UiPreferences,
}
pub fn load(s: &Services) -> Result<Snapshot> {
    let settings = s
        .settings
        .load()
        .map_err(|e| e.to_string())?
        .ok_or("设置未初始化")?;
    Ok(Snapshot {
        visibility: s
            .settings
            .permission_preset_visibility()
            .map_err(|e| e.to_string())?,
        features: settings.execution_features,
        rules: s.settings.permission_rules().map_err(|e| e.to_string())?,
        style: settings.output_style,
        shell: settings.terminal_shell,
        trusted: s.trust.list_trusted(),
        target: s
            .session_state
            .sidebar_preferences()
            .map_err(|e| e.to_string())?
            .default_open_target,
        ui: s.ui_preferences("general")?,
    })
}
pub enum Change {
    Visibility(PermissionPresetVisibility),
    Features(ExecutionFeatures),
    Rules(PermissionRules),
    Style(OutputStyle),
    Shell(TerminalShell),
    Revoke(String),
    Target(String),
    Ui(UiPreferences),
}
pub fn save(s: &Services, change: Change) -> Result<Snapshot> {
    match change {
        Change::Visibility(v) => {
            s.settings
                .set_permission_preset_visibility(v)
                .map_err(|e| e.to_string())?;
        }
        Change::Features(v) => {
            s.settings
                .set_execution_features(v)
                .map_err(|e| e.to_string())?;
        }
        Change::Rules(v) => {
            s.settings
                .set_permission_rules(v)
                .map_err(|e| e.to_string())?;
        }
        Change::Style(v) => {
            s.settings.set_output_style(v).map_err(|e| e.to_string())?;
        }
        Change::Shell(v) => {
            s.settings
                .set_terminal_shell(v)
                .map_err(|e| e.to_string())?;
        }
        Change::Revoke(path) => {
            s.trust
                .set_untrusted(std::path::Path::new(&path))
                .map_err(|e| e.to_string())?;
        }
        Change::Target(target) => {
            s.session_state.update_sidebar_preferences(deepagent_app_core::session_state_service::SidebarPreferenceAction::SetOpenTarget{target}).map_err(|e|e.to_string())?;
        }
        Change::Ui(value) => s.save_ui_preferences("general", &value)?,
    }
    load(s)
}
