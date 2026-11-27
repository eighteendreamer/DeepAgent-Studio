pub mod about;
pub mod chat;

use gpui_kit::{AnyView, App, Window};

/// Internal, compiled-in UI contributions. This is not a tool/MCP registry,
/// nor a promise of a stable dynamic-library or third-party plugin ABI.
pub struct PagePlugin {
    pub id: &'static str,
    pub label: &'static str,
    pub mount: fn(&mut Window, &mut App) -> AnyView,
    /// Optional layout control contributed to the native title bar.
    pub toggle_directory: Option<fn(&AnyView, &mut Window, &mut App)>,
}

pub const PAGES: &[PagePlugin] = &[chat::PLUGIN, about::PLUGIN];
