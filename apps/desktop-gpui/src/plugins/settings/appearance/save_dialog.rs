use super::{
    scheme_form::{self, Submission},
    scheme_preview,
};
use crate::theme::{self, model::Variant};
use gpui_kit::{
    component::{
        input::{Input, InputEvent, InputState},
        WindowExt,
    },
    prelude::*,
    *,
};
use std::cell::Cell;

pub(super) fn open(owner: Entity<theme::Controller>, w: &mut Window, cx: &mut App) {
    let editor = cx.new(|cx| SaveDialog::new(owner, w, cx));
    let initial_focus = Cell::new(true);
    w.open_dialog(cx, move |d, w, cx| {
        if initial_focus.replace(false) {
            editor.read(cx).input.focus_handle(cx).focus(w, cx);
        }
        theme::dialog(d, cx)
            .centered()
            .title("保存主题方案")
            .width(px(420.))
            .overlay_closable(false)
            .keyboard(!editor.read(cx).form.waiting)
            .close_button(!editor.read(cx).form.waiting)
            .child(editor.clone())
    });
}
struct SaveDialog {
    form: Submission,
    input: Entity<InputState>,
    variant: Variant,
}
impl SaveDialog {
    fn new(owner: Entity<theme::Controller>, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let value = &owner.read(cx).value;
        let variant = value.variant(theme::system_dark(cx));
        let base = if variant == Variant::Dark {
            "自定义深色主题"
        } else {
            "自定义浅色主题"
        };
        let mut name = base.to_string();
        let mut index = 2;
        while value.validate_preset_name(&name).is_err() {
            name = format!("{base} {index}");
            index += 1;
        }
        let input = cx.new(|cx| {
            InputState::new(w, cx)
                .default_value(name)
                .placeholder("输入方案名称（最多 60 字符）")
        });
        cx.subscribe_in(&input, w, |p, _, event, w, cx| {
            match event {
                InputEvent::PressEnter { .. } => p.submit(w, cx),
                InputEvent::Change => p.form.error = None,
                _ => {}
            }
            cx.notify();
        })
        .detach();
        cx.observe_in(&owner, w, |p, _, w, cx| {
            p.form.settle("主题方案已保存", w, cx);
            cx.notify();
        })
        .detach();
        Self {
            form: Submission::new(owner),
            input,
            variant,
        }
    }
    fn submit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let text = self.input.read(cx).value().to_string();
        let variant = self.variant;
        self.form
            .submit(move |s| s.save_preset(variant, &text).map(|_| ()), w, cx);
        cx.notify();
    }
}
impl Render for SaveDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.form.busy(cx);
        let name = self.input.read(cx).value();
        let value = &self.form.owner.read(cx).value;
        let validation = if self.form.waiting {
            None
        } else {
            value.validate_preset_name(&name).err()
        };
        let error = self.form.error.as_deref().or(validation.as_deref());
        div()
            .id("appearance-save-dialog")
            .test_support()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div().id("appearance-dialog-input").test_support().child(
                    Input::new(&self.input)
                        .focus_bordered(false)
                        .disabled(busy)
                        .aria_label("方案名称"),
                ),
            )
            .child(scheme_preview::summary(
                name.trim(),
                self.variant,
                &value.effective_palette(self.variant),
                false,
                cx,
            ))
            .when_some(error, |d, error| {
                d.child(scheme_form::error(Some(error), cx))
            })
            .child(scheme_form::footer(
                busy,
                validation.is_some(),
                "保存",
                cx.listener(|p, _, w, cx| p.submit(w, cx)),
            ))
    }
}
