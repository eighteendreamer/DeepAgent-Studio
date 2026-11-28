use super::{model::*, wallpaper};
use base64::{engine::general_purpose::STANDARD, Engine};
use image::{DynamicImage, ImageBuffer, Rgba};
use std::io::Cursor;

#[test]
fn shares_and_wallpaper_contrast_match_executed_web_contract() {
    let fixture: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/web-contract.json")).unwrap();
    let mut state = ThemeState::default();
    let previous = state.working_palettes.clone();
    assert_eq!(
        state.import(fixture["encoded"].as_str().unwrap()).unwrap(),
        Variant::Light
    );
    assert_eq!(
        state.working_palettes, previous,
        "import only appends; it must not activate"
    );
    let preset = &state.custom_presets[0];
    assert_eq!(preset.name, fixture["decoded"]["name"].as_str().unwrap());
    assert_eq!(
        preset.variants[&Variant::Light],
        serde_json::from_value::<Palette>(fixture["decoded"]["palette"].clone()).unwrap()
    );
    state.select(Variant::Light, &preset.id.clone()).unwrap();
    let exported = state.share(Variant::Light);
    let mut imported = ThemeState::default();
    imported.import(&exported).unwrap();
    assert_eq!(
        imported.custom_presets[0].variants[&Variant::Light],
        state.palette(Variant::Light).clone()
    );
    let palette = ThemeState::default().palette(Variant::Light).clone();
    assert!(
        (contrast(&palette.foreground, &palette.background)
            - fixture["contrast"].as_f64().unwrap())
        .abs()
            < 1e-9
    );
    let sample = DynamicImage::ImageRgba8(ImageBuffer::from_fn(64, 64, |x, _| {
        if x % 2 == 0 {
            Rgba([0, 0, 0, 255])
        } else {
            Rgba([255, 255, 255, 255])
        }
    }));
    for row in fixture["ratios"].as_array().unwrap() {
        let shade =
            wallpaper::text_shade(&sample, &palette, row["strength"].as_f64().unwrap() as f32);
        assert!(
            (shade as f64 - row["shade"].as_f64().unwrap()).abs() < 1e-6,
            "{row}"
        );
    }
}
#[test]
fn variants_custom_management_and_failed_import_preserve_existing_state() {
    let mut state = ThemeState::default();
    state.validate().unwrap();
    assert_eq!(PRESETS.len(), 17);
    for p in PRESETS.iter() {
        for palette in p.variants.values() {
            palette.validate().unwrap();
        }
    }
    state.edit(Variant::Light, |_| {});
    assert_eq!(state.selected_preset_ids[&Variant::Light], "codex");
    let dark = state.palette(Variant::Dark).clone();
    state.edit(Variant::Light, |p| p.background = "#ABCDEF".into());
    let id = state.save_preset(Variant::Light, "自定义方案").unwrap();
    state.rename(&id, "更名后").unwrap();
    assert_eq!(state.palette(Variant::Dark), &dark);
    let before = state.clone();
    for bad in ["", "http://example.invalid", "deepagent-theme:v1:%%%"] {
        assert!(state.import(bad).is_err());
        assert_eq!(state, before);
    }
    assert!(state.remove("codex").is_err());
    state.remove(&id).unwrap();
    assert_eq!(state.selected_preset_ids[&Variant::Light], "codex");
    assert_eq!(state.palette(Variant::Dark), &dark);
    assert!(state.select(Variant::Light, "dracula").is_err());
    let share = state.share(Variant::Light);
    state.import(&share).unwrap();
    state.import(&share).unwrap();
    assert_eq!(state.custom_presets[1].name, "Codex 2");
}
#[test]
fn wallpaper_decoding_bounds_formats_and_alpha_brightness() {
    let pixels = ImageBuffer::from_fn(2, 2, |x, _| {
        Rgba([200, 100, 50, if x == 0 { 0 } else { 128 }])
    });
    let mut png = Cursor::new(Vec::new());
    DynamicImage::ImageRgba8(pixels.clone())
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let value = BackgroundImage {
        data_url: format!(
            "data:image/png;base64,{}",
            STANDARD.encode(png.into_inner())
        )
        .into(),
        name: "fixture.png".into(),
    };
    assert_eq!(wallpaper::decode(&value).unwrap().to_rgba8(), pixels);
    // BGRA as required by GPUI, with untouched transparent/partial alpha.
    assert_eq!(
        wallpaper::brighten(&pixels, 50).as_bytes(0).unwrap(),
        &[25, 50, 100, 0, 25, 50, 100, 128, 25, 50, 100, 0, 25, 50, 100, 128]
    );
    for bad in [
        "data:image/svg+xml;base64,PHN2Zz4=",
        "data:image/png;base64,AA==",
        "https://example.invalid/wallpaper.png",
    ] {
        assert!(wallpaper::decode(&BackgroundImage {
            data_url: bad.into(),
            name: String::new()
        })
        .is_err());
    }
    assert!(wallpaper::decode(&BackgroundImage {
        data_url: "a".repeat(1024 * 1024 + 1).into(),
        name: String::new()
    })
    .is_err());
}
#[test]
fn fonts_and_transparency_keep_original_palette_override_boundaries() {
    let mut state = ThemeState::default();
    state.set_font(Variant::Light, false, "inter".into());
    assert_eq!(state.preferences.ui_font, "inter");
    assert_eq!(state.palette(Variant::Light).ui_font, None);
    assert_eq!(
        state.palette(Variant::Dark).ui_font.as_deref(),
        Some("geist")
    );
    state.set_font(Variant::Dark, false, "carlito".into());
    assert_eq!(
        state.palette(Variant::Dark).ui_font.as_deref(),
        Some("carlito")
    );
    assert_eq!(state.preferences.ui_font, "inter");
    state.select(Variant::Light, "absolutely").unwrap();
    state.set_translucent(Variant::Light, false);
    assert!(!state.preferences.translucent_sidebar);
    assert_eq!(state.palette(Variant::Light).opaque_windows, None);
    state.set_translucent(Variant::Dark, true);
    assert_eq!(state.palette(Variant::Dark).opaque_windows, Some(false));
    assert!(!state.preferences.translucent_sidebar);
}

#[test]
fn appearance_options_default_old_documents_and_validate_sizes() {
    let state = ThemeState::default();
    let mut old = serde_json::to_value(&state).unwrap();
    for key in [
        "pointerCursor",
        "reduceMotion",
        "diffMarkers",
        "uiFontSize",
        "codeFontSize",
    ] {
        old["preferences"].as_object_mut().unwrap().remove(key);
    }
    let loaded: ThemeState = serde_json::from_value(old).unwrap();
    assert_eq!(loaded, state);
    loaded.validate().unwrap();
    let mut invalid = loaded;
    invalid.preferences.ui_font_size = 0;
    assert!(invalid.validate().unwrap_err().contains("字号"));
    invalid.preferences.ui_font_size = 24;
    invalid.preferences.code_font_size = 25;
    assert!(invalid.validate().unwrap_err().contains("字号"));
}
