use super::view::AppearancePage;
use crate::{
    plugins::settings::{controls as ui, copy},
    theme::{
        self,
        model::{Mode, Variant},
    },
};
use arc_controls::{ColorPicker, Segment, SegmentedControl, Select, SelectOption};
use arc_gpui::ui::Switch;
use gpui_kit::{component::ActiveTheme, prelude::*, *};

impl AppearancePage {
    pub(super) fn theme_section(&self, cx: &mut Context<Self>) -> Div {
        let value = self.value(cx);
        let v = value.variant(theme::system_dark(cx));
        let p = value.palette(v);
        let disabled = self.disabled(cx);
        let title = if v == Variant::Dark {
            "深色主题"
        } else {
            "浅色主题"
        };
        let mut card = ui::card(cx).child(
            div()
                .p_3()
                .bg(cx.theme().muted)
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap_2()
                .child(div().font_weight(FontWeight::MEDIUM).child(title))
                .child(self.preset_controls(cx)),
        );
        let ratio = theme::model::contrast(&p.foreground, &p.background);
        if ratio < 4.5 {
            card = card.child(
                div()
                    .p_3()
                    .text_sm()
                    .text_color(cx.theme().warning)
                    .child(format!(
                    "前景与背景对比度过低（{ratio:.2}:1，建议至少 4.5:1），可能导致文字不可读。"
                )),
            );
        }
        for (i, (id, label, color)) in [
            ("appearance-accent", "强调色", &p.accent),
            ("appearance-background", "背景", &p.background),
            ("appearance-foreground", "前景", &p.foreground),
        ]
        .into_iter()
        .enumerate()
        {
            card = card.child(
                ui::row(
                    label,
                    "",
                    ColorPicker::new(id)
                        .label(label)
                        .value(color.clone())
                        .background(p.background.clone())
                        .disabled(!self.theme.read(cx).loaded || self.uploading)
                        .on_value_change(cx.listener(move |p, color: &SharedString, w, cx| {
                            p.change(w, cx, |value, v| {
                                let hex = super::arc_controls::opaque_color(
                                    color,
                                    &value.palette(v).background,
                                )?;
                                value.edit(v, |p| match i {
                                    0 => {
                                        p.accent = hex.clone();
                                        p.accent_hover = hex;
                                    }
                                    1 => p.background = hex,
                                    _ => p.foreground = hex,
                                });
                                Ok(())
                            });
                        })),
                    cx,
                )
                .py_3()
                .flex_wrap(),
            );
        }
        for (id, title, code) in [
            ("appearance-ui-font", "UI 字体", false),
            ("appearance-code-font", "代码字体", true),
        ] {
            let options = if code {
                theme::fonts::CODE
            } else {
                theme::fonts::UI
            };
            let current = if code {
                p.code_font.as_ref().unwrap_or(&value.preferences.code_font)
            } else {
                p.ui_font.as_ref().unwrap_or(&value.preferences.ui_font)
            };
            card = card.child(
                ui::row(
                    title,
                    "",
                    Select::new(id, title)
                        .hide_label(true)
                        .value(current.clone())
                        .width(px(200.))
                        .options(
                            options
                                .iter()
                                .map(|(id, label)| SelectOption::new(*id, *label)),
                        )
                        .disabled(disabled)
                        .on_value_change(cx.listener(move |p, font: &SharedString, w, cx| {
                            p.change(w, cx, |s, v| {
                                s.set_font(v, code, font.to_string());
                                Ok(())
                            });
                        })),
                    cx,
                )
                .py_3(),
            );
        }
        let translucent = p
            .opaque_windows
            .map(|v| !v)
            .unwrap_or(value.preferences.translucent_sidebar);
        card = card
            .child(
                ui::row(
                    "半透明侧边栏",
                    "",
                    Switch::new("appearance-translucent")
                        .accessibility_label("半透明侧边栏")
                        .checked(translucent)
                        .disabled(disabled)
                        .on_checked_change(cx.listener(|p, on: &bool, w, cx| {
                            p.change(w, cx, |s, v| {
                                s.set_translucent(v, *on);
                                Ok(())
                            })
                        })),
                    cx,
                )
                .py_3(),
            )
            .child(
                div()
                    .p_4()
                    .child(self.arc_slider("appearance-contrast", "对比度", true, cx)),
            );
        ui::card(cx)
            .child(
                ui::row(
                    copy::text("settings.appearance.theme"),
                    "",
                    self.modes(cx),
                    cx,
                )
                .border_b_0(),
            )
            .child(self.code_preview(cx))
            .child(
                div()
                    .p_4()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .child(card),
            )
    }
    fn modes(&self, cx: &mut Context<Self>) -> SegmentedControl {
        let value = self.value(cx);
        let key = match value.mode {
            Mode::Light => "light",
            Mode::Dark => "dark",
            Mode::System => "system",
        };
        SegmentedControl::new("appearance-mode")
            .value(key)
            .options([
                Segment::new("light", "浅色"),
                Segment::new("dark", "深色"),
                Segment::new("system", "系统"),
            ])
            .on_value_change(cx.listener(|p, key: &SharedString, w, cx| {
                if !p.disabled(cx) {
                    p.change(w, cx, |s, _| {
                        s.mode = match key.as_ref() {
                            "dark" => Mode::Dark,
                            "light" => Mode::Light,
                            _ => Mode::System,
                        };
                        Ok(())
                    });
                }
            }))
    }
}
