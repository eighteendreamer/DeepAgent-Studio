use super::view::AppearancePage;
use crate::theme;
use gpui_kit::{
    base::Disableable,
    component::{
        button::{Button, ButtonVariants},
        ActiveTheme,
    },
    prelude::*,
    *,
};
impl AppearancePage {
    pub(super) fn code_preview(&self, cx: &App) -> Div {
        let value = self.value(cx);
        let p = value.palette(value.variant(theme::system_dark(cx)));
        let mut lines = div()
            .p_3()
            .flex()
            .flex_col()
            .gap_1()
            .text_xs()
            .font_family(cx.theme().mono_font_family.clone())
            .bg(theme::code_surface(cx))
            .text_color(theme::color(&p.foreground));
        for (i, line) in [
            "const themePreview: ThemeConfig = {".into(),
            "  surface: \"sidebar\",".into(),
            format!("  accent: \"{}\",", p.accent),
            format!("  contrast: {},", p.contrast),
            "};".into(),
        ]
        .into_iter()
        .enumerate()
        {
            lines = lines.child(
                div()
                    .flex()
                    .gap_3()
                    .child(
                        div()
                            .w(px(18.))
                            .text_color(cx.theme().muted_foreground)
                            .child((i + 1).to_string()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .when((1..=3).contains(&i), |d| {
                                d.border_l_2()
                                    .border_color(theme::color(&p.accent))
                                    .text_color(theme::color(&p.accent))
                            })
                            .child(line),
                    ),
            );
        }
        div().p_4().child(
            div()
                .border_1()
                .border_color(cx.theme().border)
                .rounded_lg()
                .overflow_hidden()
                .child(lines)
                .child(
                    div()
                        .p_1()
                        .flex()
                        .justify_between()
                        .bg(cx.theme().secondary)
                        .child(
                            Button::new("appearance-preview-prev")
                                .ghost()
                                .label("‹")
                                .disabled(true)
                                .tooltip("原版此处暂无切换动作"),
                        )
                        .child("● ●")
                        .child(
                            Button::new("appearance-preview-next")
                                .ghost()
                                .label("›")
                                .disabled(true)
                                .tooltip("原版此处暂无切换动作"),
                        ),
                ),
        )
    }
}
