// Derived from Arc-rs ef516f09, MIT © 2026 Elia Kuratli / Arc-rs Contributors.
use crate::{DividerCollapseMode, ResizablePanel};
use gpui_kit::{Bounds, Context, FocusHandle, Pixels};
use std::{cell::RefCell, rc::Rc};

#[derive(Clone)]
pub struct ResizableState {
    pub(crate) available: f32,
    pub(crate) keyboard_motion: bool,
    pub(crate) preferred_pixels: Vec<Option<f32>>,
    limits: Vec<(f32, Option<f32>)>,
    /// Target share weights (normalized to sum to `100.0`).
    pub(crate) shares: Vec<f32>,
    pub(crate) collapsed: Vec<bool>,
    pub(crate) restore_shares: Vec<Option<f32>>,
    pub(crate) hovered_handle: Option<usize>,
    pub(crate) focused_handle: usize,
    pub(crate) dragging_handle: Option<usize>,
    pub(crate) drag_moved: bool,
    pub(crate) drag_start_x: f32,
    pub(crate) drag_a0_px: f32,
    pub(crate) drag_b0_px: f32,
    pub(crate) drag_pair_px: f32,
    pub(crate) drag_lo_px: f32,
    pub(crate) drag_hi_px: f32,
    pub(crate) drag_live_a_px: f32,
    pub(crate) drag_mode: DividerCollapseMode,
    pub(crate) drag_start_mode: DividerCollapseMode,
    pub(crate) group_bounds: Rc<RefCell<Option<Bounds<Pixels>>>>,
    pub(crate) focus_handle: FocusHandle,
}

impl ResizableState {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self::from_panels(&[], cx.focus_handle())
    }

    pub fn is_open(&self, index: usize) -> bool {
        !self.collapsed.get(index).copied().unwrap_or(false)
    }

    pub fn toggle(&mut self, index: usize, cx: &mut Context<Self>) {
        self.set_open(index, !self.is_open(index), cx);
    }

    pub fn set_open(&mut self, index: usize, open: bool, cx: &mut Context<Self>) {
        if index >= self.shares.len() || self.is_open(index) == open {
            return;
        }
        let neighbour = if index == 0 { 1 } else { index - 1 };
        let pair = self.shares[index] + self.shares[neighbour];
        if open {
            let pair_pixels = pair / 100. * self.available;
            let scale =
                (pair_pixels / (self.limits[index].0 + self.limits[neighbour].0).max(1.)).min(1.);
            let lower = self.limits[index].0 * scale / self.available.max(1.) * 100.;
            let upper = (pair_pixels - self.limits[neighbour].0 * scale)
                .min(self.limits[index].1.unwrap_or(pair_pixels))
                / self.available.max(1.)
                * 100.;
            let restored = self.restore_shares[index]
                .unwrap_or(pair * 0.25)
                .clamp(lower, upper.max(lower));
            self.shares[index] = restored;
            self.shares[neighbour] = pair - restored;
        } else {
            self.restore_shares[index] = Some(self.shares[index]);
            self.shares[index] = 0.;
            self.shares[neighbour] = pair;
        }
        self.collapsed[index] = !open;
        self.dragging_handle = None;
        self.keyboard_motion = false;
        cx.notify();
    }

    pub(crate) fn from_panels(panels: &[ResizablePanel], focus_handle: FocusHandle) -> Self {
        let collapsed: Vec<bool> = panels
            .iter()
            .map(|p| p.collapsible && p.default_collapsed)
            .collect();
        let raw: Vec<f32> = panels
            .iter()
            .zip(collapsed.iter())
            .map(|(p, &col)| if col { 0.0 } else { p.default_size })
            .collect();
        let sum: f32 = raw.iter().sum::<f32>().max(1.0);
        let shares = raw.into_iter().map(|v| v / sum * 100.0).collect();
        let count = panels.len();
        Self {
            available: 0.,
            keyboard_motion: false,
            preferred_pixels: panels.iter().map(|p| p.pixel_size).collect(),
            limits: panels.iter().map(|p| (p.min_size, p.max_size)).collect(),
            shares,
            collapsed,
            restore_shares: vec![None; count],
            hovered_handle: None,
            focused_handle: 0,
            dragging_handle: None,
            drag_moved: false,
            drag_start_x: 0.0,
            drag_a0_px: 0.0,
            drag_b0_px: 0.0,
            drag_pair_px: 0.0,
            drag_lo_px: 0.0,
            drag_hi_px: 0.0,
            drag_live_a_px: 0.0,
            drag_mode: DividerCollapseMode::Open,
            drag_start_mode: DividerCollapseMode::Open,
            group_bounds: Rc::new(RefCell::new(None)),
            focus_handle,
        }
    }
}
