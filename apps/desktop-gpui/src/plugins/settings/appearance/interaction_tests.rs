//! Regressions from the real appearance migration: no inline expansion or no-op saves.
use crate::{host, theme};
use gpui_kit::{
    point, px,
    test::{TestAppContextExt, TestWindowExt},
    AnyWindowHandle, AppContext, ElementId, TestAppContext,
};
use image::GenericImageView;
use std::time::Duration;

async fn ready(handle: AnyWindowHandle, cx: &mut TestAppContext) {
    cx.wait_for(handle, Duration::from_secs(5), |_, cx| {
        let owner = theme::controller(cx);
        owner.read(cx).loaded && !owner.read(cx).busy
    })
    .await;
}
fn part(group: &'static str, child: &str) -> ElementId {
    ElementId::NamedChild(ElementId::from(group).into(), child.to_string().into())
}

#[gpui_kit::test]
async fn picker_is_a_compact_floating_surface_and_escape_keeps_rows_still(cx: &mut TestAppContext) {
    let handle = host::tests::open_with_height(cx, 1700.);
    ready(handle, cx).await;
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("nav-settings", cx);
        w.within("popup-menu").click(2usize, cx);
        w.click("settings.appearance", cx);
        let before = w.find("appearance-ui-font").bounds();
        for field in [
            "appearance-accent",
            "appearance-background",
            "appearance-foreground",
        ] {
            let trigger = w.find(part(field, "trigger")).bounds();
            assert!(
                trigger.size.height <= px(32.),
                "picker must use the old compact field"
            );
            w.click(part(field, "trigger"), cx);
            assert_eq!(
                w.find("appearance-ui-font").bounds(),
                before,
                "opening must not reflow rows"
            );
            assert!(w.find(part(field, "panel")).visible());
            let bounds = w.find(part(field, "panel")).bounds();
            assert!(bounds.top() >= px(0.) && bounds.bottom() <= px(1700.));
            let area = w.find(part(field, "area")).bounds();
            assert!(
                (bounds.size.width - area.size.width - px(30.)).abs() < px(2.),
                "picker canvas fills the floating panel"
            );
            w.press("escape", cx);
            assert!(w.try_find(part(field, "panel")).is_none());
            assert_eq!(w.find("appearance-ui-font").bounds(), before);
        }
    })
    .unwrap();
}

#[gpui_kit::test]
async fn floating_picker_edits_hex_without_remounting_the_page(cx: &mut TestAppContext) {
    let handle = host::tests::open_with_height(cx, 1700.);
    ready(handle, cx).await;
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("nav-settings", cx);
        w.within("popup-menu").click(2usize, cx);
        w.click("settings.appearance", cx);
        w.click(part("appearance-accent", "trigger"), cx);
        w.click(part("appearance-accent", "input"), cx);
        w.press("ctrl-a", cx);
        w.input("#123ABC", cx);
        w.press("enter", cx);
    })
    .unwrap();
    ready(handle, cx).await;
    cx.update_window(handle, |_, w, cx| {
        let value = theme::snapshot(cx);
        assert_eq!(
            value.palette(value.variant(theme::system_dark(cx))).accent,
            "#123ABC"
        );
        assert!(w.find(part("appearance-accent", "panel")).visible());
        assert_ne!(w.find("appearance-copy").disabled(), Some(true));
        w.press("escape", cx);
    })
    .unwrap();
}

#[gpui_kit::test]
async fn prepared_wallpaper_is_visible_before_save_and_rolls_back_on_disk_failure(
    cx: &mut TestAppContext,
) {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let handle = host::tests::open(cx);
    ready(handle, cx).await;
    let before = cx.update(|cx| theme::snapshot(cx));
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(4, 4, image::Rgba([200, 100, 50, 255]))
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    let image = theme::model::BackgroundImage {
        data_url: format!(
            "data:image/png;base64,{}",
            STANDARD.encode(bytes.into_inner())
        )
        .into(),
        name: "prepared.png".into(),
    };
    let cache = theme::wallpaper::cache(Some(&image)).unwrap();
    cx.update_window(handle, |_, w, cx| {
        crate::backend::test_services(cx).db.with_conn(|conn| {
            conn.execute_batch("CREATE TRIGGER reject_wallpaper_write BEFORE INSERT ON documents WHEN NEW.collection = 'native_ui_preferences_v1' AND NEW.id = 'appearance' BEGIN SELECT RAISE(FAIL, 'wallpaper disk failure'); END;")
                .map_err(|e| deepagent_core::error::CoreError::Persistence(e.to_string()))
        }).unwrap();
        theme::controller(cx).update(cx, |s, cx| {
            s.replace_wallpaper(image, cache, w, cx).unwrap();
            assert!(s.busy);
            assert!(s.wallpaper_preview.is_some(), "preview cannot wait for disk acknowledgement");
        });
    }).unwrap();
    ready(handle, cx).await;
    cx.update(|cx| {
        let owner = theme::controller(cx);
        assert_eq!(owner.read(cx).value, before);
        assert!(owner.read(cx).wallpaper_preview.is_none());
        assert!(owner
            .read(cx)
            .error
            .as_ref()
            .unwrap()
            .contains("wallpaper disk failure"));
    });
}

#[gpui_kit::test]
async fn whole_empty_wallpaper_surface_opens_picker(cx: &mut TestAppContext) {
    let handle = host::tests::open(cx);
    ready(handle, cx).await;
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("nav-settings", cx);
        w.within("popup-menu").click(2usize, cx);
        w.click("settings.appearance", cx);
        w.click_at("appearance-wallpaper-drop", point(px(20.), px(120.)), cx);
    })
    .unwrap();
    assert!(
        cx.did_prompt_for_paths(),
        "the upload target is the entire surface"
    );
    cx.simulate_path_prompt_response(|_| None);
    cx.run_until_parked();
}

#[gpui_kit::test]
async fn no_op_theme_edit_does_not_disable_controls_or_write_again(cx: &mut TestAppContext) {
    let handle = host::tests::open(cx);
    ready(handle, cx).await;
    let before = cx.update(|cx| theme::snapshot(cx));
    cx.update_window(handle, |_, w, cx| {
        theme::controller(cx).update(cx, |s, cx| {
            s.change(|_| Ok(()), w, cx).unwrap();
            assert!(!s.busy, "no-op must not start a saving/disabled cycle");
        });
    })
    .unwrap();
    ready(handle, cx).await;
    cx.update(|cx| assert_eq!(theme::snapshot(cx), before));
}

#[test]
fn detailed_wallpaper_is_not_rejected_by_the_old_data_url_quota() {
    let path = std::env::temp_dir().join(format!(
        "deepagent-wallpaper-detail-{}.png",
        std::process::id()
    ));
    let mut seed = 42_u32;
    let pixels = image::RgbaImage::from_fn(1024, 768, |_, _| {
        let mut rgb = [0; 4];
        for channel in &mut rgb[..3] {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            *channel = seed as u8;
        }
        rgb[3] = 255;
        image::Rgba(rgb)
    });
    pixels.save(&path).unwrap();
    let result = theme::wallpaper::prepare(&path);
    std::fs::remove_file(&path).unwrap();
    let prepared = result.expect("a normal detailed image must import without the 1 MB quota");
    assert_eq!(
        theme::wallpaper::decode(&prepared).unwrap().dimensions(),
        (1024, 768)
    );
}
