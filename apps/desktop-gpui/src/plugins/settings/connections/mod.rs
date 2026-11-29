use gpui_kit::assets::IconName;
use gpui_kit::AppContext;
mod agent_manager;
mod credential_fields;
mod credentials;
mod dialogs;
mod fields;
mod flow;
mod form;
mod importer;
mod layout;
mod options;
mod routing;
mod row_actions;
#[cfg(test)]
mod tests;
mod trust;
mod view;

use crate::plugins::PagePlugin;

/// Independent category entry; business implementation belongs in this directory.
pub const PLUGIN: PagePlugin = PagePlugin {
    id: "settings.connections",
    label: "连接",
    settings_icon: Some(IconName::Link),
    mount: |w, cx| cx.new(|cx| view::ConnectionsPage::new(w, cx)).into(),
    workspace_directory: false,
    toggle_directory: None,
    on_activate: None,
};
