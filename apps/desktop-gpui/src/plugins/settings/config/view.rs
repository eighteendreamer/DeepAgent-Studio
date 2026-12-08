use super::{
    super::copy,
    controls::{CompactSelect, SelectAlign, SelectItem},
    model::{self, Change, Snapshot},
};
use crate::backend;
use arc_gpui::motion::{arc_transition, is_reduced_motion};
use arc_gpui::tokens::ActiveArcTheme as _;
use gpui_kit::{
    component::{
        input::{InputEvent, InputState},
        ActiveTheme,
    },
    prelude::*,
    *,
};

const KEY_PLACEHOLDER_SET: &str = "已保存 API Key，输入可替换";
const KEY_PLACEHOLDER_EMPTY: &str = "输入 API Key";

pub struct ConfigPage {
    pub(super) value: Option<Snapshot>,
    pub(super) threshold: Entity<InputState>,
    pub(super) budget: Entity<InputState>,
    pub(super) url: Entity<InputState>,
    pub(super) key: Entity<InputState>,
    key_placeholder_set: bool,
    pub(super) busy: bool,
    pending_saves: std::collections::VecDeque<Change>,
    pub(super) testing: Option<deepagent_app_core::WebSearchEngineId>,
    pub(super) run_id: Option<String>,
    pub(super) queued_test: Option<deepagent_app_core::WebSearchEngineId>,
    pub(super) engine_focus:
        std::collections::HashMap<deepagent_app_core::WebSearchEngineId, FocusHandle>,
    error: Option<String>,
}

pub(super) struct PickSpec {
    pub id: &'static str,
    pub label: SharedString,
    pub value: String,
    pub options: Vec<SelectItem>,
    pub trigger_width: Option<f32>,
    pub panel_width: f32,
    pub align: SelectAlign,
    pub disabled: bool,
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
                    .placeholder(KEY_PLACEHOLDER_EMPTY)
            }),
            key_placeholder_set: false,
            busy: false,
            pending_saves: std::collections::VecDeque::new(),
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

    fn sync_inputs(&mut self, v: &Snapshot, force: bool, w: &mut Window, cx: &mut Context<Self>) {
        if force || !self.threshold.read(cx).focus_handle(cx).is_focused(w) {
            let next = v.threshold.to_string();
            if self.threshold.read(cx).value().as_ref() != next {
                self.threshold.update(cx, |s, cx| s.set_value(next, w, cx));
            }
        }
        if force || !self.budget.read(cx).focus_handle(cx).is_focused(w) {
            let next = v.budget.to_string();
            if self.budget.read(cx).value().as_ref() != next {
                self.budget.update(cx, |s, cx| s.set_value(next, w, cx));
            }
        }
        if force || !self.url.read(cx).focus_handle(cx).is_focused(w) {
            let url = v
                .search
                .settings
                .engines
                .iter()
                .find(|e| e.id == deepagent_app_core::WebSearchEngineId::Searxng)
                .and_then(|e| e.base_url.clone())
                .unwrap_or_default();
            if self.url.read(cx).value().as_ref() != url {
                self.url.update(cx, |s, cx| s.set_value(url, w, cx));
            }
        }
        if self.key_placeholder_set != v.has_key {
            self.key_placeholder_set = v.has_key;
            let placeholder = if v.has_key {
                KEY_PLACEHOLDER_SET
            } else {
                KEY_PLACEHOLDER_EMPTY
            };
            self.key
                .update(cx, |s, cx| s.set_placeholder(placeholder, w, cx));
        }
    }

    pub(super) fn accept(
        &mut self,
        r: backend::Result<Snapshot>,
        force_sync: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.busy = false;
        let success = r.is_ok();
        let has_more = !self.pending_saves.is_empty();
        match r {
            Ok(v) => {
                if !has_more {
                    self.sync_inputs(&v, force_sync, w, cx);
                    self.value = Some(v);
                }
                self.error = None;
            }
            Err(e) => {
                self.pending_saves.clear();
                crate::feedback::error(e.clone(), w, cx);
                self.error = Some(e);
            }
        }
        if let Some(next) = self.pending_saves.pop_front() {
            self.dispatch_save(next, w, cx);
            return;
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
        backend::run(w, cx, model::load, |p, r, w, cx| p.accept(r, true, w, cx));
    }

    fn apply_optimistic(&mut self, v: &Change) {
        let Some(cur) = &mut self.value else {
            return;
        };
        match v {
            Change::Sandbox(next) => cur.sandbox = *next,
            Change::ToolMode(next) => cur.tool_mode = *next,
            Change::Threshold(next) => cur.threshold = next.unwrap_or(8000),
            Change::Search(next) => cur.search.settings = next.clone(),
            Change::Key(_) => cur.has_key = true,
            Change::ClearKey => cur.has_key = false,
            Change::Catalog(next) => cur.catalog = *next,
            Change::Budget(next) => cur.budget = *next,
            Change::Review(next) => cur.review = *next,
            Change::ReviewModel(next) => cur.review_model = next.clone(),
            Change::Ui(next) => cur.ui = next.clone(),
        }
    }

    fn dispatch_save(&mut self, v: Change, w: &mut Window, cx: &mut Context<Self>) {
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
                p.accept(r, false, w, cx);
            },
        );
    }

    pub(super) fn save(&mut self, v: Change, w: &mut Window, cx: &mut Context<Self>) {
        if self.testing.is_some() {
            return;
        }
        self.apply_optimistic(&v);
        if self.busy {
            self.pending_saves.push_back(v);
        } else {
            self.dispatch_save(v, w, cx);
        }
        cx.notify();
    }

    fn save_input(&mut self, index: usize, w: &mut Window, cx: &mut Context<Self>) {
        if self.testing.is_some() {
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
        spec: PickSpec,
        cx: &mut Context<Self>,
        change: impl Fn(&Snapshot, String) -> Change + 'static,
    ) -> impl IntoElement {
        let mut select = CompactSelect::new(spec.id, spec.label)
            .value(spec.value)
            .options(spec.options)
            .panel_width(spec.panel_width)
            .align(spec.align)
            .disabled(self.testing.is_some() || spec.disabled)
            .on_value_change(cx.listener(move |p, next: &SharedString, w, cx| {
                if let Some(v) = &p.value {
                    let change = change(v, next.to_string());
                    p.save(change, w, cx);
                }
            }));
        if let Some(w) = spec.trigger_width {
            select = select.trigger_width(w);
        }
        select
    }

    pub(super) fn row_opacity(id: &'static str, active: bool, w: &mut Window, cx: &mut App) -> f32 {
        let target = if active { 1.0 } else { 0.5 };
        if is_reduced_motion(cx) {
            return target;
        }
        let motion = cx.arc_theme().motion;
        arc_transition(
            (id, "row-opacity"),
            target,
            motion.duration.standard,
            motion.ease.standard,
            w,
            cx,
        )
    }
}

impl Render for ConfigPage {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = div()
            .w_full()
            .max_w(px(700.))
            .mx_auto()
            .flex()
            .flex_col()
            .gap_8()
            .pb_12()
            .when_some(self.error.clone(), |d, e| {
                d.child(div().text_sm().text_color(cx.theme().danger).child(e))
            });
        if self.value.is_some() {
            body = body
                .child(self.custom(cx))
                .child(self.tools(w, cx))
                .child(self.search(w, cx))
                .child(self.skills(w, cx))
                .child(self.dependencies(cx));
        }
        div()
            .id("config-page")
            .test_support()
            .size_full()
            .overflow_y_scroll()
            .bg(crate::theme::workspace(cx))
            .p_8()
            .flex()
            .flex_col()
            .child(
                div()
                    .w_full()
                    .max_w(px(700.))
                    .mx_auto()
                    .pb_8()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(cx.theme().foreground)
                            .child(copy::text("settings.config.title")),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .text_size(px(13.))
                            .text_color(cx.theme().muted_foreground)
                            .child(copy::text("settings.config.desc"))
                            .child(
                                div()
                                    .id("config-learn-more")
                                    .text_color(cx.theme().primary)
                                    .cursor_pointer()
                                    .child(copy::text("settings.config.learnMore")),
                            ),
                    ),
            )
            .child(body)
    }
}
