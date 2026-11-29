//! Compact Arc dialog adaptation (MIT). Motion and offsets come from the published SDK.
//! The application owns the stack, busy guard, close lifecycle and focus restoration.
use arc_gpui::{
    motion::{
        ArcPresence, ArcPresenceConfig, arc_spring_with_options, is_reduced_motion,
        spring::SpringOptions,
    },
    tokens::ActiveArcTheme as _,
    ui::overlay::dialog::dialog_card_y_offset,
};
use gpui_kit::{
    base::{FocusTrapElement, StyledExt as _},
    prelude::*,
    *,
};
use std::rc::Rc;
type CloseHandler = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct Dialog {
    id: ElementId,
    title: SharedString,
    body: AnyElement,
    footer: Option<AnyElement>,
    width: f32,
    open: bool,
    active: bool,
    busy: bool,
    dim: bool,
    focus: FocusHandle,
    layer: usize,
    close: CloseHandler,
}
impl Dialog {
    pub fn new(
        id: impl Into<ElementId>,
        title: impl Into<SharedString>,
        body: impl IntoElement,
        focus: FocusHandle,
        close: impl Fn(&mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            body: body.into_any_element(),
            footer: None,
            width: 460.,
            open: true,
            active: true,
            busy: false,
            dim: false,
            focus,
            layer: 0,
            close: Rc::new(close),
        }
    }
    pub fn footer(mut self, footer: impl IntoElement) -> Self {
        self.footer = Some(footer.into_any_element());
        self
    }
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }
    pub fn open(mut self, open: bool) -> Self {
        self.open = open;
        self
    }
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }
    pub fn busy(mut self, busy: bool) -> Self {
        self.busy = busy;
        self
    }
    pub fn dim(mut self, dim: bool) -> Self {
        self.dim = dim;
        self
    }
    pub fn layer(mut self, layer: usize) -> Self {
        self.layer = layer;
        self
    }
}
impl RenderOnce for Dialog {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.arc_theme().clone();
        let reduced = is_reduced_motion(cx);
        let presence = ArcPresence::new((self.id.clone(), "card"), self.open)
            .animate_initial(true)
            .config(ArcPresenceConfig {
                enter_duration: theme.motion.duration.fast,
                exit_duration: theme.motion.duration.fast,
                enter_ease: theme.motion.ease.enter,
                exit_ease: theme.motion.ease.standard,
                fade_on_reduced_motion: true,
            })
            .sample(w, cx);
        let mut root = div().relative();
        if !presence.should_render() {
            return root;
        }
        let viewport = w.viewport_size();
        let offset = if reduced {
            0.
        } else {
            let spring = arc_spring_with_options(
                (self.id.clone(), "y"),
                if self.open { 0. } else { 8. },
                SpringOptions::new(theme.motion.spring.smooth).with_initial_value(8.),
                w,
                cx,
            );
            dialog_card_y_offset(self.open, spring.value, presence.progress, false)
        };
        let active = self.active && self.open;
        let close_key = self.close.clone();
        let busy = self.busy;
        let footer = self.footer;
        let card = div()
            .id(self.id.clone())
            .test_support()
            .role(Role::Dialog)
            .aria_label(self.title.clone())
            .w(px(self
                .width
                .min((f32::from(viewport.width) - 32.).max(240.))))
            .max_h(viewport.height * 0.9)
            .min_h_0()
            .flex()
            .flex_col()
            .mt(px(offset))
            .rounded(px(16.))
            .border_1()
            .border_color(theme.colors.border)
            .bg(theme.colors.surface_raised)
            .text_color(theme.colors.foreground)
            .opacity(presence.progress.clamp(0., 1.))
            .track_focus(&self.focus)
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_key_down(move |e, w, cx| {
                if active && e.keystroke.key == "escape" {
                    cx.stop_propagation();
                    if !busy {
                        close_key(w, cx);
                    }
                }
            })
            .child(
                div()
                    .flex_shrink_0()
                    .px(px(24.))
                    .pt(px(16.))
                    .pb(px(12.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().text_size(px(17.)).font_semibold().child(self.title))
                    .child(
                        crate::Button::new((self.id.clone(), "close"))
                            .variant(crate::ButtonVariant::Ghost)
                            .size(crate::ButtonSize::Sm)
                            .icon(assets::IconName::X)
                            .accessibility_label("关闭")
                            .disabled(self.busy || !active)
                            .on_click(move |_, w, cx| (self.close)(w, cx)),
                    ),
            )
            .child(
                div()
                    .id((self.id.clone(), "scroll"))
                    .test_support()
                    .min_h_0()
                    .flex_shrink_1()
                    .overflow_y_scroll()
                    .px(px(24.))
                    .pt(px(4.))
                    .pb(px(16.))
                    .child(self.body),
            )
            .when_some(footer, |d, footer| {
                d.child(
                    div()
                        .flex_shrink_0()
                        .border_t_1()
                        .border_color(theme.colors.border)
                        .px(px(24.))
                        .py(px(12.))
                        .child(footer),
                )
            });
        let card = if active {
            card.focus_trap(self.id.clone(), &self.focus)
                .into_any_element()
        } else {
            card.into_any_element()
        };
        let layer = div()
            .w(viewport.width)
            .h(viewport.height)
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .when(self.dim, |d| {
                d.bg(hsla(0., 0., 0., 0.2 * presence.progress))
            })
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(card);
        // Window coordinates avoid an initial frame offset from the page slot.
        let layer = anchored()
            .position_mode(AnchoredPositionMode::Window)
            .position(point(px(0.), px(0.)))
            .child(layer);
        // Arc Select menus use priority 20; dialogs must sit below their child popups.
        root = root.child(deferred(layer).with_priority(10 + self.layer));
        root
    }
}
