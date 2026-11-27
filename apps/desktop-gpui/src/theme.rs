use gpui_kit::{component::Theme, component::ThemeMode, rgb, App};

pub fn init(cx: &mut App) {
    Theme::change(ThemeMode::Light, None, cx);
    // Initial snapshot of CODEX_LIGHT in desktop/src/theme/themePresets.ts.
    // User preferences and derived contrast tokens are a separate migration item.
    Theme::update(cx, |theme| {
        // Match the existing sans-serif Windows UI, including Chinese glyphs.
        // The default virtual family rendered serif body text in native QA.
        #[cfg(target_os = "windows")]
        {
            theme.font_family = "Microsoft YaHei UI".into();
        }
        theme.colors.background = rgb(0xFFFFFF).into();
        theme.colors.foreground = rgb(0x1A1C1F).into();
        theme.colors.muted_foreground = rgb(0x626262).into();
        theme.colors.sidebar = rgb(0xF5F5F5).into();
        theme.colors.border = rgb(0xE2E2E2).into();
        theme.colors.primary = rgb(0x339CFF).into();
    });
}
