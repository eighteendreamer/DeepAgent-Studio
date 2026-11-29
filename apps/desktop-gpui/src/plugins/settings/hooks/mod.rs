use gpui_kit::assets::IconName;
use gpui_kit::AppContext;
mod saved;
#[cfg(test)]
mod tests;
mod view;

use crate::plugins::PagePlugin;

/// Independent category entry; business implementation belongs in this directory.
pub const PLUGIN: PagePlugin = PagePlugin {
    id: "settings.hooks",
    label: "钩子",
    settings_icon: Some(IconName::Anchor),
    mount: |w, cx| cx.new(|cx| view::HooksPage::new(w, cx)).into(),
    workspace_directory: false,
    toggle_directory: None,
    on_deactivate: None,
    on_activate: None,
};
