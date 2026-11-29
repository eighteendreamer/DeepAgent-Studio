//! Shared connection modal stack, scoped to its embedding page.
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
    pub footer: Option<Footer>,
    pub busy: Guard,
    pub close: Option<Close>,
}
impl Spec {
    pub fn new(title: &'static str, width: f32) -> Self {
        Self {
            title,
            width,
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
            busy: spec.busy,
            close: spec.close,
            focus,
            previous,
            open: true,
        });
        cx.notify();
    }
    pub fn close(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self
            .entries
            .iter()
            .rev()
            .find(|e| e.open)
            .is_none_or(|e| (e.busy)(cx))
        {
            return;
        }
        self.dismiss(w, cx);
    }
    pub fn dismiss_view(&mut self, owner: EntityId, w: &mut Window, cx: &mut Context<Self>) {
        if self
            .entries
            .iter()
            .rev()
            .find(|e| e.open)
            .is_some_and(|e| e.body.entity_id() == owner)
        {
            self.dismiss(w, cx);
        }
    }
    /// Completion paths already own their form, so do not reborrow it through its guard.
    pub fn dismiss(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.entries.iter_mut().rev().find(|e| e.open) else {
            return;
        };
        entry.open = false;
        let id = entry.id;
        if let Some(close) = entry.close.clone() {
            w.defer(cx, move |w, cx| close(w, cx));
        }
        let previous = entry.previous.clone();
        // A replaced import/editor may no longer own a rendered focus path.
        // Return to the surviving parent modal; only the outer modal restores
        // focus to its page trigger.
        let restore = self
            .entries
            .iter()
            .rev()
            .find(|e| e.open)
            .map(|e| e.focus.clone())
            .or(previous);
        if let Some(restore) = restore {
            restore.focus(w, cx);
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
        if let Some(e) = self.entries.iter_mut().rev().find(|e| e.open) {
            e.title = title.into();
            cx.notify();
        }
    }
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
        let mut layers = div().absolute().inset_0();
        let active = self.entries.iter().rposition(|e| e.open);
        for (i, e) in self.entries.iter().enumerate() {
            // Suspend the selector while editing/importing; do not stack backdrops.
            // Closing layers retain their exit animation above the restored parent.
            if e.open && Some(i) != active {
                continue;
            }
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
            .busy((e.busy)(cx))
            .active(Some(i) == active)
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
