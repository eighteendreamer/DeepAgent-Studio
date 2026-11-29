use gpui_kit::assets::IconName;
use gpui_kit::AppContext;
mod calendar;
mod format;
mod model;
mod model_table;
mod presentation;
mod projection;
#[cfg(test)]
mod table_tests;
mod trend;
mod view;
#[cfg(test)]
pub(crate) use view::UsagePage;

use crate::plugins::PagePlugin;

/// Independent category entry; business implementation belongs in this directory.
pub const PLUGIN: PagePlugin = PagePlugin {
    id: "settings.usage",
    label: "使用统计",
    settings_icon: Some(IconName::ChartColumnIncreasing),
    mount: |window, cx| cx.new(|cx| view::UsagePage::new(window, cx)).into(),
    workspace_directory: false,
    toggle_directory: None,
    on_deactivate: None,
    on_activate: Some(|page, window, cx| {
        page.clone()
            .downcast::<view::UsagePage>()
            .expect("settings plugin mount contract")
            .update(cx, |page, cx| page.load(window, cx));
    }),
};
