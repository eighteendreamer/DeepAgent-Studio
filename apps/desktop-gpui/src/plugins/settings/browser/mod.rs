use gpui_kit::assets::IconName;
use gpui_kit::AppContext;
mod domains;
mod layout;
#[cfg(test)]
mod tests;
mod view;

use crate::plugins::PagePlugin;

/// Independent category entry; business implementation belongs in this directory.
pub const PLUGIN: PagePlugin = PagePlugin {
    id: "settings.browser",
    label: "浏览器",
    settings_icon: Some(IconName::Compass),
    mount: |window, cx| cx.new(|cx| view::BrowserPage::new(window, cx)).into(),
    workspace_directory: false,
    toggle_directory: None,
    on_deactivate: None,
    on_activate: None,
};
