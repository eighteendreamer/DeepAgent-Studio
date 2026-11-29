//! Local source adaptation of Arc-rs 994c81e0 (MIT); see ../README.md.
//! Ported from Arc (MIT) © 2026 Elia Kuratli
//! Reference: `Arc源码/arc-library/registry/components/color-picker/color-picker.tsx` & `.module.css`
//!
//! P4 Component #19: `color-picker`
//!
//! - A color field whose swatch expands into a full picker:
//!   - 2D saturation-brightness canvas area + Hue (0..360°) & Opacity (0..100%) sliders with
//!     pointer dragging and keyboard stepping (Arrow keys + Shift for 10x step, Home/End).
//!   - Exact color math & parser for Hex (`#RGB`/`#RGBA`/`#RRGGBB`/`#RRGGBBAA`), RGB, HSL, and
//!     OKLCH, with format cycling and `TextMorph` readout morphing.
//!   - Live WCAG contrast ratio & grade badge (`AAA`, `AA`, `AA large`, `Fails`) against a
//!     configurable background color.
//!   - Saved swatches bar with `+` save, click-to-apply, `Alt+Arrow` reorder, and `Delete` remove.
//!
//! Known deviations from upstream:
//! - Browser `EyeDropper` API is not available in desktop GPUI; omitted cleanly.
//! - The 2D area and sliders render crisp quantized gradient quads in GPUI `canvas` rather than
//!   CSS `linear-gradient` + `repeating-conic-gradient`.
//! - Local adaptation restores the old editable hex/RGB/HSL/OKLCH field in a floating panel.

use std::{cell::RefCell, rc::Rc};

use arc_gpui::motion::{is_reduced_motion, motion_now};
use arc_gpui::tokens::{ActiveArcTheme as _, Radii, Spacing, Typography, oklab_mix};
use gpui_kit::component::{
    Sizable,
    input::{Input, InputEvent, InputState},
};
use gpui_kit::{
    AnimationExt, App, Bounds, ClipboardItem, ElementId, FocusHandle, Focusable, Hsla, IntoElement,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels,
    RenderOnce, Role, SharedString, Styled, TestSupportExt as _, Window,
    base::{Button as BaseButton, StyledExt as _},
    canvas, div, fill, point,
    prelude::*,
    px, size,
};

use arc_gpui::ui::TextMorph;

use arc_gpui::ui::inputs::color_picker::{
    ColorFormat, ColorSwatch, ContrastGrade, Hsva, RgbaColor, color_to_hex, contrast_grade,
    contrast_ratio, format_color, hsv_to_rgb, parse_color, rgba_to_hsla,
};

fn clamp01(value: f32) -> f32 {
    value.clamp(0.0, 1.0)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ActiveDrag {
    Area,
    Hue,
    Alpha,
}

#[derive(Clone)]
struct ColorPickerInternal {
    input: gpui_kit::Entity<InputState>,
    input_subscription: Option<Rc<gpui_kit::Subscription>>,
    invalid: bool,
    hsva: Hsva,
    synced_value: Option<SharedString>,
    open: bool,
    format: ColorFormat,
    swatches: Vec<ColorSwatch>,
    next_swatch_id: usize,
    active_drag: Option<ActiveDrag>,
    copied_until_ms: Option<f64>,
    area_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    hue_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    alpha_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    trigger_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    trigger_focus: FocusHandle,
    area_focus: FocusHandle,
    hue_focus: FocusHandle,
    alpha_focus: FocusHandle,
}

impl ColorPickerInternal {
    fn new(
        initial_hsva: Hsva,
        synced_value: Option<SharedString>,
        open: bool,
        format: ColorFormat,
        swatches: Vec<ColorSwatch>,
        window: &mut Window,
        cx: &mut App,
    ) -> Self {
        Self {
            input: cx.new(|cx| {
                InputState::new(window, cx).default_value(format_color(initial_hsva, format))
            }),
            input_subscription: None,
            invalid: false,
            hsva: initial_hsva,
            synced_value,
            open,
            format,
            next_swatch_id: swatches.len() + 1,
            swatches,
            active_drag: None,
            copied_until_ms: None,
            area_bounds: Rc::new(RefCell::new(None)),
            hue_bounds: Rc::new(RefCell::new(None)),
            alpha_bounds: Rc::new(RefCell::new(None)),
            trigger_bounds: Rc::new(RefCell::new(None)),
            trigger_focus: cx.focus_handle(),
            area_focus: cx.focus_handle(),
            hue_focus: cx.focus_handle(),
            alpha_focus: cx.focus_handle(),
        }
    }
}

/// Arc `ColorPicker` — swatch trigger expanding into a 2D saturation/brightness area, hue &
/// opacity sliders, multi-format `TextMorph` readout, WCAG contrast meter, and saved swatches.
#[derive(IntoElement)]
pub struct ColorPicker {
    id: ElementId,
    label: SharedString,
    value: Option<SharedString>,
    default_value: SharedString,
    background: SharedString,
    default_format: ColorFormat,
    default_open: bool,
    swatches: Vec<ColorSwatch>,
    max_swatches: usize,
    disabled: bool,
    #[allow(clippy::type_complexity)]
    on_value_change: Option<Rc<dyn Fn(&SharedString, &mut Window, &mut App)>>,
    #[allow(clippy::type_complexity)]
    on_swatches_change: Option<Rc<dyn Fn(&[ColorSwatch], &mut Window, &mut App)>>,
}

impl ColorPicker {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            label: "Color".into(),
            value: None,
            default_value: "#2F6BFF".into(),
            background: "#FFFFFF".into(),
            default_format: ColorFormat::Hex,
            default_open: false,
            swatches: Vec::new(),
            max_swatches: 7,
            disabled: false,
            on_value_change: None,
            on_swatches_change: None,
        }
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = label.into();
        self
    }

    pub fn value(mut self, value: impl Into<SharedString>) -> Self {
        self.value = Some(value.into());
        self
    }

    pub fn default_value(mut self, value: impl Into<SharedString>) -> Self {
        self.default_value = value.into();
        self
    }

    pub fn background(mut self, background: impl Into<SharedString>) -> Self {
        self.background = background.into();
        self
    }

    pub fn default_format(mut self, format: ColorFormat) -> Self {
        self.default_format = format;
        self
    }

    pub fn default_open(mut self, open: bool) -> Self {
        self.default_open = open;
        self
    }

    pub fn swatches(mut self, swatches: Vec<ColorSwatch>) -> Self {
        self.swatches = swatches;
        self
    }

    pub fn max_swatches(mut self, max: usize) -> Self {
        self.max_swatches = max.max(1);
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

    pub fn on_swatches_change(
        mut self,
        handler: impl Fn(&[ColorSwatch], &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_swatches_change = Some(Rc::new(handler));
        self
    }
}

fn frac_in_bounds(bounds: Bounds<Pixels>, pos: gpui_kit::Point<Pixels>) -> (f32, f32) {
    let w = f32::from(bounds.size.width).max(1.0);
    let h = f32::from(bounds.size.height).max(1.0);
    let fx = ((f32::from(pos.x) - f32::from(bounds.origin.x)) / w).clamp(0.0, 1.0);
    let fy = ((f32::from(pos.y) - f32::from(bounds.origin.y)) / h).clamp(0.0, 1.0);
    (fx, fy)
}

fn paint_checkerboard(bounds: Bounds<Pixels>, is_dark: bool, window: &mut Window) {
    let cell = 5.0_f32;
    let c0 = if is_dark {
        rgba_to_hsla(RgbaColor {
            r: 0.30,
            g: 0.30,
            b: 0.32,
            a: 1.0,
        })
    } else {
        rgba_to_hsla(RgbaColor {
            r: 0.88,
            g: 0.88,
            b: 0.90,
            a: 1.0,
        })
    };
    let c1 = if is_dark {
        rgba_to_hsla(RgbaColor {
            r: 0.22,
            g: 0.22,
            b: 0.24,
            a: 1.0,
        })
    } else {
        rgba_to_hsla(RgbaColor {
            r: 1.0,
            g: 1.0,
            b: 1.0,
            a: 1.0,
        })
    };
    let w = f32::from(bounds.size.width);
    let h = f32::from(bounds.size.height);
    let cols = (w / cell).ceil() as usize;
    let rows = (h / cell).ceil() as usize;
    for r in 0..rows {
        for c in 0..cols {
            let x = f32::from(bounds.origin.x) + c as f32 * cell;
            let y = f32::from(bounds.origin.y) + r as f32 * cell;
            let cw = cell.min(f32::from(bounds.origin.x) + w - x).max(0.0);
            let ch = cell.min(f32::from(bounds.origin.y) + h - y).max(0.0);
            if cw > 0.0 && ch > 0.0 {
                let color = if (r + c) % 2 == 0 { c0 } else { c1 };
                window.paint_quad(fill(
                    Bounds {
                        origin: point(px(x), px(y)),
                        size: size(px(cw), px(ch)),
                    },
                    color,
                ));
            }
        }
    }
}

impl RenderOnce for ColorPicker {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = cx.arc_theme().clone();
        let colors = theme.colors;
        let is_dark = theme.mode.is_dark();
        let panel_width = 352.0_f32.min(f32::from(window.viewport_size().width) - 16.0);
        let inner_width = panel_width - 30.0;
        let mut popup_surface = colors.surface;
        popup_surface.a = 1.0;
        let now_ms = motion_now(cx) * 1000.0;
        let _reduced = is_reduced_motion(cx);

        let initial_str = self.value.as_deref().unwrap_or(self.default_value.as_ref());
        let initial_hsva = parse_color(initial_str, 220.0).unwrap_or(Hsva {
            h: 220.0,
            s: 0.8,
            v: 1.0,
            a: 1.0,
        });

        let state_id =
            ElementId::NamedChild(self.id.clone().into(), "__arc-color-picker-state".into());
        let internal = window.use_keyed_state(state_id, cx, |window, cx| {
            ColorPickerInternal::new(
                initial_hsva,
                self.value.clone(),
                self.default_open,
                self.default_format,
                self.swatches.clone(),
                window,
                cx,
            )
        });

        if internal.read(cx).input_subscription.is_none() {
            let input = internal.read(cx).input.clone();
            let owner = internal.downgrade();
            let handle = window.window_handle();
            let on_change = self.on_value_change.clone();
            let subscription = cx.subscribe(&input, move |input, event: &InputEvent, cx| {
                if !matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                    return;
                }
                let Some(owner) = owner.upgrade() else {
                    return;
                };
                let _ = handle.update(cx, |_, window, cx| {
                    let text = input.read(cx).value();
                    let current = owner.read(cx).hsva;
                    if let Some(next) = parse_color(&text, current.h) {
                        owner.update(cx, |s, _| {
                            s.hsva = next;
                            s.invalid = false;
                        });
                        if color_to_hex(next) != color_to_hex(current)
                            && let Some(cb) = &on_change
                        {
                            cb(&color_to_hex(next).into(), window, cx);
                        }
                    } else {
                        owner.update(cx, |s, _| s.invalid = true);
                    }
                    window.refresh();
                });
            });
            internal.update(cx, |s, _| {
                s.input_subscription = Some(Rc::new(subscription))
            });
        }

        let mut needs_frame = false;
        let controlled = self.value.clone();
        internal.update(cx, |s, _| {
            if let Some(ref val) = controlled
                && s.synced_value.as_ref() != Some(val)
            {
                s.synced_value = Some(val.clone());
                if val.to_ascii_uppercase() != color_to_hex(s.hsva)
                    && let Some(next) = parse_color(val.as_ref(), s.hsva.h)
                {
                    s.hsva = next;
                }
            }
            if let Some(until) = s.copied_until_ms {
                if now_ms >= until {
                    s.copied_until_ms = None;
                } else {
                    needs_frame = true;
                }
            }
        });
        if needs_frame {
            window.request_animation_frame();
        }

        let snap = internal.read(cx).clone();
        let hsva = snap.hsva;
        let open = snap.open;
        let format = snap.format;
        let swatches = snap.swatches.clone();
        let copied = snap.copied_until_ms.is_some();

        let hex = SharedString::from(color_to_hex(hsva));
        let formatted = SharedString::from(format_color(hsva, format));
        if !snap.input.read(cx).focus_handle(cx).is_focused(window)
            && snap.input.read(cx).value() != formatted
        {
            snap.input
                .update(cx, |s, cx| s.set_value(formatted.clone(), window, cx));
        }
        let current_rgba = hsv_to_rgb(hsva);
        let current_hsla = rgba_to_hsla(current_rgba);
        let opaque_hsla = rgba_to_hsla(RgbaColor {
            a: 1.0,
            ..current_rgba
        });
        let pure_hsla = rgba_to_hsla(hsv_to_rgb(Hsva {
            h: hsva.h,
            s: 1.0,
            v: 1.0,
            a: 1.0,
        }));

        let bg_rgba = parse_color(self.background.as_ref(), 0.0)
            .map(hsv_to_rgb)
            .unwrap_or(RgbaColor {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 1.0,
            });
        let bg_hsla = rgba_to_hsla(bg_rgba);
        let ratio = contrast_ratio(hsva, bg_rgba);
        let grade = contrast_grade(ratio);

        let grade_bg = match grade {
            ContrastGrade::Aaa | ContrastGrade::Aa => {
                oklab_mix(colors.success, colors.surface, 0.16)
            }
            ContrastGrade::AaLarge => oklab_mix(colors.warning, colors.surface, 0.18),
            ContrastGrade::Fails => oklab_mix(colors.danger, colors.surface, 0.16),
        };
        let grade_fg = match grade {
            ContrastGrade::Aaa | ContrastGrade::Aa => colors.success,
            ContrastGrade::AaLarge => colors.warning,
            ContrastGrade::Fails => colors.danger,
        };

        let render_chip = |chip_color: Hsla, px_size: f32| {
            div()
                .relative()
                .w(px(px_size))
                .h(px(px_size))
                .flex_none()
                .rounded_full()
                .border_1()
                .border_color(colors.border)
                .bg(colors.surface_muted)
                .child(div().size_full().rounded_full().bg(chip_color))
        };

        let trigger_measure = snap.trigger_bounds.clone();
        let focus_open = snap.area_focus.clone();
        let st_toggle = internal.clone();
        let disabled = self.disabled;
        let trigger = BaseButton::new(ElementId::NamedChild(
            self.id.clone().into(),
            "trigger".into(),
        ))
        .accessibility_label(SharedString::from(format!("{} {}", self.label, hex)))
        .disabled(disabled)
        .on_click(move |_, window, cx| {
            st_toggle.update(cx, |s, _| {
                s.open = !s.open;
            });
            if st_toggle.read(cx).open {
                window.focus(&focus_open, cx);
            }
            window.refresh();
        })
        .track_focus(&snap.trigger_focus)
        .relative()
        .h(px(32.0))
        .pl(px(6.0))
        .pr(px(10.0))
        .flex()
        .items_center()
        .gap(px(8.0))
        .rounded(px(8.0))
        .border_1()
        .border_color(if open {
            colors.control_fill
        } else {
            colors.border
        })
        .bg(colors.surface)
        .when(!disabled, |b| b.cursor_pointer())
        .child(
            canvas(
                move |rect, _, _| {
                    *trigger_measure.borrow_mut() = Some(rect);
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        )
        .child(render_chip(current_hsla, 22.0))
        .child(
            div().flex().flex_col().items_start().child(
                div()
                    .text_size(Typography::TEXT_SM)
                    .font_medium()
                    .text_color(colors.foreground)
                    .child(hex.clone()),
            ),
        );

        let close_outside = internal.clone();
        let close_key = internal.clone();
        let close_trigger_bounds = snap.trigger_bounds.clone();
        let focus_restore = snap.trigger_focus.clone();
        let panel = if open {
            let commit_helper = {
                let cb = self.on_value_change.clone();
                move |next: Hsva,
                      state: &gpui_kit::Entity<ColorPickerInternal>,
                      window: &mut Window,
                      cx: &mut App| {
                    let prev_hex = color_to_hex(state.read(cx).hsva);
                    let next_hex = SharedString::from(color_to_hex(next));
                    state.update(cx, |s, _| {
                        s.hsva = next;
                    });
                    if next_hex.as_ref() != prev_hex
                        && let Some(ref handler) = cb
                    {
                        handler(&next_hex, window, cx);
                    }
                    window.refresh();
                }
            };

            // 2D Saturation & Brightness area
            let area_bounds_cell = snap.area_bounds.clone();
            let area_h = hsva.h;
            let area_canvas = canvas(
                move |bounds, _, _| {
                    *area_bounds_cell.borrow_mut() = Some(bounds);
                    bounds
                },
                move |bounds, _, window, _| {
                    let cols = 28usize;
                    let rows = 18usize;
                    let w = f32::from(bounds.size.width);
                    let h = f32::from(bounds.size.height);
                    let cw = w / cols as f32;
                    let ch = h / rows as f32;
                    for r in 0..rows {
                        let v = 1.0 - (r as f32 + 0.5) / rows as f32;
                        for c in 0..cols {
                            let s = (c as f32 + 0.5) / cols as f32;
                            let col = rgba_to_hsla(hsv_to_rgb(Hsva {
                                h: area_h,
                                s,
                                v,
                                a: 1.0,
                            }));
                            window.paint_quad(fill(
                                Bounds {
                                    origin: point(
                                        px(f32::from(bounds.origin.x) + c as f32 * cw),
                                        px(f32::from(bounds.origin.y) + r as f32 * ch),
                                    ),
                                    size: size(px(cw + 0.75), px(ch + 0.75)),
                                },
                                col,
                            ));
                        }
                    }
                },
            )
            .size_full();

            let st_area_down = internal.clone();
            let st_area_move = internal.clone();
            let st_area_up = internal.clone();
            let st_area_key = internal.clone();
            let area_focus = snap.area_focus.clone();
            let commit_area_down = commit_helper.clone();
            let commit_area_move = commit_helper.clone();
            let commit_area_key = commit_helper.clone();
            let thumb_x_px = (hsva.s * inner_width).clamp(0.0, inner_width);
            let thumb_y_px = ((1.0 - hsva.v) * 180.0).clamp(0.0, 180.0);

            let area = div()
                .id(ElementId::NamedChild(self.id.clone().into(), "area".into()))
                .test_support()
                .track_focus(&area_focus)
                .role(Role::Slider)
                .aria_label("Saturation and brightness")
                .relative()
                .w(px(inner_width))
                .h(px(180.0))
                .overflow_hidden()
                .rounded(px(14.0))
                .border_1()
                .border_color(colors.border)
                .cursor_crosshair()
                .on_mouse_down(
                    MouseButton::Left,
                    move |event: &MouseDownEvent, window, cx| {
                        let b = *st_area_down.read(cx).area_bounds.borrow();
                        if let Some(bounds) = b {
                            let (fx, fy) = frac_in_bounds(bounds, event.position);
                            let cur = st_area_down.read(cx).hsva;
                            st_area_down.update(cx, |s, _| s.active_drag = Some(ActiveDrag::Area));
                            area_focus.focus(window, cx);
                            commit_area_down(
                                Hsva {
                                    s: fx,
                                    v: 1.0 - fy,
                                    ..cur
                                },
                                &st_area_down,
                                window,
                                cx,
                            );
                        }
                    },
                )
                .on_mouse_move(move |event: &MouseMoveEvent, window, cx| {
                    if st_area_move.read(cx).active_drag != Some(ActiveDrag::Area) {
                        return;
                    }
                    let b = *st_area_move.read(cx).area_bounds.borrow();
                    if let Some(bounds) = b {
                        let (fx, fy) = frac_in_bounds(bounds, event.position);
                        let cur = st_area_move.read(cx).hsva;
                        commit_area_move(
                            Hsva {
                                s: fx,
                                v: 1.0 - fy,
                                ..cur
                            },
                            &st_area_move,
                            window,
                            cx,
                        );
                    }
                })
                .on_mouse_up(MouseButton::Left, move |_: &MouseUpEvent, window, cx| {
                    st_area_up.update(cx, |s, _| {
                        if s.active_drag == Some(ActiveDrag::Area) {
                            s.active_drag = None;
                        }
                    });
                    window.refresh();
                })
                .on_key_down(move |event: &KeyDownEvent, window, cx| {
                    let step = if event.keystroke.modifiers.shift {
                        0.10
                    } else {
                        0.01
                    };
                    let cur = st_area_key.read(cx).hsva;
                    let next = match event.keystroke.key.as_str() {
                        "right" => Some(Hsva {
                            s: clamp01(cur.s + step),
                            ..cur
                        }),
                        "left" => Some(Hsva {
                            s: clamp01(cur.s - step),
                            ..cur
                        }),
                        "up" => Some(Hsva {
                            v: clamp01(cur.v + step),
                            ..cur
                        }),
                        "down" => Some(Hsva {
                            v: clamp01(cur.v - step),
                            ..cur
                        }),
                        "escape" => {
                            st_area_key.update(cx, |s, _| s.open = false);
                            window.refresh();
                            None
                        }
                        _ => None,
                    };
                    if let Some(n) = next {
                        commit_area_key(n, &st_area_key, window, cx);
                    }
                })
                .child(area_canvas)
                .child(
                    div()
                        .absolute()
                        .left(px(thumb_x_px - 9.0))
                        .top(px(thumb_y_px - 9.0))
                        .w(px(18.0))
                        .h(px(18.0))
                        .rounded_full()
                        .border_2()
                        .border_color(rgba_to_hsla(RgbaColor {
                            r: 1.0,
                            g: 1.0,
                            b: 1.0,
                            a: 1.0,
                        }))
                        .bg(opaque_hsla),
                );

            // Hue slider
            let hue_bounds_cell = snap.hue_bounds.clone();
            let hue_canvas = canvas(
                move |bounds, _, _| {
                    *hue_bounds_cell.borrow_mut() = Some(bounds);
                    bounds
                },
                move |bounds, _, window, _| {
                    let steps = 48usize;
                    let w = f32::from(bounds.size.width);
                    let cw = w / steps as f32;
                    for i in 0..steps {
                        let hue = (i as f32 + 0.5) / steps as f32 * 360.0;
                        let col = rgba_to_hsla(hsv_to_rgb(Hsva {
                            h: hue,
                            s: 1.0,
                            v: 1.0,
                            a: 1.0,
                        }));
                        window.paint_quad(fill(
                            Bounds {
                                origin: point(
                                    px(f32::from(bounds.origin.x) + i as f32 * cw),
                                    bounds.origin.y,
                                ),
                                size: size(px(cw + 0.75), bounds.size.height),
                            },
                            col,
                        ));
                    }
                },
            )
            .size_full();

            let st_hue_down = internal.clone();
            let st_hue_move = internal.clone();
            let st_hue_up = internal.clone();
            let st_hue_key = internal.clone();
            let hue_focus = snap.hue_focus.clone();
            let commit_hue_down = commit_helper.clone();
            let commit_hue_move = commit_helper.clone();
            let commit_hue_key = commit_helper.clone();
            let hue_thumb_x = (hsva.h / 360.0 * inner_width).clamp(9.0, inner_width - 9.0);

            let hue_slider = div()
                .id(ElementId::NamedChild(self.id.clone().into(), "hue".into()))
                .test_support()
                .track_focus(&hue_focus)
                .role(Role::Slider)
                .aria_label("Hue")
                .relative()
                .w(px(inner_width))
                .h(px(16.0))
                .rounded_full()
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    move |event: &MouseDownEvent, window, cx| {
                        let b = *st_hue_down.read(cx).hue_bounds.borrow();
                        if let Some(bounds) = b {
                            let (fx, _) = frac_in_bounds(bounds, event.position);
                            let cur = st_hue_down.read(cx).hsva;
                            st_hue_down.update(cx, |s, _| s.active_drag = Some(ActiveDrag::Hue));
                            hue_focus.focus(window, cx);
                            commit_hue_down(
                                Hsva {
                                    h: (fx * 359.9).clamp(0.0, 359.9),
                                    ..cur
                                },
                                &st_hue_down,
                                window,
                                cx,
                            );
                        }
                    },
                )
                .on_mouse_move(move |event: &MouseMoveEvent, window, cx| {
                    if st_hue_move.read(cx).active_drag != Some(ActiveDrag::Hue) {
                        return;
                    }
                    let b = *st_hue_move.read(cx).hue_bounds.borrow();
                    if let Some(bounds) = b {
                        let (fx, _) = frac_in_bounds(bounds, event.position);
                        let cur = st_hue_move.read(cx).hsva;
                        commit_hue_move(
                            Hsva {
                                h: (fx * 359.9).clamp(0.0, 359.9),
                                ..cur
                            },
                            &st_hue_move,
                            window,
                            cx,
                        );
                    }
                })
                .on_mouse_up(MouseButton::Left, move |_: &MouseUpEvent, window, cx| {
                    st_hue_up.update(cx, |s, _| {
                        if s.active_drag == Some(ActiveDrag::Hue) {
                            s.active_drag = None;
                        }
                    });
                    window.refresh();
                })
                .on_key_down(move |event: &KeyDownEvent, window, cx| {
                    let step = if event.keystroke.modifiers.shift {
                        10.0
                    } else {
                        1.0
                    };
                    let cur = st_hue_key.read(cx).hsva;
                    let next_h = match event.keystroke.key.as_str() {
                        "right" | "up" => Some((cur.h + step).clamp(0.0, 359.9)),
                        "left" | "down" => Some((cur.h - step).clamp(0.0, 359.9)),
                        "home" => Some(0.0),
                        "end" => Some(359.9),
                        _ => None,
                    };
                    if let Some(h) = next_h {
                        commit_hue_key(Hsva { h, ..cur }, &st_hue_key, window, cx);
                    }
                })
                .child(
                    div()
                        .size_full()
                        .overflow_hidden()
                        .rounded_full()
                        .border_1()
                        .border_color(colors.border)
                        .child(hue_canvas),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(hue_thumb_x - 9.0))
                        .top(px(-1.0))
                        .w(px(18.0))
                        .h(px(18.0))
                        .rounded_full()
                        .border_2()
                        .border_color(rgba_to_hsla(RgbaColor {
                            r: 1.0,
                            g: 1.0,
                            b: 1.0,
                            a: 1.0,
                        }))
                        .bg(pure_hsla),
                );

            // Opacity slider
            let alpha_bounds_cell = snap.alpha_bounds.clone();
            let alpha_canvas = canvas(
                move |bounds, _, _| {
                    *alpha_bounds_cell.borrow_mut() = Some(bounds);
                    bounds
                },
                move |bounds, _, window, _| {
                    paint_checkerboard(bounds, is_dark, window);
                    let steps = 32usize;
                    let w = f32::from(bounds.size.width);
                    let cw = w / steps as f32;
                    for i in 0..steps {
                        let a = (i as f32 + 0.5) / steps as f32;
                        let col = rgba_to_hsla(RgbaColor { a, ..current_rgba });
                        window.paint_quad(fill(
                            Bounds {
                                origin: point(
                                    px(f32::from(bounds.origin.x) + i as f32 * cw),
                                    bounds.origin.y,
                                ),
                                size: size(px(cw + 0.75), bounds.size.height),
                            },
                            col,
                        ));
                    }
                },
            )
            .size_full();

            let st_alpha_down = internal.clone();
            let st_alpha_move = internal.clone();
            let st_alpha_up = internal.clone();
            let st_alpha_key = internal.clone();
            let alpha_focus = snap.alpha_focus.clone();
            let commit_alpha_down = commit_helper.clone();
            let commit_alpha_move = commit_helper.clone();
            let commit_alpha_key = commit_helper.clone();
            let alpha_thumb_x = (hsva.a * inner_width).clamp(9.0, inner_width - 9.0);

            let alpha_slider = div()
                .id(ElementId::NamedChild(
                    self.id.clone().into(),
                    "alpha".into(),
                ))
                .test_support()
                .track_focus(&alpha_focus)
                .role(Role::Slider)
                .aria_label("Opacity")
                .relative()
                .w(px(inner_width))
                .h(px(16.0))
                .rounded_full()
                .cursor_pointer()
                .on_mouse_down(
                    MouseButton::Left,
                    move |event: &MouseDownEvent, window, cx| {
                        let b = *st_alpha_down.read(cx).alpha_bounds.borrow();
                        if let Some(bounds) = b {
                            let (fx, _) = frac_in_bounds(bounds, event.position);
                            let cur = st_alpha_down.read(cx).hsva;
                            st_alpha_down
                                .update(cx, |s, _| s.active_drag = Some(ActiveDrag::Alpha));
                            alpha_focus.focus(window, cx);
                            commit_alpha_down(Hsva { a: fx, ..cur }, &st_alpha_down, window, cx);
                        }
                    },
                )
                .on_mouse_move(move |event: &MouseMoveEvent, window, cx| {
                    if st_alpha_move.read(cx).active_drag != Some(ActiveDrag::Alpha) {
                        return;
                    }
                    let b = *st_alpha_move.read(cx).alpha_bounds.borrow();
                    if let Some(bounds) = b {
                        let (fx, _) = frac_in_bounds(bounds, event.position);
                        let cur = st_alpha_move.read(cx).hsva;
                        commit_alpha_move(Hsva { a: fx, ..cur }, &st_alpha_move, window, cx);
                    }
                })
                .on_mouse_up(MouseButton::Left, move |_: &MouseUpEvent, window, cx| {
                    st_alpha_up.update(cx, |s, _| {
                        if s.active_drag == Some(ActiveDrag::Alpha) {
                            s.active_drag = None;
                        }
                    });
                    window.refresh();
                })
                .on_key_down(move |event: &KeyDownEvent, window, cx| {
                    let step = if event.keystroke.modifiers.shift {
                        0.10
                    } else {
                        0.01
                    };
                    let cur = st_alpha_key.read(cx).hsva;
                    let next_a = match event.keystroke.key.as_str() {
                        "right" | "up" => Some(clamp01(cur.a + step)),
                        "left" | "down" => Some(clamp01(cur.a - step)),
                        "home" => Some(0.0),
                        "end" => Some(1.0),
                        _ => None,
                    };
                    if let Some(a) = next_a {
                        commit_alpha_key(Hsva { a, ..cur }, &st_alpha_key, window, cx);
                    }
                })
                .child(
                    div()
                        .size_full()
                        .overflow_hidden()
                        .rounded_full()
                        .border_1()
                        .border_color(colors.border)
                        .child(alpha_canvas),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(alpha_thumb_x - 9.0))
                        .top(px(-1.0))
                        .w(px(18.0))
                        .h(px(18.0))
                        .rounded_full()
                        .border_2()
                        .border_color(rgba_to_hsla(RgbaColor {
                            r: 1.0,
                            g: 1.0,
                            b: 1.0,
                            a: 1.0,
                        }))
                        .bg(current_hsla),
                );

            // Format cycle + TextMorph readout + Copy button
            let st_fmt = internal.clone();
            let st_copy = internal.clone();
            let formatted_for_copy = formatted.clone();
            let format_row =
                div()
                    .w_full()
                    .h(px(38.0))
                    .flex()
                    .items_center()
                    .overflow_hidden()
                    .rounded(px(12.0))
                    .border_1()
                    .border_color(colors.border)
                    .bg(colors.surface_muted)
                    .child(
                        BaseButton::new(ElementId::NamedChild(
                            self.id.clone().into(),
                            "format".into(),
                        ))
                        .accessibility_label(SharedString::from(format!(
                            "Format: {}. Switch format",
                            format.label()
                        )))
                        .on_click(move |_, window, cx| {
                            st_fmt.update(cx, |s, _| {
                                s.format = s.format.next();
                            });
                            window.refresh();
                        })
                        .h_full()
                        .min_w(px(58.0))
                        .px(px(10.0))
                        .flex()
                        .items_center()
                        .justify_center()
                        .border_r_1()
                        .border_color(colors.border)
                        .cursor_pointer()
                        .text_size(Typography::TEXT_XS)
                        .font_medium()
                        .text_color(colors.foreground)
                        .child(TextMorph::new(
                            ElementId::NamedChild(self.id.clone().into(), "fmt-label".into()),
                            format.label(),
                        )),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .px(px(10.0))
                            .flex()
                            .items_center()
                            .text_size(Typography::TEXT_XS)
                            .text_color(colors.foreground)
                            .id(ElementId::NamedChild(
                                self.id.clone().into(),
                                "input".into(),
                            ))
                            .test_support()
                            .child(
                                Input::new(&snap.input)
                                    .small()
                                    .appearance(false)
                                    .aria_label(self.label.clone()),
                            ),
                    )
                    .child(
                        BaseButton::new(ElementId::NamedChild(
                            self.id.clone().into(),
                            "copy-color".into(),
                        ))
                        .accessibility_label("Copy color value")
                        .on_click(move |_, window, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(
                                formatted_for_copy.to_string(),
                            ));
                            let until = motion_now(cx) * 1000.0 + 1600.0;
                            st_copy.update(cx, |s, _| s.copied_until_ms = Some(until));
                            window.refresh();
                        })
                        .h_full()
                        .px(px(10.0))
                        .flex()
                        .items_center()
                        .border_l_1()
                        .border_color(colors.border)
                        .cursor_pointer()
                        .text_size(Typography::TEXT_XS)
                        .text_color(if copied {
                            colors.success
                        } else {
                            colors.text_secondary
                        })
                        .child(SharedString::from(if copied { "Copied" } else { "Copy" })),
                    );

            // Contrast readout
            let contrast_row = div()
                .w_full()
                .flex()
                .items_center()
                .gap(px(10.0))
                .child(
                    div()
                        .w(px(36.0))
                        .h(px(28.0))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(9.0))
                        .border_1()
                        .border_color(colors.border)
                        .bg(bg_hsla)
                        .text_size(Typography::TEXT_SM)
                        .font_medium()
                        .text_color(current_hsla)
                        .child("Aa"),
                )
                .child(
                    div()
                        .text_size(Typography::TEXT_SM)
                        .font_medium()
                        .text_color(colors.foreground)
                        .child(SharedString::from(format!("{ratio:.2}:1"))),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(Typography::TEXT_XS)
                        .text_color(colors.text_secondary)
                        .truncate()
                        .child("against background"),
                )
                .child(
                    div()
                        .h(px(22.0))
                        .px(px(8.0))
                        .flex()
                        .items_center()
                        .rounded_full()
                        .bg(grade_bg)
                        .text_size(Typography::TEXT_XS)
                        .font_medium()
                        .text_color(grade_fg)
                        .child(SharedString::from(grade.label())),
                );

            // Swatches bar
            let st_save = internal.clone();
            let cb_sw_save = self.on_swatches_change.clone();
            let max_sw = self.max_swatches;
            let hex_for_save = hex.clone();

            let swatch_buttons = swatches.iter().enumerate().map(|(idx, entry)| {
                let is_current = entry.color.to_ascii_uppercase() == hex.as_ref();
                let parsed = parse_color(entry.color.as_ref(), hsva.h)
                    .map(|c| rgba_to_hsla(hsv_to_rgb(c)))
                    .unwrap_or(current_hsla);
                let st_apply = internal.clone();
                let st_key = internal.clone();
                let cb_sw_key = self.on_swatches_change.clone();
                let commit_sw = commit_helper.clone();
                let entry_color = entry.color.clone();
                let entry_id = entry.id.clone();

                BaseButton::new(ElementId::NamedChild(
                    self.id.clone().into(),
                    SharedString::from(format!("swatch-{}", entry.id)),
                ))
                .accessibility_label(SharedString::from(format!(
                    "{}. Delete to remove",
                    entry.color
                )))
                .on_click(move |_, window, cx| {
                    let cur_h = st_apply.read(cx).hsva.h;
                    if let Some(next) = parse_color(entry_color.as_ref(), cur_h) {
                        commit_sw(next, &st_apply, window, cx);
                    }
                })
                .on_key_down(move |event: &KeyDownEvent, window, cx| {
                    let key = event.keystroke.key.as_str();
                    let alt = event.keystroke.modifiers.alt;
                    let mut updated: Option<Vec<ColorSwatch>> = None;
                    st_key.update(cx, |s, _| {
                        if key == "delete" || key == "backspace" {
                            s.swatches.retain(|item| item.id != entry_id);
                            updated = Some(s.swatches.clone());
                        } else if alt && (key == "left" || key == "right") {
                            let to = if key == "left" {
                                idx.saturating_sub(1)
                            } else {
                                (idx + 1).min(s.swatches.len().saturating_sub(1))
                            };
                            if to != idx && idx < s.swatches.len() {
                                let item = s.swatches.remove(idx);
                                s.swatches.insert(to, item);
                                updated = Some(s.swatches.clone());
                            }
                        }
                    });
                    if let Some(list) = updated {
                        if let Some(ref handler) = cb_sw_key {
                            handler(&list, window, cx);
                        }
                        window.refresh();
                    }
                })
                .w(px(28.0))
                .h(px(28.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .border_2()
                .border_color(if is_current {
                    colors.foreground
                } else {
                    Hsla::transparent_black()
                })
                .cursor_pointer()
                .child(render_chip(parsed, if is_current { 20.0 } else { 24.0 }))
            });

            let swatches_row = div()
                .w_full()
                .flex()
                .items_center()
                .gap(px(6.0))
                .child(
                    BaseButton::new(ElementId::NamedChild(
                        self.id.clone().into(),
                        "save-swatch".into(),
                    ))
                    .accessibility_label(SharedString::from(format!("Save {hex_for_save}")))
                    .on_click(move |_, window, cx| {
                        let mut updated = Vec::new();
                        st_save.update(cx, |s, _| {
                            let id = SharedString::from(format!("swatch-{}", s.next_swatch_id));
                            s.next_swatch_id += 1;
                            s.swatches
                                .insert(0, ColorSwatch::new(id, color_to_hex(s.hsva)));
                            s.swatches.truncate(max_sw);
                            updated = s.swatches.clone();
                        });
                        if let Some(ref handler) = cb_sw_save {
                            handler(&updated, window, cx);
                        }
                        window.refresh();
                    })
                    .w(px(28.0))
                    .h(px(28.0))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .border_1()
                    .border_color(colors.border)
                    .cursor_pointer()
                    .text_size(Typography::TEXT_SM)
                    .text_color(colors.text_secondary)
                    .child("+"),
                )
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(4.0))
                        .children(swatch_buttons),
                );

            let st_done = internal.clone();
            Some(
                div()
                    .id(ElementId::NamedChild(
                        self.id.clone().into(),
                        "panel".into(),
                    ))
                    .test_support()
                    .on_mouse_down_out(move |event, window, cx| {
                        if !close_trigger_bounds
                            .borrow()
                            .is_some_and(|b| b.contains(&event.position))
                        {
                            close_outside.update(cx, |s, _| s.open = false);
                            window.refresh();
                        }
                    })
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        if event.keystroke.key == "escape" {
                            close_key.update(cx, |s, _| s.open = false);
                            window.focus(&focus_restore, cx);
                            window.refresh();
                            cx.stop_propagation();
                        }
                    })
                    .role(Role::Dialog)
                    .aria_label(SharedString::from(format!("{} color", self.label)))
                    .w(px(panel_width))
                    .max_h(window.viewport_size().height - px(16.0))
                    .overflow_y_scroll()
                    .p(px(14.0))
                    .flex()
                    .flex_col()
                    .gap(px(12.0))
                    .rounded(px(12.0))
                    .border_1()
                    .border_color(colors.border)
                    .bg(popup_surface)
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(10.0))
                                    .child(render_chip(current_hsla, 28.0))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .child(
                                                div()
                                                    .text_size(Typography::TEXT_XS)
                                                    .text_color(colors.text_secondary)
                                                    .child(self.label.clone()),
                                            )
                                            .child(
                                                div()
                                                    .text_size(Typography::TEXT_SM)
                                                    .font_medium()
                                                    .text_color(colors.foreground)
                                                    .child(hex.clone()),
                                            ),
                                    ),
                            )
                            .child(
                                BaseButton::new(ElementId::NamedChild(
                                    self.id.clone().into(),
                                    "done".into(),
                                ))
                                .accessibility_label("Done")
                                .on_click(move |_, window, cx| {
                                    st_done.update(cx, |s, _| s.open = false);
                                    window.refresh();
                                })
                                .h(px(28.0))
                                .px(px(10.0))
                                .flex()
                                .items_center()
                                .rounded(Radii::CONTROL)
                                .border_1()
                                .border_color(colors.border)
                                .cursor_pointer()
                                .text_size(Typography::TEXT_XS)
                                .text_color(colors.foreground)
                                .child("Done"),
                            ),
                    )
                    .child(area)
                    .child(hue_slider)
                    .child(alpha_slider)
                    .child(format_row)
                    .when(snap.invalid, |d| {
                        d.child(
                            div()
                                .text_size(Typography::TEXT_XS)
                                .text_color(colors.danger)
                                .child("请输入有效的颜色值"),
                        )
                    })
                    .child(contrast_row)
                    .child(swatches_row),
            )
        } else {
            None
        };

        div()
            .id(self.id.clone())
            .test_support()
            .flex()
            .flex_col()
            .items_start()
            .gap(Spacing::S2)
            .child(trigger)
            .when_some(panel, |this, p| {
                let bounds = snap.trigger_bounds.borrow().unwrap_or_default();
                this.child(
                    gpui_kit::deferred(
                        gpui_kit::base::Positioner::side(bounds)
                            .placement(gpui_kit::base::Placement::Bottom)
                            .align(gpui_kit::base::Align::End)
                            .offset(px(6.0))
                            .margin(px(8.0))
                            .child(p.with_animation(
                                ElementId::NamedChild(
                                    self.id.clone().into(),
                                    "popover-enter".into(),
                                ),
                                gpui_kit::Animation::new(std::time::Duration::from_millis(150)),
                                move |p, delta| {
                                    p.opacity(delta)
                                        .shadow(crate::floating_shadows(theme.mode, delta))
                                },
                            )),
                    )
                    .with_priority(30),
                )
            })
    }
}
