use gpui_kit::{
    px, size, test::TestWindowExt, AppContext, Bounds, TestAppContext, WindowBounds, WindowOptions,
};

fn open(cx: &mut TestAppContext) -> gpui_kit::AnyWindowHandle {
    open_with_height(cx, 780.)
}

fn open_with_height(cx: &mut TestAppContext, height: f32) -> gpui_kit::AnyWindowHandle {
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::theme::init(cx);
        cx.set_reduce_motion(true);
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1060.), px(height)),
                    cx,
                ))),
                ..gpui_kit::component::TitleBar::window_options()
            },
            cx,
            |window, cx| cx.new(|cx| super::DesktopHost::new(window, cx)),
        )
        .unwrap()
        .0
    })
}

#[gpui_kit::test]
fn every_settings_route_mounts_its_own_content(cx: &mut TestAppContext) {
    // Keep all route buttons visible; scrolling is exercised by the About entry tests.
    let handle = open_with_height(cx, 1600.);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("nav-settings", cx);
        window.within("popup-menu").click(2usize, cx);
        for page in crate::plugins::registry::settings_pages() {
            window.click(page.id, cx);
            assert_eq!(window.find("settings-frame").label(), Some(page.label));
            if page.id == "settings.about" {
                assert!(window.find("about-page").visible());
                assert!(window.try_find("settings-pending").is_none());
            } else {
                assert_eq!(window.find("settings-pending").label(), Some(page.label));
                assert!(window.find(format!("settings-page-{}", page.id)).visible());
            }
        }
        window.click("settings.usage", cx);
        assert_eq!(window.find("settings-pending").label(), Some("使用统计"));
        assert!(window.try_find("about-page").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn settings_menu_opens_above_gear_and_enters_full_settings_frame(cx: &mut TestAppContext) {
    let handle = open(cx);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let gear = window.find("nav-settings").bounds();
        window.click("nav-settings", cx);
        assert!(
            window.try_find("chat-page").is_some(),
            "opening menu must not navigate"
        );
        assert!(window.find("popup-menu").bounds().bottom() <= gear.bottom());
        assert_eq!(
            window.within("popup-menu").find(2usize).label(),
            Some("设置")
        );
        assert_eq!(
            window.within("popup-menu").find(3usize).label(),
            Some("关闭桌宠")
        );
        assert_eq!(
            window.within("popup-menu").find(4usize).label(),
            Some("退出登录")
        );
        window.within("popup-menu").click(2usize, cx);
        assert!(window.try_find("chat-page").is_none());
        assert!(window.find("settings-frame").visible());
        assert_eq!(window.find("settings-frame").label(), Some("使用统计"));
        assert_eq!(window.find_all("settings-pending").len(), 1);
        for category in crate::plugins::registry::settings_pages() {
            assert!(window.try_find(category.id).is_some());
        }
        window.click("settings.general", cx);
        assert_eq!(window.find("settings-frame").label(), Some("常规"));
        window.click("settings-back", cx);
        assert!(window.find("chat-page").visible());
        assert!(window.try_find("settings-frame").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn settings_menu_dismisses_and_reopens_without_changing_page(cx: &mut TestAppContext) {
    use gpui_kit::test::TestAppContextExt;
    use std::time::Duration;
    let handle = open(cx);
    for outside_click in [false, true] {
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.click("nav-settings", cx);
        })
        .unwrap();
        cx.wait_for(handle, Duration::from_secs(1), |window, _| {
            window.try_find("popup-menu").is_some()
        })
        .await;
        cx.update_window(handle, |_, window, cx| {
            if outside_click {
                window.click("chat-center", cx);
            } else {
                window.press("escape", cx);
            }
        })
        .unwrap();
        cx.wait_for(handle, Duration::from_secs(1), |window, _| {
            window.try_find("popup-menu").is_none()
        })
        .await;
        cx.update_window(handle, |_, window, _| {
            assert!(window.try_find("settings-frame").is_none());
            assert!(window.find("chat-page").visible());
        })
        .unwrap();
    }
}

#[gpui_kit::test]
async fn settings_sidebar_collapses_without_losing_category_or_affecting_chat(
    cx: &mut TestAppContext,
) {
    use gpui_kit::test::TestAppContextExt;
    use std::time::Duration;
    let handle = open(cx);
    let resized = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.click("nav-settings", cx);
            window.within("popup-menu").click(2usize, cx);
            window.click("settings.general", cx);
            let expanded_width = window.find("settings-pending").bounds().size.width;
            window.click("toggle-directory", cx);
            assert!(
                window.try_find("settings-categories").is_none(),
                "title bar must collapse the settings sidebar"
            );
            assert_eq!(window.find("settings-frame").label(), Some("常规"));
            assert!(
                window.find("settings-pending").bounds().size.width > expanded_width + px(200.)
            );
            assert_eq!(window.find("navigation-rail").bounds().size.width, px(64.));
            window.click("toggle-directory", cx);
            assert!(window.find("settings-categories").visible());
            assert_eq!(window.find("settings-frame").label(), Some("常规"));
            let sidebar = window.find("settings-sidebar").bounds();
            window.drag(
                gpui_kit::point(sidebar.right(), sidebar.center().y),
                gpui_kit::point(sidebar.right() + px(50.), sidebar.center().y),
                cx,
            );
            let resized = window.find("settings-sidebar").bounds().size.width;
            assert!(resized > sidebar.size.width + px(35.));
            window.click("toggle-directory", cx);
            window.click("nav-chat", cx);
            assert!(
                window.find("chat-directory").visible(),
                "settings visibility must not collapse chat"
            );
            window.click("toggle-directory", cx);
            resized
        })
        .unwrap();
    // Let the previous menu's deferred dismissal finish before reopening it.
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.click("nav-settings", cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(1), |window, _| {
        window.try_find("popup-menu").is_some()
    })
    .await;
    cx.update_window(handle, |_, window, cx| {
        window.within("popup-menu").click(2usize, cx);
        assert!(
            window.try_find("settings-categories").is_none(),
            "settings keeps its own collapsed state"
        );
        window.click("toggle-directory", cx);
        assert!((window.find("settings-sidebar").bounds().size.width - resized).abs() <= px(2.));
        window.click("settings-back", cx);
        assert!(
            window.try_find("chat-directory").is_none(),
            "chat keeps its own collapsed state"
        );
    })
    .unwrap();
}
