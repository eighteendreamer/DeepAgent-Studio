use gpui_kit::assets::IconName;
use gpui_kit::AppContext;
mod detail;
mod editor;
mod list;
mod view;

use crate::plugins::PagePlugin;

/// Independent category entry; business implementation belongs in this directory.
pub const PLUGIN: PagePlugin = PagePlugin {
    id: "settings.env",
    label: "环境",
    settings_icon: Some(IconName::Leaf),
    mount: |w, cx| cx.new(|cx| view::EnvironmentPage::new(w, cx)).into(),
    workspace_directory: false,
    toggle_directory: None,
    on_activate: None,
};
