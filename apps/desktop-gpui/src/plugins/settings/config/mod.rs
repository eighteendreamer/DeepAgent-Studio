use gpui_kit::assets::IconName;
use gpui_kit::AppContext;

use crate::plugins::PagePlugin;
mod controls;
mod model;
mod search;
mod sections;
mod view;

/// Independent category entry; business implementation belongs in this directory.
pub const PLUGIN: PagePlugin = PagePlugin {
    id: "settings.config",
    label: "配置",
    settings_icon: Some(IconName::SlidersHorizontal),
    mount: |w, cx| cx.new(|cx| view::ConfigPage::new(w, cx)).into(),
    workspace_directory: false,
    toggle_directory: None,
    on_deactivate: None,
    on_activate: None,
};
