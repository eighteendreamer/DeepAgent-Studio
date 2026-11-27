pub mod about;

use gpui_kit::{AnyView, App, Window};

/// Internal, compiled-in UI contributions. This is not a tool/MCP registry,
/// nor a promise of a stable dynamic-library or third-party plugin ABI.
pub struct PagePlugin {
    pub id: &'static str,
    pub label: &'static str,
    pub mount: fn(&mut Window, &mut App) -> AnyView,
}

pub const PAGES: &[PagePlugin] = &[about::PLUGIN];
