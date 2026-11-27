//! Project-map display preferences, shared with its future native workbench view.
use serde::{Deserialize, Serialize};
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct DebugPreferences {
    pub button_visible: bool,
    pub enabled: bool,
}
impl DebugPreferences {
    pub fn set_button_visible(&mut self, visible: bool) {
        self.button_visible = visible;
        if !visible {
            self.enabled = false;
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hiding_entry_also_disables_debug() {
        let mut p = DebugPreferences {
            button_visible: true,
            enabled: true,
        };
        p.set_button_visible(false);
        assert_eq!(p, DebugPreferences::default());
        p.set_button_visible(true);
        assert!(!p.enabled);
    }
}
