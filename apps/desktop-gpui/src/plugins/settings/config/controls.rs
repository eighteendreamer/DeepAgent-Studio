//! 配置页专用的简约紧凑版 Arc 动效控件。
//!
//! 保留 Arc 的物理弹簧、颜色插值与弹出交互手感，同时收敛为桌面设置页的紧凑尺寸：
//! - 紧凑弹簧开关：36×20px 轨道、14px 滑块、按压拉伸与弹簧滑行；
//! - 紧凑动效按钮：28px 高度、按压缩放弹簧与加载旋转弧；
//! - 紧凑双行下拉菜单：28px 触发器 + 旋转箭头 + 浮层弹出动画 + 完整折行的双行描述选项。

use std::{cell::RefCell, rc::Rc, time::Duration};

use arc_gpui::motion::{
    arc_spring, arc_transition, is_reduced_motion, motion_now, scaled_bounds, ArcPresence,
    CubicBezier, TransformOrigin,
};
use arc_gpui::tokens::{oklab_mix, ActiveArcTheme as _, Radii, Shadows, SpringSpec};
use gpui_kit::{
    assets::IconName,
    base::{Button as BaseButton, Switch as BaseSwitch},
    canvas,
    component::{ActiveTheme, Icon},
    deferred, div, point,
    prelude::*,
    px, quad, App, BorderStyle, Bounds, ClickEvent, Corners, Edges, ElementId, FocusHandle,
    FontWeight, Hsla, IntoElement, KeyDownEvent, KeyUpEvent, MouseButton, MouseDownEvent,
    ParentElement, PathBuilder, Pixels, RenderOnce, Role, SharedString, Styled,
    TestSupportExt as _, Window,
};

// ============================================================================
// 紧凑弹簧开关（36×20px，与旧版 w-9 h-5 一致）
// ============================================================================

const SWITCH_TRACK_W: f32 = 36.0;
const SWITCH_TRACK_H: f32 = 20.0;
const SWITCH_PADDING: f32 = 3.0;
const SWITCH_THUMB: f32 = 14.0;
const SWITCH_TRAVEL: f32 = SWITCH_TRACK_W - 2.0 * SWITCH_PADDING - SWITCH_THUMB;
const SWITCH_STRETCH: f32 = 4.0;
const SWITCH_GLIDE: SpringSpec = SpringSpec::visual(0.28, 0.0);

type SwitchChangeHandler = Rc<dyn Fn(&bool, &mut Window, &mut App)>;

#[derive(Clone, Copy, Default)]
struct SwitchState {
    pressed: bool,
    hovered: bool,
}

#[derive(IntoElement)]
pub(super) struct CompactSwitch {
    id: ElementId,
    checked: bool,
    disabled: bool,
    accessibility_label: Option<SharedString>,
    on_checked_change: Option<SwitchChangeHandler>,
}

impl CompactSwitch {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            checked: false,
            disabled: false,
            accessibility_label: None,
            on_checked_change: None,
        }
    }

    pub fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn accessibility_label(mut self, label: impl Into<SharedString>) -> Self {
        self.accessibility_label = Some(label.into());
        self
    }

    pub fn on_checked_change(
        mut self,
        handler: impl Fn(&bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_checked_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for CompactSwitch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.arc_theme().clone();
        let colors = theme.colors;
        let motion = theme.motion;
        let reduced = is_reduced_motion(cx);

        let state_id = ElementId::NamedChild(self.id.clone().into(), "__compact-switch".into());
        let state = window.use_keyed_state(state_id, cx, |_, _| SwitchState::default());
        let snap = *state.read(cx);

        let on = self.checked;
        let disabled = self.disabled;
        let extra = if snap.pressed && !reduced && !disabled {
            SWITCH_STRETCH
        } else {
            0.0
        };
        let target_x = if on { SWITCH_TRAVEL - extra } else { 0.0 };
        let target_w = SWITCH_THUMB + extra;

        let thumb_x = if reduced {
            target_x
        } else {
            arc_spring(
                (self.id.clone(), "thumb-x"),
                target_x,
                SWITCH_GLIDE,
                window,
                cx,
            )
        };
        let thumb_w = if reduced {
            target_w
        } else {
            arc_spring(
                (self.id.clone(), "thumb-w"),
                target_w,
                motion.spring.snappy,
                window,
                cx,
            )
        };
        let track_on_opacity = if reduced {
            if on {
                1.0
            } else {
                0.0
            }
        } else {
            arc_transition(
                (self.id.clone(), "track-on"),
                if on { 1.0 } else { 0.0 },
                motion.duration.standard,
                motion.ease.standard,
                window,
                cx,
            )
        };
        let hover_t = if reduced {
            if snap.hovered && !on && !disabled {
                1.0
            } else {
                0.0
            }
        } else {
            arc_transition(
                (self.id.clone(), "track-hover"),
                if snap.hovered && !on && !disabled {
                    1.0
                } else {
                    0.0
                },
                motion.duration.fast,
                motion.ease.standard,
                window,
                cx,
            )
        };

        let track_bg = oklab_mix(colors.control_track_hover, colors.control_track, hover_t);
        let on_bg = cx.theme().primary;
        let drawn_x = thumb_x.clamp(0.0, SWITCH_TRACK_W - 2.0 * SWITCH_PADDING - thumb_w);

        let on_change = self.on_checked_change;
        let st_hover = state.clone();
        let st_down = state.clone();
        let st_up = state.clone();
        let st_up_out = state.clone();

        let mut base = BaseSwitch::new(self.id)
            .checked(on)
            .disabled(disabled)
            .on_change(move |next, _, window, cx| {
                if let Some(cb) = &on_change {
                    cb(&next, window, cx);
                }
                window.refresh();
            });
        if let Some(label) = self.accessibility_label {
            base = base.accessibility_label(label);
        }

        base.flex()
            .items_center()
            .flex_shrink_0()
            .when(disabled, |d| d.opacity(0.5))
            .when(!disabled, |d| d.cursor_pointer())
            .on_hover(move |hovered, window, cx| {
                st_hover.update(cx, |s, _| {
                    s.hovered = *hovered;
                    if !*hovered {
                        s.pressed = false;
                    }
                });
                window.refresh();
            })
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                if !disabled {
                    st_down.update(cx, |s, _| s.pressed = true);
                    window.refresh();
                }
            })
            .on_mouse_up(MouseButton::Left, move |_, window, cx| {
                st_up.update(cx, |s, _| s.pressed = false);
                window.refresh();
            })
            .on_mouse_up_out(MouseButton::Left, move |_, window, cx| {
                st_up_out.update(cx, |s, _| s.pressed = false);
                window.refresh();
            })
            .child(
                div()
                    .relative()
                    .flex_none()
                    .w(px(SWITCH_TRACK_W))
                    .h(px(SWITCH_TRACK_H))
                    .rounded(Radii::PILL)
                    .bg(track_bg)
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(Radii::PILL)
                            .bg(on_bg)
                            .opacity(track_on_opacity),
                    )
                    .child(
                        div()
                            .absolute()
                            .top(px(SWITCH_PADDING))
                            .left(px(SWITCH_PADDING + drawn_x))
                            .w(px(thumb_w))
                            .h(px(SWITCH_THUMB))
                            .rounded(Radii::PILL)
                            .bg(colors.control_thumb_on)
                            .shadow(Shadows::control_thumb(theme.mode)),
                    ),
            )
    }
}

// ============================================================================
// 紧凑动效按钮（28px 高度、按压缩放弹簧 + 加载旋转弧）
// ============================================================================

const BUTTON_HEIGHT: f32 = 28.0;
const BUTTON_RADIUS: f32 = 8.0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum CompactButtonKind {
    Secondary,
    Ghost,
    Danger,
}

type ButtonClickHandler = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

#[derive(Clone, Copy, Default)]
struct ButtonState {
    pressed: bool,
    hovered: bool,
}

fn paint_spinner_arc(
    center_x: f32,
    center_y: f32,
    radius: f32,
    angle_rad: f32,
    color: Hsla,
    window: &mut Window,
) {
    let steps = 18usize;
    let sweep = std::f32::consts::TAU * 0.72;
    let mut builder = PathBuilder::stroke(px(1.6));
    for i in 0..=steps {
        let a = angle_rad + sweep * (i as f32 / steps as f32);
        let p = point(
            px(center_x + radius * a.cos()),
            px(center_y + radius * a.sin()),
        );
        if i == 0 {
            builder.move_to(p);
        } else {
            builder.line_to(p);
        }
    }
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

#[derive(IntoElement)]
pub(super) struct CompactButton {
    id: ElementId,
    kind: CompactButtonKind,
    label: SharedString,
    icon_start: Option<IconName>,
    icon_end: Option<IconName>,
    loading: bool,
    disabled: bool,
    on_click: Option<ButtonClickHandler>,
}

impl CompactButton {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            kind: CompactButtonKind::Secondary,
            label: label.into(),
            icon_start: None,
            icon_end: None,
            loading: false,
            disabled: false,
            on_click: None,
        }
    }

    pub fn kind(mut self, kind: CompactButtonKind) -> Self {
        self.kind = kind;
        self
    }

    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon_start = Some(icon);
        self
    }

    pub fn icon_end(mut self, icon: IconName) -> Self {
        self.icon_end = Some(icon);
        self
    }

    pub fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for CompactButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let arc_theme = cx.arc_theme().clone();
        let motion = arc_theme.motion;
        let reduced = is_reduced_motion(cx);
        let now = motion_now(cx);
        let inert = self.disabled || self.loading;

        let state_id = ElementId::NamedChild(self.id.clone().into(), "__compact-btn".into());
        let state = window.use_keyed_state(state_id, cx, |_, _| ButtonState::default());
        let snap = *state.read(cx);

        let scale = if reduced {
            1.0
        } else {
            arc_spring(
                (self.id.clone(), "press-scale"),
                if !inert && snap.pressed { 0.965 } else { 1.0 },
                motion.spring.snappy,
                window,
                cx,
            )
        };
        let hover_t = if reduced {
            if !inert && (snap.hovered || snap.pressed) {
                1.0
            } else {
                0.0
            }
        } else {
            arc_transition(
                (self.id.clone(), "hover-t"),
                if !inert && (snap.hovered || snap.pressed) {
                    1.0
                } else {
                    0.0
                },
                motion.duration.fast,
                motion.ease.standard,
                window,
                cx,
            )
        };

        let kit_theme = cx.theme();
        let (bg, border, fg) = match self.kind {
            CompactButtonKind::Secondary => {
                let base_bg = kit_theme.muted;
                let hover_bg = kit_theme.secondary_hover;
                let bg = oklab_mix(hover_bg, base_bg, hover_t);
                let fg = if self.disabled {
                    kit_theme.muted_foreground
                } else {
                    kit_theme.foreground
                };
                (bg, kit_theme.border, fg)
            }
            CompactButtonKind::Ghost => {
                let base_bg = Hsla::transparent_black();
                let hover_bg = kit_theme.muted;
                let bg = oklab_mix(hover_bg, base_bg, hover_t);
                let fg = if self.disabled {
                    kit_theme.muted_foreground
                } else {
                    oklab_mix(kit_theme.foreground, kit_theme.muted_foreground, hover_t)
                };
                (bg, Hsla::transparent_black(), fg)
            }
            CompactButtonKind::Danger => {
                let base_bg = crate::theme::card(cx);
                let hover_bg = kit_theme.danger.opacity(0.08);
                let bg = oklab_mix(hover_bg, base_bg, hover_t);
                let border = oklab_mix(kit_theme.danger.opacity(0.55), kit_theme.border, hover_t);
                let fg = if self.disabled {
                    kit_theme.danger.opacity(0.5)
                } else {
                    kit_theme.danger
                };
                (bg, border, fg)
            }
        };

        let backdrop = canvas(
            |_, _, _| {},
            move |rect, _, window, _| {
                let paint_rect = scaled_bounds(rect, scale, scale, TransformOrigin::CENTER);
                if bg.a > 0.0 || border.a > 0.0 {
                    window.paint_quad(quad(
                        paint_rect,
                        Corners::all(px(BUTTON_RADIUS)),
                        bg,
                        Edges::all(if border.a > 0.0 { px(1.0) } else { px(0.0) }),
                        border,
                        BorderStyle::Solid,
                    ));
                }
            },
        )
        .absolute()
        .inset_0();

        let spinner = if self.loading {
            let spin_angle = if reduced {
                0.0
            } else {
                window.request_animation_frame();
                ((now % 0.7) / 0.7) as f32 * std::f32::consts::TAU
            };
            Some(
                canvas(
                    |_, _, _| {},
                    move |rect, _, window, _| {
                        let cx_pt = f32::from(rect.origin.x + rect.size.width * 0.5);
                        let cy_pt = f32::from(rect.origin.y + rect.size.height * 0.5);
                        paint_spinner_arc(cx_pt, cy_pt, 5.0, spin_angle, fg, window);
                    },
                )
                .size(px(13.))
                .flex_none(),
            )
        } else {
            None
        };

        let is_loading = self.loading;
        let is_disabled = self.disabled;
        let on_click = self.on_click;
        let st_hover = state.clone();
        let st_down = state.clone();
        let st_up = state.clone();
        let st_out = state.clone();

        let mut base = BaseButton::new(self.id)
            .disabled(self.disabled)
            .accessibility_label(self.label.clone());
        if let Some(cb) = on_click {
            base = base.on_click(move |event, window, cx| {
                if is_loading || is_disabled {
                    return;
                }
                cb(event, window, cx);
            });
        }

        base.relative()
            .flex()
            .items_center()
            .justify_center()
            .flex_shrink_0()
            .h(px(BUTTON_HEIGHT))
            .px(px(10.))
            .gap(px(5.))
            .rounded(px(BUTTON_RADIUS))
            .text_size(px(12.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(fg)
            .when(self.disabled, |d| d.opacity(0.55))
            .when(!inert, |d| d.cursor_pointer())
            .on_hover(move |hovered, window, cx| {
                st_hover.update(cx, |s, _| {
                    s.hovered = *hovered;
                    if !*hovered {
                        s.pressed = false;
                    }
                });
                window.refresh();
            })
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                if !inert {
                    st_down.update(cx, |s, _| s.pressed = true);
                    window.refresh();
                }
            })
            .on_mouse_up(MouseButton::Left, move |_, window, cx| {
                st_up.update(cx, |s, _| s.pressed = false);
                window.refresh();
            })
            .on_mouse_up_out(MouseButton::Left, move |_, window, cx| {
                st_out.update(cx, |s, _| s.pressed = false);
                window.refresh();
            })
            .child(backdrop)
            .when_some(spinner, |d, sp| d.child(sp))
            .when(self.icon_start.is_some() && !self.loading, |d| {
                d.child(
                    Icon::new(self.icon_start.unwrap())
                        .size(px(13.))
                        .text_color(fg)
                        .flex_none(),
                )
            })
            .child(div().whitespace_nowrap().child(self.label))
            .when_some(self.icon_end, |d, icon| {
                d.child(Icon::new(icon).size(px(12.)).text_color(fg).flex_none())
            })
    }
}

// ============================================================================
// 紧凑双行下拉选择器（28px 触发器 + Arc 旋转箭头与浮层动效 + 完整双行描述）
// ============================================================================

const SELECT_TRIGGER_H: f32 = 28.0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SelectAlign {
    Start,
    End,
}

#[derive(Clone)]
pub(super) struct SelectItem {
    pub value: SharedString,
    pub label: SharedString,
    pub description: Option<SharedString>,
}

impl SelectItem {
    pub fn new(value: impl Into<SharedString>, label: impl Into<SharedString>) -> Self {
        Self {
            value: value.into(),
            label: label.into(),
            description: None,
        }
    }

    pub fn description(mut self, desc: impl Into<SharedString>) -> Self {
        self.description = Some(desc.into());
        self
    }
}

type SelectChangeHandler = Rc<dyn Fn(&SharedString, &mut Window, &mut App)>;

#[derive(Clone)]
struct SelectState {
    open: bool,
    opened_at_secs: f64,
    hovered_idx: Option<usize>,
    trigger_hovered: bool,
    trigger_pressed: bool,
    trigger_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    menu_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    focus_handle: FocusHandle,
}

impl SelectState {
    fn new(focus_handle: FocusHandle) -> Self {
        Self {
            open: false,
            opened_at_secs: f64::NEG_INFINITY,
            hovered_idx: None,
            trigger_hovered: false,
            trigger_pressed: false,
            trigger_bounds: Rc::new(RefCell::new(None)),
            menu_bounds: Rc::new(RefCell::new(None)),
            focus_handle,
        }
    }
}

fn paint_chevron(cx: f32, cy: f32, angle_deg: f32, color: Hsla, window: &mut Window) {
    let rad = angle_deg.to_radians();
    let cos_a = rad.cos();
    let sin_a = rad.sin();
    let pts = [(-3.5_f32, -1.75_f32), (0.0, 1.75), (3.5, -1.75)];
    let mut builder = PathBuilder::stroke(px(1.5));
    for (i, (lx, ly)) in pts.iter().enumerate() {
        let rx = cx + lx * cos_a - ly * sin_a;
        let ry = cy + lx * sin_a + ly * cos_a;
        let p = point(px(rx), px(ry));
        if i == 0 {
            builder.move_to(p);
        } else {
            builder.line_to(p);
        }
    }
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

fn paint_check(cx: f32, cy: f32, scale: f32, color: Hsla, window: &mut Window) {
    let pts = [(-4.0_f32, 0.2_f32), (-1.2, 3.0), (4.4, -2.8)];
    let mut builder = PathBuilder::stroke(px(1.6));
    for (i, (lx, ly)) in pts.iter().enumerate() {
        let p = point(px(cx + lx * scale), px(cy + ly * scale));
        if i == 0 {
            builder.move_to(p);
        } else {
            builder.line_to(p);
        }
    }
    if let Ok(path) = builder.build() {
        window.paint_path(path, color);
    }
}

fn indicator_sample(elapsed: f64, reduced: bool) -> (f32, f32) {
    if reduced {
        return (1.0, 1.0);
    }
    if elapsed <= 0.03 {
        return (0.0, 0.65);
    }
    let t = ((elapsed - 0.03) / 0.20).clamp(0.0, 1.0) as f32;
    let e = CubicBezier::new(0.16, 1.0, 0.3, 1.0).sample(t);
    (e, 0.65 + 0.35 * e)
}

#[derive(IntoElement)]
pub(super) struct CompactSelect {
    id: ElementId,
    label: SharedString,
    value: SharedString,
    options: Vec<SelectItem>,
    trigger_width: Option<f32>,
    panel_width: f32,
    align: SelectAlign,
    disabled: bool,
    on_value_change: Option<SelectChangeHandler>,
}

impl CompactSelect {
    pub fn new(id: impl Into<ElementId>, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            value: SharedString::default(),
            options: Vec::new(),
            trigger_width: None,
            panel_width: 300.0,
            align: SelectAlign::End,
            disabled: false,
            on_value_change: None,
        }
    }

    pub fn value(mut self, value: impl Into<SharedString>) -> Self {
        self.value = value.into();
        self
    }

    pub fn options(mut self, options: Vec<SelectItem>) -> Self {
        self.options = options;
        self
    }

    pub fn trigger_width(mut self, width: f32) -> Self {
        self.trigger_width = Some(width);
        self
    }

    pub fn panel_width(mut self, width: f32) -> Self {
        self.panel_width = width;
        self
    }

    pub fn align(mut self, align: SelectAlign) -> Self {
        self.align = align;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_value_change(
        mut self,
        handler: impl Fn(&SharedString, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_value_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for CompactSelect {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let arc_theme = cx.arc_theme().clone();
        let motion = arc_theme.motion;
        let reduced = is_reduced_motion(cx);
        let now = motion_now(cx);

        let state_id = ElementId::NamedChild(self.id.clone().into(), "__compact-select".into());
        let internal =
            window.use_keyed_state(state_id, cx, |_, cx| SelectState::new(cx.focus_handle()));
        let snap = internal.read(cx).clone();
        let is_open = snap.open && !self.disabled;

        if self.disabled && snap.open {
            internal.update(cx, |s, _| s.open = false);
        }

        let current_idx = self.options.iter().position(|o| o.value == self.value);
        let display_label = current_idx
            .and_then(|i| self.options.get(i))
            .map(|o| o.label.clone())
            .unwrap_or_else(|| self.value.clone());

        let chevron_deg = if reduced {
            if is_open {
                180.0
            } else {
                0.0
            }
        } else {
            arc_spring(
                (self.id.clone(), "chevron"),
                if is_open { 180.0 } else { 0.0 },
                motion.spring.snappy,
                window,
                cx,
            )
        };
        let hover_t = if reduced {
            if !self.disabled && (snap.trigger_hovered || is_open) {
                1.0
            } else {
                0.0
            }
        } else {
            arc_transition(
                (self.id.clone(), "trigger-hover"),
                if !self.disabled && (snap.trigger_hovered || is_open) {
                    1.0
                } else {
                    0.0
                },
                motion.duration.fast,
                motion.ease.standard,
                window,
                cx,
            )
        };
        let content_presence = ArcPresence::new((self.id.clone(), "menu-presence"), is_open)
            .animate_initial(false)
            .enter(Duration::from_millis(180), motion.ease.enter)
            .exit(Duration::from_millis(110), motion.ease.exit)
            .sample(window, cx);

        let kit_theme = cx.theme();
        let trigger_bg = oklab_mix(kit_theme.secondary_hover, kit_theme.muted, hover_t);
        let trigger_border = oklab_mix(
            kit_theme.border,
            kit_theme.border.opacity(0.75),
            if is_open { 1.0 } else { hover_t },
        );
        let chevron_color = kit_theme.muted_foreground;
        let popover_bg = crate::theme::card(cx);
        let popover_border = kit_theme.border;
        let fg_color = kit_theme.foreground;
        let muted_fg = kit_theme.muted_foreground;
        let row_hover_bg = kit_theme.muted;
        let floating_shadows = Shadows::floating(arc_theme.mode);

        // 点击浮层及触发器外部时关闭菜单
        let trig_ref = snap.trigger_bounds.clone();
        let trig_outside = snap.trigger_bounds.clone();
        let menu_outside = snap.menu_bounds.clone();
        let int_outside = internal.clone();
        let trigger_probe = canvas(
            move |rect, _, _| {
                *trig_ref.borrow_mut() = Some(rect);
            },
            move |_, _, window, _| {
                if is_open {
                    let t_ref = trig_outside.clone();
                    let m_ref = menu_outside.clone();
                    let st = int_outside.clone();
                    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
                        if !phase.bubble() {
                            return;
                        }
                        let in_trig = t_ref.borrow().is_some_and(|b| b.contains(&event.position));
                        let in_menu = m_ref.borrow().is_some_and(|b| b.contains(&event.position));
                        if !in_trig && !in_menu {
                            st.update(cx, |s, _| s.open = false);
                            window.refresh();
                        }
                    });
                }
            },
        )
        .absolute()
        .inset_0();

        let int_click = internal.clone();
        let int_hover = internal.clone();
        let int_down = internal.clone();
        let int_up = internal.clone();
        let int_out = internal.clone();
        let focus_for_open = snap.focus_handle.clone();
        let disabled = self.disabled;

        let trigger = BaseButton::new(self.id.clone())
            .accessibility_label(self.label.clone())
            .disabled(disabled)
            .on_click(move |_, window, cx| {
                if disabled {
                    return;
                }
                let t_now = motion_now(cx);
                let mut became_open = false;
                int_click.update(cx, |s, _| {
                    s.open = !s.open;
                    became_open = s.open;
                    if s.open {
                        s.opened_at_secs = t_now;
                        s.hovered_idx = current_idx;
                    }
                });
                if became_open {
                    window.focus(&focus_for_open, cx);
                }
                window.refresh();
            })
            .relative()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .h(px(SELECT_TRIGGER_H))
            .when_some(self.trigger_width, |d, w| d.w(px(w)))
            .px(px(10.))
            .rounded_lg()
            .border_1()
            .border_color(trigger_border)
            .bg(trigger_bg)
            .text_size(px(12.))
            .font_weight(FontWeight::MEDIUM)
            .text_color(fg_color)
            .when(disabled, |d| d.opacity(0.5))
            .when(!disabled, |d| d.cursor_pointer())
            .on_hover(move |hovered, window, cx| {
                int_hover.update(cx, |s, _| {
                    s.trigger_hovered = *hovered;
                    if !*hovered {
                        s.trigger_pressed = false;
                    }
                });
                window.refresh();
            })
            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                if !disabled {
                    int_down.update(cx, |s, _| s.trigger_pressed = true);
                    window.refresh();
                }
            })
            .on_mouse_up(MouseButton::Left, move |_, window, cx| {
                int_up.update(cx, |s, _| s.trigger_pressed = false);
                window.refresh();
            })
            .on_mouse_up_out(MouseButton::Left, move |_, window, cx| {
                int_out.update(cx, |s, _| s.trigger_pressed = false);
                window.refresh();
            })
            .child(trigger_probe)
            .child(div().flex_1().min_w_0().truncate().child(display_label))
            .child(
                canvas(
                    |_, _, _| {},
                    move |rect, _, window, _| {
                        let cx_pt = f32::from(rect.origin.x + rect.size.width * 0.5);
                        let cy_pt = f32::from(rect.origin.y + rect.size.height * 0.5);
                        paint_chevron(cx_pt, cy_pt, chevron_deg, chevron_color, window);
                    },
                )
                .size(px(14.))
                .flex_none(),
            );

        let menu_el = if content_presence.should_render() && !self.options.is_empty() {
            let p = content_presence.progress.clamp(0.0, 1.0);
            let menu_y = if reduced { 0.0 } else { -5.0 * (1.0 - p) };
            let elapsed = (now - snap.opened_at_secs).max(0.0);
            let (check_op, check_scale) = indicator_sample(elapsed, reduced);
            if is_open && !reduced && elapsed < 0.25 {
                window.request_animation_frame();
            }

            let menu_bounds_ref = snap.menu_bounds.clone();
            let menu_probe = canvas(
                move |rect, _, _| {
                    *menu_bounds_ref.borrow_mut() = Some(rect);
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0();

            let int_key = internal.clone();
            let options_for_key = self.options.clone();
            let on_change_key = self.on_value_change.clone();
            let focus_handle = snap.focus_handle.clone();
            let menu_id = ElementId::NamedChild(self.id.clone().into(), "menu".into());

            let items = self
                .options
                .into_iter()
                .enumerate()
                .map(|(idx, opt)| {
                    let is_selected = current_idx == Some(idx);
                    let is_hovered = snap.hovered_idx == Some(idx);
                    let int_hi = internal.clone();
                    let int_sel = internal.clone();
                    let on_change = self.on_value_change.clone();
                    let opt_val = opt.value.clone();
                    let item_id = ElementId::NamedChild(
                        self.id.clone().into(),
                        SharedString::from(format!("opt-{idx}")),
                    );
                    let check_color = Hsla {
                        a: fg_color.a * check_op,
                        ..fg_color
                    };

                    div()
                        .id(item_id)
                        .test_support()
                        .role(Role::ListBoxOption)
                        .aria_label(opt.label.clone())
                        .w_full()
                        .px(px(10.))
                        .py(px(7.))
                        .rounded_md()
                        .cursor_pointer()
                        .flex()
                        .items_start()
                        .justify_between()
                        .gap_3()
                        .when(is_hovered, |d| d.bg(row_hover_bg))
                        .on_hover(move |hovered, window, cx| {
                            if *hovered {
                                int_hi.update(cx, |s, _| s.hovered_idx = Some(idx));
                                window.refresh();
                            }
                        })
                        .on_mouse_down(MouseButton::Left, |_, _, cx| {
                            cx.stop_propagation();
                        })
                        .on_click(move |_, window, cx| {
                            int_sel.update(cx, |s, _| s.open = false);
                            if let Some(cb) = &on_change {
                                cb(&opt_val, window, cx);
                            }
                            window.refresh();
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(fg_color)
                                        .child(opt.label),
                                )
                                .when_some(opt.description, |d, desc| {
                                    d.child(
                                        div()
                                            .text_size(px(11.5))
                                            .line_height(px(16.))
                                            .text_color(muted_fg)
                                            .child(desc),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .w(px(14.))
                                .h(px(18.))
                                .flex_none()
                                .flex()
                                .items_center()
                                .justify_center()
                                .when(is_selected, |d| {
                                    d.child(
                                        canvas(
                                            |_, _, _| {},
                                            move |rect, _, window, _| {
                                                let cx_pt = f32::from(
                                                    rect.origin.x + rect.size.width * 0.5,
                                                );
                                                let cy_pt = f32::from(
                                                    rect.origin.y + rect.size.height * 0.5,
                                                );
                                                paint_check(
                                                    cx_pt,
                                                    cy_pt,
                                                    check_scale,
                                                    check_color,
                                                    window,
                                                );
                                            },
                                        )
                                        .size(px(13.)),
                                    )
                                }),
                        )
                })
                .collect::<Vec<_>>();

            let align_end = self.align == SelectAlign::End;
            Some(
                deferred(
                    div()
                        .id(menu_id)
                        .test_support()
                        .role(Role::ListBox)
                        .track_focus(&focus_handle)
                        .on_key_down(move |event: &KeyDownEvent, window, cx| {
                            if !int_key.read(cx).open {
                                return;
                            }
                            let len = options_for_key.len();
                            if len == 0 {
                                return;
                            }
                            match event.keystroke.key.as_str() {
                                "escape" => {
                                    int_key.update(cx, |s, _| s.open = false);
                                    window.refresh();
                                }
                                "down" | "arrowdown" => {
                                    int_key.update(cx, |s, _| {
                                        s.hovered_idx = Some(match s.hovered_idx {
                                            Some(i) => (i + 1) % len,
                                            None => 0,
                                        });
                                    });
                                    window.refresh();
                                }
                                "up" | "arrowup" => {
                                    int_key.update(cx, |s, _| {
                                        s.hovered_idx = Some(match s.hovered_idx {
                                            Some(i) => (i + len - 1) % len,
                                            None => len - 1,
                                        });
                                    });
                                    window.refresh();
                                }
                                "enter" | " " | "space" => {
                                    let idx = int_key.read(cx).hovered_idx;
                                    if let Some(opt) = idx.and_then(|i| options_for_key.get(i)) {
                                        let next = opt.value.clone();
                                        int_key.update(cx, |s, _| s.open = false);
                                        if let Some(cb) = &on_change_key {
                                            cb(&next, window, cx);
                                        }
                                        window.refresh();
                                    }
                                }
                                _ => {}
                            }
                        })
                        .on_key_up(|_: &KeyUpEvent, _, _| {})
                        .absolute()
                        .top_full()
                        .when(align_end, |d| d.right_0())
                        .when(!align_end, |d| d.left_0())
                        .mt(px(4.0 + menu_y))
                        .w(px(self.panel_width))
                        .max_h(px(300.))
                        .p(px(4.))
                        .rounded_xl()
                        .border_1()
                        .border_color(popover_border)
                        .bg(popover_bg)
                        .shadow(floating_shadows)
                        .opacity(p)
                        .occlude()
                        .overflow_y_scroll()
                        .child(menu_probe)
                        .child(div().w_full().flex().flex_col().gap(px(1.)).children(items)),
                )
                .with_priority(20),
            )
        } else {
            None
        };

        div()
            .relative()
            .flex_shrink_0()
            .child(trigger)
            .when_some(menu_el, |d, m| d.child(m))
    }
}
