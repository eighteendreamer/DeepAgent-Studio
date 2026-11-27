use gpui_kit::{component::Theme, component::ThemeMode, rgb, rgba, App};

pub fn init(cx: &mut App) {
    apply(ThemeMode::Light, cx);
}

pub fn toggle(cx: &mut App) {
    let mode = if Theme::global(cx).mode.is_dark() {
        ThemeMode::Light
    } else {
        ThemeMode::Dark
    };
    apply(mode, cx);
}

fn apply(mode: ThemeMode, cx: &mut App) {
    Theme::change(mode, None, cx);
    // Initial snapshot of CODEX_LIGHT in desktop/src/theme/themePresets.ts.
    // User preferences and derived contrast tokens are a separate migration item.
    Theme::update(cx, |theme| {
        // Match the existing sans-serif Windows UI, including Chinese glyphs.
        // The default virtual family rendered serif body text in native QA.
        #[cfg(target_os = "windows")]
        {
            theme.font_family = "Microsoft YaHei UI".into();
        }
        let dark = mode.is_dark();
        theme.colors.background = rgb(if dark { 0x000000 } else { 0xFFFFFF }).into();
        theme.colors.foreground = rgb(if dark { 0xEDEDED } else { 0x1A1C1F }).into();
        theme.colors.muted_foreground = rgb(if dark { 0xA1A1A1 } else { 0x626262 }).into();
        theme.colors.sidebar = rgb(if dark { 0x121212 } else { 0xF5F5F5 }).into();
        theme.colors.border = rgb(if dark { 0x292929 } else { 0xE2E2E2 }).into();
        theme.colors.primary = rgb(if dark { 0x006EFE } else { 0x339CFF }).into();
        theme.colors.overlay = rgba(0x00000033).into();
    });
}
