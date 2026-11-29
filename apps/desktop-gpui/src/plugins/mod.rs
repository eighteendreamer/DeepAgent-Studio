pub mod automation;
pub mod canvas;
pub mod chat;
pub mod extensions;
pub mod knowledge;
pub mod registry;
pub mod remote;
pub mod settings;
pub mod skills;

use gpui_kit::{assets::IconName, AnyView, App, Window};

/// Internal, compiled-in UI contributions. This is not a tool/MCP registry,
/// nor a promise of a stable dynamic-library or third-party plugin ABI.
pub struct PagePlugin {
    pub id: &'static str,
    pub label: &'static str,
    /// Present only for pages contributed to the settings sidebar.
    pub settings_icon: Option<IconName>,
    pub workspace_directory: bool,
    pub mount: fn(&mut Window, &mut App) -> AnyView,
    /// Optional layout control contributed to the native title bar.
    pub toggle_directory: Option<fn(&AnyView, &mut Window, &mut App)>,
    /// Stop page-owned in-flight UI work before navigating away.
    pub on_deactivate: Option<fn(&AnyView, &mut Window, &mut App)>,
    /// Refresh live data when a retained page becomes visible again.
    pub on_activate: Option<fn(&AnyView, &mut Window, &mut App)>,
}
