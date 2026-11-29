use super::model::{normalize_prefix, GitPreferences};
use crate::backend;
use gpui_kit::{
    component::input::{InputState, TextareaState},
    *,
};

pub struct GitPage {
    pub(super) value: GitPreferences,
    pub(super) prefix: Entity<InputState>,
    pub(super) instructions: Entity<TextareaState>,
    pub(super) busy: bool,
    pub(super) loaded: bool,
    pub(super) error: Option<String>,
}
impl GitPage {
    pub fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut page = Self {
            value: GitPreferences::default(),
            prefix: cx.new(|cx| InputState::new(w, cx).placeholder("codex/")),
            instructions: cx.new(|cx| {
                TextareaState::new(w, cx)
                    .rows(4)
                    .soft_wrap(true)
                    .placeholder("例如：提交信息使用中文，首行不超过 50 个字。")
            }),
            busy: false,
            loaded: false,
            error: None,
        };
        page.load(w, cx);
        page
    }
    fn matches(&self, v: &GitPreferences, cx: &App) -> bool {
        self.prefix.read(cx).value().as_ref() == v.branch_prefix
            && self.instructions.read(cx).value().as_ref() == v.commit_instructions
            && self.value.confirm_before_push == v.confirm_before_push
            && self.value.batch_stage_all == v.batch_stage_all
    }
    pub(super) fn load(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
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
        cx.notify();
    }
    pub(super) fn save(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || !self.loaded {
            return;
        }
        let source = GitPreferences {
            branch_prefix: self.prefix.read(cx).value().to_string(),
            commit_instructions: self.instructions.read(cx).value().to_string(),
            ..self.value.clone()
        };
        let value = GitPreferences {
            branch_prefix: normalize_prefix(&source.branch_prefix),
            ..source.clone()
        };
        self.busy = true;
        self.error = None;
        backend::run(
            w,
            cx,
            move |s| {
                s.save_ui_preferences("git", &value)?;
                Ok(value)
            },
            move |p, r, w, cx| {
                p.busy = false;
                match r {
                    Ok(v) => {
                        let unchanged = p.matches(&source, cx);
                        if unchanged {
                            p.value = v.clone();
                            p.prefix
                                .update(cx, |s, cx| s.set_value(v.branch_prefix, w, cx));
                        }
                        p.error = None;
                        crate::feedback::success("已保存", w, cx);
                    }
                    Err(e) => {
                        crate::feedback::error(e.clone(), w, cx);
                        p.error = Some(e);
                    }
                }
            },
        );
        cx.notify();
    }
}
