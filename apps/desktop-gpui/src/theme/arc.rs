//! Project the existing theme into Arc's source components; retain upstream geometry/motion.
use arc_gpui::tokens::{Accent, ArcTheme, ThemeMode};
use gpui_kit::{component::ActiveTheme, App};

pub(super) fn apply(cx: &mut App) {
    let kit = cx.theme();
    let mut arc = ArcTheme::new(
        if kit.mode.is_dark() {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        },
        Accent::Neutral,
    );
    let c = &mut arc.colors;
    c.background = super::viewport(cx);
    c.surface = super::card(cx);
    c.surface_raised = kit.popover;
    c.surface_muted = kit.muted;
    c.foreground = kit.foreground;
    c.text_secondary = kit.muted_foreground;
    c.text_muted = kit.muted_foreground;
    c.border = kit.border;
    c.border_subtle = kit.border;
    c.border_strong = kit.border;
    c.accent = kit.primary;
    c.accent_strong = kit.primary_hover;
    c.accent_subtle = kit.selection;
    c.accent_foreground = kit.primary_foreground;
    c.control_on = kit.primary;
    c.control_on_subtle = kit.selection;
    c.control_fill = kit.primary;
    c.control_glyph = kit.primary_foreground;
    c.focus_ring = kit.ring;
    c.focus_outline = kit.ring;
    c.success = kit.success;
    c.warning = kit.warning;
    c.danger = kit.danger;
    c.info = kit.primary;
    cx.set_global(arc);
}
