use super::{model::text, view::AutomationPage};
use crate::backend::{self, automation};
use arc_controls::{Button, ButtonVariant};
use gpui_kit::{
    base::{Disableable as _, FocusableExt as _},
    component::{
        checkbox::Checkbox,
        input::{Input, InputEvent, InputState, Textarea, TextareaState},
        ActiveTheme, WindowExt,
    },
    prelude::*,
    *,
};
use std::cell::Cell;

pub(super) fn open(page: WeakEntity<AutomationPage>, w: &mut Window, cx: &mut App) {
    let editor = cx.new(|cx| Custom::new(page, w, cx));
    let first = Cell::new(true);
    w.open_dialog(cx, move |d, w, cx| {
        if first.replace(false) {
            editor.read(cx).prompt.focus_handle(cx).focus(w, cx);
        }
        crate::theme::dialog(d, cx)
            .centered()
            .title(text("customTitle"))
            .width(px(512.))
            .overlay_closable(!editor.read(cx).saving)
            .keyboard(!editor.read(cx).saving)
            .close_button(!editor.read(cx).saving)
            .child(editor.clone())
    });
}
struct Custom {
    page: WeakEntity<AutomationPage>,
    prompt: Entity<TextareaState>,
    cron: Entity<InputState>,
    recurring: bool,
    saving: bool,
    error: Option<String>,
}
impl Custom {
    fn new(page: WeakEntity<AutomationPage>, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let prompt = cx.new(|cx| TextareaState::new(w, cx).placeholder(text("promptPlaceholder")));
        let cron = cx.new(|cx| {
            InputState::new(w, cx)
                .default_value("0 9 * * 1-5")
                .placeholder("0 9 * * 1-5")
        });
        cx.subscribe_in(&prompt, w, |_, state, event, w, cx| {
            if matches!(event, InputEvent::Change) {
                let value = state.read(cx).value();
                if value.encode_utf16().count() > 4000 {
                    let mut units = 0;
                    let limited: String = value
                        .chars()
                        .take_while(|c| {
                            units += c.len_utf16();
                            units <= 4000
                        })
                        .collect();
                    state.update(cx, |state, cx| state.set_value(limited, w, cx));
                }
                cx.notify();
            }
        })
        .detach();
        cx.observe(&cron, |_, _, cx| cx.notify()).detach();
        Self {
            page,
            prompt,
            cron,
            recurring: true,
            saving: false,
            error: None,
        }
    }
    fn ready(&self, cx: &App) -> bool {
        !self.saving
            && !self.prompt.read(cx).value().trim().is_empty()
            && !self.cron.read(cx).value().trim().is_empty()
    }
    fn submit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.ready(cx) {
            return;
        }
        let Some(owner) = self.page.upgrade() else {
            return;
        };
        if owner.read(cx).busy.is_some() {
            return;
        }
        self.saving = true;
        self.error = None;
        owner.update(cx, |p, cx| {
            p.busy = Some("custom".into());
            cx.notify();
        });
        let prompt = self.prompt.read(cx).value().trim().to_owned();
        let cron = self.cron.read(cx).value().trim().to_owned();
        let recurring = self.recurring;
        backend::run(
            w,
            cx,
            move |s| automation::create(s, cron, prompt, recurring),
            |d, r, w, cx| {
                d.saving = false;
                let _ = d.page.update(cx, |p, cx| {
                    p.busy = None;
                    cx.notify();
                });
                match r {
                    Ok(_) => {
                        let _ = d.page.update(cx, |p, cx| p.load(w, cx));
                        w.close_dialog(cx);
                        crate::feedback::success(text("created"), w, cx);
                    }
                    Err(e) => d.error = Some(e),
                }
            },
        );
        cx.notify();
    }
}
impl Render for Custom {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("automation-custom-dialog")
            .test_support()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .text_size(px(12.))
                    .child(div().mb(px(6.)).child(text("promptLabel")))
                    .child(
                        div().id("automation-prompt").test_support().child(
                            Textarea::new(&self.prompt)
                                .h(px(96.))
                                .appearance(false)
                                .border_1()
                                .border_color(cx.theme().border)
                                .rounded_md()
                                .p_3()
                                .disabled(self.saving),
                        ),
                    ),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .child(div().mb(px(6.)).child(text("cronLabel")))
                    .child(
                        div().id("automation-cron").test_support().child(
                            Input::new(&self.cron)
                                .focus_bordered(false)
                                .disabled(self.saving)
                                .aria_label(text("cronLabel")),
                        ),
                    )
                    .child(
                        div()
                            .mt_1()
                            .text_color(cx.theme().muted_foreground)
                            .child(text("cronHint")),
                    ),
            )
            .child(
                Checkbox::new("automation-recurring")
                    .focus_ring(false)
                    .disabled(self.saving)
                    .checked(self.recurring)
                    .label(text("recurringLabel"))
                    .on_click(cx.listener(|p, checked, _, cx| {
                        if !p.saving {
                            p.recurring = *checked;
                            cx.notify();
                        }
                    })),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(cx.theme().muted_foreground)
                    .child(text("expires")),
            )
            .when_some(self.error.clone(), |d, e| {
                d.child(
                    div()
                        .id("automation-custom-error")
                        .test_support()
                        .text_size(px(13.))
                        .text_color(cx.theme().danger)
                        .child(e),
                )
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("automation-custom-cancel")
                            .variant(ButtonVariant::Ghost)
                            .label(text("cancel"))
                            .disabled(self.saving)
                            .on_click(|_, w, cx| w.close_dialog(cx)),
                    )
                    .child(
                        Button::new("automation-custom-submit")
                            .label(text(if self.saving { "saving" } else { "save" }))
                            .disabled(!self.ready(cx))
                            .on_click(cx.listener(|d, _, w, cx| d.submit(w, cx))),
                    ),
            )
    }
}
