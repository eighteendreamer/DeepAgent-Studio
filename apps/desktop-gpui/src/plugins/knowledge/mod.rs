mod view;
use super::PagePlugin;
use gpui_kit::AppContext;
pub const PLUGIN: PagePlugin = PagePlugin {
    id: "knowledge",
    label: "知识库",
    settings_icon: None,
    workspace_directory: true,
    mount: |window, cx| cx.new(|cx| view::KnowledgePage::new(window, cx)).into(),
    toggle_directory: None,
    on_activate: None,
};
