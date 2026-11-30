//! Compact toolbar adaptation of arc-ui 0.1.0 inputs/input.rs (MIT).
//! Same editing engine and Arc theme/focus language, without the form label row.
use arc_gpui::tokens::ActiveArcTheme as _;
use gpui_kit::{
    component::input::{Input as KitInput, InputState},
    prelude::*,
    *,
};
#[derive(IntoElement)]
pub struct CompactInput {
    id: ElementId,
    label: SharedString,
    state: Entity<InputState>,
    disabled: bool,
}
impl CompactInput {
    pub fn new(
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        state: &Entity<InputState>,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            state: state.clone(),
            disabled: false,
        }
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}
impl RenderOnce for CompactInput {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let colors = cx.arc_theme().colors;
        let focused = self.state.read(cx).focus_handle(cx).is_focused(w);
        let focus = self.state.clone();
        let disabled = self.disabled;
        div()
            .id(self.id)
            .test_support()
            .aria_label(self.label)
            .h(px(30.))
            .w_full()
            .min_w_0()
            .px_2()
            .flex()
            .items_center()
            .rounded(px(6.))
            .border_1()
            .border_color(if focused {
                colors.foreground
            } else {
                colors.border_strong
            })
            .bg(colors.surface)
            .text_size(px(12.))
            .text_color(colors.foreground)
            .hover(move |s| s.border_color(colors.foreground))
            .on_mouse_down(MouseButton::Left, move |_, w, cx| {
                if !disabled {
                    focus.read(cx).focus_handle(cx).focus(w, cx)
                }
            })
            .child(
                KitInput::new(&self.state)
                    .appearance(false)
                    .disabled(disabled)
                    .w_full(),
            )
    }
}
