use super::{
    super::{controls as ui, copy},
    model::{self, Change, Snapshot},
};
use crate::backend;
use gpui_kit::{
    base::Disableable,
    component::{
        button::{Button, ButtonVariants},
        input::TextareaState,
        switch::Switch,
        ActiveTheme,
    },
    prelude::*,
    *,
};

pub struct GeneralPage {
    pub(super) value: Option<Snapshot>,
    pub(super) rules: [Entity<TextareaState>; 3],
    pub(super) busy: bool,
    error: Option<String>,
}
impl GeneralPage {
    pub fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut p = Self {
            value: None,
            rules: std::array::from_fn(|_| cx.new(|cx| TextareaState::new(w, cx))),
            busy: false,
            error: None,
        };
        p.load(w, cx);
        p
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
    fn load(&mut self, w: &mut Window, cx: &mut Context<Self>) {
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
        ui::dropdown(id, value, options, self.busy, cx, move |p, value, w, cx| {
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
        ui::row(
            title.clone(),
            desc,
            Switch::new(id)
                .checked(checked)
                .disabled(self.busy)
                .accessibility_label(title)
                .on_click(cx.listener(move |p, on, w, cx| {
                    if let Some(v) = &p.value {
                        let mut ui = v.ui.clone();
                        update(&mut ui, *on);
                        p.save(Change::Ui(ui), w, cx);
                    }
                })),
            cx,
        )
    }
}
impl Render for GeneralPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = ui::body().when_some(self.error.clone(), |d, e| {
            d.child(div().text_color(cx.theme().danger).child(e))
        });
        if self.value.is_some() {
            body = body
                .child(self.execution_settings(cx))
                .child(self.other_settings(cx));
        }

        body = body.child(
            Button::new("general-reload")
                .ghost()
                .label("重新加载")
                .disabled(self.busy)
                .on_click(cx.listener(|p, _, w, cx| p.load(w, cx))),
        );
        ui::page("general-page", copy::text("settings.general.title"), cx).child(body)
    }
}
