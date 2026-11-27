use gpui_kit::assets::IconName;

use crate::plugins::PagePlugin;

/// Independent category entry; business implementation belongs in this directory.
pub const PLUGIN: PagePlugin = PagePlugin {
    id: "settings.personalize",
    label: "个性化",
    settings_icon: Some(IconName::CircleUser),
    mount: |_, cx| super::pending::mount(PLUGIN.id, PLUGIN.label, cx),
    workspace_directory: false,
    toggle_directory: None,
};
