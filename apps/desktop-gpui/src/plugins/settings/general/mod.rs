use gpui_kit::assets::IconName;
use gpui_kit::AppContext;
mod model;
mod sections;
mod view;

use crate::plugins::PagePlugin;

/// Independent category entry; business implementation belongs in this directory.
pub const PLUGIN: PagePlugin = PagePlugin {
    id: "settings.general",
    label: "常规",
    settings_icon: Some(IconName::Settings),
    mount: |w, cx| cx.new(|cx| view::GeneralPage::new(w, cx)).into(),
    workspace_directory: false,
    toggle_directory: None,
    on_deactivate: None,
    on_activate: None,
};
