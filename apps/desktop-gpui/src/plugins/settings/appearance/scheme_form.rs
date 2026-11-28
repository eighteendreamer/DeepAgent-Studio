//! Shared dialog presentation and acknowledgement handling; no independent settings store.
use crate::{feedback, theme};
use arc_controls::{Button, ButtonSize, ButtonVariant};
use gpui_kit::{
    component::{ActiveTheme, WindowExt},
    prelude::*,
    *,
};

pub(super) struct Submission {
    pub owner: Entity<theme::Controller>,
    pub waiting: bool,
    pub error: Option<String>,
}
impl Submission {
    pub fn new(owner: Entity<theme::Controller>) -> Self {
        Self {
            owner,
            waiting: false,
            error: None,
        }
    }
    pub fn busy(&self, cx: &App) -> bool {
        self.waiting || self.owner.read(cx).busy
    }
    pub fn submit(
        &mut self,
        edit: impl FnOnce(&mut theme::model::ThemeState) -> theme::model::Result<()>,
        w: &mut Window,
        cx: &mut App,
    ) {
        if self.busy(cx) {
            return;
        }
        match self.owner.update(cx, |s, cx| s.change(edit, w, cx)) {
            Ok(()) => {
                self.waiting = true;
                self.error = None;
            }
            Err(error) => self.error = Some(error),
        }
    }
    /// A successful in-memory edit is not success until the shared controller acknowledges disk.
    pub fn settle(&mut self, success: &'static str, w: &mut Window, cx: &mut App) {
        if !self.waiting || self.owner.read(cx).busy {
            return;
        }
        self.waiting = false;
        self.error = self.owner.read(cx).error.clone();
        if self.error.is_none() {
            w.close_dialog(cx);
            feedback::success(success, w, cx);
        }
    }
}

pub(super) fn error(message: Option<&str>, cx: &App) -> impl IntoElement {
    div()
        .id("appearance-dialog-error")
        .test_support()
        .aria_label(message.unwrap_or_default().to_string())
        .text_sm()
        .text_color(cx.theme().danger)
        .when_some(message, |d, message| d.child(message.to_string()))
}

pub(super) fn footer(
    busy: bool,
    disabled: bool,
    label: &'static str,
    submit: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    div()
        .flex()
        .justify_end()
        .gap_2()
        .child(
            Button::new("appearance-dialog-cancel")
                .variant(ButtonVariant::Secondary)
                .size(ButtonSize::Sm)
                .label("取消")
                .disabled(busy)
                .on_click(|_, w, cx| w.close_dialog(cx)),
        )
        .child(
            Button::new("appearance-dialog-submit")
                .variant(ButtonVariant::Primary)
                .size(ButtonSize::Sm)
                .label(if busy { "保存中…" } else { label })
                .loading(busy)
                .disabled(disabled || busy)
                .on_click(submit),
        )
}
