mod detail;
mod dialogs;
mod editor;
mod layout;
mod model;
#[cfg(test)]
mod tests;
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
    on_deactivate: None,
    on_activate: Some(|view, w, cx| {
        if let Ok(page) = view.clone().downcast::<view::KnowledgePage>() {
            page.update(cx, |p, cx| {
                if !p.busy && !(p.drawer_open && p.editor.is_some()) {
                    p.load(false, w, cx);
                }
            });
        }
    }),
};
