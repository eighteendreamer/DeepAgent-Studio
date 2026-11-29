use super::arc_controls::opaque_color;
use crate::{host, theme};
use gpui_kit::{
    component::ActiveTheme,
    test::{TestAppContextExt, TestWindowExt},
    AppContext, ElementId, TestAppContext,
};
use std::time::Duration;

#[test]
fn arc_color_values_keep_the_existing_opaque_palette_contract() {
    assert_eq!(opaque_color("#339CFF", "#FFFFFF").unwrap(), "#339CFF");
    assert_eq!(opaque_color("#00000080", "#FFFFFF").unwrap(), "#7F7F7F");
    assert_eq!(opaque_color("#FF000000", "#1A1C1F").unwrap(), "#1A1C1F");
    assert!(opaque_color("invalid", "#FFFFFF").is_err());
}

#[gpui_kit::test]
async fn arc_picker_real_hue_keys_save_and_theme_projection_tracks_palette(
    cx: &mut TestAppContext,
) {
    let handle = host::tests::open_with_height(cx, 1080.);
    cx.wait_for(handle, Duration::from_secs(5), |_, cx| {
        let owner = theme::controller(cx);
        let owner = owner.read(cx);
        owner.loaded && !owner.busy
    })
    .await;
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("nav-settings", cx);
        w.within("popup-menu").click(2usize, cx);
        w.click("settings.appearance", cx);
        super::tests::reveal(w, "appearance-accent", cx);
        w.click(
            ElementId::NamedChild(
                ElementId::from("appearance-accent").into(),
                "trigger".into(),
            ),
            cx,
        );
        super::tests::reveal(
            w,
            ElementId::NamedChild(ElementId::from("appearance-accent").into(), "hue".into()),
            cx,
        );
        w.click(
            ElementId::NamedChild(ElementId::from("appearance-accent").into(), "hue".into()),
            cx,
        );
        w.press("right", cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(5), |_, cx| {
        let owner = theme::controller(cx);
        let owner = owner.read(cx);
        owner.value.revision > 0 && !owner.busy
    })
    .await;
    cx.update_window(handle, |_, _, cx| {
        let value = theme::snapshot(cx);
        let variant = value.variant(theme::system_dark(cx));
        assert_ne!(value.palette(variant).accent, "#339CFF");
        value.validate().unwrap();
        let arc = arc_gpui::tokens::ArcTheme::global(cx);
        assert_eq!(arc.colors.accent, cx.theme().primary);
        assert_eq!(arc.colors.foreground, cx.theme().foreground);
        assert_eq!(arc.colors.control_fill, cx.theme().primary);
    })
    .unwrap();
}
