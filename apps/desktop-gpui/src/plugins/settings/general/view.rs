use super::{
    super::{controls as ui, copy},
    model::{self, Change, Snapshot},
};
use crate::backend;
use gpui_kit::{
    base::FocusableExt,
    component::{
        input::{InputEvent, TextareaState},
        switch::Switch,
        ActiveTheme,
    },
    prelude::*,
    *,
};

const RULE_PLACEHOLDERS: [&str; 3] = [
    "Bash(git:*)\nread_file",
    "Bash(rm:*)\nwrite_file",
    "WebSearch\nBash(sudo:*)",
];

pub struct GeneralPage {
    pub(super) value: Option<Snapshot>,
    pub(super) rules: [Entity<TextareaState>; 3],
    pub(super) busy: bool,
    error: Option<String>,
}
impl GeneralPage {
    pub fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let rules = std::array::from_fn(|i| {
            cx.new(|cx| TextareaState::new(w, cx).placeholder(RULE_PLACEHOLDERS[i]))
        });
        for rule in &rules {
            cx.observe(rule, |_, _, cx| cx.notify()).detach();
            cx.subscribe_in(rule, w, |p, _, e, w, cx| {
                if matches!(e, InputEvent::Blur) {
                    p.save_rules_if_changed(w, cx);
                }
            })
            .detach();
        }
        let mut p = Self {
            value: None,
            rules,
            busy: false,
            error: None,
        };
        p.load(w, cx);
        p
    }
    pub(super) fn save_rules_if_changed(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(v) = &self.value else {
            return;
        };
        let [allow, ask, deny] = self.rules.each_ref().map(|s| {
            s.read(cx)
                .value()
                .lines()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect::<Vec<_>>()
        });
        let next = deepagent_hooks::PermissionRules { allow, ask, deny };
        if next.allow == v.rules.allow && next.ask == v.rules.ask && next.deny == v.rules.deny {
            return;
        }
        self.save(Change::Rules(next), w, cx);
    }
    fn accept(
        &mut self,
        result: backend::Result<Snapshot>,
        reset_rules: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.busy = false;
        match result {
            Ok(v) => {
                if reset_rules {
                    for (i, lines) in [&v.rules.allow, &v.rules.ask, &v.rules.deny]
                        .iter()
                        .enumerate()
                    {
                        self.rules[i].update(cx, |s, cx| s.set_value(lines.join("\n"), w, cx));
                    }
                }
                self.value = Some(v);
                self.error = None;
            }
            Err(e) => self.error = Some(e),
        }
    }
    pub(super) fn load(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        backend::run(w, cx, model::load, |p, r, w, cx| p.accept(r, true, w, cx));
    }
    pub(super) fn save(&mut self, change: Change, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if let Some(v) = &mut self.value {
            match &change {
                Change::Visibility(next) => v.visibility = next.clone(),
                Change::Features(next) => v.features = *next,
                Change::Rules(next) => v.rules = next.clone(),
                Change::Style(next) => v.style = *next,
                Change::Shell(next) => v.shell = *next,
                Change::Revoke(path) => v.trusted.retain(|p| p != path),
                Change::Target(next) => v.target = next.clone(),
                Change::Ui(next) => v.ui = next.clone(),
            }
        }
        self.busy = true;
        backend::run(
            w,
            cx,
            move |s| model::save(s, change),
            |p, r, w, cx| p.accept(r, false, w, cx),
        );
        cx.notify();
    }
    pub(super) fn pick(
        &self,
        id: &'static str,
        value: String,
        options: Vec<(String, String)>,
        cx: &mut Context<Self>,
        change: impl Fn(&Snapshot, String) -> Change + 'static,
    ) -> impl IntoElement {
        ui::dropdown(id, value, options, false, cx, move |p, value, w, cx| {
            if let Some(v) = &p.value {
                let change = change(v, value);
                p.save(change, w, cx);
            }
        })
    }
    pub(super) fn local_toggle(
        &self,
        id: &'static str,
        title: SharedString,
        desc: SharedString,
        checked: bool,
        update: fn(&mut model::UiPreferences, bool),
        cx: &mut Context<Self>,
    ) -> Div {
        let control = Switch::new(id)
            .focus_ring(false)
            .checked(checked)
            .accessibility_label(title.clone())
            .on_click(cx.listener(move |p, on, w, cx| {
                if let Some(v) = &p.value {
                    let mut ui = v.ui.clone();
                    update(&mut ui, *on);
                    p.save(Change::Ui(ui), w, cx);
                }
            }));
        ui::row(title, desc, control, cx)
    }
    pub(super) fn last_local_toggle(
        &self,
        id: &'static str,
        title: SharedString,
        desc: SharedString,
        checked: bool,
        update: fn(&mut model::UiPreferences, bool),
        cx: &mut Context<Self>,
    ) -> Div {
        let control = Switch::new(id)
            .focus_ring(false)
            .checked(checked)
            .accessibility_label(title.clone())
            .on_click(cx.listener(move |p, on, w, cx| {
                if let Some(v) = &p.value {
                    let mut ui = v.ui.clone();
                    update(&mut ui, *on);
                    p.save(Change::Ui(ui), w, cx);
                }
            }));
        ui::last_row(title, desc, control, cx)
    }
}
impl Render for GeneralPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = div()
            .w_full()
            .max_w(px(700.))
            .mx_auto()
            .flex()
            .flex_col()
            .gap_10()
            .pb_12()
            .when_some(self.error.clone(), |d, e| {
                d.child(div().text_color(cx.theme().danger).child(e))
            });
        if self.value.is_some() {
            body = body
                .child(self.execution_settings(cx))
                .child(self.other_settings(cx));
        }
        div()
            .id("general-page")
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
                    .text_2xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(copy::text("settings.general.title")),
            )
            .child(body)
    }
}
