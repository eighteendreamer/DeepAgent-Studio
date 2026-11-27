use gpui_kit::{
    component::notification::Notification, component::WindowExt, App, SharedString, Window,
};

/// The sole application feedback boundary; pages never use Alert/AlertDialog.
pub fn success(message: impl Into<SharedString>, window: &mut Window, cx: &mut App) {
    window.push_notification(Notification::success(message), cx);
}

pub fn error(message: impl Into<SharedString>, window: &mut Window, cx: &mut App) {
    window.push_notification(Notification::error(message), cx);
}
