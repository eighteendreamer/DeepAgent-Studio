use gpui_kit::assets::IconName;
use gpui_kit::AppContext;
mod arc_controls;
#[cfg(test)]
mod arc_tests;
mod background;
mod dialogs;
mod extras;
mod import_dialog;
#[cfg(test)]
mod interaction_tests;
#[cfg(test)]
mod preset_tests;
mod presets;
mod preview;
mod save_dialog;
mod scheme_form;
mod scheme_preview;
#[cfg(test)]
mod tests;
mod theme_section;
mod view;

use crate::plugins::PagePlugin;

/// Independent category entry; business implementation belongs in this directory.
pub const PLUGIN: PagePlugin = PagePlugin {
    id: "settings.appearance",
    label: "外观",
    settings_icon: Some(IconName::Sun),
    mount: |w, cx| cx.new(|cx| view::AppearancePage::new(w, cx)).into(),
    workspace_directory: false,
    toggle_directory: None,
    on_deactivate: None,
    on_activate: None,
};
