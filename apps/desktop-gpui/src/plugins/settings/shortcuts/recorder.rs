use crate::{
    backend,
    features::shortcuts::{self, Bindings, CATALOG},
};
use gpui_kit::{
    base::Disableable,
    component::{
        button::{Button, ButtonVariants},
        WindowExt,
    },
    prelude::*,
    *,
};
pub(super) fn open(id: String, slot: usize, title: SharedString, w: &mut Window, cx: &mut App) {
    let editor = cx.new(|cx| Recorder {
        id,
        slot,
        focus: cx.focus_handle(),
        draft: None,
        busy: false,
        initial: true,
    });
    w.open_dialog(cx, move |dialog, w, cx| {
        if editor.read(cx).initial {
            editor.update(cx, |p, _| p.initial = false);
            let focus = editor.read(cx).focus.clone();
            focus.focus(w, cx);
        }
        crate::theme::dialog(dialog, cx)
            .title(title.clone())
            .keyboard(!editor.read(cx).busy)
            .close_button(!editor.read(cx).busy)
            .overlay_closable(!editor.read(cx).busy)
            .child(editor.clone())
    });
}
struct Recorder {
    id: String,
    slot: usize,
    focus: FocusHandle,
    draft: Option<String>,
    busy: bool,
    initial: bool,
}
impl Recorder {
    fn save(&mut self, key: Option<String>, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let mut b = cx.global::<Bindings>().clone();
        if let Err(e) = b.assign(&self.id, self.slot, key) {
            crate::feedback::error(e, w, cx);
            return;
        }
        self.busy = true;
        backend::run(
            w,
            cx,
            move |s| {
                s.save_ui_preferences("shortcuts", &b)?;
                Ok(b)
            },
            |p, r, w, cx| {
                p.busy = false;
                match r {
                    Ok(b) => {
                        cx.set_global(b);
                        cx.refresh_windows();
                        w.close_dialog(cx);
                    }
                    Err(e) => crate::feedback::error(e, w, cx),
                }
            },
        );
        cx.notify();
    }
}
impl Render for Recorder {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let b = cx.global::<Bindings>();
        let conflicts = CATALOG
            .iter()
            .filter(|d| shortcuts::supported(&d.id))
            .filter(|d| {
                b.slots(&d.id)
                    .iter()
                    .any(|k| k.is_some() && *k == self.draft)
            })
            .map(|d| d.id.clone())
            .collect::<Vec<_>>();
        div()
            .id("shortcut-recorder")
            .test_support()
            .key_context("ShortcutRecorder")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|p, e: &KeyDownEvent, w, cx| {
                if !p.busy && !e.is_held {
                    if e.keystroke.key == "escape" {
                        w.close_dialog(cx);
                        cx.stop_propagation();
                        return;
                    }
                    p.draft = shortcuts::key(&e.keystroke);
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .flex()
            .flex_col()
            .gap_4()
            .child("按下要绑定的组合键，再点击保存。冲突绑定会同时清除。")
            .child(self.draft.clone().unwrap_or_else(|| "等待按键…".into()))
            .when(!conflicts.is_empty(), |d| {
                d.child(format!("冲突：{}", conflicts.join(", ")))
            })
            .child(
                div()
                    .flex()
                    .gap_2()
                    .justify_end()
                    .child(
                        Button::new("shortcut-reset")
                            .outline()
                            .label("恢复默认")
                            .disabled(self.busy)
                            .on_click(cx.listener(|p, _, w, cx| {
                                let key = CATALOG
                                    .iter()
                                    .find(|d| d.id == p.id)
                                    .and_then(|d| d.keys.get(p.slot))
                                    .cloned();
                                p.save(key, w, cx);
                            })),
                    )
                    .child(
                        Button::new("shortcut-clear")
                            .outline()
                            .label("清除")
                            .disabled(self.busy)
                            .on_click(cx.listener(|p, _, w, cx| p.save(None, w, cx))),
                    )
                    .child(
                        Button::new("shortcut-save")
                            .primary()
                            .label("保存")
                            .disabled(self.busy || self.draft.is_none())
                            .on_click(cx.listener(|p, _, w, cx| p.save(p.draft.clone(), w, cx))),
                    ),
            )
    }
}
