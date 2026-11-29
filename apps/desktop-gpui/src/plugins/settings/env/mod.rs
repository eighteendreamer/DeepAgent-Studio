use gpui_kit::assets::IconName;
use gpui_kit::AppContext;
mod actions;
mod detail;
mod editor;
mod layout;
mod list;
mod projects;
mod scripts;
#[cfg(test)]
mod tests;
mod view;

use crate::plugins::PagePlugin;

/// Independent category entry; business implementation belongs in this directory.
pub const PLUGIN: PagePlugin = PagePlugin {
    id: "settings.env",
    label: "环境",
    settings_icon: Some(IconName::Leaf),
    mount: |w, cx| cx.new(|cx| view::EnvironmentPage::new(w, cx)).into(),
    workspace_directory: false,
    toggle_directory: None,
    on_deactivate: None,
    on_activate: Some(|view, w, cx| {
        if let Ok(page) = view.clone().downcast::<view::EnvironmentPage>() {
            page.update(cx, |p, cx| {
                if p.route == view::Route::List {
                    p.load(w, cx);
                }
            });
        }
    }),
};
