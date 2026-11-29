mod actions;
mod create;
mod detail;
mod detail_sections;
mod install;
mod list;
mod presentation;
#[cfg(test)]
mod tests;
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
    on_deactivate: None,
    on_activate: Some(|view, w, cx| {
        if let Ok(page) = view.clone().downcast::<view::ExtensionsPage>() {
            page.update(cx, |p, cx| p.load(w, cx));
        }
    }),
};
