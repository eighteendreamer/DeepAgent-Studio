use super::{
    super::controls as ui,
    model::{normalize_prefix, GitPreferences},
};
use crate::backend;
use gpui_kit::{
    base::Disableable,
    component::{
        button::{Button, ButtonVariants},
        input::{Input, InputState, Textarea, TextareaState},
        switch::Switch,
        ActiveTheme,
    },
    prelude::*,
    *,
};

pub struct GitPage {
    value: GitPreferences,
    prefix: Entity<InputState>,
    instructions: Entity<TextareaState>,
    busy: bool,
    loaded: bool,
    error: Option<String>,
}
impl GitPage {
    pub fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut page = Self {
            value: GitPreferences::default(),
            prefix: cx.new(|cx| InputState::new(w, cx).placeholder("codex/")),
            instructions: cx.new(|cx| {
                TextareaState::new(w, cx)
                    .placeholder("例如：提交信息使用中文，首行不超过 50 个字。")
            }),
            busy: false,
            loaded: false,
            error: None,
        };
        page.load(w, cx);
        page
    }
    fn load(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.busy = true;
        backend::run(
            w,
            cx,
            |s| s.ui_preferences::<GitPreferences>("git"),
            |p, r, w, cx| {
                p.busy = false;
                match r {
                    Ok(v) => {
                        p.prefix
                            .update(cx, |s, cx| s.set_value(v.branch_prefix.clone(), w, cx));
                        p.instructions.update(cx, |s, cx| {
                            s.set_value(v.commit_instructions.clone(), w, cx)
                        });
                        p.value = v;
                        p.loaded = true;
                        p.error = None;
                    }
                    Err(e) => p.error = Some(e),
                }
            },
        );
    }
    fn save(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || !self.loaded {
            return;
        }
        self.busy = true;
        let value = GitPreferences {
            branch_prefix: normalize_prefix(&self.prefix.read(cx).value()),
            commit_instructions: self.instructions.read(cx).value().to_string(),
            ..self.value.clone()
        };
        backend::run(
            w,
            cx,
            move |s| {
                s.save_ui_preferences("git", &value)?;
                Ok(value)
            },
            |p, r, w, cx| {
                p.busy = false;
                match r {
                    Ok(v) => {
                        p.prefix
                            .update(cx, |s, cx| s.set_value(v.branch_prefix.clone(), w, cx));
                        p.value = v;
                        p.error = None;
                        crate::feedback::success("已保存", w, cx);
                    }
                    Err(e) => p.error = Some(e),
                }
            },
        );
        cx.notify();
    }
}
impl Render for GitPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let disabled = self.busy || !self.loaded;
        ui::page("git-page", "Git", cx).child(
            ui::body()
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child("控制当前项目的分支显示、提交和上传行为。"),
                )
                .when_some(self.error.clone(), |d, e| {
                    d.child(div().text_color(cx.theme().danger).child(e))
                })
                .child(
                    ui::card(cx)
                        .child(ui::row(
                            "分支前缀",
                            "创建新分支时默认使用的前缀。",
                            div().w(px(220.)).child(
                                Input::new(&self.prefix)
                                    .id("git-prefix")
                                    .accessibility_id("git-prefix")
                                    .disabled(disabled),
                            ),
                            cx,
                        ))
                        .child(ui::row(
                            "上传前确认",
                            "单分支上传和多项目同分支上传前弹出确认。",
                            Switch::new("git-confirm-push")
                                .checked(self.value.confirm_before_push)
                                .disabled(disabled)
                                .accessibility_label("上传前确认")
                                .on_click(cx.listener(|p, v, _, cx| {
                                    p.value.confirm_before_push = *v;
                                    cx.notify();
                                })),
                            cx,
                        ))
                        .child(ui::row(
                            "批量提交自动暂存",
                            "批量提交时默认暂存每个项目的全部 Git 变更。",
                            Switch::new("git-stage-all")
                                .checked(self.value.batch_stage_all)
                                .disabled(disabled)
                                .accessibility_label("批量提交自动暂存")
                                .on_click(cx.listener(|p, v, _, cx| {
                                    p.value.batch_stage_all = *v;
                                    cx.notify();
                                })),
                            cx,
                        ))
                        .child(
                            div()
                                .p_4()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child("提交说明")
                                .child(
                                    div()
                                        .text_xs()
                                        .child("保存本机提交信息偏好，供后续生成提交说明时使用。"),
                                )
                                .child(
                                    Textarea::new(&self.instructions)
                                        .h(px(160.))
                                        .accessibility_id("git-instructions")
                                        .disabled(disabled),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(
                            Button::new("git-reload")
                                .ghost()
                                .label("重新加载")
                                .disabled(self.busy)
                                .on_click(cx.listener(|p, _, w, cx| p.load(w, cx))),
                        )
                        .child(
                            Button::new("git-save")
                                .primary()
                                .label("保存")
                                .disabled(disabled)
                                .on_click(cx.listener(|p, _, w, cx| p.save(w, cx))),
                        ),
                ),
        )
    }
}
