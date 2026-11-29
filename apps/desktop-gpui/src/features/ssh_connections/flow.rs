//! Shared UI orchestration over the original scoped SSH challenge protocol.
use super::{connection::ConnectionPhase, fields as f, view::ConnectionManager};
use deepagent_ssh::*;
use gpui_kit::{component::input::InputState, *};
mod challenge;
mod layout;
mod requests;
#[cfg(test)]
mod tests;
use challenge::Step;

pub(super) fn start(
    id: String,
    remote: bool,
    parent: WeakEntity<ConnectionManager>,
    dialogs: Entity<super::dialogs::Dialogs>,
    w: &mut Window,
    cx: &mut App,
) -> Entity<Flow> {
    cx.new(|cx| {
        let mut p = Flow {
            id,
            parent,
            dialogs,
            remote,
            shown: false,
            step: None,
            responses: Vec::new(),
            ack: false,
            busy: false,
            closed: false,
            error: None,
            attempt: None,
            generation: 0,
        };
        p.begin(w, cx);
        p
    })
}
pub(super) struct Flow {
    dialogs: Entity<super::dialogs::Dialogs>,
    shown: bool,
    id: String,
    parent: WeakEntity<ConnectionManager>,
    remote: bool,
    step: Option<Step>,
    responses: Vec<Entity<InputState>>,
    ack: bool,
    busy: bool,
    closed: bool,
    error: Option<String>,
    attempt: Option<String>,
    generation: u64,
}
impl Flow {
    #[cfg(test)]
    pub(super) fn response_values(&self, cx: &App) -> Vec<String> {
        self.responses.iter().map(|s| f::value(s, cx)).collect()
    }
    fn clear_responses(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        for field in &self.responses {
            field.update(cx, |s, cx| s.set_value("", w, cx));
        }
        self.responses.clear();
    }
    fn current(&self, cx: &Context<Self>) -> bool {
        self.parent.upgrade().is_some_and(|parent| {
            parent
                .read(cx)
                .flow
                .as_ref()
                .is_some_and(|flow| flow.entity_id() == cx.entity_id())
        })
    }
    fn publish(&self, phase: ConnectionPhase, cx: &mut Context<Self>) {
        let owner = cx.entity_id();
        let _ = self.parent.update(cx, |p, cx| {
            if p.flow.as_ref().is_some_and(|f| f.entity_id() == owner) {
                p.phase = phase;
                p.connection_error = self.error.clone();
                cx.notify();
            }
        });
    }
    fn dismiss(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.shown {
            self.shown = false;
            let owner = cx.entity_id();
            self.dialogs
                .update(cx, |d, cx| d.dismiss_view(owner, w, cx));
        }
    }
    /// Used by the owning page before replacing this flow. Does not reborrow it.
    pub(super) fn stop(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.closed {
            return;
        }
        self.closed = true;
        self.generation += 1;
        if !self.busy {
            if let Some(step) = self.step.take() {
                self.cleanup(step, w, cx);
            }
        }
        self.step = None;
        self.clear_responses(w, cx);
        self.dismiss(w, cx);
        cx.notify();
    }
    fn cancel(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.closed {
            return;
        }
        self.stop(w, cx);
        self.publish(ConnectionPhase::Cancelled, cx);
        let owner = cx.entity_id();
        let _ = self.parent.update(cx, |p, cx| {
            if p.flow.as_ref().is_some_and(|f| f.entity_id() == owner) {
                p.testing = None;
                cx.notify();
            }
        });
    }
    fn fail(&mut self, error: String, w: &mut Window, cx: &mut Context<Self>) {
        self.error = Some(error.clone());
        if let Some(step) = self.step.take() {
            self.cleanup(step, w, cx);
        }
        self.closed = true;
        self.clear_responses(w, cx);
        self.publish(ConnectionPhase::Failed, cx);
        crate::feedback::error(error.clone(), w, cx);
        let owner = cx.entity_id();
        let _ = self.parent.update(cx, |p, cx| {
            if p.flow.as_ref().is_some_and(|f| f.entity_id() == owner) {
                if !self.remote {
                    p.pending_result = Some((self.id.clone(), Err(error)));
                }
                p.testing = None;
                p.load(w, cx);
            }
        });
        self.dismiss(w, cx);
    }
    fn accept(
        &mut self,
        result: crate::backend::Result<SshConnectionAttempt>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.busy = false;
        if self.closed || !self.current(cx) {
            if let Ok(outcome) = result {
                if let Some(step) = Step::from_outcome(outcome) {
                    self.cleanup(step, w, cx);
                }
            }
            return;
        }
        self.ack = false;
        self.clear_responses(w, cx);
        self.generation += 1;
        let outcome = match result {
            Ok(v) => v,
            Err(e) => {
                self.fail(e, w, cx);
                return;
            }
        };
        let Some(step) = Step::from_outcome(outcome) else {
            self.step = None;
            self.verify(w, cx);
            return;
        };
        if let Err(error) = step.validate(&self.id, self.attempt.as_deref()) {
            self.cleanup(step, w, cx);
            self.fail(error, w, cx);
            return;
        }
        self.attempt = Some(step.ids().0);
        let phase = if matches!(step, Step::Host(_)) {
            ConnectionPhase::HostVerification
        } else {
            ConnectionPhase::Authentication
        };
        if let Step::Authentication(c) = &step {
            for prompt in &c.prompts {
                let field = f::input("", !prompt.echo, w, cx);
                cx.subscribe_in(&field, w, |p, _, event, w, cx| {
                    if matches!(
                        event,
                        gpui_kit::component::input::InputEvent::PressEnter { .. }
                    ) {
                        p.respond(None, w, cx);
                    }
                })
                .detach();
                self.responses.push(field);
            }
        }
        let expires = step.expires();
        let title = step.title();
        self.step = Some(step);
        self.publish(phase, cx);
        if !self.shown {
            self.shown = true;
            let view = cx.entity();
            let guard = view.clone();
            let close = view.downgrade();
            let mut spec = super::dialogs::Spec::new(title, 600.);
            spec.busy = std::rc::Rc::new(move |cx| guard.read(cx).busy);
            spec.close = Some(std::rc::Rc::new(move |w, cx| {
                let _ = close.update(cx, |p, cx| p.cancel(w, cx));
            }));
            self.dialogs.update(cx, |d, cx| d.push(view, spec, w, cx));
        } else {
            self.dialogs.update(cx, |d, cx| d.title(title, cx));
        }
        if let Some(field) = self.responses.first() {
            field.read(cx).focus_handle(cx).focus(w, cx);
        }
        let generation = self.generation;
        cx.spawn_in(w, async move |flow, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(
                    (expires - now()).max(0) as u64
                ))
                .await;
            let _ = flow.update_in(cx, |p, w, cx| {
                if !p.closed && p.generation == generation && !p.busy {
                    p.fail("确认已过期，请重新连接".into(), w, cx);
                }
            });
        })
        .detach();
        cx.notify();
    }
}
fn now() -> i64 {
    use deepagent_core::clock::{Clock, SystemClock};
    SystemClock.now().as_millis()
}
