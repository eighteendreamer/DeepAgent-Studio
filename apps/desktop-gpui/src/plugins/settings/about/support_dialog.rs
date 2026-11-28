use gpui_kit::{
    base::StyledExt as _,
    component::{dialog::DialogEntrance, ActiveTheme, WindowExt},
    prelude::*,
    *,
};

use super::model::{AboutCopy, Developer};

pub fn open(copy: AboutCopy, developer: Developer, window: &mut Window, cx: &mut App) {
    window.open_dialog(cx, move |dialog, window, cx| {
        let side = ((window.viewport_size().width - px(112.)) / 2.).min(px(228.));
        let codes = ["wechat", "alipay"].into_iter().map(|payment| {
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .child(
                    img(SharedString::from(developer.qr(payment)))
                        .object_fit(ObjectFit::Cover)
                        .rounded_md()
                        .size(side)
                        .id(SharedString::from(format!("support-{payment}")))
                        .test_support()
                        .aria_label(copy.text(&format!("supportDialog.{payment}"))),
                )
                .child(
                    div()
                        .text_xs()
                        .child(copy.text(&format!("supportDialog.{payment}"))),
                )
        });
        crate::theme::dialog(dialog, cx)
            .centered()
            .entrance(DialogEntrance::FadeSlide)
            .width(px(520.))
            .px_6()
            .py_5()
            .rounded(px(16.))
            .title(copy.text("supportDialog.title"))
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(copy.developer(developer, "name")),
            )
            .child(
                div()
                    .mt_5()
                    .text_center()
                    .text_sm()
                    .font_medium()
                    .child(copy.text("supportDialog.heading")),
            )
            .child(div().mt_4().flex().justify_center().gap_4().children(codes))
            .child(
                div()
                    .mt_4()
                    .mb_2()
                    .text_center()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(copy.text("supportDialog.pending")),
            )
    });
}
