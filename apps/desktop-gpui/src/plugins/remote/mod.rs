mod empty_state;
mod files;
mod forwarding;
mod sidebar;
mod terminals;
#[cfg(test)]
mod tests;
mod view;
mod workbench;
use super::PagePlugin;
use gpui_kit::AppContext;
pub const PLUGIN: PagePlugin = PagePlugin {
    id: "remote",
    label: "远程连接",
    settings_icon: None,
    workspace_directory: false,
    mount: |w, cx| cx.new(|cx| view::RemotePage::new(w, cx)).into(),
    toggle_directory: Some(|page, w, cx| {
        page.clone()
            .downcast::<view::RemotePage>()
            .expect("remote plugin mount contract")
            .update(cx, |page, cx| page.toggle_directory(w, cx));
    }),
    on_deactivate: Some(|page, w, cx| {
        page.clone()
            .downcast::<view::RemotePage>()
            .expect("remote plugin mount contract")
            .update(cx, |page, cx| page.deactivate(w, cx));
    }),
    on_activate: Some(|page, w, cx| {
        page.clone()
            .downcast::<view::RemotePage>()
            .expect("remote plugin mount contract")
            .update(cx, |page, cx| page.activate(w, cx));
    }),
};
