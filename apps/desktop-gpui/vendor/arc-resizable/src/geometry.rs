// Derived from Arc-rs ef516f09, MIT © 2026 Elia Kuratli / Arc-rs Contributors.
/// Default minimum width in `px` before a pane starts resisting (`80px`).
pub const PANEL_DEFAULT_MIN: f32 = 80.0;
/// Asymptotic rubber-band stretch cap in `px` past a pane limit (`44px`).
pub const PANEL_STRETCH_LIMIT: f32 = 44.0;
/// Standard keyboard resize step in `px` (`16px`).
pub const PANEL_KEY_STEP: f32 = 16.0;
/// Shift-modified keyboard resize step in `px` (`64px`).
pub const PANEL_KEY_BIG_STEP: f32 = 64.0;

/// Collapse state of the pair of panes adjacent to a divider handle.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DividerCollapseMode {
    #[default]
    Open,
    /// The pane before the divider is collapsed (`width == 0`).
    Before,
    /// The pane after the divider is collapsed (`width == 0`).
    After,
}

/// Elastic rubber-band curve past a pane's `min_size` / `max_size`, approaching [`PANEL_STRETCH_LIMIT`] (`44px`).
pub fn panel_rubber(overshoot: f32) -> f32 {
    let o = overshoot.max(0.0);
    o * PANEL_STRETCH_LIMIT * 0.55 / (PANEL_STRETCH_LIMIT + 0.55 * o)
}

/// Applies [`panel_rubber`] outside `[lo, hi]`.
pub fn panel_band(value: f32, lo: f32, hi: f32) -> f32 {
    if value < lo {
        lo - panel_rubber(lo - value)
    } else if value > hi {
        hi + panel_rubber(value - hi)
    } else {
        value
    }
}

/// Width threshold (`px`) below which a collapsible pane snaps closed (`min - max(min * 0.5, 40)`).
pub fn panel_collapse_threshold(min_size: f32) -> f32 {
    min_size - (min_size * 0.5).max(40.0)
}

/// Resolves `(DividerCollapseMode, pane_a_width)` for a divider drag at `raw_a` within `pair_width`
/// and limits `[lo, hi]`.
#[allow(clippy::too_many_arguments)]
pub fn resolve_panel_boundary(
    raw_a: f32,
    pair_width: f32,
    lo: f32,
    hi: f32,
    min_a: f32,
    min_b: f32,
    collapsible_a: bool,
    collapsible_b: bool,
) -> (DividerCollapseMode, f32) {
    if collapsible_a && raw_a < panel_collapse_threshold(min_a) {
        return (DividerCollapseMode::Before, 0.0);
    }
    if collapsible_b && (pair_width - raw_a) < panel_collapse_threshold(min_b) {
        return (DividerCollapseMode::After, pair_width);
    }
    (DividerCollapseMode::Open, panel_band(raw_a, lo, hi))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn panel_rubber_approaches_44px_asymptote() {
        assert!(panel_rubber(0.0).abs() < 1e-5);
        let r40 = panel_rubber(40.0);
        let r200 = panel_rubber(200.0);
        assert!(r40 > 12.0 && r40 < PANEL_STRETCH_LIMIT);
        assert!(r200 > r40 && r200 < PANEL_STRETCH_LIMIT);
    }

    #[test]
    fn resolve_panel_boundary_snaps_collapsible_panes_below_threshold() {
        // min_a = 120 -> collapse threshold = 120 - 60 = 60
        let (mode_closed, w_closed) =
            resolve_panel_boundary(48.0, 600.0, 120.0, 480.0, 120.0, 120.0, true, false);
        assert_eq!(mode_closed, DividerCollapseMode::Before);
        assert!(w_closed.abs() < 1e-4);

        // Above threshold but below min_a -> rubber-banded open
        let (mode_band, w_band) =
            resolve_panel_boundary(90.0, 600.0, 120.0, 480.0, 120.0, 120.0, true, false);
        assert_eq!(mode_band, DividerCollapseMode::Open);
        assert!(w_band > 90.0 && w_band < 120.0);
    }
}
