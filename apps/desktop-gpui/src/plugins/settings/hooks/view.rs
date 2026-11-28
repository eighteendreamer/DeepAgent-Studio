use super::super::{controls as ui, copy};
use crate::backend::{self, hooks};
use gpui_kit::{
    base::Disableable,
    component::{
        button::{Button, ButtonVariants},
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
            draft: cx.new(|cx| TextareaState::new(w, cx)),
            busy: false,
            error: None,
            result: None,
        };
        cx.observe(&p.draft, |_, _, cx| cx.notify()).detach();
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
                "{} 个分组 · {} 个动作",
                g.len(),
                g.iter().map(|g| g.actions.len()).sum::<usize>()
            ),
            Err(e) => e.clone(),
        };
        let actions = div()
            .flex()
            .gap_2()
            .child(
                Button::new("hook-test")
                    .outline()
                    .label(if self.busy {
                        "处理中…"
                    } else {
                        "测试第一条"
                    })
                    .disabled(self.busy || !testable)
                    .tooltip("执行草稿中的第一条 command，经过原生产钩子调度链")
                    .on_click(cx.listener(|p, _, w, cx| p.test(w, cx))),
            )
            .child(
                Button::new("hook-format")
                    .outline()
                    .label(copy::text("settings.hooks.format"))
                    .disabled(self.busy || !has_input)
                    .on_click(cx.listener(|p, _, w, cx| p.format(w, cx))),
            )
            .child(
                Button::new("hook-save")
                    .primary()
                    .label(copy::text("settings.hooks.save"))
                    .disabled(self.busy || !valid || self.saved.is_none())
                    .on_click(cx.listener(|p, _, w, cx| p.save(w, cx))),
            );
        let editor = ui::card(cx)
            .p_4()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(copy::text("settings.hooks.editorTitle"))
                    .child(actions),
            )
            .child(copy::text("settings.hooks.editorDesc"))
            .child(
                div()
                    .id("hook-draft")
                    .test_support()
                    .child(Textarea::new(&self.draft).h(px(230.)).disabled(self.busy)),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(if has_input {
                        validation
                    } else {
                        "仅新增：保存后追加到下方列表并清空草稿".into()
                    }),
            );
        let body = ui::body()
            .child(copy::text("settings.hooks.desc"))
            .child(editor)
            .when_some(self.error.clone(), |d, e| {
                d.child(div().text_color(cx.theme().danger).child(e))
            })
            .when_some(self.result.clone(), |d, r| {
                d.child(ui::card(cx).p_4().child(r))
            })
            .child(
                Button::new("hook-refresh")
                    .outline()
                    .label("刷新已保存配置")
                    .disabled(self.busy)
                    .on_click(cx.listener(|p, _, w, cx| p.load(w, cx))),
            )
            .child(self.saved_list(cx));
        ui::page("settings-hooks", copy::text("settings.hooks.title"), cx).child(body)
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
