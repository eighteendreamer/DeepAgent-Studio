use gpui_kit::{
    px, size, test::TestWindowExt, AppContext, Bounds, TestAppContext, WindowBounds, WindowOptions,
};

/// Exercise the real plugin mount, Root overlay host and button callbacks.
/// This uses GPUI's test clipboard/browser; it launches no external app.
#[gpui_kit::test]
fn about_plugin_buttons_reach_clipboard_and_browser(cx: &mut TestAppContext) {
    let window = cx.update(|cx| {
        gpui_kit::init(cx);
        crate::theme::init(cx);
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1060.), px(780.)),
                    cx,
                ))),
                ..Default::default()
            },
            cx,
            |window, cx| cx.new(|cx| crate::host::DesktopHost::new(window, cx)),
        )
        .expect("mount production host and about plugin")
        .0
    });

    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let version = window.find("about-version");
        assert_eq!(
            version.label(),
            Some(concat!("v", env!("DEEPAGENT_PRODUCT_VERSION")))
        );
        let copy = window.find("about-copy-repository");
        assert!(copy.visible());
        assert!(copy.bounds().size.width > px(0.));
        window.click("about-copy-repository", cx);
        assert_eq!(
            cx.read_from_clipboard().and_then(|item| item.text()),
            Some("https://github.com/eighteendreamer/DeepAgent-Studio".into())
        );
        window.click("about-open-repository", cx);
    })
    .expect("interact with about plugin");

    assert_eq!(
        cx.opened_url().as_deref(),
        Some("https://github.com/eighteendreamer/DeepAgent-Studio")
    );
}
