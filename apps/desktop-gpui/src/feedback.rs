use arc_gpui::motion::{is_reduced_motion, motion_now, CubicBezier};
use gpui_kit::{
    assets::IconName,
    base::{Toast, ToastTransitionStatus},
    component::{notification::Notification, ActiveTheme, Icon, WindowExt},
    div, px, App, AppContext, ClipboardItem, Global, IntoElement, ParentElement, SharedString,
    Styled, Window, WindowId,
};
use std::{collections::HashMap, time::Duration};

pub const COPY_HOLD: Duration = Duration::from_millis(1800);
pub const COPY_TRANSITION: Duration = Duration::from_millis(265);

pub fn copy_progress(start: f64, window: &Window, cx: &mut App) -> f32 {
    if is_reduced_motion(cx) {
        return 1.;
    }
    let t = (motion_now(cx) - start) / COPY_TRANSITION.as_secs_f64();
    if t < 1. {
        window.request_animation_frame();
    }
    CubicBezier::new(0.32, 0.05, 0.18, 1.).sample(t.clamp(0., 1.) as f32)
}

pub fn copy_text(text: &str, cx: &mut App) -> bool {
    cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
    cx.read_from_clipboard()
        .and_then(|item| item.text())
        .as_deref()
        == Some(text)
}

// Kit's standard Notification hardcodes a 400 ms, 96 px slide. Use its underlying
// semantic Toast for this variant so the copy motion isn't applied twice.
struct CopyNotification {
    label: &'static str,
    success: bool,
    start: f64,
    _expiry: gpui_kit::Task<()>,
}

#[derive(Default)]
struct CopyNotifications(HashMap<WindowId, CopyNotification>);
impl Global for CopyNotifications {}

pub fn copy_with_notice(text: &str, label: &'static str, window: &mut Window, cx: &mut App) {
    let success = copy_text(text, cx);
    let handle = window.window_handle();
    let id = handle.window_id();
    // A second copy renews the visible toast without replaying its entrance.
    let start = cx
        .try_global::<CopyNotifications>()
        .and_then(|notices| notices.0.get(&id))
        .map(|notice| notice.start)
        .unwrap_or_else(|| motion_now(cx));
    // Replacing the entry drops the previous timer. Never store the clipboard payload.
    let expiry = cx.spawn(async move |cx| {
        cx.background_executor().timer(COPY_HOLD).await;
        cx.update(|cx| {
            cx.global_mut::<CopyNotifications>().0.remove(&id);
        });
        let _ = cx.update_window(handle, |_, w, _| w.refresh());
    });
    cx.default_global::<CopyNotifications>().0.insert(
        id,
        CopyNotification {
            label: if success {
                label
            } else {
                "复制失败，请重试"
            },
            success,
            start,
            _expiry: expiry,
        },
    );
    window.refresh();
}

pub fn copy_notification(window: &Window, cx: &mut App) -> Option<impl IntoElement> {
    let notice = cx
        .try_global::<CopyNotifications>()?
        .0
        .get(&window.window_handle().window_id())?;
    let (label, success, start) = (notice.label, notice.success, notice.start);
    let progress = copy_progress(start, window, cx);
    let (icon, color) = if success {
        (IconName::CircleCheck, cx.theme().success)
    } else {
        (IconName::CircleX, cx.theme().danger)
    };
    Some(
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(12. + progress * 12.))
            .flex()
            .justify_center()
            .opacity(progress)
            .child(
                Toast::new("copy-notification")
                    .transition_status(if progress < 1. {
                        ToastTransitionStatus::Starting
                    } else {
                        ToastTransitionStatus::Present
                    })
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .px(px(16.))
                    .py(px(10.))
                    .rounded(px(14.))
                    .border_1()
                    .border_color(cx.theme().border)
                    .bg(cx.theme().popover)
                    .shadow_md()
                    .text_size(px(13.))
                    .text_color(color)
                    .child(Icon::new(icon).size(px(16.)).text_color(color))
                    .child(label),
            ),
    )
}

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
