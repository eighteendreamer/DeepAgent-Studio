use gpui_kit::{
    component::resizable::{h_resizable, resizable_panel, ResizableState},
    prelude::*,
    *,
};
use std::ops::Range;

/// Shared two-panel layout. Callers own visibility and Kit size state.
#[derive(IntoElement)]
pub struct SidebarLayout {
    pub id: &'static str,
    pub state: Entity<ResizableState>,
    pub open: bool,
    pub initial_width: Pixels,
    pub width_range: Range<Pixels>,
    pub min_content_width: Pixels,
    pub sidebar: AnyElement,
    pub content: AnyElement,
}

impl RenderOnce for SidebarLayout {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        h_resizable(self.id)
            .with_state(&self.state)
            .child(
                resizable_panel()
                    .visible(self.open)
                    .size(self.initial_width)
                    .fixed()
                    .size_range(self.width_range)
                    .child(self.sidebar),
            )
            .child(
                resizable_panel()
                    .size_range(self.min_content_width..Pixels::MAX)
                    .child(self.content),
            )
    }
}
