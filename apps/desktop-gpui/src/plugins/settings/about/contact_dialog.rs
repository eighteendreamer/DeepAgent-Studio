use gpui_kit::{
    component::{dialog::DialogEntrance, ActiveTheme, WindowExt},
    prelude::*,
    *,
};

use super::{
    contact_field::ContactField,
    model::{AboutCopy, Developer},
};

pub fn open(copy: AboutCopy, developer: Developer, window: &mut Window, cx: &mut App) {
    // Create retained state outside the idempotent dialog render builder.
    let fields = ["email", "phone", "qq", "wechat"].map(|field| {
        cx.new(|_| {
            ContactField::new(
                format!("contact-copy-{field}").into(),
                copy.text(&format!("contactDialog.{field}")),
                copy.developer(developer, &format!("contact.{field}")),
                copy.text("contactDialog.clickToCopy"),
                copy.text("contactDialog.copied"),
            )
        })
    });
    window.open_dialog(cx, move |dialog, _, cx| {
        crate::theme::dialog(dialog, cx)
            .centered()
            .width(px(620.))
            .px_6()
            .py_5()
            .rounded(px(16.))
            .entrance(DialogEntrance::FadeSlide)
            .title(copy.text("contactDialog.title"))
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(copy.developer(developer, "name")),
            )
            .child(
                div()
                    .mt_6()
                    .mb_1()
                    .flex()
                    .flex_col()
                    .gap_5()
                    .children(fields.iter().cloned()),
            )
    });
}
