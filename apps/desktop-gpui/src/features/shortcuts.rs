//! One preference feeds the native recorder and host dispatcher.
use crate::backend;
use gpui_kit::{component::WindowExt, *};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::LazyLock};
#[derive(Deserialize)]
pub struct Definition {
    pub id: String,
    pub keys: Vec<String>,
}
pub static CATALOG: LazyLock<Vec<Definition>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/shortcuts.json"))).unwrap()
});
pub type Overrides = BTreeMap<String, Vec<Option<String>>>;
#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Bindings {
    pub overrides: Overrides,
    #[serde(skip)]
    pub loaded: bool,
    #[serde(skip)]
    pub loading: bool,
}
impl Global for Bindings {}
pub fn supported(id: &str) -> bool {
    matches!(
        id,
        "newChat"
            | "toggleSidebar"
            | "settings"
            | "keyboardShortcuts"
            | "showShortcuts"
            | "searchChats"
    )
}
impl Bindings {
    pub fn slots(&self, id: &str) -> Vec<Option<String>> {
        self.overrides.get(id).cloned().unwrap_or_else(|| {
            let keys = CATALOG
                .iter()
                .find(|d| d.id == id)
                .map(|d| d.keys.clone())
                .unwrap_or_default();
            if keys.is_empty() {
                vec![None]
            } else {
                keys.into_iter().map(Some).collect()
            }
        })
    }
    pub fn assign(&mut self, id: &str, slot: usize, key: Option<String>) -> backend::Result<()> {
        if !supported(id) || slot >= self.slots(id).len() {
            return Err("该命令尚无原生执行入口".into());
        }
        if key
            .as_ref()
            .is_some_and(|key| key.trim().is_empty() || key.len() > 120)
        {
            return Err("快捷键格式无效".into());
        }
        if let Some(key) = &key {
            for def in CATALOG.iter().filter(|d| supported(&d.id)) {
                let slots = self
                    .slots(&def.id)
                    .into_iter()
                    .map(|s| if s.as_ref() == Some(key) { None } else { s })
                    .collect();
                self.overrides.insert(def.id.clone(), slots);
            }
        }
        let mut slots = self.slots(id);
        slots[slot] = key;
        self.overrides.insert(id.into(), slots);
        Ok(())
    }
}
pub fn load<V: 'static>(w: &Window, cx: &mut Context<V>) {
    if cx
        .try_global::<Bindings>()
        .is_some_and(|b| b.loaded || b.loading)
    {
        return;
    }
    cx.set_global(Bindings {
        loading: true,
        ..Default::default()
    });
    backend::run(
        w,
        cx,
        |s| s.ui_preferences::<Bindings>("shortcuts"),
        |_, r, w, cx| match r {
            Ok(mut b) => {
                b.overrides.retain(|id, slots| {
                    CATALOG
                        .iter()
                        .any(|d| d.id == *id && slots.len() == d.keys.len().max(1))
                        && slots
                            .iter()
                            .flatten()
                            .all(|key| !key.trim().is_empty() && key.len() <= 120)
                });
                b.loaded = true;
                b.loading = false;
                cx.set_global(b);
                cx.refresh_windows();
            }
            Err(e) => {
                cx.global_mut::<Bindings>().loading = false;
                crate::feedback::error(e, w, cx);
            }
        },
    );
}
pub fn key(stroke: &Keystroke) -> Option<String> {
    let key = stroke.key.to_lowercase();
    if matches!(
        key.as_str(),
        "control" | "shift" | "alt" | "platform" | "fn"
    ) || key.is_empty()
    {
        return None;
    }
    let m = stroke.modifiers;
    let mut parts = Vec::new();
    if cfg!(target_os = "macos") {
        if m.platform {
            parts.push("mod");
        }
        if m.control {
            parts.push("ctrl");
        }
    } else if m.control {
        parts.push("mod");
    }
    if m.alt {
        parts.push("alt");
    }
    if m.shift {
        parts.push("shift");
    }
    if !cfg!(target_os = "macos") && m.platform {
        parts.push("meta");
    }
    parts.push(&key);
    Some(parts.join("+"))
}
pub fn command(event: &KeyDownEvent, w: &mut Window, cx: &mut App) -> Option<String> {
    if event.is_held
        || event.prefer_character_input
        || w.has_active_dialog(cx)
        || w.context_stack().iter().any(|c| {
            c.contains("Input") || c.contains("PopupMenu") || c.contains("ShortcutRecorder")
        })
    {
        return None;
    }
    let pressed = key(&event.keystroke)?;
    let b = cx.try_global::<Bindings>()?;
    CATALOG
        .iter()
        .find(|d| supported(&d.id) && b.slots(&d.id).iter().any(|s| s.as_ref() == Some(&pressed)))
        .map(|d| d.id.clone())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[::core::prelude::v1::test]
    fn generated_catalog_preserves_tool_bindings_and_bracket_keys() {
        let bindings = Bindings::default();
        for (id, key) in [
            ("openSideChat", "mod+alt+s"),
            ("toggleTerminal", "mod+j"),
            ("goForward", "mod+]"),
        ] {
            assert_eq!(bindings.slots(id), vec![Some(key.to_owned())]);
        }
    }

    #[::core::prelude::v1::test]
    fn assignment_clears_conflicts_preserves_other_slots_and_rejects_unsupported_commands() {
        let mut b = Bindings::default();
        let original = b.slots("newChat");
        assert_eq!(original.len(), 2);
        b.assign("settings", 0, Some("mod+n".into())).unwrap();
        assert_eq!(b.slots("newChat")[0], None);
        assert_eq!(b.slots("newChat")[1], original[1]);
        assert_eq!(b.slots("settings")[0].as_deref(), Some("mod+n"));
        b.assign("settings", 0, None).unwrap();
        assert_eq!(b.slots("settings"), vec![None]);
        assert!(b.assign("toggleTerminal", 0, Some("mod+j".into())).is_err());
        assert!(b.assign("newChat", 4, None).is_err());
        let restored: Bindings = serde_json::from_str(&serde_json::to_string(&b).unwrap()).unwrap();
        assert_eq!(restored.slots("newChat"), b.slots("newChat"));
    }
}
