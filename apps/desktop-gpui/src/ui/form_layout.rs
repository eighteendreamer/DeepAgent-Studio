//! Shared field presentation; no page state or business behavior.
use gpui_kit::{component::ActiveTheme, prelude::*, *};
pub fn card(cx: &App) -> Div {
    div()
        .w_full()
        .bg(crate::theme::card(cx))
        .rounded_xl()
        .border_1()
        .border_color(cx.theme().border)
        .flex()
        .flex_col()
        .overflow_hidden()
}

pub fn row(
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    control: impl IntoElement,
    cx: &App,
) -> Div {
    let description = description.into();
    div()
        .p_4()
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .border_b_1()
        .border_color(cx.theme().border)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .child(title.into()),
                )
                .when(!description.is_empty(), |d| {
                    d.child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(description),
                    )
                }),
        )
        .child(control)
}
