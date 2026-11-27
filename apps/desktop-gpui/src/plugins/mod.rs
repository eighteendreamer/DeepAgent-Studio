pub mod chat;
pub mod registry;
pub mod settings;

use gpui_kit::{assets::IconName, AnyView, App, Window};

/// Internal, compiled-in UI contributions. This is not a tool/MCP registry,
/// nor a promise of a stable dynamic-library or third-party plugin ABI.
pub struct PagePlugin {
    pub id: &'static str,
    pub label: &'static str,
    /// Present only for pages contributed to the settings sidebar.
    pub settings_icon: Option<IconName>,
    pub mount: fn(&mut Window, &mut App) -> AnyView,
    /// Optional layout control contributed to the native title bar.
    pub toggle_directory: Option<fn(&AnyView, &mut Window, &mut App)>,
}
