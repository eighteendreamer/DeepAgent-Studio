// Derived from Arc-rs ef516f09, MIT © 2026 Elia Kuratli / Arc-rs Contributors.
use std::rc::Rc;

use arc_motion::{arc_spring, is_reduced_motion};
use arc_tokens::{Radii, Shadows};
use gpui_kit::{
    App, ElementId, Hsla, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement, PathBuilder, RenderOnce, Role, SharedString, Styled,
    TestSupportExt as _, Window, canvas, div, point, prelude::*, px,
};
use gpui_kit::{Entity, component::ActiveTheme, relative};

use crate::{ResizablePanel, ResizableState, geometry::*};

fn paint_horizontal_chevron(
    cx: f32,
    cy: f32,
    point_right: bool,
    vertical: bool,
    color: Hsla,
    window: &mut Window,
) {
    let dir = if point_right { 1.0_f32 } else { -1.0_f32 };
    let mut b = PathBuilder::stroke(px(1.75));
    let coord = |a, b| {
        if vertical {
            point(px(cx + b), px(cy + a))
        } else {
            point(px(cx + a), px(cy + b))
        }
    };
    b.move_to(coord(-1.6 * dir, -3.6));
    b.line_to(coord(2.0 * dir, 0.));
    b.line_to(coord(-1.6 * dir, 3.6));
    if let Ok(path) = b.build() {
        window.paint_path(path, color);
    }
}

type LayoutChangeCallback = Rc<dyn Fn(&[f32], &mut Window, &mut App)>;

/// Arc `ResizablePanels` — horizontal split pane group with 1:1 divider drag, `44px` rubber-band
/// resistance past limits, collapsible panes with restore tabs, double-click reset, and keyboard resizing.
#[derive(IntoElement)]
pub struct ResizablePanels {
    id: ElementId,
    label: Option<SharedString>,
    height: f32,
    vertical: bool,
    fill: bool,
    state: Option<Entity<ResizableState>>,
    panels: Vec<ResizablePanel>,
    on_layout_change: Option<LayoutChangeCallback>,
}

impl ResizablePanels {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            label: None,
            height: 280.0,
            vertical: false,
            fill: false,
            state: None,
            panels: Vec::new(),
            on_layout_change: None,
        }
    }

    pub fn vertical(mut self) -> Self {
        self.vertical = true;
        self
    }
    pub fn fill(mut self) -> Self {
        self.fill = true;
        self
    }
    pub fn with_state(mut self, state: &Entity<ResizableState>) -> Self {
        self.state = Some(state.clone());
        self
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn height(mut self, height_px: f32) -> Self {
        self.height = height_px.max(120.0);
        self
    }

    pub fn panel(mut self, panel: ResizablePanel) -> Self {
        self.panels.push(panel);
        self
    }

    pub fn panels(mut self, panels: impl IntoIterator<Item = ResizablePanel>) -> Self {
        self.panels.extend(panels);
        self
    }

    pub fn on_layout_change(
        mut self,
        handler: impl Fn(&[f32], &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_layout_change = Some(Rc::new(handler));
        self
    }
}

impl RenderOnce for ResizablePanels {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let theme = arc_tokens::ArcTheme::new(
            if cx.theme().mode.is_dark() {
                arc_tokens::ThemeMode::Dark
            } else {
                arc_tokens::ThemeMode::Light
            },
            arc_tokens::Accent::Neutral,
        );
        let mut colors = theme.colors;
        colors.border = cx.theme().border;
        colors.border_strong = cx.theme().muted_foreground;
        colors.foreground = cx.theme().foreground;
        colors.text_secondary = cx.theme().muted_foreground;
        colors.surface = cx.theme().background;
        let vertical = self.vertical;
        let motion = theme.motion;
        let reduced = is_reduced_motion(cx);
        let count = self.panels.len();

        let state_id = ElementId::NamedChild(
            self.id.clone().into(),
            "__arc-resizable-panels-state".into(),
        );
        let internal = self.state.unwrap_or_else(|| {
            window.use_keyed_state(state_id, cx, |_, cx| ResizableState::new(cx))
        });
        if internal.read(cx).shares.len() != count {
            internal.update(cx, |state, _| {
                *state = ResizableState::from_panels(&self.panels, state.focus_handle.clone());
            });
        }
        let snap = internal.read(cx).clone();
        let gaps = count.saturating_sub(1) as f32;
        let total_w = snap
            .group_bounds
            .borrow()
            .map(|b| {
                f32::from(if vertical {
                    b.size.height
                } else {
                    b.size.width
                })
            })
            .unwrap_or(680.0)
            .max(240.0);
        let available = (total_w - gaps).max(1.0);
        // Keep pixel side panes stable when nested groups or the window resize.
        if (snap.available - available).abs() > 0.1 {
            internal.update(cx, |state, _| {
                let mut fixed_total = 0.;
                for (i, panel) in self.panels.iter().enumerate() {
                    if let Some(initial) = panel.pixel_size {
                        if !state.collapsed[i] {
                            let min_total: f32 = self
                                .panels
                                .iter()
                                .enumerate()
                                .filter(|(j, _)| !state.collapsed[*j])
                                .map(|(_, p)| p.min_size)
                                .sum();
                            let scale = (available / min_total.max(1.)).min(1.);
                            let other_min: f32 = self
                                .panels
                                .iter()
                                .enumerate()
                                .filter(|(j, _)| *j != i && !state.collapsed[*j])
                                .map(|(_, p)| p.min_size * scale)
                                .sum();
                            let extent = state.preferred_pixels[i].unwrap_or(initial).clamp(
                                panel.min_size * scale,
                                panel
                                    .max_size
                                    .unwrap_or(available)
                                    .min(available - other_min)
                                    .max(panel.min_size * scale),
                            );
                            state.shares[i] = extent / available * 100.;
                            fixed_total += state.shares[i];
                        } else {
                            // A pane starting closed has no previous live share yet.
                            // Seed its first restore from the configured pixel extent.
                            let pixels = state.restore_shares[i]
                                .map(|saved| saved / 100. * state.available)
                                .unwrap_or(state.preferred_pixels[i].unwrap_or(initial));
                            state.restore_shares[i] = Some(pixels / available * 100.);
                        }
                    }
                }
                let flexible: Vec<_> = self
                    .panels
                    .iter()
                    .enumerate()
                    .filter(|(i, p)| p.pixel_size.is_none() && !state.collapsed[*i])
                    .map(|(i, _)| i)
                    .collect();
                if !flexible.is_empty() {
                    let share = (100. - fixed_total).max(0.) / flexible.len() as f32;
                    for i in flexible {
                        state.shares[i] = share;
                    }
                }
                state.available = available;
            });
        }
        let snap = internal.read(cx).clone();

        let min_total: f32 = self.panels.iter().map(|p| p.min_size).sum::<f32>().max(1.0);
        let mins: Vec<f32> = self
            .panels
            .iter()
            .map(|p| {
                if available < min_total {
                    p.min_size * available / min_total
                } else {
                    p.min_size
                }
            })
            .collect();
        let maxs: Vec<f32> = self
            .panels
            .iter()
            .map(|p| p.max_size.unwrap_or(available))
            .collect();
        let min_of = |idx: usize| -> f32 { mins.get(idx).copied().unwrap_or(PANEL_DEFAULT_MIN) };
        let max_of = |idx: usize| -> f32 { maxs.get(idx).copied().unwrap_or(available) };

        let default_shares: Vec<f32> = {
            let fixed: f32 = self
                .panels
                .iter()
                .filter(|p| !(p.collapsible && p.default_collapsed))
                .filter_map(|p| p.pixel_size)
                .sum();
            let flexible: f32 = self
                .panels
                .iter()
                .filter(|p| p.pixel_size.is_none() && !(p.collapsible && p.default_collapsed))
                .map(|p| p.default_size)
                .sum::<f32>()
                .max(1.);
            self.panels
                .iter()
                .map(|p| {
                    if p.collapsible && p.default_collapsed {
                        0.
                    } else if let Some(size) = p.pixel_size {
                        size / available * 100.
                    } else {
                        p.default_size / flexible * (1. - fixed / available).max(0.) * 100.
                    }
                })
                .collect()
        };
        let default_collapsed: Vec<bool> = self
            .panels
            .iter()
            .map(|p| p.collapsible && p.default_collapsed)
            .collect();
        let default_pixels: Vec<Option<f32>> = self.panels.iter().map(|p| p.pixel_size).collect();

        // Compute each pane's current width in px (either live drag or spring-animated from target shares).
        let mut current_px = Vec::with_capacity(count);
        for idx in 0..count {
            let share = snap.shares.get(idx).copied().unwrap_or(0.0);
            let target_w = share / 100.0 * available;
            let live_w = if let Some(h) = snap.dragging_handle
                && snap.drag_moved
                && (idx == h || idx == h + 1)
            {
                let w = if idx == h {
                    snap.drag_live_a_px
                } else {
                    (snap.drag_pair_px - snap.drag_live_a_px).max(0.0)
                };
                let _ = arc_motion::arc_spring_with_options(
                    (self.id.clone(), SharedString::from(format!("pane-w-{idx}"))),
                    w,
                    arc_motion::spring::SpringOptions::new(motion.spring.snappy).with_travel(false),
                    window,
                    cx,
                );
                w
            } else if reduced {
                target_w
            } else {
                arc_spring(
                    (self.id.clone(), SharedString::from(format!("pane-w-{idx}"))),
                    target_w,
                    if snap.keyboard_motion {
                        motion.spring.snappy
                    } else {
                        motion.spring.smooth
                    },
                    window,
                    cx,
                )
            };
            current_px.push(live_w.max(0.0));
        }

        let bounds_ref = snap.group_bounds.clone();
        let active_drag = snap.dragging_handle;
        let int_win = internal.clone();
        let on_change_win = self.on_layout_change.clone();
        let collapsible_flags: Vec<(bool, f32)> = self
            .panels
            .iter()
            .enumerate()
            .map(|(i, p)| (p.collapsible, min_of(i)))
            .collect();

        let group_probe = canvas(
            move |rect, window, _| {
                if *bounds_ref.borrow() != Some(rect) {
                    *bounds_ref.borrow_mut() = Some(rect);
                    window.request_animation_frame();
                }
            },
            move |_, _, window, _| {
                if let Some(h) = active_drag {
                    let st_move = int_win.clone();
                    let flags_move = collapsible_flags.clone();
                    window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                        if !phase.bubble() {
                            return;
                        }
                        let x = f32::from(if vertical {
                            event.position.y
                        } else {
                            event.position.x
                        });
                        st_move.update(cx, |s, _| {
                            let dx = x - s.drag_start_x;
                            if !s.drag_moved && dx.abs() < 2.0 {
                                return;
                            }
                            s.drag_moved = true;
                            let (col_a, min_a) =
                                flags_move.get(h).copied().unwrap_or((false, 80.0));
                            let (col_b, min_b) =
                                flags_move.get(h + 1).copied().unwrap_or((false, 80.0));
                            let (mode, size_a) = resolve_panel_boundary(
                                s.drag_a0_px + dx,
                                s.drag_pair_px,
                                s.drag_lo_px,
                                s.drag_hi_px,
                                min_a,
                                min_b,
                                col_a,
                                col_b,
                            );
                            s.drag_mode = mode;
                            s.drag_live_a_px = size_a;
                        });
                        window.refresh();
                    });

                    let st_up = int_win.clone();
                    let cb_up = on_change_win.clone();
                    let flags_up = collapsible_flags.clone();
                    window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                        if !phase.bubble() {
                            return;
                        }
                        let mut notify_shares: Option<Vec<f32>> = None;
                        st_up.update(cx, |s, _| {
                            let moved = s.drag_moved;
                            let start_mode = s.drag_start_mode;
                            let mode = s.drag_mode;
                            let pair = s.drag_pair_px;
                            let lo = s.drag_lo_px;
                            let hi = s.drag_hi_px;
                            let raw_a = s.drag_live_a_px;
                            s.dragging_handle = None;
                            s.drag_moved = false;

                            let (_, min_a) = flags_up.get(h).copied().unwrap_or((false, 80.0));
                            let (_, min_b) = flags_up.get(h + 1).copied().unwrap_or((false, 80.0));

                            if !moved {
                                // Clicking a collapsed divider restores the hidden neighbour.
                                if start_mode != DividerCollapseMode::Open {
                                    let restored_a = match start_mode {
                                        DividerCollapseMode::Before => {
                                            let saved = s
                                                .restore_shares
                                                .get(h)
                                                .and_then(|v| *v)
                                                .map(|sh| sh / 100.0 * available)
                                                .unwrap_or(min_a);
                                            saved.clamp(lo, hi)
                                        }
                                        DividerCollapseMode::After => {
                                            let saved_b = s
                                                .restore_shares
                                                .get(h + 1)
                                                .and_then(|v| *v)
                                                .map(|sh| sh / 100.0 * available)
                                                .unwrap_or(min_b);
                                            (pair - saved_b).clamp(lo, hi)
                                        }
                                        DividerCollapseMode::Open => raw_a.clamp(lo, hi),
                                    };
                                    if let Some(c) = s.collapsed.get_mut(h) {
                                        *c = false;
                                    }
                                    if let Some(c) = s.collapsed.get_mut(h + 1) {
                                        *c = false;
                                    }
                                    s.shares[h] = restored_a / available * 100.0;
                                    s.shares[h + 1] =
                                        (pair - restored_a).max(0.0) / available * 100.0;
                                    notify_shares = Some(s.shares.clone());
                                }
                                return;
                            }

                            let final_a = match mode {
                                DividerCollapseMode::Before => {
                                    if s.drag_a0_px > 1.0 {
                                        s.restore_shares[h] =
                                            Some(s.drag_a0_px / available * 100.0);
                                    }
                                    0.0
                                }
                                DividerCollapseMode::After => {
                                    if s.drag_b0_px > 1.0 {
                                        s.restore_shares[h + 1] =
                                            Some(s.drag_b0_px / available * 100.0);
                                    }
                                    pair
                                }
                                DividerCollapseMode::Open => raw_a.clamp(lo, hi),
                            };
                            s.collapsed[h] = mode == DividerCollapseMode::Before;
                            s.collapsed[h + 1] = mode == DividerCollapseMode::After;
                            s.shares[h] = final_a / available * 100.0;
                            s.shares[h + 1] = (pair - final_a).max(0.0) / available * 100.0;
                            if mode == DividerCollapseMode::Open {
                                for i in [h, h + 1] {
                                    if s.preferred_pixels[i].is_some() {
                                        s.preferred_pixels[i] =
                                            Some(s.shares[i] / 100. * available);
                                    }
                                }
                            }
                            notify_shares = Some(s.shares.clone());
                        });
                        if let (Some(sh), Some(cb)) = (notify_shares, &cb_up) {
                            cb(&sh, window, cx);
                        }
                        window.refresh();
                    });
                }
            },
        )
        .absolute()
        .inset_0();

        let int_key = internal.clone();
        let on_change_key = self.on_layout_change.clone();
        let collapsible_for_key: Vec<(bool, f32, f32)> = self
            .panels
            .iter()
            .enumerate()
            .map(|(i, p)| (p.collapsible, min_of(i), max_of(i)))
            .collect();

        let mut root = div()
            .id(self.id.clone())
            .test_support()
            .track_focus(&snap.focus_handle)
            .role(Role::Group)
            .when_some(self.label, |d, l| d.aria_label(l))
            .relative()
            .w_full()
            .when(self.fill, |d| d.h_full())
            .when(!self.fill, |d| d.h(px(self.height)))
            .overflow_hidden()
            .flex()
            .when(vertical, |d| d.flex_col())
            .when(!vertical, |d| d.flex_row())
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                if !int_key.read(cx).focus_handle.is_focused(window) || count < 2 {
                    return;
                }
                let h = int_key.read(cx).focused_handle.min(count - 2);
                let (col_a, min_a, max_a) = collapsible_for_key[h];
                let (col_b, min_b, max_b) = collapsible_for_key[h + 1];
                let raw_key = event.keystroke.key.as_str();
                let key = if vertical {
                    match raw_key {
                        "up" | "arrowup" => "left",
                        "down" | "arrowdown" => "right",
                        _ => raw_key,
                    }
                } else {
                    raw_key
                };
                let step = if event.keystroke.modifiers.shift {
                    PANEL_KEY_BIG_STEP
                } else {
                    PANEL_KEY_STEP
                };

                let mut changed: Option<Vec<f32>> = None;
                int_key.update(cx, |s, _| {
                    let a_px = s.shares[h] / 100.0 * available;
                    let b_px = s.shares[h + 1] / 100.0 * available;
                    let pair = a_px + b_px;
                    let lo = min_a.max(pair - max_b).clamp(0.0, pair);
                    let hi = max_a.min(pair - min_b).clamp(lo, pair);
                    let mode = if s.collapsed[h] {
                        DividerCollapseMode::Before
                    } else if s.collapsed[h + 1] {
                        DividerCollapseMode::After
                    } else {
                        DividerCollapseMode::Open
                    };

                    match key {
                        "enter" => {
                            if mode != DividerCollapseMode::Open {
                                let target_a = if mode == DividerCollapseMode::Before {
                                    s.restore_shares[h]
                                        .map(|sh| sh / 100.0 * available)
                                        .unwrap_or(min_a)
                                        .clamp(lo, hi)
                                } else {
                                    let sb = s.restore_shares[h + 1]
                                        .map(|sh| sh / 100.0 * available)
                                        .unwrap_or(min_b);
                                    (pair - sb).clamp(lo, hi)
                                };
                                s.collapsed[h] = false;
                                s.collapsed[h + 1] = false;
                                s.shares[h] = target_a / available * 100.0;
                                s.shares[h + 1] = (pair - target_a).max(0.0) / available * 100.0;
                                changed = Some(s.shares.clone());
                            } else if col_a {
                                s.restore_shares[h] = Some(s.shares[h]);
                                s.collapsed[h] = true;
                                s.shares[h] = 0.0;
                                s.shares[h + 1] = pair / available * 100.0;
                                changed = Some(s.shares.clone());
                            } else if col_b {
                                s.restore_shares[h + 1] = Some(s.shares[h + 1]);
                                s.collapsed[h + 1] = true;
                                s.shares[h] = pair / available * 100.0;
                                s.shares[h + 1] = 0.0;
                                changed = Some(s.shares.clone());
                            }
                        }
                        "left" | "arrowleft" => {
                            if mode == DividerCollapseMode::After {
                                s.collapsed[h + 1] = false;
                                s.shares[h] = hi / available * 100.0;
                                s.shares[h + 1] = (pair - hi).max(0.0) / available * 100.0;
                            } else if mode == DividerCollapseMode::Open && a_px <= lo + 0.5 && col_a
                            {
                                s.restore_shares[h] = Some(s.shares[h]);
                                s.collapsed[h] = true;
                                s.shares[h] = 0.0;
                                s.shares[h + 1] = pair / available * 100.0;
                            } else if mode == DividerCollapseMode::Open {
                                let next_a = (a_px - step).clamp(lo, hi);
                                s.shares[h] = next_a / available * 100.0;
                                s.shares[h + 1] = (pair - next_a).max(0.0) / available * 100.0;
                            }
                            changed = Some(s.shares.clone());
                        }
                        "right" | "arrowright" => {
                            if mode == DividerCollapseMode::Before {
                                s.collapsed[h] = false;
                                s.shares[h] = lo / available * 100.0;
                                s.shares[h + 1] = (pair - lo).max(0.0) / available * 100.0;
                            } else if mode == DividerCollapseMode::Open && a_px >= hi - 0.5 && col_b
                            {
                                s.restore_shares[h + 1] = Some(s.shares[h + 1]);
                                s.collapsed[h + 1] = true;
                                s.shares[h] = pair / available * 100.0;
                                s.shares[h + 1] = 0.0;
                            } else if mode == DividerCollapseMode::Open {
                                let next_a = (a_px + step).clamp(lo, hi);
                                s.shares[h] = next_a / available * 100.0;
                                s.shares[h + 1] = (pair - next_a).max(0.0) / available * 100.0;
                            }
                            changed = Some(s.shares.clone());
                        }
                        "home" if mode == DividerCollapseMode::Open => {
                            s.shares[h] = lo / available * 100.0;
                            s.shares[h + 1] = (pair - lo).max(0.0) / available * 100.0;
                            changed = Some(s.shares.clone());
                        }
                        "end" if mode == DividerCollapseMode::Open => {
                            s.shares[h] = hi / available * 100.0;
                            s.shares[h + 1] = (pair - hi).max(0.0) / available * 100.0;
                            changed = Some(s.shares.clone());
                        }
                        _ => {}
                    }
                });
                if let Some(sh) = changed {
                    int_key.update(cx, |state, _| {
                        state.keyboard_motion = true;
                        for i in [h, h + 1] {
                            if state.preferred_pixels[i].is_some() && !state.collapsed[i] {
                                state.preferred_pixels[i] =
                                    Some(state.shares[i] / 100. * available);
                            }
                        }
                    });
                    if let Some(cb) = &on_change_key {
                        cb(&sh, window, cx);
                    }
                    window.refresh();
                }
            })
            .child(group_probe);

        for (index, panel) in self.panels.into_iter().enumerate() {
            if index > 0 {
                let handle_idx = index - 1;
                let mode = if snap.dragging_handle == Some(handle_idx) && snap.drag_moved {
                    snap.drag_mode
                } else if snap.collapsed.get(handle_idx).copied().unwrap_or(false) {
                    DividerCollapseMode::Before
                } else if snap.collapsed.get(index).copied().unwrap_or(false) {
                    DividerCollapseMode::After
                } else {
                    DividerCollapseMode::Open
                };

                let is_hovered = snap.hovered_handle == Some(handle_idx);
                let is_active = snap.dragging_handle == Some(handle_idx);
                let is_focused =
                    snap.focus_handle.is_focused(window) && snap.focused_handle == handle_idx;
                let show_grip =
                    (is_hovered || is_active || is_focused) && mode == DividerCollapseMode::Open;
                let grip_p = if reduced {
                    if show_grip { 1.0 } else { 0.0 }
                } else {
                    arc_spring(
                        (
                            self.id.clone(),
                            SharedString::from(format!("grip-p-{handle_idx}")),
                        ),
                        if show_grip { 1.0 } else { 0.0 },
                        motion.spring.snappy,
                        window,
                        cx,
                    )
                };
                let grip_h = 32.0 * (0.6 + 0.4 * grip_p);

                let line_bg = if mode != DividerCollapseMode::Open {
                    Hsla::transparent_black()
                } else if is_active || is_hovered {
                    colors.border_strong
                } else {
                    colors.border
                };
                let grip_bg = if is_active {
                    colors.foreground
                } else {
                    colors.border_strong
                };

                let int_hover = internal.clone();
                let int_down = internal.clone();
                let on_change_dbl = self.on_layout_change.clone();
                let focus_down = snap.focus_handle.clone();
                let def_shares = default_shares.clone();
                let def_col = default_collapsed.clone();
                let def_pixels = default_pixels.clone();
                let a_cur = current_px[handle_idx];
                let b_cur = current_px[index];
                let min_a = min_of(handle_idx);
                let max_a = max_of(handle_idx);
                let min_b = min_of(index);
                let max_b = max_of(index);

                let mut divider = div()
                    .id(ElementId::NamedChild(
                        self.id.clone().into(),
                        SharedString::from(format!("handle-{handle_idx}")),
                    ))
                    .test_support()
                    .role(Role::Slider)
                    .aria_label(panel.label.clone())
                    .relative()
                    .when(!vertical, |d| {
                        d.w(px(13.)).mx(px(-6.)).h_full().cursor_col_resize()
                    })
                    .when(vertical, |d| {
                        d.h(px(13.)).my(px(-6.)).w_full().cursor_row_resize()
                    })
                    .flex_none()
                    .bg(Hsla::transparent_black())
                    .on_hover(move |hovered, window, cx| {
                        int_hover.update(cx, |s, _| {
                            if *hovered {
                                s.hovered_handle = Some(handle_idx);
                            } else if s.hovered_handle == Some(handle_idx) {
                                s.hovered_handle = None;
                            }
                        });
                        window.refresh();
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        move |event: &MouseDownEvent, window, cx| {
                            // Nested separator hit bands can meet at a corner.
                            // The frontmost handle owns the gesture and focus.
                            cx.stop_propagation();
                            window.prevent_default();
                            focus_down.focus(window, cx);
                            // Use the platform click sequence. Timing two unrelated
                            // gestures treated a fast post-keyboard click as a reset.
                            let is_double = event.click_count >= 2;
                            if is_double {
                                int_down.update(cx, |s, _| {
                                    s.shares = def_shares.clone();
                                    s.keyboard_motion = false;
                                    s.preferred_pixels = def_pixels.clone();
                                    s.restore_shares = def_pixels
                                        .iter()
                                        .map(|size| size.map(|v| v / available * 100.))
                                        .collect();
                                    s.collapsed = def_col.clone();
                                    s.dragging_handle = None;
                                    s.drag_moved = false;
                                });
                                if let Some(cb) = &on_change_dbl {
                                    cb(&def_shares, window, cx);
                                }
                                window.refresh();
                                return;
                            }

                            let pair = a_cur + b_cur;
                            let mut lo = min_a.max(pair - max_b);
                            let mut hi = max_a.min(pair - min_b);
                            if a_cur > 0.0 && b_cur > 0.0 {
                                lo = lo.min(a_cur);
                                hi = hi.max(a_cur);
                            }
                            if lo > hi {
                                let mid = ((lo + hi) * 0.5).clamp(0.0, pair);
                                lo = mid;
                                hi = mid;
                            }
                            lo = lo.clamp(0.0, pair);
                            hi = hi.clamp(0.0, pair);

                            int_down.update(cx, |s, _| {
                                s.focused_handle = handle_idx;
                                s.keyboard_motion = false;
                                s.dragging_handle = Some(handle_idx);
                                s.drag_moved = false;
                                s.drag_start_x = f32::from(if vertical {
                                    event.position.y
                                } else {
                                    event.position.x
                                });
                                s.drag_a0_px = a_cur;
                                s.drag_b0_px = b_cur;
                                s.drag_pair_px = pair;
                                s.drag_lo_px = lo;
                                s.drag_hi_px = hi;
                                s.drag_live_a_px = a_cur;
                                s.drag_mode = mode;
                                s.drag_start_mode = mode;
                            });
                            window.refresh();
                        },
                    )
                    .child(
                        // The event-bearing element has the full 13px hit band;
                        // negative margins keep its layout contribution at 1px.
                        div()
                            .absolute()
                            .bg(line_bg)
                            .when(!vertical, |d| d.top_0().bottom_0().left(px(6.)).w(px(1.)))
                            .when(vertical, |d| d.left_0().right_0().top(px(6.)).h(px(1.))),
                    );

                if grip_p > 0.01 && mode == DividerCollapseMode::Open {
                    divider = divider.child(
                        div()
                            .id(ElementId::NamedChild(
                                self.id.clone().into(),
                                format!("grip-{handle_idx}").into(),
                            ))
                            .test_support()
                            .absolute()
                            .when(!vertical, |d| {
                                d.left(px(4.5))
                                    .top(relative(0.5))
                                    .mt(px(-grip_h * 0.5))
                                    .w(px(4.))
                                    .h(px(grip_h))
                            })
                            .when(vertical, |d| {
                                d.top(px(4.5))
                                    .left(relative(0.5))
                                    .ml(px(-grip_h * 0.5))
                                    .h(px(4.))
                                    .w(px(grip_h))
                            })
                            .rounded(Radii::PILL)
                            .bg(grip_bg)
                            .opacity(grip_p),
                    );
                }

                if mode != DividerCollapseMode::Open {
                    let restore_state = internal.clone();
                    let restore_index = if mode == DividerCollapseMode::Before {
                        handle_idx
                    } else {
                        index
                    };
                    let point_right = mode == DividerCollapseMode::Before;
                    let tab_left = if point_right { 11.0 } else { -16.0 };
                    let tab_border = if is_hovered {
                        colors.border_strong
                    } else {
                        colors.border
                    };
                    let tab_icon = if is_hovered {
                        colors.foreground
                    } else {
                        colors.text_secondary
                    };
                    divider = divider.child(
                        div()
                            .id(ElementId::NamedChild(
                                self.id.clone().into(),
                                format!("restore-{handle_idx}").into(),
                            ))
                            .test_support()
                            .role(Role::Button)
                            .aria_label("恢复面板")
                            .on_click(move |_, window, cx| {
                                restore_state.update(cx, |state, cx| {
                                    state.set_open(restore_index, true, cx)
                                });
                                window.refresh();
                            })
                            .absolute()
                            .when(!vertical, |d| {
                                d.left(px(tab_left))
                                    .top(relative(0.5))
                                    .mt(px(-20.))
                                    .w(px(18.))
                                    .h(px(40.))
                            })
                            .when(vertical, |d| {
                                d.top(px(tab_left))
                                    .left(relative(0.5))
                                    .ml(px(-20.))
                                    .h(px(18.))
                                    .w(px(40.))
                            })
                            .rounded(Radii::PILL)
                            .border_1()
                            .border_color(tab_border)
                            .bg(colors.surface)
                            .shadow(Shadows::resting(theme.mode))
                            .child(
                                canvas(
                                    |_, _, _| {},
                                    move |bounds, _, window, _| {
                                        let cx_pt = f32::from(bounds.origin.x)
                                            + f32::from(bounds.size.width) * 0.5;
                                        let cy_pt = f32::from(bounds.origin.y)
                                            + f32::from(bounds.size.height) * 0.5;
                                        paint_horizontal_chevron(
                                            cx_pt,
                                            cy_pt,
                                            point_right,
                                            vertical,
                                            tab_icon,
                                            window,
                                        );
                                    },
                                )
                                .size_full(),
                            ),
                    );
                }

                // Keep the Arc 13px grab band above adjacent scrollable panes.
                root = root.child(gpui_kit::deferred(divider));
            }

            let pane_w = current_px[index];
            let min_w = min_of(index);
            let fade_opacity = (pane_w / min_w.max(1.0)).clamp(0.0, 1.0);
            let inner_w = pane_w.max(min_w);

            root = root.child(
                div()
                    .id(ElementId::NamedChild(self.id.clone().into(), panel.id))
                    .test_support()
                    .relative()
                    .when(!vertical, |d| d.w(px(pane_w)).h_full())
                    .when(vertical, |d| d.h(px(pane_w)).w_full())
                    .flex_none()
                    .overflow_hidden()
                    .when(pane_w > 0.5, |d| {
                        d.child(
                            div()
                                .when(!vertical, |d| d.w(px(inner_w)).h_full())
                                .when(vertical, |d| d.h(px(inner_w)).w_full())
                                .opacity(fade_opacity)
                                .child(panel.content),
                        )
                    }),
            );
        }

        root
    }
}
