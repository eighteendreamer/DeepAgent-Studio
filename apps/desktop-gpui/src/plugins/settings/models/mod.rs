use gpui_kit::assets::IconName;
use gpui_kit::AppContext;
mod data;
mod logo;
mod model_editor;
mod provider_editor;
mod view;

use crate::plugins::PagePlugin;

/// Independent category entry; business implementation belongs in this directory.
pub const PLUGIN: PagePlugin = PagePlugin {
    id: "settings.models",
    label: "模型",
    settings_icon: Some(IconName::Boxes),
    mount: |w, cx| cx.new(|cx| view::ModelsPage::new(w, cx)).into(),
    workspace_directory: false,
    toggle_directory: None,
    on_deactivate: None,
    on_activate: None,
};
