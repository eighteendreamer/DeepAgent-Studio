mod arc;
pub(crate) mod fonts;
pub mod model;
pub(crate) mod options;
mod runtime;
#[cfg(test)]
mod tests;
mod tokens;
pub mod wallpaper;
#[cfg(test)]
pub use runtime::snapshot;
pub use runtime::{attach, controller, Controller};
pub use tokens::{
    card, code_surface, color, host_background, surface, system_dark, viewport, wallpaper_layer,
    workspace,
};

#[cfg(test)]
use gpui_kit::component::ThemeMode;
use gpui_kit::App;

pub fn init(cx: &mut App) {
    arc_gpui::ui::install_overlay_layer(cx);
    fonts::init(cx);
    tokens::apply(&model::ThemeState::default(), None, cx);
    options::apply(&model::ThemeState::default(), cx);
}
/// Kit's root and workspace have different opacity, so every modal gets its
/// own readable material rather than inheriting a transparent window root.
pub fn dialog(
    dialog: gpui_kit::component::dialog::Dialog,
    cx: &App,
) -> gpui_kit::component::dialog::Dialog {
    use gpui_kit::{component::Theme, Styled};
    dialog.bg(Theme::global(cx).popover)
}

#[cfg(test)]
pub fn toggle(cx: &mut App) {
    let mut value = snapshot(cx);
    let mode = if value.variant(tokens::system_dark(cx)) == model::Variant::Dark {
        ThemeMode::Light
    } else {
        ThemeMode::Dark
    };
    value.mode = if mode.is_dark() {
        model::Mode::Dark
    } else {
        model::Mode::Light
    };
    // Tests exercise the same live theme projection without persisting.
    let sample = if let Some(entity) = runtime::try_controller(cx) {
        let sample = entity.read(cx).sample.clone();
        entity.update(cx, |state, cx| {
            state.value = value.clone();
            cx.notify();
        });
        sample
    } else {
        None
    };
    tokens::apply(&value, sample.as_ref(), cx);
    options::apply(&value, cx);
}
