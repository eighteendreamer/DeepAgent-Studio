use gpui_kit::{
    px, size, test::TestWindowExt, AppContext, Bounds, TestAppContext, WindowBounds, WindowOptions,
};

fn open(cx: &mut TestAppContext) -> gpui_kit::AnyWindowHandle {
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::theme::init(cx);
        cx.set_reduce_motion(true);
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1060.), px(780.)),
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
        for category in super::settings_categories::CATEGORIES {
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
