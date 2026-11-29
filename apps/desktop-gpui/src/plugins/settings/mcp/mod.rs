use gpui_kit::assets::IconName;
use gpui_kit::AppContext;
mod editor;
mod fields;
mod list;
mod view;

use crate::plugins::PagePlugin;

/// Independent category entry; business implementation belongs in this directory.
pub const PLUGIN: PagePlugin = PagePlugin {
    id: "settings.mcp",
    label: "MCP 服务器",
    settings_icon: Some(IconName::Server),
    mount: |w, cx| cx.new(|cx| view::McpPage::new(w, cx)).into(),
    workspace_directory: false,
    toggle_directory: None,
    on_deactivate: None,
    on_activate: None,
};
