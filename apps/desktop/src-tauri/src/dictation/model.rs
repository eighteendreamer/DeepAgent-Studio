use serde::{Deserialize, Serialize};
use tauri_plugin_global_shortcut::{Modifiers, Shortcut};

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default)]
pub struct DictationSettings {
    pub hold: Option<String>,
    pub toggle: Option<String>,
    pub dictionary: Vec<String>,
}

impl DictationSettings {
    pub fn validate(&self) -> Result<Vec<Shortcut>, String> {
        if !cfg!(windows) && (self.hold.is_some() || self.toggle.is_some()) {
            return Err("当前版本的全局听写暂仅支持 Windows。".into());
        }
        let shortcuts = [&self.hold, &self.toggle]
            .into_iter()
            .flatten()
            .map(|value| parse_shortcut(value))
            .collect::<Result<Vec<_>, _>>()?;
        if shortcuts.len() == 2 && shortcuts[0].id() == shortcuts[1].id() {
            return Err("按住听写和切换听写不能使用同一个快捷键。".into());
        }
        if self.dictionary.len() > 100
            || self
                .dictionary
                .iter()
                .any(|word| word.trim().is_empty() || word.chars().count() > 80)
        {
            return Err("词典最多 100 项，每项需为 1–80 个字符。".into());
        }
        Ok(shortcuts)
    }
}

pub fn parse_shortcut(value: &str) -> Result<Shortcut, String> {
    let parts = value
        .split('+')
        .map(|key| match key {
            "mod" => "CommandOrControl",
            "ctrl" => "Control",
            "meta" => "Super",
            "alt" => "Alt",
            "shift" => "Shift",
            "up" => "ArrowUp",
            "down" => "ArrowDown",
            "left" => "ArrowLeft",
            "right" => "ArrowRight",
            other => other,
        })
        .collect::<Vec<_>>();
    let shortcut: Shortcut = parts
        .join("+")
        .parse()
        .map_err(|e| format!("无效的全局快捷键：{e}"))?;
    let function_key = value
        .rsplit('+')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
        .strip_prefix('f')
        .and_then(|number| number.parse::<u8>().ok())
        .is_some_and(|number| (1..=24).contains(&number));
    if !function_key
        && !shortcut
            .mods
            .intersects(Modifiers::CONTROL | Modifiers::ALT | Modifiers::SUPER)
    {
        return Err("全局听写快捷键须包含 Ctrl、Alt 或 Win，或使用功能键。".into());
    }
    Ok(shortcut)
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct DictationStatus {
    pub phase: String,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct DictationRecord {
    pub id: String,
    pub created_at: u64,
    pub text: String,
    pub inserted: bool,
}

#[derive(Serialize)]
pub struct DictationSnapshot {
    pub supported: bool,
    pub settings: DictationSettings,
    pub status: DictationStatus,
    pub history: Vec<DictationRecord>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Hold,
    Toggle,
}

/// A press is accepted once; releases only stop a hold recording of the same mode.
pub fn should_stop(active: Mode, incoming: Mode, pressed: bool) -> bool {
    active == incoming
        && ((active == Mode::Hold && !pressed) || (active == Mode::Toggle && pressed))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hold_and_toggle_do_not_stop_each_other() {
        assert!(should_stop(Mode::Hold, Mode::Hold, false));
        assert!(!should_stop(Mode::Hold, Mode::Hold, true));
        assert!(!should_stop(Mode::Toggle, Mode::Toggle, false));
        assert!(should_stop(Mode::Toggle, Mode::Toggle, true));
        assert!(!should_stop(Mode::Hold, Mode::Toggle, true));
    }
    #[test]
    fn shortcut_aliases_conflict_and_dictionary_is_bounded() {
        assert!(parse_shortcut("d").is_err());
        assert!(parse_shortcut("shift+d").is_err());
        assert!(parse_shortcut("f8").is_ok());
        assert!(parse_shortcut("mod+.").is_ok());
        assert_eq!(
            parse_shortcut("mod+shift+d").unwrap().id(),
            parse_shortcut("Control+Shift+D").unwrap().id()
        );
        let mut settings = DictationSettings {
            hold: Some("mod+shift+d".into()),
            toggle: Some("Control+Shift+D".into()),
            ..Default::default()
        };
        assert!(settings.validate().is_err());
        settings.hold = None;
        settings.toggle = None;
        settings.dictionary = vec!["".into()];
        assert!(settings.validate().is_err());
        settings.dictionary = vec!["DeepAgent".into()];
        assert!(settings.validate().is_ok());
    }
}
