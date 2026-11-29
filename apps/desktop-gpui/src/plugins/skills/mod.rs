mod detail;
mod install;
mod installed;
mod market;
mod provider;
#[cfg(test)]
mod tests;
mod toolbar;
mod view;
use super::PagePlugin;
use gpui_kit::AppContext;
pub const PLUGIN: PagePlugin = PagePlugin {
    id: "skills",
    label: "技能",
    settings_icon: None,
    workspace_directory: true,
    mount: |window, cx| cx.new(|cx| view::SkillsPage::new(window, cx)).into(),
    toggle_directory: None,
    on_deactivate: None,
    on_activate: Some(|view, w, cx| {
        if let Ok(page) = view.clone().downcast::<view::SkillsPage>() {
            page.update(cx, |p, cx| {
                p.close_detail(cx);
                p.load(false, w, cx);
            });
        }
    }),
};
