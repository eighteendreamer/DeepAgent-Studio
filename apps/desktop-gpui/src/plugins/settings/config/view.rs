use super::{
    super::{controls as ui, copy},
    model::{self, Change, Snapshot},
};
use crate::backend;
use gpui_kit::{
    base::Disableable,
    component::{
        button::{Button, ButtonVariants},
        input::{InputEvent, InputState},
        ActiveTheme,
    },
    prelude::*,
    *,
};

pub struct ConfigPage {
    pub(super) value: Option<Snapshot>,
    pub(super) threshold: Entity<InputState>,
    pub(super) budget: Entity<InputState>,
    pub(super) url: Entity<InputState>,
    pub(super) key: Entity<InputState>,
    pub(super) busy: bool,
    pub(super) testing: Option<deepagent_app_core::WebSearchEngineId>,
    pub(super) run_id: Option<String>,
    pub(super) queued_test: Option<deepagent_app_core::WebSearchEngineId>,
    pub(super) engine_focus:
        std::collections::HashMap<deepagent_app_core::WebSearchEngineId, FocusHandle>,
    error: Option<String>,
}
impl ConfigPage {
    pub fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut p = Self {
            value: None,
            threshold: cx.new(|cx| InputState::new(w, cx)),
            budget: cx.new(|cx| InputState::new(w, cx)),
            url: cx.new(|cx| InputState::new(w, cx).placeholder("https://search.example.com")),
            key: cx.new(|cx| {
                InputState::new(w, cx)
                    .masked(true)
                    .placeholder("输入 API Key，留空保留已保存的密钥")
            }),
            busy: false,
            testing: None,
            run_id: None,
            queued_test: None,
            engine_focus: deepagent_app_core::WebSearchEngineId::ALL
                .into_iter()
                .map(|id| (id, cx.focus_handle()))
                .collect(),
            error: None,
        };
        for (index, input) in [&p.threshold, &p.budget, &p.url, &p.key]
            .into_iter()
            .enumerate()
        {
            cx.subscribe_in(input, w, move |p, _, e, w, cx| {
                if matches!(e, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                    p.save_input(index, w, cx);
                }
            })
            .detach();
        }
        p.load(w, cx);
        p
    }
    pub(super) fn accept(
        &mut self,
        r: backend::Result<Snapshot>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.busy = false;
        let success = r.is_ok();
        match r {
            Ok(v) => {
                self.threshold
                    .update(cx, |s, cx| s.set_value(v.threshold.to_string(), w, cx));
                self.budget
                    .update(cx, |s, cx| s.set_value(v.budget.to_string(), w, cx));
                let url = v
                    .search
                    .settings
                    .engines
                    .iter()
                    .find(|e| e.id == deepagent_app_core::WebSearchEngineId::Searxng)
                    .and_then(|e| e.base_url.clone())
                    .unwrap_or_default();
                self.url.update(cx, |s, cx| s.set_value(url, w, cx));
                self.value = Some(v);
                self.error = None;
            }
            Err(e) => {
                crate::feedback::error(e.clone(), w, cx);
                self.error = Some(e);
            }
        }
        if let Some(id) = self.queued_test.take() {
            if success {
                self.test_engine(id, w, cx);
            }
        }
    }
    fn load(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        backend::run(w, cx, model::load, |p, r, w, cx| p.accept(r, w, cx));
    }
    pub(super) fn save(&mut self, v: Change, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.testing.is_some() {
            return;
        }
        self.busy = true;
        let key_change = matches!(v, Change::Key(_) | Change::ClearKey);
        backend::run(
            w,
            cx,
            move |s| model::save(s, v),
            move |p, r, w, cx| {
                if r.is_ok() && key_change {
                    p.key.update(cx, |s, cx| s.set_value("", w, cx));
                }
                p.accept(r, w, cx);
            },
        );
        cx.notify();
    }
    fn save_input(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.testing.is_some() {
            return;
        }
        let Some(v) = &self.value else {
            return;
        };
        let change = match index {
            0 => match model::number(self.threshold.read(cx).value().as_ref(), None) {
                Ok(n) if n.unwrap_or(8000) != v.threshold => Change::Threshold(n),
                Ok(_) => return,
                Err(e) => {
                    crate::feedback::error(e, w, cx);
                    return;
                }
            },
            1 => match model::number(self.budget.read(cx).value().as_ref(), Some(32000)) {
                Ok(Some(n)) if n != v.budget => Change::Budget(n),
                Ok(_) => return,
                Err(e) => {
                    crate::feedback::error(e, w, cx);
                    return;
                }
            },
            2 => {
                let url = self.url.read(cx).value().trim().to_owned();
                let mut s = v.search.settings.clone();
                let Some(e) = s
                    .engines
                    .iter_mut()
                    .find(|e| e.id == deepagent_app_core::WebSearchEngineId::Searxng)
                else {
                    return;
                };
                let next = (!url.is_empty()).then_some(url);
                if e.base_url == next {
                    return;
                }
                e.base_url = next;
                Change::Search(s)
            }
            _ => {
                let key = self.key.read(cx).value().trim().to_owned();
                if key.is_empty() {
                    return;
                }
                Change::Key(key)
            }
        };
        self.save(change, w, cx);
    }
    pub(super) fn pick(
        &self,
        id: &'static str,
        value: String,
        options: Vec<(String, String)>,
        disabled: bool,
        cx: &mut Context<Self>,
        change: impl Fn(&Snapshot, String) -> Change + 'static,
    ) -> impl IntoElement {
        ui::dropdown(
            id,
            value,
            options,
            self.busy || self.testing.is_some() || disabled,
            cx,
            move |p, s, w, cx| {
                if let Some(v) = &p.value {
                    let next = change(v, s);
                    p.save(next, w, cx);
                }
            },
        )
    }
}
impl Render for ConfigPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = ui::body().child(copy::text("settings.config.desc"));
        if let Some(e) = &self.error {
            body = body.child(div().text_color(cx.theme().danger).child(e.clone()));
        }
        if self.value.is_some() {
            body = body
                .child(self.custom(cx))
                .child(self.tools(cx))
                .child(self.search(cx))
                .child(self.skills(cx))
                .child(self.dependencies(cx));
        }
        body = body.child(
            Button::new("config-reload")
                .ghost()
                .label(if self.busy {
                    "正在读取…"
                } else {
                    "重新加载"
                })
                .disabled(self.busy || self.testing.is_some())
                .on_click(cx.listener(|p, _, w, cx| p.load(w, cx))),
        );
        ui::page("config-page", copy::text("settings.config.title"), cx).child(body)
    }
}
