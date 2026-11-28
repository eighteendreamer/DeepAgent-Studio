#[cfg(test)]
mod arc_panel_tests;
pub mod sidebar_layout;
pub mod workspace_directory;

use gpui_kit::{
    assets::IconName,
    base::{Disableable as _, StyledExt as _},
    component::{
        button::{Button, ButtonVariants},
        ActiveTheme, Icon,
    },
    prelude::*,
    *,
};

/// Shared presentation primitives only; each page owns its controls and state.
pub fn page(
    id: &'static str,
    title: &'static str,
    description: &'static str,
    cx: &App,
) -> impl IntoElement + ParentElement {
    div()
        .id(id)
        .test_support()
        .size_full()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .p_8()
        .gap_6()
        .bg(crate::theme::workspace(cx))
        .child(
            div()
                .text_2xl()
                .font_semibold()
                .bg(crate::theme::surface(cx))
                .child(title),
        )
        .child(
            div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child(description),
        )
}

pub fn pending(icon: IconName, message: &'static str, cx: &App) -> Div {
    div()
        .flex_1()
        .min_h(px(180.))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_4()
        .text_color(cx.theme().muted_foreground)
        .child(Icon::new(icon).size(px(36.)))
        .child(div().text_sm().text_center().child(message))
}

pub fn unavailable(id: &'static str, label: &'static str, icon: IconName) -> Button {
    Button::new(id)
        .ghost()
        .icon(icon)
        .label(label)
        .disabled(true)
        .tooltip("此功能尚未迁移，请使用原桌面端")
}

/// Plain Dialog has no implicit buttons in Kit 0.11; use its typed actions.
pub fn confirmation_footer() -> Div {
    use gpui_kit::component::{
        button::{Button, ButtonVariants},
        dialog::{Cancel, Confirm},
    };
    div()
        .flex()
        .justify_end()
        .gap_2()
        .child(
            Button::new("confirmation-cancel")
                .outline()
                .label("取消")
                .on_click(|_, w, cx| w.dispatch_action(Box::new(Cancel), cx)),
        )
        .child(
            Button::new("confirmation-confirm")
                .primary()
                .label("确认")
                .on_click(|_, w, cx| w.dispatch_action(Box::new(Confirm { secondary: false }), cx)),
        )
}
