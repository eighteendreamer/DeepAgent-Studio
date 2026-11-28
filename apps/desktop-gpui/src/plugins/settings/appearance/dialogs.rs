//! Nonblocking Kit dialogs replace the old prompt/confirm/alert calls.
use crate::{feedback, theme};
use gpui_kit::{
    base::Disableable,
    component::{
        button::{Button, ButtonVariants},
        input::{Input, InputState},
        ActiveTheme, WindowExt,
    },
    prelude::*,
    *,
};
#[derive(Clone)]
pub(super) enum Operation {
    Save,
    Import,
    Rename(String, String),
    Delete(String),
}
impl Operation {
    fn title(&self) -> &'static str {
        match self {
            Self::Save => "保存主题方案",
            Self::Import => "导入主题",
            Self::Rename(..) => "重命名方案",
            Self::Delete(..) => "删除主题方案",
        }
    }
}
pub(super) fn open(
    owner: Entity<theme::Controller>,
    operation: Operation,
    w: &mut Window,
    cx: &mut App,
) {
    let title = operation.title();
    let editor = cx.new(|cx| Editor::new(owner, operation, w, cx));
    w.open_dialog(cx, move |dialog, _, cx| {
        crate::theme::dialog(dialog, cx)
            .title(title)
            .overlay_closable(false)
            .keyboard(!editor.read(cx).waiting)
            .close_button(!editor.read(cx).waiting)
            .child(editor.clone())
    });
}
struct Editor {
    owner: Entity<theme::Controller>,
    operation: Operation,
    input: Entity<InputState>,
    error: Option<String>,
    waiting: bool,
}
impl Editor {
    fn new(
        owner: Entity<theme::Controller>,
        operation: Operation,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let initial = match &operation {
            Operation::Rename(_, name) => name.clone(),
            _ => String::new(),
        };
        let input = cx.new(|cx| {
            InputState::new(w, cx).default_value(initial).placeholder(
                if matches!(operation, Operation::Import) {
                    "粘贴 deepagent-theme:v1: 分享字符串"
                } else {
                    "输入方案名称（最多 60 字符）"
                },
            )
        });
        input.update(cx, |s, cx| s.focus(w, cx));
        cx.observe(&input, |_, _, cx| cx.notify()).detach();
        cx.observe_in(&owner, w, |p, _, w, cx| {
            if p.waiting && !p.owner.read(cx).busy {
                p.waiting = false;
                if let Some(error) = &p.owner.read(cx).error {
                    p.error = Some(error.clone());
                } else {
                    w.close_dialog(cx);
                    feedback::success("主题方案已保存", w, cx);
                }
                cx.notify();
            }
        })
        .detach();
        Self {
            owner,
            operation,
            input,
            error: None,
            waiting: false,
        }
    }
    fn submit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.waiting || self.owner.read(cx).busy {
            return;
        }
        let operation = self.operation.clone();
        let text = self.input.read(cx).value().to_string();
        let variant = self.owner.read(cx).value.variant(theme::system_dark(cx));
        let result = self.owner.update(cx, |owner, cx| {
            owner.change(
                move |value| match operation {
                    Operation::Save => value.save_preset(variant, &text).map(|_| ()),
                    Operation::Import => value.import(&text).map(|_| ()),
                    Operation::Rename(id, _) => value.rename(&id, &text),
                    Operation::Delete(id) => value.remove(&id),
                },
                w,
                cx,
            )
        });
        match result {
            Ok(()) => {
                self.waiting = true;
                self.error = None;
            }
            Err(error) => {
                self.error = Some(error.clone());
                feedback::error(error, w, cx);
            }
        }
        cx.notify();
    }
}
impl Render for Editor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let busy = self.waiting || self.owner.read(cx).busy;
        div()
            .flex()
            .flex_col()
            .gap_4()
            .when(matches!(self.operation, Operation::Delete(_)), |d| {
                d.child("删除后，正在使用此方案的明暗模式将恢复为 Codex。")
            })
            .when(!matches!(self.operation, Operation::Delete(_)), |d| {
                d.child(
                    div()
                        .id("appearance-dialog-input")
                        .test_support()
                        .child(Input::new(&self.input).disabled(busy)),
                )
            })
            .when(matches!(self.operation, Operation::Import), |d| {
                d.child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child(
                            "导入后保存在对应明暗模式的方案列表，请手动选择；不会覆盖当前主题。",
                        ),
                )
            })
            .when_some(self.error.clone(), |d, e| {
                d.child(div().text_sm().text_color(cx.theme().danger).child(e))
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("appearance-dialog-cancel")
                            .outline()
                            .label("取消")
                            .disabled(busy)
                            .on_click(|_, w, cx| w.close_dialog(cx)),
                    )
                    .child(
                        Button::new("appearance-dialog-submit")
                            .primary()
                            .label(if self.waiting {
                                "保存中…"
                            } else {
                                "确定"
                            })
                            .disabled(
                                busy || (!matches!(self.operation, Operation::Delete(_))
                                    && self.input.read(cx).value().trim().is_empty()),
                            )
                            .on_click(cx.listener(|p, _, w, cx| p.submit(w, cx))),
                    ),
            )
    }
}
