use super::view::AppearancePage;
use crate::{
    plugins::settings::{controls as ui, copy},
    theme::{
        self,
        model::{Mode, Variant},
    },
};
use gpui_kit::{
    assets::IconName,
    base::Disableable,
    component::{
        button::{Button, ButtonVariants},
        color_picker::ColorPicker,
        menu::{DropdownMenu, PopupMenuItem},
        slider::Slider,
        switch::Switch,
        ActiveTheme, Icon, Selectable,
    },
    prelude::*,
    *,
};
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
        let modes = self.modes(cx);
        let actions = self.preset_controls(cx);
        let ratio = theme::model::contrast(&p.foreground, &p.background);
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
                .child(actions),
        );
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
        for (i, (id, label)) in [
            ("appearance-accent", "强调色"),
            ("appearance-background", "背景"),
            ("appearance-foreground", "前景"),
        ]
        .into_iter()
        .enumerate()
        {
            card = card.child(ui::row(
                label,
                "",
                div().id(id).test_support().child(
                    ColorPicker::new(&self.colors[i])
                        .label([&p.accent, &p.background, &p.foreground][i].clone())
                        .p_2()
                        .border_1()
                        .border_color(cx.theme().border)
                        .rounded_lg()
                        .cursor(theme::options::pointer_cursor(cx))
                        .accessibility_label(label),
                ),
                cx,
            ));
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
            let current = current.clone();
            let owner = cx.entity().downgrade();
            let label = options
                .iter()
                .find(|(id, _)| *id == current)
                .map(|(_, name)| *name)
                .unwrap_or("系统");
            let menu = Button::new(id)
                .outline()
                .w(px(200.))
                .label(label)
                .child(Icon::new(IconName::ChevronDown).size(px(14.)))
                .bg(cx.theme().muted)
                .rounded_lg()
                .cursor(theme::options::pointer_cursor(cx))
                .disabled(disabled)
                .dropdown_menu(move |mut menu, _, _| {
                    for (font, name) in options {
                        let owner = owner.clone();
                        menu = menu.item(
                            PopupMenuItem::new(*name)
                                .checked(*font == current)
                                .on_click(move |_, w, cx| {
                                    let _ = owner.update(cx, |p, cx| {
                                        p.change(w, cx, |s, v| {
                                            s.set_font(v, code, (*font).into());
                                            Ok(())
                                        })
                                    });
                                }),
                        );
                    }
                    menu
                });
            card = card.child(ui::row(title, "", menu, cx));
        }
        let translucent = p
            .opaque_windows
            .map(|v| !v)
            .unwrap_or(value.preferences.translucent_sidebar);
        card = card
            .child(ui::row(
                "半透明侧边栏",
                "",
                Switch::new("appearance-translucent")
                    .checked(translucent)
                    .disabled(disabled)
                    .cursor(theme::options::pointer_cursor(cx))
                    .on_click(cx.listener(|p, on: &bool, w, cx| {
                        p.change(w, cx, |s, v| {
                            s.set_translucent(v, *on);
                            Ok(())
                        })
                    })),
                cx,
            ))
            .child(
                ui::row(
                    "对比度",
                    "",
                    div()
                        .w(px(180.))
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(
                            div()
                                .id("appearance-contrast")
                                .test_support()
                                .flex_1()
                                .child(
                                    Slider::new(&self.contrast)
                                        .horizontal()
                                        .disabled(disabled)
                                        .accessibility_label("对比度"),
                                ),
                        )
                        .child(format!("{:.0}", p.contrast)),
                    cx,
                )
                .border_b_0(),
            );
        ui::card(cx)
            .child(ui::row(copy::text("settings.appearance.theme"), "", modes, cx).border_b_0())
            .child(self.code_preview(cx))
            .child(
                div()
                    .p_4()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .child(card),
            )
    }
    fn modes(&self, cx: &mut Context<Self>) -> Div {
        let value = self.value(cx);
        let disabled = self.disabled(cx);
        let mut modes = div().flex().gap_1().p_1().rounded_lg().bg(cx.theme().muted);
        for (id, label, mode) in [
            ("appearance-light", "浅色", Mode::Light),
            ("appearance-dark", "深色", Mode::Dark),
            ("appearance-system", "系统", Mode::System),
        ] {
            modes = modes.child(
                Button::new(id)
                    .ghost()
                    .label(label)
                    .selected(value.mode == mode)
                    .cursor(theme::options::pointer_cursor(cx))
                    .when(value.mode == mode, |b| b.bg(theme::card(cx)).shadow_sm())
                    .disabled(disabled)
                    .on_click(cx.listener(move |p, _, w, cx| {
                        p.change(w, cx, |s, _| {
                            s.mode = mode;
                            Ok(())
                        })
                    })),
            );
        }
        modes
    }
}
