use gpui_kit::{
    assets::IconName,
    component::{notification::Notification, ActiveTheme, Icon, WindowExt},
    div, px, App, IntoElement, ParentElement, SharedString, Styled, Window,
};

fn estimate_toast_width(message: &str) -> f32 {
    let text_w: f32 = message
        .chars()
        .map(|ch| if ch.is_ascii() { 7.5 } else { 13.5 })
        .sum();
    // 12px 左右内边距 + 16px 图标 + 8px 间距 + 20px 右侧关闭按钮留白
    (text_w + 72.).ceil().clamp(160., 340.)
}

fn compact_toast(icon: IconName, is_error: bool, message: SharedString) -> Notification {
    let width = estimate_toast_width(&message);
    Notification::new()
        .w(px(width))
        .ml_auto()
        .py(px(10.))
        .px(px(12.))
        .content(move |_, _, cx| {
            let color = if is_error {
                cx.theme().danger
            } else {
                cx.theme().success
            };
            div()
                .flex()
                .items_center()
                .gap_2()
                .pr(px(14.))
                .child(
                    Icon::new(icon)
                        .size(px(15.))
                        .text_color(color)
                        .flex_shrink_0(),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(13.))
                        .text_color(cx.theme().foreground)
                        .child(message.clone()),
                )
                .into_any_element()
        })
}

/// The sole application feedback boundary; pages never use Alert/AlertDialog.
pub fn success(message: impl Into<SharedString>, window: &mut Window, cx: &mut App) {
    window.push_notification(
        compact_toast(IconName::CircleCheck, false, message.into()),
        cx,
    );
}

pub fn error(message: impl Into<SharedString>, window: &mut Window, cx: &mut App) {
    window.push_notification(compact_toast(IconName::CircleX, true, message.into()), cx);
}
