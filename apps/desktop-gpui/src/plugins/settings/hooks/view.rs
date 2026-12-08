use super::super::{controls as ui, copy};
use crate::backend::{self, hooks};
use arc_controls::{Button, ButtonSize, ButtonVariant};
use gpui_kit::{
    component::{
        input::{Textarea, TextareaState},
        ActiveTheme,
    },
    prelude::*,
    *,
};

pub struct HooksPage {
    pub(super) saved: Option<hooks::Snapshot>,
    draft: Entity<TextareaState>,
    pub(super) busy: bool,
    pub(super) error: Option<String>,
    result: Option<String>,
}
impl HooksPage {
    pub fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut p = Self {
            saved: None,
            draft: cx.new(|cx| {
                TextareaState::new(w, cx).placeholder(
                    r#"{
  "hooks": {
    "PreToolUse": [
      {
        "matcher": "Bash",
        "hooks": [
          { "type": "command", "command": "python3 validate.py", "timeout": 10 }
        ]
      }
    ]
  }
}"#,
                )
            }),
            busy: false,
            error: None,
            result: None,
        };
        cx.observe(&p.draft, |p, _, cx| {
            p.result = None;
            p.error = None;
            cx.notify();
        })
        .detach();
        p.load(w, cx);
        p
    }
    fn load(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.busy = true;
        backend::run(w, cx, hooks::load, |p, r, _, _| {
            p.busy = false;
            match r {
                Ok(s) => {
                    p.saved = Some(s);
                    p.error = None;
                }
                Err(e) => p.error = Some(e),
            }
        });
    }
    pub(super) fn apply(
        &mut self,
        r: backend::Result<hooks::Snapshot>,
        clear: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.busy = false;
        match r {
            Ok(s) => {
                self.saved = Some(s);
                self.error = None;
                if clear {
                    self.draft.update(cx, |s, cx| s.set_value("", w, cx));
                }
                crate::feedback::success("钩子配置已保存", w, cx);
            }
            Err(e) => {
                self.error = Some(e);
                crate::feedback::error("保存失败，草稿已保留", w, cx);
            }
        }
    }
    fn save(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(saved) = &self.saved else {
            return;
        };
        let expected = saved.json.clone();
        let raw = self.draft.read(cx).value().to_string();
        self.busy = true;
        backend::run(
            w,
            cx,
            move |s| hooks::append(s, expected, raw),
            |p, r, w, cx| p.apply(r, true, w, cx),
        );
        cx.notify();
    }
    fn test(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let raw = self.draft.read(cx).value().to_string();
        self.busy = true;
        self.result = None;
        backend::run(
            w,
            cx,
            move |s| hooks::test(s, raw),
            |p, r, _, _| {
                p.busy = false;
                match r {
                    Ok(r) => {
                        p.result = Some(format!(
                            "{} · {} ms\n{}",
                            r.outcome, r.duration_ms, r.detail
                        ));
                        p.error = None;
                    }
                    Err(e) => p.error = Some(e),
                }
            },
        );
        cx.notify();
    }
}
impl Render for HooksPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let raw = self.draft.read(cx).value().to_string();
        let has_input = !raw.trim().is_empty();
        let parsed = hooks::parse(&raw, "user");
        let valid = has_input && parsed.is_ok();
        let testable = parsed.as_ref().is_ok_and(|groups| {
            groups.iter().any(|g| {
                g.actions.iter().any(|a| {
                    a.action_type == deepagent_hooks::HookActionType::Command
                        && !a.command.trim().is_empty()
                })
            })
        });
        let validation = match &parsed {
            Ok(g) => format!(
                "已注册 {} 个动作",
                g.iter().map(|g| g.actions.len()).sum::<usize>()
            ),
            Err(e) => e.clone(),
        };
        let actions = div()
            .flex()
            .gap_2()
            .child(
                Button::new("hook-test")
                    .size(ButtonSize::Sm)
                    .variant(ButtonVariant::Secondary)
                    .anchors_layer(true)
                    .label(if self.busy {
                        "处理中…"
                    } else {
                        "测试第一条"
                    })
                    .disabled(self.busy || !testable)
                    .on_click(cx.listener(|p, _, w, cx| p.test(w, cx))),
            )
            .child(
                Button::new("hook-format")
                    .size(ButtonSize::Sm)
                    .variant(ButtonVariant::Secondary)
                    .anchors_layer(true)
                    .label(copy::text("settings.hooks.format"))
                    .disabled(self.busy || !has_input)
                    .on_click(cx.listener(|p, _, w, cx| p.format(w, cx))),
            )
            .child(
                Button::new("hook-save")
                    .size(ButtonSize::Sm)
                    .variant(ButtonVariant::Primary)
                    .anchors_layer(true)
                    .label(copy::text("settings.hooks.save"))
                    .disabled(self.busy || !valid || self.saved.is_none())
                    .on_click(cx.listener(|p, _, w, cx| p.save(w, cx))),
            );
        let editor = div()
            .w_full()
            .flex()
            .flex_col()
            .border_t_1()
            .border_color(cx.theme().border)
            .pt_4()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(copy::text("settings.hooks.editorTitle")),
                    )
                    .child(actions),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(cx.theme().muted_foreground)
                    .child(copy::text("settings.hooks.editorDesc")),
            )
            .child(
                div().id("hook-draft").test_support().child(
                    Textarea::new(&self.draft)
                        .h(px(310.))
                        .text_size(px(12.))
                        .font_family("monospace")
                        .disabled(self.busy),
                ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(if has_input {
                        validation
                    } else {
                        "已注册 0 个动作".into()
                    }),
            );
        let body = ui::body()
            .max_w(px(700.))
            .gap_5()
            .text_size(px(13.))
            .child(
                div()
                    .mb_3()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(copy::text("settings.hooks.title")),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(cx.theme().muted_foreground)
                            .child(copy::text("settings.hooks.desc")),
                    ),
            )
            .child(editor)
            .when_some(self.error.clone(), |d, e| {
                d.child(div().text_color(cx.theme().danger).child(e))
            })
            .when_some(self.result.clone(), |d, r| {
                d.child(
                    div()
                        .text_size(px(12.))
                        .text_color(cx.theme().muted_foreground)
                        .child(r),
                )
            })
            .when(self.saved.is_none() && !self.busy, |d| {
                d.child(
                    Button::new("hook-refresh")
                        .size(ButtonSize::Sm)
                        .variant(ButtonVariant::Secondary)
                        .label("重试加载")
                        .on_click(cx.listener(|p, _, w, cx| p.load(w, cx))),
                )
            })
            .child(self.saved_list(cx));
        div()
            .id("settings-hooks")
            .test_support()
            .size_full()
            .overflow_y_scroll()
            .p_8()
            .child(body)
    }
}
impl HooksPage {
    fn format(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let raw = self.draft.read(cx).value().to_string();
        match serde_json::from_str::<serde_json::Value>(&raw)
            .and_then(|v| serde_json::to_string_pretty(&v))
        {
            Ok(v) => {
                self.error = None;
                self.result = None;
                self.draft.update(cx, |s, cx| s.set_value(v, w, cx));
            }
            Err(e) => self.error = Some(e.to_string()),
        }
        cx.notify();
    }
}
