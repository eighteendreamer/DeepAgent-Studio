use crate::{
    backend, host,
    theme::{
        self,
        model::{Mode, Variant},
    },
};
use gpui_kit::{
    component::{ActiveTheme, Theme, WindowExt},
    point, px,
    test::{TestAppContextExt, TestWindowExt},
    AnyWindowHandle, AppContext, ScrollDelta, TestAppContext,
};
use std::time::Duration;

async fn ready(handle: AnyWindowHandle, cx: &mut TestAppContext) {
    cx.wait_for(handle, Duration::from_secs(5), |_, cx| {
        let owner = theme::controller(cx);
        let p = owner.read(cx);
        p.loaded && !p.busy
    })
    .await;
}
fn arc_child(group: &'static str, part: &str) -> gpui_kit::ElementId {
    gpui_kit::ElementId::NamedChild(
        gpui_kit::ElementId::from(group).into(),
        part.to_string().into(),
    )
}
pub(super) fn reveal(
    w: &mut gpui_kit::Window,
    id: impl Into<gpui_kit::ElementId>,
    cx: &mut gpui_kit::App,
) {
    let page = w.find("appearance-page").bounds();
    let target = w.find(id).bounds();
    w.scroll(
        "appearance-page",
        ScrollDelta::Pixels(point(
            px(0.),
            page.top() + page.size.height * 0.25 - target.center().y,
        )),
        cx,
    );
}
#[gpui_kit::test]
async fn import_dialog_rejects_invalid_text_without_overwriting_then_saves(
    cx: &mut TestAppContext,
) {
    let handle = host::tests::open_with_height(cx, 1080.);
    ready(handle, cx).await;
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("nav-settings", cx);
        w.within("popup-menu").click(2usize, cx);
        w.click("settings.appearance", cx);
        w.scroll(
            "appearance-page",
            ScrollDelta::Pixels(point(px(0.), px(-400.))),
            cx,
        );
        w.click("appearance-import", cx);
        w.click("appearance-dialog-input", cx);
        w.input("invalid-theme", cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(5), |w, _| {
        w.try_find("appearance-dialog-error").is_some()
    })
    .await;
    cx.update_window(handle, |_, w, cx| {
        w.click("appearance-dialog-submit", cx);
        assert!(w.has_active_dialog(cx));
        assert!(theme::snapshot(cx).custom_presets.is_empty());
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../../../theme/fixtures/web-contract.json"))
                .unwrap();
        w.click("appearance-dialog-input", cx);
        w.press("ctrl-a", cx);
        w.input(fixture["encoded"].as_str().unwrap(), cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(5), |w, _| {
        w.try_find("appearance-import-preview")
            .is_some_and(|p| p.visible())
    })
    .await;
    cx.update_window(handle, |_, w, cx| {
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
        assert_eq!(value.custom_presets.len(), 1);
        assert_eq!(
            value.selected_preset_ids[&Variant::Light],
            value.custom_presets[0].id
        );
        assert_eq!(value.mode, Mode::Light);
        w.click("appearance-copy", cx);
        assert_eq!(w.find("appearance-copy").label(), Some("已复制"));
        assert!(cx
            .read_from_clipboard()
            .unwrap()
            .text()
            .unwrap()
            .starts_with("deepagent-theme:v1:"));
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(2), |w, _| {
        w.find("appearance-copy").label() == Some("复制主题")
    })
    .await;
}
#[gpui_kit::test]
async fn wallpaper_and_contrast_real_sliders_persist_after_drag_and_keyboard(
    cx: &mut TestAppContext,
) {
    use base64::Engine;
    let mut value = theme::model::ThemeState {
        mode: Mode::Light,
        ..Default::default()
    };
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image::ImageBuffer::from_fn(64, 64, |x, _| {
        image::Rgba([x as u8 * 4, 180, 90, 255])
    }))
    .write_to(&mut bytes, image::ImageFormat::Png)
    .unwrap();
    value.preferences.background_image = Some(theme::model::BackgroundImage {
        data_url: format!(
            "data:image/png;base64,{}",
            base64::engine::general_purpose::STANDARD.encode(bytes.into_inner())
        )
        .into(),
        name: "synthetic.png".into(),
    });
    cx.update(|cx| {
        backend::test_services(cx)
            .save_ui_preferences("appearance", &value)
            .unwrap()
    });
    let handle = host::tests::open_with_height(cx, 1080.);
    ready(handle, cx).await;
    cx.wait_for(handle, Duration::from_secs(5), |_, cx| {
        theme::controller(cx).read(cx).wallpaper.is_some()
    })
    .await;
    cx.update_window(handle, |_, w, cx| {
        assert_eq!(theme::workspace(cx).a, 0.);
        assert!(theme::card(cx).a >= 0.48);
        assert!(cx.theme().popover.a >= 0.62);
        assert_eq!(cx.theme().background.a, 0.);
        w.render_frame(cx);
        w.click("nav-settings", cx);
        w.within("popup-menu").click(2usize, cx);
        w.click("settings.appearance", cx);
        let bounds = w
            .find(arc_child("appearance-wallpaper-strength", "control"))
            .bounds();
        w.drag(
            point(bounds.left() + bounds.size.width * 0.15, bounds.center().y),
            point(bounds.left() + bounds.size.width * 0.70, bounds.center().y),
            cx,
        );
    })
    .unwrap();
    ready(handle, cx).await;
    cx.update_window(handle, |_, w, cx| {
        let persisted = backend::test_services(cx)
            .ui_preferences::<theme::model::ThemeState>("appearance")
            .unwrap();
        assert!(persisted.preferences.background_strength > 55.);
        w.scroll(
            "appearance-page",
            ScrollDelta::Pixels(point(px(0.), px(-820.))),
            cx,
        );
        reveal(w, arc_child("appearance-contrast", "thumb-0"), cx);
        w.click(arc_child("appearance-contrast", "thumb-0"), cx);
    })
    .unwrap();
    ready(handle, cx).await;
    let before = cx.update(|cx| theme::snapshot(cx).palette(Variant::Light).contrast);
    cx.update_window(handle, |_, w, cx| w.press("right", cx))
        .unwrap();
    ready(handle, cx).await;
    cx.update(|cx| {
        let persisted = backend::test_services(cx)
            .ui_preferences::<theme::model::ThemeState>("appearance")
            .unwrap();
        assert_eq!(persisted.palette(Variant::Light).contrast, before + 1.);
        assert_eq!(
            persisted.palette(Variant::Dark),
            value.palette(Variant::Dark)
        );
    });
    cx.update_window(handle, |_, w, cx| {
        theme::controller(cx).update(cx, |p, cx| p.preview(None, Some(0.), w, cx));
        assert_eq!(
            theme::workspace(cx).a,
            1.,
            "zero strength restores the original opaque content surface"
        );
        assert_eq!(theme::card(cx).a, 1.);
    })
    .unwrap();
}
#[gpui_kit::test]
async fn real_mode_controls_persist_reload_apply_globally_and_keep_variants(
    cx: &mut TestAppContext,
) {
    let handle = host::tests::open_with_height(cx, 1080.);
    ready(handle, cx).await;
    let before = cx.update(|cx| theme::snapshot(cx));
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("nav-settings", cx);
        w.within("popup-menu").click(2usize, cx);
        w.click("settings.appearance", cx);
        w.scroll(
            "appearance-page",
            ScrollDelta::Pixels(point(px(0.), px(-330.))),
            cx,
        );
        w.click(arc_child("appearance-mode", "seg-dark"), cx);
        assert!(Theme::global(cx).mode.is_dark());
        assert_eq!(
            cx.theme().foreground,
            theme::color(&before.palette(Variant::Dark).foreground)
        );
        assert_eq!(
            theme::snapshot(cx).palette(Variant::Light),
            before.palette(Variant::Light)
        );
    })
    .unwrap();
    ready(handle, cx).await;
    cx.update_window(handle, |_, w, cx| {
        let saved = backend::test_services(cx)
            .ui_preferences::<theme::model::ThemeState>("appearance")
            .unwrap();
        assert_eq!(saved.mode, Mode::Dark);
        // Exercise the global owner reload rather than merely serializing a clone.
        theme::toggle(cx);
        assert!(!Theme::global(cx).mode.is_dark());
        w.scroll(
            "appearance-page",
            ScrollDelta::Pixels(point(px(0.), px(-1800.))),
            cx,
        );
        assert!(w.try_find("appearance-reload").is_none());
        theme::controller(cx).update(cx, |p, cx| p.load(w, cx));
    })
    .unwrap();
    ready(handle, cx).await;
    cx.update_window(handle, |_, w, cx| {
        assert!(Theme::global(cx).mode.is_dark());
        w.click("nav-chat", cx);
        assert!(w.find("chat-page").visible());
        assert_eq!(
            cx.theme().foreground,
            theme::color(&before.palette(Variant::Dark).foreground)
        );
    })
    .unwrap();
}
#[gpui_kit::test]
async fn invalid_async_save_rolls_back_and_can_be_retried(cx: &mut TestAppContext) {
    let handle = host::tests::open(cx);
    ready(handle, cx).await;
    let saved = cx.update(|cx| theme::snapshot(cx));
    cx.update_window(handle, |_, w, cx| {
        theme::controller(cx).update(cx, |p, cx| {
            p.change(
                |s| {
                    s.preferences.background_strength = 101.;
                    Ok(())
                },
                w,
                cx,
            )
            .unwrap()
        });
    })
    .unwrap();
    ready(handle, cx).await;
    cx.update_window(handle, |_, w, cx| {
        let owner = theme::controller(cx);
        assert_eq!(owner.read(cx).value, saved);
        assert!(owner
            .read(cx)
            .error
            .as_deref()
            .unwrap()
            .contains("背景强度"));
        backend::test_services(cx).db.with_conn(|conn|conn.execute_batch("CREATE TRIGGER reject_theme_write BEFORE INSERT ON documents WHEN NEW.collection = 'native_ui_preferences_v1' AND NEW.id = 'appearance' BEGIN SELECT RAISE(FAIL, 'simulated storage failure'); END;").map_err(|e|deepagent_core::error::CoreError::Persistence(e.to_string()))).unwrap();
        owner.update(cx, |p, cx| {
            p.change(
                |s| {
                    s.mode = Mode::Dark;
                    Ok(())
                },
                w,
                cx,
            )
            .unwrap()
        });
    })
    .unwrap();
    ready(handle, cx).await;
    cx.update_window(handle, |_, w, cx| {
        let owner = theme::controller(cx);
        assert_eq!(owner.read(cx).value, saved);
        assert!(owner
            .read(cx)
            .error
            .as_deref()
            .unwrap()
            .contains("simulated storage failure"));
        let s = backend::test_services(cx);
        assert_eq!(
            s.ui_preferences::<theme::model::ThemeState>("appearance")
                .unwrap(),
            saved
        );
        s.db.with_conn(|conn| {
            conn.execute_batch("DROP TRIGGER reject_theme_write;")
                .map_err(|e| deepagent_core::error::CoreError::Persistence(e.to_string()))
        })
        .unwrap();
        owner.update(cx, |p, cx| {
            p.change(
                |s| {
                    s.mode = Mode::Dark;
                    Ok(())
                },
                w,
                cx,
            )
            .unwrap()
        });
    })
    .unwrap();
    ready(handle, cx).await;
    cx.update(|cx| {
        assert_eq!(theme::snapshot(cx).mode, Mode::Dark);
        assert!(theme::controller(cx).read(cx).error.is_none());
    });
}

#[gpui_kit::test]
async fn bundled_presets_and_fonts_apply_from_the_real_menus(cx: &mut TestAppContext) {
    let handle = host::tests::open_with_height(cx, 1080.);
    ready(handle, cx).await;
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("nav-settings", cx);
        w.within("popup-menu").click(2usize, cx);
        w.click("settings.appearance", cx);
        assert!(w.try_find("appearance-reload").is_none());
        assert!(w.try_find("appearance-preview-prev").is_none());
        w.click(arc_child("appearance-mode", "seg-light"), cx);
    })
    .unwrap();
    ready(handle, cx).await;
    cx.update_window(handle, |_, w, cx| {
        reveal(w, "appearance-presets", cx);
        w.click(arc_child("appearance-presets", "trigger"), cx);
        w.click(arc_child("appearance-presets", "option-absolutely"), cx);
    })
    .unwrap();
    ready(handle, cx).await;
    cx.update_window(handle, |_, w, cx| {
        assert_eq!(
            theme::snapshot(cx).selected_preset_ids[&Variant::Light],
            "absolutely"
        );
        reveal(w, "appearance-ui-font", cx);
        w.click(arc_child("appearance-ui-font", "trigger"), cx);
        w.click(arc_child("appearance-ui-font", "option-inter"), cx);
    })
    .unwrap();
    ready(handle, cx).await;
    cx.update_window(handle, |_, w, cx| {
        assert_eq!(cx.theme().font_family, theme::fonts::family("inter", false));
        reveal(w, "appearance-code-font", cx);
        w.click(arc_child("appearance-code-font", "trigger"), cx);
        w.click(
            arc_child("appearance-code-font", "option-jetbrains-mono"),
            cx,
        );
    })
    .unwrap();
    ready(handle, cx).await;
    cx.update(|cx| {
        assert_eq!(
            cx.theme().mono_font_family,
            theme::fonts::family("jetbrains-mono", true)
        );
        let saved = backend::test_services(cx)
            .ui_preferences::<theme::model::ThemeState>("appearance")
            .unwrap();
        assert_eq!(saved, theme::snapshot(cx));
    });
}

#[gpui_kit::test]
async fn extra_options_save_sizes_and_apply_motion_without_a_reload_button(
    cx: &mut TestAppContext,
) {
    use theme::options::{DiffMarkers, Motion};
    let handle = host::tests::open_with_height(cx, 1080.);
    ready(handle, cx).await;
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("nav-settings", cx);
        w.within("popup-menu").click(2usize, cx);
        w.click("settings.appearance", cx);
        reveal(w, "appearance-pointer", cx);
        w.click("appearance-pointer", cx);
    })
    .unwrap();
    ready(handle, cx).await;
    cx.update_window(handle, |_, w, cx| {
        reveal(w, arc_child("appearance-motion", "seg-off"), cx);
        w.click(arc_child("appearance-motion", "seg-off"), cx);
    })
    .unwrap();
    ready(handle, cx).await;
    cx.update_window(handle, |_, w, cx| {
        assert!(!cx.reduce_motion());
        reveal(w, arc_child("appearance-motion", "seg-on"), cx);
        w.click(arc_child("appearance-motion", "seg-on"), cx);
    })
    .unwrap();
    ready(handle, cx).await;
    cx.update_window(handle, |_, w, cx| {
        assert!(cx.reduce_motion());
        reveal(w, "appearance-ui-size", cx);
        w.click("appearance-ui-size", cx);
        w.press("ctrl-a", cx);
        w.input("18", cx);
        w.press("enter", cx);
    })
    .unwrap();
    ready(handle, cx).await;
    cx.update_window(handle, |_, w, cx| {
        assert_eq!(cx.theme().font_size, px(18.));
        reveal(w, "appearance-code-size", cx);
        w.click("appearance-code-size", cx);
        w.press("ctrl-a", cx);
        w.input("16", cx);
        w.press("enter", cx);
    })
    .unwrap();
    ready(handle, cx).await;
    cx.update_window(handle, |_, w, cx| {
        assert_eq!(cx.theme().mono_font_size, px(16.));
        reveal(w, arc_child("appearance-diff", "seg-symbols"), cx);
        w.click(arc_child("appearance-diff", "seg-symbols"), cx);
    })
    .unwrap();
    ready(handle, cx).await;
    cx.update_window(handle, |_, w, cx| {
        let saved = backend::test_services(cx)
            .ui_preferences::<theme::model::ThemeState>("appearance")
            .unwrap();
        assert!(saved.preferences.pointer_cursor);
        assert_eq!(saved.preferences.reduce_motion, Motion::On);
        assert_eq!(saved.preferences.diff_markers, DiffMarkers::Symbols);
        assert_eq!(
            (
                saved.preferences.ui_font_size,
                saved.preferences.code_font_size
            ),
            (18, 16)
        );
        theme::controller(cx).update(cx, |p, cx| p.load(w, cx));
    })
    .unwrap();
    ready(handle, cx).await;
    cx.update(|cx| {
        assert_eq!(cx.theme().font_size, px(18.));
        assert_eq!(cx.theme().mono_font_size, px(16.));
        assert!(cx.reduce_motion());
    });
}

#[gpui_kit::test]
async fn wallpaper_upload_cancel_replace_reject_and_delete_use_the_same_card(
    cx: &mut TestAppContext,
) {
    let directory = std::env::temp_dir().join(format!(
        "deepagent-wallpaper-controls-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&directory).unwrap();
    let handle = host::tests::open_with_height(cx, 2000.);
    ready(handle, cx).await;
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("nav-settings", cx);
        w.within("popup-menu").click(2usize, cx);
        w.click("settings.appearance", cx);
        w.click("appearance-wallpaper-upload", cx);
    })
    .unwrap();
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|options| {
        assert!(options.files && !options.multiple && !options.directories);
        None
    });
    cx.run_until_parked();
    cx.update(|cx| assert!(theme::snapshot(cx).preferences.background_image.is_none()));
    for (name, color) in [
        ("first.png", [200, 100, 50, 255]),
        ("replacement.png", [40, 180, 220, 255]),
    ] {
        let path = directory.join(name);
        image::RgbaImage::from_pixel(32, 32, image::Rgba(color))
            .save(&path)
            .unwrap();
        cx.update_window(handle, |_, w, cx| {
            w.click("appearance-wallpaper-upload", cx)
        })
        .unwrap();
        cx.simulate_path_prompt_response(move |_| Some(vec![path]));
        cx.wait_for(handle, Duration::from_secs(5), |_, cx| {
            let owner = theme::controller(cx);
            let owner = owner.read(cx);
            !owner.busy
                && owner
                    .value
                    .preferences
                    .background_image
                    .as_ref()
                    .is_some_and(|p| p.name == name)
                && owner.wallpaper_preview.is_some()
        })
        .await;
    }
    let before = cx.update(|cx| theme::snapshot(cx));
    let path = directory.join("invalid.png");
    std::fs::write(&path, b"not an image").unwrap();
    cx.update_window(handle, |_, w, cx| {
        w.click("appearance-wallpaper-upload", cx)
    })
    .unwrap();
    cx.simulate_path_prompt_response(move |_| Some(vec![path]));
    cx.wait_for(handle, Duration::from_secs(5), |w, _| {
        w.find("appearance-wallpaper-upload").label() == Some("替换图片")
    })
    .await;
    cx.update_window(handle, |_, w, cx| {
        assert_eq!(theme::snapshot(cx), before);
        w.click("appearance-wallpaper-remove", cx);
    })
    .unwrap();
    ready(handle, cx).await;
    cx.update_window(handle, |_, w, cx| {
        assert!(theme::snapshot(cx).preferences.background_image.is_none());
        assert!(theme::controller(cx).read(cx).wallpaper_preview.is_none());
        assert!(w.try_find("appearance-wallpaper-remove").is_none());
        assert!(w.try_find("appearance-wallpaper-upload").is_some());
        assert!(backend::test_services(cx)
            .ui_preferences::<theme::model::ThemeState>("appearance")
            .unwrap()
            .preferences
            .background_image
            .is_none());
    })
    .unwrap();
    std::fs::remove_dir_all(directory).unwrap();
}
