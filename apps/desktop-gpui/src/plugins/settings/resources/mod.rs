use gpui_kit::assets::IconName;
use gpui_kit::AppContext;
mod actions;
mod layout;
mod list;
#[cfg(test)]
mod tests;
mod transfer;
mod view;

use crate::plugins::PagePlugin;

/// Independent category entry; business implementation belongs in this directory.
pub const PLUGIN: PagePlugin = PagePlugin {
    id: "settings.resources",
    label: "按需下载资源",
    settings_icon: Some(IconName::Download),
    mount: |w, cx| cx.new(|cx| view::ResourcesPage::new(w, cx)).into(),
    workspace_directory: false,
    toggle_directory: None,
    on_deactivate: None,
    on_activate: None,
};
