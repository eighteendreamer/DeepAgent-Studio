use super::view::AppearancePage;
use crate::{
    feedback,
    plugins::settings::{controls as ui, copy},
    theme::{
        self,
        options::{DiffMarkers, Motion},
    },
};
use gpui_kit::{
    base::Disableable,
    component::{
        button::{Button, ButtonVariants},
        input::NumberInput,
        switch::Switch,
        ActiveTheme, Selectable,
    },
    prelude::*,
    *,
};
impl AppearancePage {
    pub(super) fn extras(&self, cx: &mut Context<Self>) -> Div {
        let value = self.value(cx);
        let p = &value.preferences;
        let disabled = self.disabled(cx);
        let mut motion = div().flex().gap_1().p_1().rounded_lg().bg(cx.theme().muted);
        for (id, label, option) in [
            ("system", "系统", Motion::System),
            ("on", "开启", Motion::On),
            ("off", "关闭", Motion::Off),
        ] {
            motion = motion.child(
                Button::new(format!("appearance-motion-{id}"))
                    .ghost()
                    .label(label)
                    .selected(p.reduce_motion == option)
                    .disabled(disabled)
                    .cursor(theme::options::pointer_cursor(cx))
                    .when(p.reduce_motion == option, |b| {
                        b.bg(theme::card(cx)).shadow_sm()
                    })
                    .on_click(cx.listener(move |p, _, w, cx| {
                        p.change(w, cx, |s, _| {
                            s.preferences.reduce_motion = option;
                            Ok(())
                        })
                    })),
            );
        }
        let mut diff = div().flex().gap_1().p_1().rounded_lg().bg(cx.theme().muted);
        for (id, label, option) in [
            ("color", "颜色", DiffMarkers::Color),
            ("symbols", "+/-", DiffMarkers::Symbols),
        ] {
            diff = diff.child(
                Button::new(format!("appearance-diff-{id}"))
                    .ghost()
                    .label(label)
                    .selected(p.diff_markers == option)
                    .disabled(disabled)
                    .cursor(theme::options::pointer_cursor(cx))
                    .when(p.diff_markers == option, |b| {
                        b.bg(theme::card(cx)).shadow_sm()
                    })
                    .on_click(cx.listener(move |p, _, w, cx| {
                        p.change(w, cx, |s, _| {
                            s.preferences.diff_markers = option;
                            Ok(())
                        })
                    })),
            );
        }
        let mut card = ui::card(cx)
            .child(ui::row(
                copy::text("settings.appearance.usePointerCursor"),
                "",
                Switch::new("appearance-pointer")
                    .checked(p.pointer_cursor)
                    .disabled(disabled)
                    .cursor(theme::options::pointer_cursor(cx))
                    .on_click(cx.listener(|p, on, w, cx| {
                        p.change(w, cx, |s, _| {
                            s.preferences.pointer_cursor = *on;
                            Ok(())
                        })
                    })),
                cx,
            ))
            .child(ui::row(
                copy::text("settings.appearance.reduceMotion"),
                "",
                motion,
                cx,
            ));
        for (index, (id, label)) in [
            ("appearance-ui-size", "UI 字号"),
            ("appearance-code-size", "代码字体大小"),
        ]
        .into_iter()
        .enumerate()
        {
            card = card.child(ui::row(
                label,
                "",
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div().id(id).test_support().w(px(64.)).child(
                            NumberInput::new(&self.font_sizes[index])
                                .stepper(false)
                                .disabled(disabled)
                                .accessibility_label(label),
                        ),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child("px"),
                    ),
                cx,
            ));
        }
        card.child(
            ui::row(copy::text("settings.appearance.diffMarkers"), "", diff, cx).border_b_0(),
        )
    }
    pub(super) fn save_font_size(&self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        let input = self.font_sizes[index].clone();
        let text = input.read(cx).value();
        let value = self.value(cx);
        let old = if index == 0 {
            value.preferences.ui_font_size
        } else {
            value.preferences.code_font_size
        };
        match text.trim().parse::<u8>() {
            Ok(size) if (10..=24).contains(&size) => {
                if size != old {
                    self.change(w, cx, |s, _| {
                        if index == 0 {
                            s.preferences.ui_font_size = size;
                        } else {
                            s.preferences.code_font_size = size;
                        }
                        Ok(())
                    });
                }
            }
            _ => {
                input.update(cx, |s, cx| s.set_value(old.to_string(), w, cx));
                feedback::error("字号必须在 10–24 px 之间", w, cx);
            }
        }
    }
}
