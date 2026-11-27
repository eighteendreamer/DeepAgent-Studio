use gpui_kit::assets::IconName;

use crate::plugins::PagePlugin;

/// Independent category entry; business implementation belongs in this directory.
pub const PLUGIN: PagePlugin = PagePlugin {
    id: "settings.worktree",
    label: "工作树",
    settings_icon: Some(IconName::GitFork),
    mount: |_, cx| super::pending::mount(PLUGIN.id, PLUGIN.label, cx),
    workspace_directory: false,
    toggle_directory: None,
};
