use super::{
    automation, canvas, chat, extensions, knowledge, remote, settings, skills, PagePlugin,
};

/// The single page route table. Sidebar metadata comes from these same entries.
/// Settings ordering follows the existing desktop SettingsSidebar contract.
pub const PAGES: &[PagePlugin] = &[
    chat::PLUGIN,
    skills::PLUGIN,
    knowledge::PLUGIN,
    extensions::PLUGIN,
    automation::PLUGIN,
    canvas::PLUGIN,
    remote::PLUGIN,
    settings::usage::PLUGIN,
    settings::general::PLUGIN,
    settings::appearance::PLUGIN,
    settings::pet::PLUGIN,
    settings::config::PLUGIN,
    settings::models::PLUGIN,
    settings::personalize::PLUGIN,
    settings::shortcuts::PLUGIN,
    settings::resources::PLUGIN,
    settings::mcp::PLUGIN,
    settings::hooks::PLUGIN,
    settings::connections::PLUGIN,
    settings::git::PLUGIN,
    settings::env::PLUGIN,
    settings::worktree::PLUGIN,
    settings::browser::PLUGIN,
    settings::computer::PLUGIN,
    settings::project_map_debug::PLUGIN,
    settings::archive::PLUGIN,
    settings::about::PLUGIN,
];

pub fn find(id: &str) -> Option<&'static PagePlugin> {
    PAGES.iter().find(|page| page.id == id)
}

pub fn settings_pages() -> impl Iterator<Item = &'static PagePlugin> {
    PAGES.iter().filter(|page| page.settings_icon.is_some())
}

#[cfg(test)]
mod tests {
    #[test]
    fn route_ids_are_unique_and_existing_settings_order_is_preserved() {
        let ids: std::collections::HashSet<_> = super::PAGES.iter().map(|page| page.id).collect();
        assert_eq!(ids.len(), super::PAGES.len());
        assert!(super::find("settings.unknown").is_none());
        assert_eq!(
            super::settings_pages()
                .map(|page| page.id)
                .collect::<Vec<_>>(),
            [
                "settings.usage",
                "settings.general",
                "settings.appearance",
                "settings.pet",
                "settings.config",
                "settings.models",
                "settings.personalize",
                "settings.shortcuts",
                "settings.resources",
                "settings.mcp",
                "settings.hooks",
                "settings.connections",
                "settings.git",
                "settings.env",
                "settings.worktree",
                "settings.browser",
                "settings.computer",
                "settings.project_map_debug",
                "settings.archive",
                "settings.about",
            ]
        );
    }
}
