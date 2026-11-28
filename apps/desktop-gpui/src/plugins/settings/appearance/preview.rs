use super::view::AppearancePage;
use crate::theme;
use gpui_kit::{component::ActiveTheme, prelude::*, *};
impl AppearancePage {
    pub(super) fn code_preview(&self, cx: &App) -> Div {
        let value = self.value(cx);
        let p = value.palette(value.variant(theme::system_dark(cx)));
        let accent = theme::color(&p.accent);
        let mut selection = accent;
        selection.a = 0.10;
        let mut lines = div()
            .py_2()
            .flex()
            .flex_col()
            .text_size(cx.theme().mono_font_size)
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
                    .min_h(px(18.))
                    .child(
                        div()
                            .w(px(32.))
                            .flex_shrink_0()
                            .pr_2()
                            .text_right()
                            .text_color(cx.theme().muted_foreground)
                            .child((i + 1).to_string()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .pl_3()
                            .when((1..=3).contains(&i), |d| {
                                d.bg(selection)
                                    .border_l_2()
                                    .border_color(accent)
                                    .text_color(accent)
                            })
                            .when(i == 0, |d| d.text_color(theme::color(&p.foreground)))
                            .child(line),
                    ),
            );
        }
        div().px_4().pb_4().child(
            div()
                .id("appearance-code-preview")
                .test_support()
                .border_1()
                .border_color(cx.theme().border)
                .rounded_lg()
                .overflow_hidden()
                .child(lines),
        )
    }
}
