use gpui_kit::{
    assets::IconName,
    component::{
        input::{Input, InputState},
        ActiveTheme, Icon, WindowExt,
    },
    prelude::*,
    *,
};
use std::cell::Cell;

/// A modal feature, not a page route. Query state belongs to this opening.
pub fn open(window: &mut Window, cx: &mut App) {
    let query = cx.new(|cx| InputState::new(window, cx).placeholder("搜索对话"));
    let initial_focus = Cell::new(true);
    window.open_dialog(cx, move |dialog, window, cx| {
        if initial_focus.replace(false) {
            query.focus_handle(cx).focus(window, cx);
        }
        crate::theme::dialog(dialog, cx)
            .centered()
            .width(px(640.))
            .rounded(px(16.))
            .title("搜索对话")
            .child(
                div()
                    .id("session-search-dialog")
                    .test_support()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(Icon::new(IconName::Search).size_4())
                            .child(
                                Input::new(&query)
                                    .accessibility_id("session-search-query")
                                    .aria_label("搜索对话"),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("近期对话"),
                    )
                    .child(
                        div()
                            .h(px(260.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .px_4()
                            .child(
                                div()
                                    .text_sm()
                                    .text_center()
                                    .text_color(cx.theme().muted_foreground)
                                    .child("会话搜索尚未接入，请使用原桌面端。"),
                            ),
                    ),
            )
            .footer(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("Esc 关闭"),
            )
    });
}
