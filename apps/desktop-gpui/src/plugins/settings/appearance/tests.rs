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
        w.click("appearance-dialog-submit", cx);
        assert!(w.has_active_dialog(cx));
        assert!(theme::snapshot(cx).custom_presets.is_empty());
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../../../theme/fixtures/web-contract.json"))
                .unwrap();
        w.click("appearance-dialog-input", cx);
        w.press("ctrl-a", cx);
        w.input(fixture["encoded"].as_str().unwrap(), cx);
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
        assert_eq!(value.selected_preset_ids[&Variant::Light], "codex");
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
        let bounds = w.find("appearance-wallpaper-strength").bounds();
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
        w.click("appearance-contrast", cx);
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
        w.click("appearance-dark", cx);
        assert!(Theme::global(cx).mode.is_dark());
        assert_eq!(cx.theme().foreground, theme::color("#EDEDED"));
        assert_eq!(
            theme::snapshot(cx).palette(Variant::Light).background,
            "#FFFFFF"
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
        w.click("appearance-reload", cx);
    })
    .unwrap();
    ready(handle, cx).await;
    cx.update_window(handle, |_, w, cx| {
        assert!(Theme::global(cx).mode.is_dark());
        w.click("nav-chat", cx);
        assert!(w.find("chat-page").visible());
        assert_eq!(cx.theme().foreground, theme::color("#EDEDED"));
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
