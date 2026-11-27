//! Ported from Arc (MIT) © 2026 Elia Kuratli
//! Reference: `Arc源码/arc-library/registry/components/resizable-panels/resizable-panels.tsx` & `.module.css`
//!
//! P3 Component #14: `resizable-panels`
//! Local adaptation of Arc-rs ef516f09: both axes, retained control state and
//! full-container sizing. See README.md for integration fixes and provenance.
//!
//! - Horizontal split view with `1px` visual dividers (`13px` grab area) and a `4×32px` center grip
//!   pill that springs from `scaleY(0.6) -> 1.0` when hovered, focused, or dragged.
//! - Dividers follow the pointer 1:1 inside `[lo, hi]`, apply asymptotic rubber-band resistance
//!   (`panel_rubber`, `STRETCH = 44px`) past a pane's `min_size` / `max_size`, and snap
//!   `collapsible` panes closed once dragged below `panel_collapse_threshold(min)`
//!   (`min - max(min * 0.5, 40)`).
//! - Collapsing panes dissolve (`opacity = clamp(width / min_size, 0, 1)`) rather than reflowing
//!   below their minimum width; collapsed dividers reveal an `18×40px` restore tab with a directional
//!   chevron (`ChevronRight` when the leading pane is hidden, `ChevronLeft` when the trailing pane
//!   is hidden).
//! - Clicking a collapsed divider (or pressing `Enter`) restores the hidden pane; double-clicking a
//!   divider resets all panes to their default shares on `motion.spring.smooth`; `ArrowLeft` /
//!   `ArrowRight` step by `16px` (`Shift` -> `64px`) on `motion.spring.snappy`, and `Home` / `End`
//!   jump to limits.

mod geometry;
mod panel;
mod state;
mod view;

pub use geometry::*;
pub use panel::ResizablePanel;
pub use state::ResizableState;
pub use view::ResizablePanels;
