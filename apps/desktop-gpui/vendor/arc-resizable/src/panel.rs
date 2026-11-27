// Derived from Arc-rs ef516f09, MIT © 2026 Elia Kuratli / Arc-rs Contributors.
use crate::geometry::PANEL_DEFAULT_MIN;
use gpui_kit::{AnyElement, IntoElement, SharedString};

/// Configuration for one pane inside [`crate::ResizablePanels`].
pub struct ResizablePanel {
    pub id: SharedString,
    pub label: SharedString,
    pub default_size: f32,
    pub min_size: f32,
    pub max_size: Option<f32>,
    pub collapsible: bool,
    pub default_collapsed: bool,
    pub content: AnyElement,
    pub(crate) pixel_size: Option<f32>,
}

impl ResizablePanel {
    pub fn new(
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        default_size: f32,
        content: impl IntoElement,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            default_size: default_size.max(1.0),
            min_size: PANEL_DEFAULT_MIN,
            max_size: None,
            collapsible: false,
            default_collapsed: false,
            content: content.into_any_element(),
            pixel_size: None,
        }
    }

    /// Fixed initial extent in pixels. The remaining pane fills the container.
    pub fn size_pixels(mut self, size: f32) -> Self {
        self.pixel_size = Some(size);
        self
    }

    pub fn min_size(mut self, min_px: f32) -> Self {
        self.min_size = min_px.max(32.0);
        self
    }

    pub fn max_size(mut self, max_px: f32) -> Self {
        self.max_size = Some(max_px.max(64.0));
        self
    }

    pub fn collapsible(mut self, collapsible: bool) -> Self {
        self.collapsible = collapsible;
        self
    }

    pub fn default_collapsed(mut self, default_collapsed: bool) -> Self {
        self.default_collapsed = default_collapsed;
        self
    }
}
