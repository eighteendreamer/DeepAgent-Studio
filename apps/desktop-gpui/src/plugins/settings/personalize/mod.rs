use gpui_kit::assets::IconName;
use gpui_kit::AppContext;

use crate::plugins::PagePlugin;
mod view;

/// Independent category entry; business implementation belongs in this directory.
pub const PLUGIN: PagePlugin = PagePlugin {
    id: "settings.personalize",
    label: "个性化",
    settings_icon: Some(IconName::CircleUser),
    mount: |window, cx| cx.new(|cx| view::PersonalizePage::new(window, cx)).into(),
    workspace_directory: false,
    toggle_directory: None,
    on_deactivate: None,
    on_activate: None,
};
