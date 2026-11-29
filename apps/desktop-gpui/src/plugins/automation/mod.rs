mod custom;
mod layout;
mod model;
mod templates;
#[cfg(test)]
mod tests;
mod view;
use super::PagePlugin;
use gpui_kit::AppContext;
pub const PLUGIN: PagePlugin = PagePlugin {
    id: "automation",
    label: "自动化",
    settings_icon: None,
    workspace_directory: true,
    mount: |w, cx| cx.new(|cx| view::AutomationPage::new(w, cx)).into(),
    toggle_directory: None,
    on_deactivate: None,
    on_activate: Some(|view, w, cx| {
        if let Ok(page) = view.clone().downcast::<view::AutomationPage>() {
            page.update(cx, |p, cx| p.load(w, cx));
        }
    }),
};
