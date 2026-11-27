mod view;

use gpui_kit::AppContext;

use super::PagePlugin;

pub const PLUGIN: PagePlugin = PagePlugin {
    id: "settings.about",
    label: "关于",
    mount: |_, cx| cx.new(|_| view::AboutPage).into(),
};
