mod connection_dialog;
mod empty_state;
mod sidebar;
#[cfg(test)]
mod tests;
mod view;
use super::PagePlugin;
use gpui_kit::AppContext;
pub const PLUGIN: PagePlugin = PagePlugin {
    id: "remote",
    label: "远程连接",
    settings_icon: None,
    workspace_directory: false,
    mount: |_, cx| cx.new(view::RemotePage::new).into(),
    toggle_directory: Some(|page, _, cx| {
        page.clone()
            .downcast::<view::RemotePage>()
            .expect("remote plugin mount contract")
            .update(cx, |page, cx| page.toggle_directory(cx));
    }),
    on_activate: None,
};
