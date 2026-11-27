use super::super::{controls as ui, copy};
use crate::backend;
use deepagent_app_core::settings::BrowserSettings;
use gpui_kit::component::Selectable;
use gpui_kit::{
    base::Disableable,
    component::{
        button::{Button, ButtonVariants},
        input::{Input, InputState},
        switch::Switch,
        ActiveTheme,
    },
    prelude::*,
    *,
};

pub struct BrowserPage {
    value: Option<BrowserSettings>,
    blocked: Entity<InputState>,
    allowed: Entity<InputState>,
    busy: bool,
    error: Option<String>,
}
impl BrowserPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut page = Self {
            value: None,
            blocked: cx.new(|cx| InputState::new(window, cx).placeholder("example.com")),
            allowed: cx.new(|cx| InputState::new(window, cx).placeholder("example.com")),
            busy: false,
            error: None,
        };
        cx.observe(&page.blocked, |_, _, cx| cx.notify()).detach();
        cx.observe(&page.allowed, |_, _, cx| cx.notify()).detach();
        page.load(window, cx);
        page
    }
    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.busy = true;
        backend::run(
            window,
            cx,
            |s| s.settings.browser_settings().map_err(|e| e.to_string()),
            |page, result, _, _| {
                page.busy = false;
                match result {
                    Ok(value) => {
                        page.value = Some(value);
                        page.error = None;
                    }
                    Err(error) => page.error = Some(error),
                }
            },
        );
    }
    fn save(
        &mut self,
        value: BrowserSettings,
        clear: Option<bool>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        self.busy = true;
        backend::run(
            window,
            cx,
            move |s| {
                s.settings
                    .set_browser_settings(value)
                    .map_err(|e| e.to_string())
            },
            move |page, result, window, cx| {
                page.busy = false;
                match result {
                    Ok(value) => {
                        page.value = Some(value);
                        page.error = None;
                        if let Some(blocked) = clear {
                            let field = if blocked {
                                &page.blocked
                            } else {
                                &page.allowed
                            };
                            field.update(cx, |s, cx| s.set_value("", window, cx));
                        }
                    }
                    Err(error) => {
                        crate::feedback::error("保存浏览器设置失败", window, cx);
                        page.error = Some(error);
                    }
                }
            },
        );
        cx.notify();
    }
    fn add(&mut self, blocked: bool, window: &mut Window, cx: &mut Context<Self>) {
        let input = if blocked {
            &self.blocked
        } else {
            &self.allowed
        };
        let domain = input.read(cx).value().trim().to_owned();
        if domain.is_empty() {
            return;
        }
        if let Some(mut value) = self.value.clone() {
            if blocked {
                value.blocked_domains.push(domain);
            } else {
                value.allowed_domains.push(domain);
            }
            self.save(value, Some(blocked), window, cx);
        }
    }
    fn domains(&self, blocked: bool, cx: &mut Context<Self>) -> Div {
        let values = self
            .value
            .as_ref()
            .map(|v| {
                if blocked {
                    v.blocked_domains.clone()
                } else {
                    v.allowed_domains.clone()
                }
            })
            .unwrap_or_default();
        let input = if blocked {
            &self.blocked
        } else {
            &self.allowed
        };
        let busy = self.busy || self.value.is_none();
        ui::card(cx)
            .p_4()
            .gap_3()
            .child(copy::text(if blocked {
                "settings.browser.blockedDomains"
            } else {
                "settings.browser.allowedDomains"
            }))
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(copy::text(if blocked {
                        "settings.browser.blockedDesc"
                    } else {
                        "settings.browser.allowedDesc"
                    })),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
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
                            .disabled(busy),
                    )
                    .child(
                        Button::new(if blocked {
                            "browser-blocked-add"
                        } else {
                            "browser-allowed-add"
                        })
                        .label(copy::text("settings.browser.add"))
                        .disabled(busy || input.read(cx).value().trim().is_empty())
                        .on_click(cx.listener(move |p, _, w, cx| p.add(blocked, w, cx))),
                    ),
            )
            .children(values.into_iter().enumerate().map(|(i, domain)| {
                let removed = domain.clone();
                ui::row(
                    domain,
                    "",
                    Button::new((
                        if blocked {
                            "browser-blocked-remove"
                        } else {
                            "browser-allowed-remove"
                        },
                        i,
                    ))
                    .ghost()
                    .label(copy::text("settings.browser.remove"))
                    .disabled(busy)
                    .on_click(cx.listener(move |page, _, w, cx| {
                        if let Some(mut value) = page.value.clone() {
                            let domains = if blocked {
                                &mut value.blocked_domains
                            } else {
                                &mut value.allowed_domains
                            };
                            domains.retain(|v| v != &removed);
                            page.save(value, None, w, cx);
                        }
                    })),
                    cx,
                )
            }))
    }
}
impl Render for BrowserPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.busy || self.value.is_none();
        let mut content = ui::body().when_some(self.error.clone(), |d, e| {
            d.child(div().text_color(cx.theme().danger).child(e))
        });
        if let Some(value) = &self.value {
            let settings = ui::card(cx)
                .child(ui::row(
                    copy::text("settings.browser.enabled"),
                    "",
                    Switch::new("browser-enabled")
                        .checked(value.enabled)
                        .disabled(busy)
                        .accessibility_label("启用浏览器")
                        .on_click(cx.listener(|p, on, w, cx| {
                            if let Some(mut v) = p.value.clone() {
                                v.enabled = *on;
                                p.save(v, None, w, cx);
                            }
                        })),
                    cx,
                ))
                .child(ui::row(
                    copy::text("settings.browser.screenshots"),
                    "",
                    Switch::new("browser-screenshots")
                        .checked(value.screenshots_enabled)
                        .disabled(busy)
                        .accessibility_label("允许截图")
                        .on_click(cx.listener(|p, on, w, cx| {
                            if let Some(mut v) = p.value.clone() {
                                v.screenshots_enabled = *on;
                                p.save(v, None, w, cx);
                            }
                        })),
                    cx,
                ))
                .child(ui::row(
                    copy::text("settings.browser.approval"),
                    "",
                    div().flex().gap_2().children([false, true].map(|ask| {
                        Button::new(if ask {
                            "browser-ask"
                        } else {
                            "browser-inherit"
                        })
                        .ghost()
                        .selected(value.require_approval == ask)
                        .label(copy::text(if ask {
                            "settings.browser.alwaysAsk"
                        } else {
                            "settings.browser.inherit"
                        }))
                        .disabled(busy)
                        .on_click(cx.listener(move |p, _, w, cx| {
                            if let Some(mut v) = p.value.clone() {
                                v.require_approval = ask;
                                p.save(v, None, w, cx);
                            }
                        }))
                    })),
                    cx,
                ));
            content = content
                .child(settings)
                .child(self.domains(true, cx))
                .child(self.domains(false, cx));
        }
        content = content.child(
            Button::new("browser-reload")
                .ghost()
                .label("重新加载")
                .disabled(self.busy)
                .on_click(cx.listener(|p, _, w, cx| p.load(w, cx))),
        );
        ui::page("browser-page", copy::text("settings.browser.title"), cx).child(content)
    }
}
