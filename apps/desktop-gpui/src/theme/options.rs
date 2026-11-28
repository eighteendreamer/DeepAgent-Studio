//! Native UI preferences added to the existing appearance document.
use gpui_kit::{base, component::Theme, px, App};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Motion {
    #[default]
    System,
    On,
    Off,
}
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DiffMarkers {
    #[default]
    Color,
    Symbols,
}
pub fn apply(value: &super::model::ThemeState, cx: &mut App) {
    super::arc::apply(cx);
    let p = &value.preferences;
    Theme::update(cx, |t| {
        t.font_size = px(p.ui_font_size as f32);
        t.mono_font_size = px(p.code_font_size as f32);
    });
    base::set_reduce_motion_preference(
        match p.reduce_motion {
            Motion::System => base::ReduceMotionPreference::System,
            Motion::On => base::ReduceMotionPreference::Reduce,
            Motion::Off => base::ReduceMotionPreference::Allow,
        },
        cx,
    );
}
