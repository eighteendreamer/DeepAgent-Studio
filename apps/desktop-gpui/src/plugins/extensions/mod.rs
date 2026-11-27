mod view;
use super::PagePlugin;
use gpui_kit::AppContext;
pub const PLUGIN: PagePlugin = PagePlugin {
    id: "plugins",
    label: "插件",
    settings_icon: None,
    workspace_directory: true,
    mount: |window, cx| cx.new(|cx| view::ExtensionsPage::new(window, cx)).into(),
    toggle_directory: None,
    on_activate: None,
};
