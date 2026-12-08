//! Compact, floating variants of the pinned Arc source controls. See README.md.
mod button;
mod color_picker;
mod dialog;
mod drawer;
mod segmented_control;
mod select;
mod shortcut_recorder;
pub use button::{Button, ButtonSize, ButtonVariant};
pub use color_picker::ColorPicker;
pub use dialog::Dialog;
pub use drawer::Drawer;
pub use segmented_control::{Segment, SegmentedControl};
pub use select::{Select, SelectOption};
pub use shortcut_recorder::*;

/// GPUI fades individual primitives. Ramp shadows faster so they cannot show
/// through the popup as a dark rectangle during the old popover enter motion.
pub(crate) fn floating_shadows(
    mode: arc_gpui::tokens::ThemeMode,
    progress: f32,
) -> Vec<gpui_kit::BoxShadow> {
    arc_gpui::tokens::Shadows::floating(mode)
        .into_iter()
        .map(|mut shadow| {
            shadow.color.a *= progress * progress * progress;
            shadow
        })
        .collect()
}
mod compact_input;
pub use compact_input::CompactInput;
