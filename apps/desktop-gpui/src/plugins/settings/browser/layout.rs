use super::{super::copy, view::BrowserPage};
use arc_controls::{Button, ButtonVariant, Select, SelectOption};
use gpui_kit::{
    base::StyledExt as _,
    component::{switch::Switch, ActiveTheme, Disableable, FocusableExt},
    prelude::*,
    *,
};

pub(super) fn card(cx: &App) -> Div {
    div()
        .w_full()
        .flex()
        .flex_col()
        .rounded_xl()
        .border_1()
        .border_color(cx.theme().border)
        .bg(crate::theme::card(cx))
        .overflow_hidden()
}
fn row(label: SharedString, control: impl IntoElement, divider: bool, cx: &App) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_3()
        .px_4()
        .py_3()
        .when(divider, |d| d.border_b_1().border_color(cx.theme().border))
        .child(div().text_sm().font_medium().child(label))
        .child(control)
}
impl BrowserPage {
    fn settings(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let value = self.value.clone().unwrap_or_default();
        let disabled = self.busy || self.value.is_none();
        card(cx)
            .id("browser-options")
            .test_support()
            .child(row(
                copy::text("settings.browser.enabled"),
                Switch::new("browser-enabled")
                    .color(cx.theme().foreground)
                    .focus_ring(false)
                    .checked(value.enabled)
                    .disabled(disabled)
                    .accessibility_label(copy::text("settings.browser.enabled"))
                    .on_change(cx.listener(|p, on: &bool, w, cx| {
                        if let Some(mut value) = p.value.clone() {
                            value.enabled = *on;
                            p.save(value, None, w, cx);
                        }
                    })),
                true,
                cx,
            ))
            .child(row(
                copy::text("settings.browser.screenshots"),
                Switch::new("browser-screenshots")
                    .color(cx.theme().foreground)
                    .focus_ring(false)
                    .checked(value.screenshots_enabled)
                    .disabled(disabled)
                    .accessibility_label(copy::text("settings.browser.screenshots"))
                    .on_change(cx.listener(|p, on: &bool, w, cx| {
                        if let Some(mut value) = p.value.clone() {
                            value.screenshots_enabled = *on;
                            p.save(value, None, w, cx);
                        }
                    })),
                true,
                cx,
            ))
            .child(row(
                copy::text("settings.browser.approval"),
                Select::new("browser-approval", copy::text("settings.browser.approval"))
                    .hide_label(true)
                    .width(px(192.))
                    .disabled(disabled)
                    .value(if value.require_approval {
                        "ask"
                    } else {
                        "inherit"
                    })
                    .options([
                        SelectOption::new("inherit", copy::text("settings.browser.inherit")),
                        SelectOption::new("ask", copy::text("settings.browser.alwaysAsk")),
                    ])
                    .on_value_change(cx.listener(|p, selected: &SharedString, w, cx| {
                        if let Some(mut value) = p.value.clone() {
                            value.require_approval = selected == "ask";
                            p.save(value, None, w, cx);
                        }
                    })),
                false,
                cx,
            ))
    }
}
impl Render for BrowserPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("browser-page")
            .test_support()
            .size_full()
            .overflow_y_scroll()
            .bg(crate::theme::workspace(cx))
            .text_color(cx.theme().foreground)
            .p_8()
            .child(
                div()
                    .id("browser-content")
                    .test_support()
                    .w_full()
                    .max_w(px(700.))
                    .mx_auto()
                    .flex()
                    .flex_col()
                    .gap(px(20.))
                    .pb(px(80.))
                    .child(
                        div()
                            .text_2xl()
                            .font_semibold()
                            .child(copy::text("settings.browser.title")),
                    )
                    .when_some(self.error.clone(), |d, e| {
                        d.child(
                            div()
                                .id("browser-error")
                                .test_support()
                                .text_sm()
                                .text_color(cx.theme().danger)
                                .child(e)
                                .when(self.value.is_none(), |d| {
                                    d.child(
                                        Button::new("browser-load-retry")
                                            .variant(ButtonVariant::Ghost)
                                            .label("重试")
                                            .disabled(self.busy)
                                            .on_click(cx.listener(|p, _, w, cx| p.load(w, cx))),
                                    )
                                }),
                        )
                    })
                    .when(self.value.is_none() && self.error.is_none(), |d| {
                        d.child(div().text_sm().child("加载中…"))
                    })
                    .when(self.value.is_some(), |d| {
                        d.child(self.settings(cx))
                            .child(self.domains(true, cx))
                            .child(self.domains(false, cx))
                    }),
            )
    }
}
