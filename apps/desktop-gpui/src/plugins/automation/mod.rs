mod view;
use super::PagePlugin;
use gpui_kit::AppContext;
pub const PLUGIN: PagePlugin = PagePlugin {
    id: "automation",
    label: "自动化",
    settings_icon: None,
    workspace_directory: true,
    mount: |_, cx| cx.new(|_| view::AutomationPage).into(),
    toggle_directory: None,
    on_activate: None,
};
