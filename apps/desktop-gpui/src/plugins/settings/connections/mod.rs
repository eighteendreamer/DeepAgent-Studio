use crate::{features::ssh_connections::ConnectionManager, plugins::PagePlugin};
use gpui_kit::{assets::IconName, AppContext};

/// Settings owns its route; forms and configuration are shared with Remote.
pub const PLUGIN: PagePlugin = PagePlugin {
    id: "settings.connections",
    label: "连接",
    settings_icon: Some(IconName::Link),
    mount: |w, cx| cx.new(|cx| ConnectionManager::new(w, cx)).into(),
    workspace_directory: false,
    toggle_directory: None,
    on_deactivate: Some(|page, w, cx| {
        page.clone()
            .downcast::<ConnectionManager>()
            .expect("connections mount contract")
            .update(cx, |p, cx| p.cancel_connection(w, cx));
    }),
    on_activate: Some(|page, w, cx| {
        page.clone()
            .downcast::<ConnectionManager>()
            .expect("connections mount contract")
            .update(cx, |p, cx| p.refresh(w, cx));
    }),
};
