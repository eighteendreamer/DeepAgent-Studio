//! Accepted save/import workflow through the actual toolbar and dialogs.
use crate::{backend, host, theme};
use gpui_kit::{
    component::WindowExt,
    test::{TestAppContextExt, TestWindowExt},
    AnyWindowHandle, AppContext, TestAppContext,
};
use std::time::Duration;

async fn ready(handle: AnyWindowHandle, cx: &mut TestAppContext) {
    cx.wait_for(handle, Duration::from_secs(5), |_, cx| {
        let owner = theme::controller(cx);
        owner.read(cx).loaded && !owner.read(cx).busy
    })
    .await;
}
fn open_appearance(w: &mut gpui_kit::Window, cx: &mut gpui_kit::App) {
    w.render_frame(cx);
    w.click("nav-settings", cx);
    w.within("popup-menu").click(2usize, cx);
    w.click("settings.appearance", cx);
    super::tests::reveal(w, "appearance-import", cx);
}
fn assert_dialog_centered(w: &mut gpui_kit::Window) {
    let center = w.within("dialog").find("surface").bounds().center();
    let viewport = w.viewport_size();
    let tolerance = gpui_kit::px(2.);
    assert!((center.x - viewport.width / 2.).abs() <= tolerance);
    assert!((center.y - viewport.height / 2.).abs() <= tolerance);
}

#[test]
fn saved_scheme_captures_effective_fonts_and_transparency_and_rejects_duplicate_names() {
    use theme::model::{ThemeState, Variant};
    let mut value = ThemeState::default();
    value.preferences.ui_font = "inter".into();
    value.preferences.code_font = "cascadia-mono".into();
    value.set_translucent(Variant::Light, false);
    let id = value.save_preset(Variant::Light, "  我的方案  ").unwrap();
    let saved = value.presets().find(|p| p.id == id).unwrap();
    assert_eq!(saved.name, "我的方案");
    let p = &saved.variants[&Variant::Light];
    assert_eq!(p.ui_font.as_deref(), Some("inter"));
    assert_eq!(p.code_font.as_deref(), Some("cascadia-mono"));
    assert_eq!(p.opaque_windows, Some(true));
    let before = value.clone();
    assert!(value.save_preset(Variant::Light, "我的方案").is_err());
    assert_eq!(value, before);
}

#[test]
fn imported_duplicate_long_names_keep_the_sixty_unit_contract() {
    use theme::model::{ThemeState, Variant};
    let mut value = ThemeState::default();
    value.save_preset(Variant::Light, &"界".repeat(60)).unwrap();
    let share = value.share(Variant::Light);
    value.import(&share).unwrap();
    let imported = value.custom_presets.last().unwrap();
    assert!(imported.name.ends_with(" 2"));
    assert!(imported.name.encode_utf16().count() <= 60);
    assert_ne!(value.custom_presets[0].id, imported.id);
}

#[gpui_kit::test]
async fn fixed_toolbar_saves_named_scheme_and_keeps_it_after_reload(cx: &mut TestAppContext) {
    let handle = host::tests::open_with_height(cx, 1080.);
    ready(handle, cx).await;
    cx.update_window(handle, |_, w, cx| {
        open_appearance(w, cx);
        for id in [
            "appearance-save-preset",
            "appearance-import",
            "appearance-copy",
        ] {
            assert!(w.find(id).visible());
        }
        w.click("appearance-save-preset", cx);
        assert_dialog_centered(w);
        w.press("ctrl-a", cx);
        w.input("我的浅色方案", cx);
        w.click("appearance-dialog-submit", cx);
    })
    .unwrap();
    ready(handle, cx).await;
    cx.wait_for(handle, Duration::from_secs(5), |w, cx| {
        !w.has_active_dialog(cx)
    })
    .await;
    cx.update_window(handle, |_, w, cx| {
        let value = theme::snapshot(cx);
        let v = value.variant(theme::system_dark(cx));
        let saved = value
            .custom_presets
            .iter()
            .find(|p| p.name == "我的浅色方案")
            .unwrap();
        assert_eq!(value.selected_preset_ids[&v], saved.id);
        w.click("appearance-save-preset", cx);
        w.click("appearance-dialog-input", cx);
        w.press("ctrl-a", cx);
        w.input("我的浅色方案", cx);
        w.click("appearance-dialog-submit", cx);
        assert!(w.has_active_dialog(cx));
        assert!(w.find("appearance-dialog-error").visible());
        assert_eq!(theme::snapshot(cx).custom_presets.len(), 1);
        w.click("appearance-dialog-cancel", cx);
        theme::controller(cx).update(cx, |s, cx| s.load(w, cx));
    })
    .unwrap();
    ready(handle, cx).await;
    cx.update(|cx| assert_eq!(theme::snapshot(cx).custom_presets[0].name, "我的浅色方案"));
}

#[gpui_kit::test]
async fn import_previews_without_mutation_then_applies_the_dark_variant(cx: &mut TestAppContext) {
    use theme::model::{Mode, ThemeState, Variant};
    let handle = host::tests::open_with_height(cx, 1080.);
    ready(handle, cx).await;
    let share = ThemeState::default().share(Variant::Dark);
    let before = cx.update(|cx| theme::snapshot(cx));
    cx.update_window(handle, |_, w, cx| {
        open_appearance(w, cx);
        w.click("appearance-import", cx);
        assert_dialog_centered(w);
        w.input(&share, cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(5), |w, _| {
        w.try_find("appearance-import-preview")
            .is_some_and(|p| p.visible())
    })
    .await;
    cx.update_window(handle, |_, w, cx| {
        assert_dialog_centered(w);
        assert!(
            w.try_find("appearance-import-preview")
                .is_some_and(|p| p.visible()),
            "preview failed: {:?}",
            w.try_find("appearance-dialog-error")
                .and_then(|e| e.label().map(str::to_string))
        );
        assert_eq!(
            theme::snapshot(cx),
            before,
            "pasting is a local preview only"
        );
        w.click("appearance-dialog-submit", cx);
    })
    .unwrap();
    ready(handle, cx).await;
    cx.wait_for(handle, Duration::from_secs(5), |w, cx| {
        !w.has_active_dialog(cx)
    })
    .await;
    cx.update(|cx| {
        let value = theme::snapshot(cx);
        assert_eq!(value.mode, Mode::Dark);
        assert_eq!(value.custom_presets.len(), 1);
        assert_eq!(
            value.selected_preset_ids[&Variant::Dark],
            value.custom_presets[0].id
        );
        assert_eq!(
            value.working_palettes[&Variant::Light],
            before.working_palettes[&Variant::Light]
        );
        assert_eq!(value.preferences, before.preferences);
    });
}

#[gpui_kit::test]
async fn failed_scheme_save_keeps_input_for_retry_and_restores_the_theme(cx: &mut TestAppContext) {
    let handle = host::tests::open_with_height(cx, 1080.);
    ready(handle, cx).await;
    let before = cx.update(|cx| theme::snapshot(cx));
    cx.update_window(handle, |_, w, cx| {
        backend::test_services(cx).db.with_conn(|conn| conn.execute_batch("CREATE TRIGGER reject_scheme BEFORE INSERT ON documents WHEN NEW.collection = 'native_ui_preferences_v1' AND NEW.id = 'appearance' BEGIN SELECT RAISE(FAIL, 'scheme disk failure'); END;").map_err(|e|deepagent_core::error::CoreError::Persistence(e.to_string()))).unwrap();
        open_appearance(w, cx);
        w.click("appearance-save-preset", cx);
        w.click("appearance-dialog-input", cx);
        w.press("ctrl-a", cx);
        w.input("失败后重试", cx);
        w.click("appearance-dialog-submit", cx);
    }).unwrap();
    ready(handle, cx).await;
    cx.update_window(handle, |_, w, cx| {
        assert!(w.has_active_dialog(cx));
        assert!(w.find("appearance-dialog-error").visible());
        assert_eq!(theme::snapshot(cx), before);
        backend::test_services(cx)
            .db
            .with_conn(|conn| {
                conn.execute_batch("DROP TRIGGER reject_scheme;")
                    .map_err(|e| deepagent_core::error::CoreError::Persistence(e.to_string()))
            })
            .unwrap();
        w.click("appearance-dialog-submit", cx);
    })
    .unwrap();
    ready(handle, cx).await;
    cx.wait_for(handle, Duration::from_secs(5), |w, cx| {
        !w.has_active_dialog(cx)
    })
    .await;
    cx.update(|cx| assert_eq!(theme::snapshot(cx).custom_presets[0].name, "失败后重试"));
}
