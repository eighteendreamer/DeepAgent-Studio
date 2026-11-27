mod composer;
mod directory;
mod view;
mod workspaces;

#[cfg(test)]
mod tests;

use gpui_kit::AppContext;

use super::PagePlugin;

pub const PLUGIN: PagePlugin = PagePlugin {
    id: "chat",
    label: "对话",
    settings_icon: None,
    mount: |window, cx| cx.new(|cx| view::ChatPage::new(window, cx)).into(),
    toggle_directory: Some(|page, _, cx| {
        page.clone()
            .downcast::<view::ChatPage>()
            .expect("chat plugin mount contract")
            .update(cx, |page, cx| page.toggle_directory(cx));
    }),
};
