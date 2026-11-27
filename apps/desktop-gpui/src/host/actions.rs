use gpui_kit::{App, ClipboardItem, Window};

const PROJECT_URL: &str = "https://github.com/eighteendreamer/DeepAgent-Studio";

/// A finite set of host actions. Runtime operations must reuse the existing
/// permission/AppCore boundary, rather than adding arbitrary execution.
pub enum HostAction {
    CopyProjectUrl,
    OpenProjectUrl,
}

pub fn dispatch(action: HostAction, window: &mut Window, cx: &mut App) {
    match action {
        HostAction::CopyProjectUrl => {
            cx.write_to_clipboard(ClipboardItem::new_string(PROJECT_URL.into()));
            crate::feedback::success("已复制项目地址", window, cx);
        }
        HostAction::OpenProjectUrl => cx.open_url(PROJECT_URL),
    }
}
