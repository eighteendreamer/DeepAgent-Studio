mod view;
use super::PagePlugin;
use gpui_kit::AppContext;
pub const PLUGIN: PagePlugin = PagePlugin {
    id: "canvas",
    label: "无限画布",
    settings_icon: None,
    workspace_directory: false,
    mount: |_, cx| cx.new(|_| view::CanvasPage).into(),
    toggle_directory: None,
    on_deactivate: None,
    on_activate: None,
};
