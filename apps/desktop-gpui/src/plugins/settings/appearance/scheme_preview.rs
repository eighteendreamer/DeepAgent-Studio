//! Read-only scheme summary shared by save and import dialogs.
use crate::theme::{
    self,
    model::{Palette, Variant},
};
use gpui_kit::{component::ActiveTheme, prelude::*, *};

pub(super) fn summary(
    name: &str,
    variant: Variant,
    palette: &Palette,
    code: bool,
    cx: &App,
) -> Div {
    let colors = [&palette.background, &palette.foreground, &palette.accent];
    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap_3()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .child(name.to_string()),
                )
                .child(
                    div()
                        .flex_none()
                        .text_xs()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .bg(cx.theme().muted)
                        .child(if variant == Variant::Dark {
                            "深色"
                        } else {
                            "浅色"
                        }),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .children(colors.map(|color| {
                    div()
                        .size(px(24.))
                        .rounded_md()
                        .border_1()
                        .border_color(cx.theme().border)
                        .bg(theme::color(color))
                })),
        )
        .when(code, |d| {
            d.child(
                div()
                    .p_3()
                    .rounded_lg()
                    .border_1()
                    .border_color(cx.theme().border)
                    .bg(theme::color(&palette.background))
                    .text_color(theme::color(&palette.foreground))
                    .font_family(theme::fonts::family(
                        palette.code_font.as_deref().unwrap_or("system"),
                        true,
                    ))
                    .text_xs()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child("const themePreview = {")
                    .child(
                        div()
                            .text_color(theme::color(&palette.accent))
                            .child(format!("  accent: \"{}\",", palette.accent)),
                    )
                    .child(format!("  contrast: {},", palette.contrast))
                    .child("};"),
            )
        })
}
