use gpui_kit::{
    point, px, size, test::TestWindowExt, AnyWindowHandle, AppContext, Bounds, TestAppContext,
    WindowBounds, WindowOptions,
};

fn open(cx: &mut TestAppContext) -> AnyWindowHandle {
    let handle = cx.update(|cx| {
        gpui_kit::init(cx);
        crate::theme::init(cx);
        cx.set_reduce_motion(true);
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1440.), px(920.)),
                    cx,
                ))),
                ..gpui_kit::component::TitleBar::window_options()
            },
            cx,
            |window, cx| cx.new(|cx| crate::host::DesktopHost::new(window, cx)),
        )
        .unwrap()
        .0
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        for button in ["toggle-directory", "toggle-right", "toggle-bottom"] {
            window.click(button, cx);
            window.render_frame(cx);
        }
    })
    .unwrap();
    handle
}

#[gpui_kit::test]
fn every_panel_combination_reclaims_space_and_keeps_navigation(cx: &mut TestAppContext) {
    let handle = open(cx);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let directory = window.find("chat-directory").bounds();
        let bottom = window.find("chat-bottom-workspace").bounds();
        let right = window.find("chat-right-workspace").bounds();
        assert_eq!(directory.size.width, px(280.));
        assert_eq!(bottom.size.height, px(240.));
        assert_eq!(right.size.width, px(360.));
        for id in [
            "chat-directory",
            "chat-bottom-workspace",
            "chat-right-workspace",
        ] {
            assert!(
                window.find(id).visible(),
                "initial native surface must be visible: {id}"
            );
        }
        assert!(bottom.left() >= directory.right() - px(1.));
        assert!(right.bottom() <= bottom.top() + px(1.));
        assert!(directory.bottom() > bottom.top());
        let mut current = 7;
        for target in 0..8 {
            for (bit, button) in [
                (1, "toggle-directory"),
                (2, "toggle-right"),
                (4, "toggle-bottom"),
            ] {
                if (current & bit) != (target & bit) {
                    window.click(button, cx);
                }
            }
            current = target;
            window.render_frame(cx);
            for (bit, id) in [
                (1, "chat-directory"),
                (2, "chat-right-workspace"),
                (4, "chat-bottom-workspace"),
            ] {
                assert_eq!(
                    window.try_find(id).is_some(),
                    target & bit != 0,
                    "visibility for {id}, combination {target}"
                );
            }
            assert_eq!(window.find("navigation-rail").bounds().size.width, px(64.));
            let center = window.find("chat-center").bounds();
            let page = window.find("chat-page").bounds();
            if target & 3 == 0 {
                assert!((center.size.width - page.size.width).abs() <= px(2.));
            }
            if target & 4 == 0 {
                assert!((center.bottom() - page.bottom()).abs() <= px(2.));
            }
        }
    })
    .unwrap();
}

#[gpui_kit::test]
fn actual_divider_drags_survive_collapse_and_page_navigation(cx: &mut TestAppContext) {
    let handle = open(cx);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let left = window.find("chat-directory").bounds();
        window.drag(
            point(left.right(), left.center().y),
            point(left.right() + px(55.), left.center().y),
            cx,
        );
        let resized_left = window.find("chat-directory").bounds().size.width;
        assert!(
            resized_left > left.size.width + px(40.),
            "left divider must drag"
        );
        let right = window.find("chat-right-workspace").bounds();
        window.drag(
            point(right.left(), right.center().y),
            point(right.left() - px(45.), right.center().y),
            cx,
        );
        let resized_right = window.find("chat-right-workspace").bounds().size.width;
        assert!(
            resized_right > right.size.width + px(30.),
            "right divider must drag: before={:?}, after={resized_right:?}",
            right
        );
        let bottom = window.find("chat-bottom-workspace").bounds();
        window.drag(
            point(bottom.center().x, bottom.top()),
            point(bottom.center().x, bottom.top() - px(50.)),
            cx,
        );
        let resized_bottom = window.find("chat-bottom-workspace").bounds().size.height;
        assert!(
            resized_bottom > bottom.size.height + px(35.),
            "bottom divider must drag"
        );
        for button in ["toggle-directory", "toggle-right", "toggle-bottom"] {
            window.click(button, cx);
        }
        window.click("nav-settings", cx);
        window.within("popup-menu").click(2usize, cx);
        assert!(window.try_find("settings-frame").is_some());
        window.click("nav-chat", cx);
        assert!(window.try_find("chat-directory").is_none());
        for button in ["toggle-directory", "toggle-right", "toggle-bottom"] {
            window.click(button, cx);
        }
        for (id, expected, vertical) in [
            ("chat-directory", resized_left, false),
            ("chat-right-workspace", resized_right, false),
            ("chat-bottom-workspace", resized_bottom, true),
        ] {
            let bounds = window.find(id).bounds();
            let actual = if vertical {
                bounds.size.height
            } else {
                bounds.size.width
            };
            assert!(
                (actual - expected).abs() <= px(2.),
                "remembered size for {id}: {actual:?} vs {expected:?}"
            );
        }
        window.click("bottom-close", cx);
        assert!(window.try_find("chat-bottom-workspace").is_none());
        window.click("toggle-bottom", cx);
        window.click("directory-collapse", cx);
        assert!(window.try_find("chat-directory").is_none());
        window.click("toggle-directory", cx);
    })
    .unwrap();
}

#[gpui_kit::test]
fn draft_survives_layout_and_plugin_switches_without_enabling_send(cx: &mut TestAppContext) {
    use gpui_kit::component::WindowExt;
    let handle = open(cx);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click_at("chat-composer", point(px(30.), px(30.)), cx);
        window.input("框架草稿\nsecond line", cx);
        let input = window
            .focused_input(cx)
            .expect("composer textarea receives focus");
        assert_eq!(input.value(cx).as_ref(), "框架草稿\nsecond line");
        for button in ["toggle-directory", "toggle-right", "toggle-bottom"] {
            window.click(button, cx);
        }
        crate::tests::enter_about(window, cx);
        window.click("nav-chat", cx);
        window.click_at("chat-composer", point(px(30.), px(30.)), cx);
        let restored = window
            .focused_input(cx)
            .expect("retained textarea can be focused");
        assert_eq!(
            restored, input,
            "page navigation keeps the draft's owning input"
        );
        assert_eq!(restored.value(cx).as_ref(), "框架草稿\nsecond line");
        assert_eq!(window.find("composer-send").disabled(), Some(true));
    })
    .unwrap();
}
