//! Projection of the original themeTokens.ts into Kit's semantic colors.
use super::{
    fonts,
    model::{self, ThemeState, Variant},
    runtime,
};
use gpui_kit::{
    component::{ActiveTheme, Theme, ThemeMode},
    prelude::*,
    *,
};

pub fn color(value: &str) -> Hsla {
    let [r, g, b] = model::hex(value).expect("validated theme color");
    rgb(((r as u32) << 16) | ((g as u32) << 8) | b as u32).into()
}
pub fn system_dark(cx: &App) -> bool {
    matches!(
        cx.window_appearance(),
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}
struct Materials {
    viewport: Hsla,
    workspace: Hsla,
    host: Hsla,
    caption: Hsla,
    card: Hsla,
    popover: Hsla,
    code: Hsla,
}
impl Global for Materials {}
pub fn apply(value: &ThemeState, sample: Option<&image::DynamicImage>, cx: &mut App) {
    let variant = value.variant(system_dark(cx));
    let p = value.palette(variant);
    let mode = if variant == Variant::Dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    if cx.theme().mode != mode {
        Theme::change(mode, None, cx);
    }
    let glass = translucent(value, cx);
    let base = color(&p.background);
    let active = has_wallpaper(value);
    let shade = sample
        .filter(|_| active)
        .map(|image| super::wallpaper::text_shade(image, p, value.preferences.background_strength))
        .unwrap_or(0.);
    let tint = |minimum: f32| {
        let mut color = base;
        color.a = shade.max(minimum);
        color
    };
    let materials = Materials {
        viewport: base,
        workspace: if active {
            let mut c = base;
            c.a = 0.;
            c
        } else {
            base
        },
        host: if glass {
            let mut c = base;
            c.a = 0.;
            c
        } else {
            base
        },
        caption: if active { tint(0.) } else { base },
        card: if active {
            tint(0.48)
        } else {
            color(&p.elevated)
        },
        popover: if active {
            tint(0.62)
        } else {
            color(&p.elevated)
        },
        code: if active { tint(0.76) } else { base },
    };
    Theme::update(cx, |t| {
        t.font_family = fonts::family(
            p.ui_font.as_deref().unwrap_or(&value.preferences.ui_font),
            false,
        );
        t.mono_font_family = fonts::family(
            p.code_font
                .as_deref()
                .unwrap_or(&value.preferences.code_font),
            true,
        );
        t.font_size = px(14.);
        t.mono_font_size = px(12.);
        t.focus_ring = false;
        t.notification.width = px(340.);
        let c = &mut t.colors;
        c.background = color(&p.background);
        // A single Host wallpaper sits beneath native content. Input/menu surfaces stay solid.
        if active || glass {
            c.background.a = 0.;
        }
        c.foreground = color(&p.foreground);
        c.muted_foreground = color(&model::blend(&p.foreground_muted, p, 0.45, 0.35));
        if active {
            c.muted_foreground = color(&model::mix(&p.foreground, &p.foreground_muted, 0.3));
        }
        c.border = color(&model::blend(&p.border, p, 0.35, 0.45));
        c.sidebar = color(&model::blend(&p.sidebar, p, 0.12, 0.35));
        if glass {
            c.sidebar.a = if variant == Variant::Dark { 0.65 } else { 0.55 };
        }
        if active {
            c.sidebar = materials.caption;
        }
        c.sidebar_foreground = c.foreground;
        c.sidebar_border = c.border;
        c.title_bar = c.sidebar;
        c.title_bar_border = c.border;
        c.secondary = c.sidebar;
        c.muted = c.sidebar;
        c.primary = color(&p.accent);
        c.primary_hover = color(&p.accent_hover);
        c.primary_active = c.primary_hover;
        c.button_primary = c.primary;
        c.button_primary_hover = c.primary_hover;
        c.button_primary_active = c.primary_active;
        c.caret = c.primary;
        c.ring = c.primary;
        c.slider_bar = c.primary;
        c.link = c.primary;
        c.link_hover = c.primary_hover;
        c.selection = color(&model::mix(
            &p.selection,
            &p.accent,
            ((p.contrast as f64 - 50.) / 50.).max(0.) * 0.2,
        ));
        if p.contrast < 50. {
            c.selection = color(&model::mix(
                &p.selection,
                &p.background,
                (50. - p.contrast as f64) / 50. * 0.35,
            ));
        }
        let hover = color(&model::blend(&p.hover, p, 0.25, 0.45));
        c.list_hover = hover;
        c.list_active = c.selection;
        c.sidebar_accent = hover;
        c.sidebar_accent_foreground = c.foreground;
        c.button_hover = hover;
        c.secondary_hover = hover;
        let surface = color(&p.elevated);
        c.input = c.border;
        c.popover = materials.popover;
        c.popover_foreground = c.foreground;
        c.list = surface;
        c.table = surface;
        c.table_head = c.sidebar;
        c.table_head_foreground = c.foreground;
        c.table_hover = hover;
        c.table_active = c.selection;
        c.table_row_border = c.border;
        c.secondary_foreground = c.foreground;
        c.button_foreground = c.foreground;
        c.tab_bar = c.sidebar;
        c.tab = c.sidebar;
        c.tab_foreground = c.muted_foreground;
        c.tab_active = surface;
        c.tab_active_foreground = c.foreground;
        c.overlay = rgba(0x00000033).into();
    });
    cx.set_global(materials);
    cx.refresh_windows();
}
pub fn window_appearance(value: &ThemeState, cx: &App) -> WindowBackgroundAppearance {
    if translucent(value, cx) {
        WindowBackgroundAppearance::Blurred
    } else {
        WindowBackgroundAppearance::Opaque
    }
}
fn has_wallpaper(value: &ThemeState) -> bool {
    value.preferences.background_image.is_some() && value.preferences.background_strength > 0.
}
fn translucent(value: &ThemeState, cx: &App) -> bool {
    let p = value.palette(value.variant(system_dark(cx)));
    !has_wallpaper(value)
        && p.opaque_windows
            .map(|v| !v)
            .unwrap_or(value.preferences.translucent_sidebar)
}
pub fn viewport(cx: &App) -> Hsla {
    cx.global::<Materials>().viewport
}
pub fn host_background(cx: &App) -> Hsla {
    cx.global::<Materials>().host
}
pub fn surface(cx: &App) -> Hsla {
    cx.global::<Materials>().caption
}
pub fn card(cx: &App) -> Hsla {
    cx.global::<Materials>().card
}
pub fn workspace(cx: &App) -> Hsla {
    cx.global::<Materials>().workspace
}
pub fn code_surface(cx: &App) -> Hsla {
    cx.global::<Materials>().code
}
pub fn wallpaper_layer(cx: &App) -> Div {
    let value = runtime::try_controller(cx).and_then(|e| {
        let p = e.read(cx);
        if !has_wallpaper(&p.value) {
            return None;
        }
        p.wallpaper
            .clone()
            .map(|image| (image, p.value.preferences.background_strength / 100.))
    });
    div()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .when_some(value, |d, (image, opacity)| {
            d.child(
                img(image)
                    .size_full()
                    .opacity(opacity)
                    .object_fit(ObjectFit::Cover),
            )
        })
}
