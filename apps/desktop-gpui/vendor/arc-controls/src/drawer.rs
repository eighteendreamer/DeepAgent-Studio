//! Style-free contained right Drawer adaptation of Arc-rs 994c81e0 (MIT).
//! Arc owns presence, spring, rubber-band and fling math. Callers supply the
//! header/body and surface; there is no gallery backdrop, shadow or radius.
use arc_gpui::motion::{
    ArcPresence, ArcPresenceConfig, arc_spring, arc_spring_with_options, is_reduced_motion,
    motion_now, spring::SpringOptions,
};
use arc_gpui::tokens::ActiveArcTheme as _;
use arc_gpui::ui::overlay::drawer::{
    DrawerSide, drawer_exit_opacity, drawer_pan_offset, drawer_should_dismiss,
};
use gpui_kit::{prelude::*, *};
use std::{cell::RefCell, rc::Rc};
type Close = Rc<dyn Fn(&mut Window, &mut App)>;
type Outside = Rc<dyn Fn(&MouseDownEvent, &mut Window, &mut App)>;
#[derive(Clone)]
struct State {
    open: bool,
    epoch: usize,
    opened: f64,
    focus: FocusHandle,
    previous_focus: Option<FocusHandle>,
    bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    dragging: bool,
    start: Point<Pixels>,
    last: Point<Pixels>,
    last_at: f64,
    offset: f32,
    velocity: f32,
}
#[derive(IntoElement)]
pub struct Drawer {
    id: ElementId,
    open: bool,
    label: SharedString,
    width: f32,
    surface: Hsla,
    border: Hsla,
    header: AnyElement,
    body: AnyElement,
    close: Close,
    outside: Option<Outside>,
}
impl Drawer {
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        header: impl IntoElement,
        body: impl IntoElement,
        close: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            open: false,
            label: label.into(),
            width: 560.,
            surface: rgb(0xffffff).into(),
            border: rgb(0xe5e7eb).into(),
            header: header.into_any_element(),
            body: body.into_any_element(),
            close: Rc::new(close),
            outside: None,
        }
    }
    pub fn open(mut self, value: bool) -> Self {
        self.open = value;
        self
    }
    pub fn width(mut self, value: f32) -> Self {
        self.width = value;
        self
    }
    /// Let a contained host exclude its toolbar and nested overlays from outside dismissal.
    pub fn on_interact_outside(
        mut self,
        callback: impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.outside = Some(Rc::new(callback));
        self
    }
    pub fn colors(mut self, surface: Hsla, border: Hsla) -> Self {
        self.surface = surface;
        self.surface.a = 1.;
        self.border = border;
        self
    }
}
impl RenderOnce for Drawer {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let now = motion_now(cx);
        let reduced = is_reduced_motion(cx);
        let motion = cx.arc_theme().motion;
        let internal = w.use_keyed_state((self.id.clone(), "state"), cx, |_, cx| State {
            open: false,
            epoch: 0,
            opened: now,
            focus: cx.focus_handle(),
            previous_focus: None,
            bounds: Rc::new(RefCell::new(None)),
            dragging: false,
            start: point(px(0.), px(0.)),
            last: point(px(0.), px(0.)),
            last_at: now,
            offset: 0.,
            velocity: 0.,
        });
        if internal.read(cx).open != self.open {
            let previous = w.focused(cx);
            internal.update(cx, |s, _| {
                s.open = self.open;
                s.dragging = false;
                s.offset = 0.;
                if self.open {
                    s.epoch += 1;
                    s.opened = now;
                    s.previous_focus = previous;
                }
            });
            let s = internal.read(cx).clone();
            if self.open {
                s.focus.focus(w, cx);
            } else if let Some(f) = &s.previous_focus {
                f.focus(w, cx);
            }
        }
        let snap = internal.read(cx).clone();
        let presence = ArcPresence::new((self.id.clone(), "presence"), self.open)
            .animate_initial(false)
            .config(ArcPresenceConfig {
                enter_duration: motion.duration.standard,
                exit_duration: motion.duration.standard,
                enter_ease: motion.ease.enter,
                exit_ease: motion.ease.standard,
                fade_on_reduced_motion: true,
            })
            .sample(w, cx);
        // A zero-width anchor cannot intercept clicks in the page behind this
        // non-modal drawer. The explicitly sized panel extends left from it.
        let root = div().absolute().top_0().bottom_0().right_0().w(px(0.));
        if !presence.should_render() {
            return root;
        }
        let width = self.width.max(0.);
        let slide = if reduced {
            0.
        } else {
            arc_spring_with_options(
                (self.id.clone(), format!("slide-{}", snap.epoch)),
                if self.open { 0. } else { width },
                SpringOptions::new(motion.spring.smooth).with_initial_value(width),
                w,
                cx,
            )
            .value
        };
        let drag = if reduced {
            0.
        } else if snap.dragging {
            snap.offset
        } else {
            arc_spring((self.id.clone(), "drag"), 0., motion.spring.snappy, w, cx)
        };
        if snap.dragging && !reduced {
            let _ = arc_spring(
                (self.id.clone(), "drag"),
                snap.offset,
                motion.spring.snappy,
                w,
                cx,
            );
        }
        let bounds = snap.bounds.clone();
        let events = internal.clone();
        let close = self.close.clone();
        let on_outside = self.outside;
        let probe = canvas(
            move |rect, _, _| *bounds.borrow_mut() = Some(rect),
            move |_, _, w, _| {
                if snap.open {
                    let outside = events.clone();
                    let close_outside = close.clone();
                    w.on_mouse_event(move |e: &MouseDownEvent, phase, w, cx| {
                        if phase.bubble()
                            && motion_now(cx) - snap.opened > 0.05
                            && outside
                                .read(cx)
                                .bounds
                                .borrow()
                                .is_some_and(|b| !b.contains(&e.position))
                        {
                            if let Some(callback) = &on_outside {
                                callback(e, w, cx);
                            } else {
                                close_outside(w, cx);
                            }
                        }
                    });
                }
                if snap.dragging {
                    let moving = events.clone();
                    w.on_mouse_event(move |e: &MouseMoveEvent, phase, w, cx| {
                        if !phase.bubble() {
                            return;
                        }
                        let now = motion_now(cx);
                        moving.update(cx, |s, _| {
                            s.velocity = f32::from(e.position.x - s.last.x)
                                / (now - s.last_at).max(0.004) as f32;
                            s.last = e.position;
                            s.last_at = now;
                            s.offset = drawer_pan_offset(
                                DrawerSide::Right,
                                f32::from(e.position.x - s.start.x),
                            );
                        });
                        w.refresh();
                    });
                    let release = events.clone();
                    let close_release = close.clone();
                    w.on_mouse_event(move |_: &MouseUpEvent, phase, w, cx| {
                        if !phase.bubble() {
                            return;
                        }
                        let s = release.read(cx);
                        let dismiss =
                            drawer_should_dismiss(DrawerSide::Right, s.offset, s.velocity, width);
                        release.update(cx, |s, _| {
                            s.dragging = false;
                            s.offset = 0.;
                        });
                        if dismiss {
                            close_release(w, cx);
                        }
                        w.refresh();
                    });
                }
            },
        )
        .absolute()
        .inset_0();
        let drag_start = internal.clone();
        let header = div()
            .id((self.id.clone(), "header"))
            .flex_none()
            .w_full()
            .on_mouse_down(MouseButton::Left, move |e, w, cx| {
                if !reduced {
                    let now = motion_now(cx);
                    drag_start.update(cx, |s, _| {
                        s.dragging = true;
                        s.start = e.position;
                        s.last = e.position;
                        s.last_at = now;
                        s.offset = 0.;
                        s.velocity = 0.;
                    });
                    w.refresh();
                }
            })
            .child(self.header);
        let close_key = self.close;
        let panel = div()
            .id(self.id)
            .test_support()
            .role(Role::Dialog)
            .aria_label(self.label)
            .track_focus(&snap.focus)
            .absolute()
            .top_0()
            .bottom_0()
            .right(px(-slide - drag))
            .w(px(width))
            .flex()
            .flex_col()
            .overflow_hidden()
            .occlude()
            .border_l_1()
            .border_color(self.border)
            .bg(self.surface)
            .opacity(drawer_exit_opacity(self.open, presence.progress, reduced))
            .on_key_down(move |e, w, cx| {
                if e.keystroke.key == "escape" {
                    cx.stop_propagation();
                    close_key(w, cx);
                }
            })
            .child(probe)
            .child(header)
            .child(self.body);
        root.child(panel)
    }
}
