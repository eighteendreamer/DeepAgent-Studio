use super::view::AppearancePage;
use crate::{
    feedback,
    plugins::settings::{controls as ui, copy},
    theme::options::{DiffMarkers, Motion},
};
use arc_controls::{Segment, SegmentedControl};
use arc_gpui::ui::Switch;
use gpui_kit::{
    base::Disableable,
    component::{input::NumberInput, ActiveTheme},
    prelude::*,
    *,
};
impl AppearancePage {
    pub(super) fn extras(&self, cx: &mut Context<Self>) -> Div {
        let value = self.value(cx);
        let p = &value.preferences;
        let disabled = self.disabled(cx);
        let motion = SegmentedControl::new("appearance-motion")
            .value(match p.reduce_motion {
                Motion::System => "system",
                Motion::On => "on",
                Motion::Off => "off",
            })
            .options([
                Segment::new("system", "系统"),
                Segment::new("on", "开启"),
                Segment::new("off", "关闭"),
            ])
            .on_value_change(cx.listener(|p, value: &SharedString, w, cx| {
                p.change(w, cx, |s, _| {
                    s.preferences.reduce_motion = match value.as_ref() {
                        "on" => Motion::On,
                        "off" => Motion::Off,
                        _ => Motion::System,
                    };
                    Ok(())
                })
            }));
        let diff = SegmentedControl::new("appearance-diff")
            .value(match p.diff_markers {
                DiffMarkers::Color => "color",
                DiffMarkers::Symbols => "symbols",
            })
            .options([
                Segment::new("color", "颜色"),
                Segment::new("symbols", "+/-"),
            ])
            .on_value_change(cx.listener(|p, value: &SharedString, w, cx| {
                p.change(w, cx, |s, _| {
                    s.preferences.diff_markers = if value.as_ref() == "symbols" {
                        DiffMarkers::Symbols
                    } else {
                        DiffMarkers::Color
                    };
                    Ok(())
                })
            }));
        let mut card = ui::card(cx)
            .child(
                ui::row(
                    copy::text("settings.appearance.usePointerCursor"),
                    "",
                    Switch::new("appearance-pointer")
                        .accessibility_label("使用指针光标")
                        .checked(p.pointer_cursor)
                        .disabled(disabled)
                        .on_checked_change(cx.listener(|p, on, w, cx| {
                            p.change(w, cx, |s, _| {
                                s.preferences.pointer_cursor = *on;
                                Ok(())
                            })
                        })),
                    cx,
                )
                .py_3(),
            )
            .child(
                ui::row(
                    copy::text("settings.appearance.reduceMotion"),
                    "",
                    motion,
                    cx,
                )
                .py_3(),
            );
        for (index, (id, label)) in [
            ("appearance-ui-size", "UI 字号"),
            ("appearance-code-size", "代码字体大小"),
        ]
        .into_iter()
        .enumerate()
        {
            card = card.child(
                ui::row(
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
                )
                .py_3(),
            );
        }
        card.child(
            ui::row(copy::text("settings.appearance.diffMarkers"), "", diff, cx)
                .py_3()
                .border_b_0(),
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
