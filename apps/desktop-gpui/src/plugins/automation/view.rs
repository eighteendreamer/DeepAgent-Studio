use super::model::{text, Template};
use crate::backend::{self, automation};
use deepagent_app_core::ScheduledTaskView;
use gpui_kit::*;

pub struct AutomationPage {
    pub(super) tasks: Vec<ScheduledTaskView>,
    pub(super) loading: bool,
    pub(super) loaded: bool,
    pub(super) error: Option<String>,
    pub(super) busy: Option<String>,
    pub(super) pending_delete: Option<String>,
    pub(super) height: f32,
    pub(super) scroll: ScrollHandle,
    pub(super) focus: FocusHandle,
}
impl AutomationPage {
    pub fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut p = Self {
            tasks: Vec::new(),
            loading: false,
            loaded: false,
            error: None,
            busy: None,
            pending_delete: None,
            height: 880.,
            scroll: ScrollHandle::new(),
            focus: cx.focus_handle(),
        };
        p.load(w, cx);
        p
    }
    pub(super) fn load(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.loading = true;
        backend::run(w, cx, automation::list, |p, r, _, _| {
            p.loading = false;
            p.loaded = true;
            match r {
                Ok(tasks) => {
                    p.tasks = tasks;
                    p.error = None;
                }
                Err(error) => p.error = Some(error),
            }
        });
        cx.notify();
    }
    pub(super) fn create_template(
        &mut self,
        template: Template,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy.is_some() {
            return;
        }
        self.busy = Some(template.id.into());
        self.error = None;
        let prompt = text(&format!("prompts.{}", template.id)).to_string();
        backend::run(
            w,
            cx,
            move |s| automation::create(s, template.cron.into(), prompt, true),
            |p, r, w, cx| {
                p.busy = None;
                match r {
                    Ok(_) => {
                        crate::feedback::success(text("created"), w, cx);
                        p.load(w, cx);
                    }
                    Err(e) => {
                        p.error = Some(e.clone());
                        crate::feedback::error(e, w, cx);
                    }
                }
            },
        );
        cx.notify();
    }
    pub(super) fn remove(&mut self, id: String, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        if self.pending_delete.as_deref() != Some(&id) {
            self.pending_delete = Some(id);
            cx.notify();
            return;
        }
        self.busy = Some(id.clone());
        backend::run(
            w,
            cx,
            move |s| automation::delete(s, &id),
            |p, r, w, cx| {
                p.busy = None;
                match r {
                    Ok(_) => {
                        p.pending_delete = None;
                        crate::feedback::success(text("deleted"), w, cx);
                        p.load(w, cx);
                    }
                    Err(e) => {
                        p.error = Some(e.clone());
                        crate::feedback::error(e, w, cx);
                    }
                }
            },
        );
        cx.notify();
    }
}
