//! Connection-owned modal stack. No SSH state or business rules live in the host.
use gpui_kit::{prelude::*, *};
use std::rc::Rc;
type Footer = Rc<dyn Fn(&App) -> AnyElement>;
type Guard = Rc<dyn Fn(&App) -> bool>;
type Close = Rc<dyn Fn(&mut Window, &mut App)>;
struct Entry {
    id: u64,
    title: String,
    body: AnyView,
    footer: Option<Footer>,
    width: f32,
    dim: bool,
    busy: Guard,
    close: Option<Close>,
    focus: FocusHandle,
    previous: Option<FocusHandle>,
    open: bool,
}
#[derive(Default)]
pub(super) struct Dialogs {
    entries: Vec<Entry>,
    next: u64,
}
pub(super) struct Spec {
    pub title: &'static str,
    pub width: f32,
    pub dim: bool,
    pub footer: Option<Footer>,
    pub busy: Guard,
    pub close: Option<Close>,
}
impl Spec {
    pub fn new(title: &'static str, width: f32) -> Self {
        Self {
            title,
            width,
            dim: false,
            footer: None,
            busy: Rc::new(|_| false),
            close: None,
        }
    }
}
impl Dialogs {
    pub fn push<V: Render + 'static>(
        &mut self,
        body: Entity<V>,
        spec: Spec,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.next += 1;
        let focus = cx.focus_handle();
        let previous = w.focused(cx);
        focus.focus(w, cx);
        cx.observe(&body, |_, _, cx| cx.notify()).detach();
        self.entries.push(Entry {
            id: self.next,
            title: spec.title.into(),
            body: body.into(),
            footer: spec.footer,
            width: spec.width,
            dim: spec.dim,
            busy: spec.busy,
            close: spec.close,
            focus,
            previous,
            open: true,
        });
        cx.notify();
    }
    pub fn close(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.entries.last().is_none_or(|e| (e.busy)(cx)) {
            return;
        }
        self.dismiss(w, cx);
    }
    /// Completion paths already own their form, so do not reborrow it through its guard.
    pub fn dismiss(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.entries.last_mut() else {
            return;
        };
        if !entry.open {
            return;
        }
        entry.open = false;
        let id = entry.id;
        if let Some(close) = entry.close.clone() {
            w.defer(cx, move |w, cx| close(w, cx));
        }
        if let Some(previous) = entry.previous.clone() {
            previous.focus(w, cx);
        }
        cx.spawn_in(w, async move |p, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(240))
                .await;
            let _ = p.update(cx, |p, cx| {
                p.entries.retain(|e| e.id != id);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }
    pub fn title(&mut self, title: &str, cx: &mut Context<Self>) {
        if let Some(e) = self.entries.last_mut() {
            e.title = title.into();
            cx.notify();
        }
    }
    #[cfg(test)]
    pub fn is_open(&self) -> bool {
        self.entries.iter().any(|e| e.open)
    }
    #[cfg(test)]
    pub fn top<V: 'static>(&self) -> Entity<V> {
        self.entries
            .iter()
            .rev()
            .find(|e| e.open)
            .expect("open dialog")
            .body
            .clone()
            .downcast::<V>()
            .expect("dialog type")
    }
}
impl Render for Dialogs {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut layers = div();
        let len = self.entries.len();
        for (i, e) in self.entries.iter().enumerate() {
            let owner = cx.entity().downgrade();
            let mut dialog = arc_controls::Dialog::new(
                ("ssh-modal", e.id),
                e.title.clone(),
                e.body.clone(),
                e.focus.clone(),
                move |w, cx| {
                    let _ = owner.update(cx, |p, cx| p.close(w, cx));
                },
            )
            .width(e.width)
            .dim(e.dim)
            .busy((e.busy)(cx))
            .active(i + 1 == len)
            .open(e.open)
            .layer(i);
            if let Some(footer) = &e.footer {
                dialog = dialog.footer(footer(cx));
            }
            layers = layers.child(dialog);
        }
        layers
    }
}
