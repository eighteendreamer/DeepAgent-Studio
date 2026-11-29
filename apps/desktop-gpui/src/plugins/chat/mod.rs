mod composer;
mod view;
mod workspaces;

#[cfg(test)]
mod tests;

use gpui_kit::AppContext;

use super::PagePlugin;

pub const PLUGIN: PagePlugin = PagePlugin {
    id: "chat",
    label: "对话",
    settings_icon: None,
    workspace_directory: true,
    mount: |window, cx| cx.new(|cx| view::ChatPage::new(window, cx)).into(),
    toggle_directory: None,
    on_deactivate: None,
    on_activate: None,
};

/// New conversation opens the existing start surface; it does not allocate a
/// persistent session until the existing runtime accepts the first submission.
pub fn prepare_new(
    page: &gpui_kit::AnyView,
    window: &mut gpui_kit::Window,
    cx: &mut gpui_kit::App,
) {
    page.clone()
        .downcast::<view::ChatPage>()
        .expect("chat plugin mount contract")
        .update(cx, |page, cx| page.focus_composer(window, cx));
}

/// Cross-page navigation stays a typed host action. The main chat sender is
/// still pending migration; this prepares the original prompt without sending.
pub fn compose_automation(
    page: &gpui_kit::AnyView,
    w: &mut gpui_kit::Window,
    cx: &mut gpui_kit::App,
) {
    page.clone()
        .downcast::<view::ChatPage>()
        .expect("chat plugin mount contract")
        .update(cx, |p, cx| p.compose_automation(w, cx));
}
