mod contact_dialog;
mod contact_field;
mod developer_card;
pub(crate) mod model;
mod support_dialog;
mod text;
mod view;

use gpui_kit::AppContext;

use crate::plugins::PagePlugin;

pub const PLUGIN: PagePlugin = PagePlugin {
    id: "settings.about",
    label: "关于",
    settings_icon: Some(gpui_kit::assets::IconName::Info),
    mount: |_, cx| cx.new(view::AboutPage::new).into(),
    workspace_directory: false,
    toggle_directory: None,
    on_deactivate: None,
    on_activate: None,
};
