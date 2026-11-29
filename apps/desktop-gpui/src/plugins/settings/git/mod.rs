use gpui_kit::assets::IconName;
use gpui_kit::AppContext;
mod layout;
mod model;
#[cfg(test)]
mod tests;
mod view;

use crate::plugins::PagePlugin;

/// Independent category entry; business implementation belongs in this directory.
pub const PLUGIN: PagePlugin = PagePlugin {
    id: "settings.git",
    label: "Git",
    settings_icon: Some(IconName::GitBranch),
    mount: |window, cx| cx.new(|cx| view::GitPage::new(window, cx)).into(),
    workspace_directory: false,
    toggle_directory: None,
    on_deactivate: None,
    on_activate: None,
};
