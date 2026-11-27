mod contact_dialog;
mod contact_field;
mod developer_card;
pub(crate) mod model;
mod support_dialog;
mod text;
mod view;

use gpui_kit::AppContext;

use super::PagePlugin;

pub const PLUGIN: PagePlugin = PagePlugin {
    id: "settings.about",
    label: "关于",
    mount: |_, cx| cx.new(view::AboutPage::new).into(),
    toggle_directory: None,
};
