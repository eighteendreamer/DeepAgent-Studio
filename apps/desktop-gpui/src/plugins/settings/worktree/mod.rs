use gpui_kit::assets::IconName;
use gpui_kit::AppContext;
mod view;

use crate::plugins::PagePlugin;

/// Independent category entry; business implementation belongs in this directory.
pub const PLUGIN: PagePlugin = PagePlugin {
    id: "settings.worktree",
    label: "工作树",
    settings_icon: Some(IconName::GitFork),
    mount: |_, cx| cx.new(|_| view::WorktreePage).into(),
    workspace_directory: false,
    toggle_directory: None,
    on_deactivate: None,
    on_activate: None,
};
