use crate::backend;
use deepagent_app_core::settings::BrowserSettings;
use gpui_kit::{
    component::input::{InputEvent, InputState},
    *,
};

pub struct BrowserPage {
    pub(super) value: Option<BrowserSettings>,
    pub(super) blocked: Entity<InputState>,
    pub(super) allowed: Entity<InputState>,
    pub(super) busy: bool,
    pub(super) error: Option<String>,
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
        for (blocked, input) in [(true, &page.blocked), (false, &page.allowed)] {
            cx.subscribe_in(input, window, move |p, _, event, w, cx| match event {
                InputEvent::PressEnter { .. } => p.add(blocked, w, cx),
                InputEvent::Change => cx.notify(),
                _ => {}
            })
            .detach();
        }
        page.load(window, cx);
        page
    }
    pub(super) fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.error = None;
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
        cx.notify();
    }
    pub(super) fn save(
        &mut self,
        value: BrowserSettings,
        clear: Option<bool>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        self.error = None;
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
                        page.error = Some(error);
                    }
                }
            },
        );
        cx.notify();
    }
    pub(super) fn add(&mut self, blocked: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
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
}
