use arc_resizable::{ResizablePanel, ResizablePanels, ResizableState};
use gpui_kit::{prelude::*, *};
use std::ops::Range;

/// Shared Arc-rs layout. Every caller retains its own component state.
#[derive(IntoElement)]
pub struct SidebarLayout {
    pub id: &'static str,
    pub state: Entity<ResizableState>,
    pub initial_width: Pixels,
    pub default_collapsed: bool,
    pub width_range: Range<Pixels>,
    pub min_content_width: Pixels,
    pub sidebar: AnyElement,
    pub content: AnyElement,
}

impl RenderOnce for SidebarLayout {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        ResizablePanels::new(self.id)
            .fill()
            .with_state(&self.state)
            .panel(
                ResizablePanel::new("sidebar", "左侧工作区", 25., self.sidebar)
                    .size_pixels(self.initial_width.into())
                    .min_size(self.width_range.start.into())
                    .max_size(self.width_range.end.into())
                    .collapsible(true)
                    .default_collapsed(self.default_collapsed),
            )
            .panel(
                ResizablePanel::new("content", "主内容区", 75., self.content)
                    .min_size(self.min_content_width.into()),
            )
    }
}
