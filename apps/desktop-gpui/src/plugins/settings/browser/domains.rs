use super::{super::copy, layout::card, view::BrowserPage};
use arc_controls::{Button, ButtonVariant};
use gpui_kit::{
    base::StyledExt as _,
    component::{input::Input, ActiveTheme},
    prelude::*,
    *,
};

impl BrowserPage {
    pub(super) fn domains(&self, blocked: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let values = self.value.as_ref().map(|v| {
            if blocked {
                &v.blocked_domains
            } else {
                &v.allowed_domains
            }
        });
        let input = if blocked {
            &self.blocked
        } else {
            &self.allowed
        };
        let id = if blocked {
            "browser-blocked"
        } else {
            "browser-allowed"
        };
        let title = copy::text(if blocked {
            "settings.browser.blockedDomains"
        } else {
            "settings.browser.allowedDomains"
        });
        let disabled = self.busy || self.value.is_none();
        let mut body = card(cx)
            .id(id)
            .test_support()
            .p_4()
            .child(div().text_sm().font_medium().child(title.clone()))
            .child(
                div()
                    .mt_1()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(copy::text(if blocked {
                        "settings.browser.blockedDesc"
                    } else {
                        "settings.browser.allowedDesc"
                    })),
            )
            .child(
                div()
                    .mt_3()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(input)
                                .id(if blocked {
                                    "browser-blocked-input"
                                } else {
                                    "browser-allowed-input"
                                })
                                .accessibility_id(if blocked {
                                    "browser-blocked-input"
                                } else {
                                    "browser-allowed-input"
                                })
                                .aria_label(title)
                                .focus_bordered(false)
                                .disabled(disabled),
                        ),
                    )
                    .child(
                        Button::new(if blocked {
                            "browser-blocked-add"
                        } else {
                            "browser-allowed-add"
                        })
                        .variant(ButtonVariant::Secondary)
                        .label(copy::text("settings.browser.add"))
                        .disabled(disabled || input.read(cx).value().trim().is_empty())
                        .on_click(cx.listener(move |p, _, w, cx| p.add(blocked, w, cx))),
                    ),
            );
        if let Some(values) = values.filter(|v| !v.is_empty()) {
            let mut list = div().mt_3().flex().flex_col();
            for (i, domain) in values.iter().enumerate() {
                let removed = domain.clone();
                list = list.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .py(px(6.))
                        .when(i > 0, |d| d.border_t_1().border_color(cx.theme().border))
                        .child(div().min_w_0().flex_1().text_sm().child(domain.clone()))
                        .child(
                            Button::new((
                                if blocked {
                                    "browser-blocked-remove"
                                } else {
                                    "browser-allowed-remove"
                                },
                                i,
                            ))
                            .variant(ButtonVariant::Ghost)
                            .label(copy::text("settings.browser.remove"))
                            .accessibility_label(format!("移除 {domain}"))
                            .disabled(disabled)
                            .on_click(cx.listener(
                                move |p, _, w, cx| {
                                    if let Some(mut value) = p.value.clone() {
                                        let domains = if blocked {
                                            &mut value.blocked_domains
                                        } else {
                                            &mut value.allowed_domains
                                        };
                                        domains.retain(|v| v != &removed);
                                        p.save(value, None, w, cx);
                                    }
                                },
                            )),
                        ),
                );
            }
            body = body.child(list);
        }
        body
    }
}
