use gpui_kit::assets::IconName;
use gpui_kit::AppContext;
mod recorder;
mod view;

use crate::plugins::PagePlugin;

/// Independent category entry; business implementation belongs in this directory.
pub const PLUGIN: PagePlugin = PagePlugin {
    id: "settings.shortcuts",
    label: "键盘快捷键",
    settings_icon: Some(IconName::Keyboard),
    mount: |w, cx| cx.new(|cx| view::ShortcutsPage::new(w, cx)).into(),
    workspace_directory: false,
    toggle_directory: None,
    on_deactivate: None,
    on_activate: None,
};
