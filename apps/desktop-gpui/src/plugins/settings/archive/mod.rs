use gpui_kit::assets::IconName;
use gpui_kit::AppContext;
mod view;

use crate::plugins::PagePlugin;

/// Independent category entry; business implementation belongs in this directory.
pub const PLUGIN: PagePlugin = PagePlugin {
    id: "settings.archive",
    label: "已归档对话",
    settings_icon: Some(IconName::Archive),
    mount: |window, cx| cx.new(|cx| view::ArchivePage::new(window, cx)).into(),
    workspace_directory: false,
    toggle_directory: None,
    on_deactivate: None,
    on_activate: Some(|page, window, cx| {
        page.clone()
            .downcast::<view::ArchivePage>()
            .expect("settings plugin mount contract")
            .update(cx, |page, cx| page.load(window, cx));
    }),
};
