use gpui_kit::{component::notification::Notification, component::WindowExt, App, Window};

/// The sole application feedback boundary; pages never use Alert/AlertDialog.
pub fn success(message: &'static str, window: &mut Window, cx: &mut App) {
    window.push_notification(Notification::success(message), cx);
}
