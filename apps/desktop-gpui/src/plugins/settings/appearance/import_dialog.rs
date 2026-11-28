use super::{
    scheme_form::{self, Submission},
    scheme_preview,
};
use crate::theme::{
    self,
    model::{Preset, ThemeState, Variant},
};
use gpui_kit::{
    component::{
        input::{InputEvent, Textarea, TextareaState},
        WindowExt,
    },
    prelude::*,
    *,
};
use std::cell::Cell;

pub(super) fn open(owner: Entity<theme::Controller>, w: &mut Window, cx: &mut App) {
    let editor = cx.new(|cx| ImportDialog::new(owner, w, cx));
    let initial_focus = Cell::new(true);
    w.open_dialog(cx, move |d, w, cx| {
        if initial_focus.replace(false) {
            editor.read(cx).input.focus_handle(cx).focus(w, cx);
        }
        theme::dialog(d, cx)
            .centered()
            .title("导入主题方案")
            .width(px(480.))
            .overlay_closable(false)
            .keyboard(!editor.read(cx).form.waiting)
            .close_button(!editor.read(cx).form.waiting)
            .child(editor.clone())
    });
}
struct ImportDialog {
    form: Submission,
    input: Entity<TextareaState>,
    preview: Option<(Variant, Preset)>,
}
impl ImportDialog {
    fn new(owner: Entity<theme::Controller>, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let input =
            cx.new(|cx| TextareaState::new(w, cx).placeholder("粘贴 deepagent-theme:v1: 分享内容"));
        cx.subscribe(&input, |p, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                p.parse(cx);
                cx.notify();
            }
        })
        .detach();
        cx.observe_in(&owner, w, |p, _, w, cx| {
            p.form.settle("主题方案已导入并应用", w, cx);
            cx.notify();
        })
        .detach();
        Self {
            form: Submission::new(owner),
            input,
            preview: None,
        }
    }
    fn parse(&mut self, cx: &App) {
        self.preview = None;
        self.form.error = None;
        let text = self.input.read(cx).value();
        if text.trim().is_empty() {
            return;
        }
        // Parse with the one existing decoder on a throwaway snapshot. Pasting never edits globals.
        let mut draft: ThemeState = self.form.owner.read(cx).value.clone();
        match draft.import(&text) {
            Ok(variant) => {
                self.preview = draft.custom_presets.last().cloned().map(|p| (variant, p))
            }
            Err(error) => self.form.error = Some(error),
        }
    }
    fn submit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.preview.is_none() {
            return;
        }
        let text = self.input.read(cx).value().to_string();
        self.form.submit(move |s| s.import_and_apply(&text), w, cx);
        cx.notify();
    }
}
impl Render for ImportDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.form.busy(cx);
        div()
            .id("appearance-import-dialog")
            .test_support()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div().id("appearance-dialog-input").test_support().child(
                    Textarea::new(&self.input)
                        .h(px(100.))
                        .disabled(busy)
                        .aria_label("主题分享内容"),
                ),
            )
            .when_some(self.preview.as_ref(), |d, (variant, preset)| {
                d.child(div().id("appearance-import-preview").test_support().child(
                    scheme_preview::summary(
                        &preset.name,
                        *variant,
                        &preset.variants[variant],
                        true,
                        cx,
                    ),
                ))
            })
            .when_some(self.form.error.as_deref(), |d, error| {
                d.child(scheme_form::error(Some(error), cx))
            })
            .child(scheme_form::footer(
                busy,
                self.preview.is_none(),
                "导入并应用",
                cx.listener(|p, _, w, cx| p.submit(w, cx)),
            ))
    }
}
