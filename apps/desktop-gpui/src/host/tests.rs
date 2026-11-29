use gpui_kit::{
    component::WindowExt, px, size, test::TestWindowExt, AppContext, Bounds, TestAppContext,
    WindowBounds, WindowOptions,
};

pub(crate) fn open(cx: &mut TestAppContext) -> gpui_kit::AnyWindowHandle {
    open_with_height(cx, 780.)
}

pub(crate) fn open_expanded(cx: &mut TestAppContext) -> gpui_kit::AnyWindowHandle {
    let handle = open(cx);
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

pub(crate) fn open_with_height(cx: &mut TestAppContext, height: f32) -> gpui_kit::AnyWindowHandle {
    open_with_host(cx, height).0
}

pub(crate) fn open_with_host(
    cx: &mut TestAppContext,
    height: f32,
) -> (
    gpui_kit::AnyWindowHandle,
    gpui_kit::Entity<super::DesktopHost>,
) {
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
            } else if let Some(id) = match page.id {
                "settings.usage" => Some("usage-page"),
                "settings.general" => Some("general-page"),
                "settings.appearance" => Some("appearance-page"),
                "settings.config" => Some("config-page"),
                "settings.models" => Some("models-page"),
                "settings.project_map_debug" => Some("project-map-debug-page"),
                "settings.git" => Some("git-page"),
                "settings.personalize" => Some("personalize-page"),
                "settings.browser" => Some("browser-page"),
                "settings.archive" => Some("archive-page"),
                "settings.computer" => Some("computer-page"),
                "settings.worktree" => Some("worktree-page"),
                "settings.shortcuts" => Some("shortcuts-page"),
                "settings.resources" => Some("settings-resources"),
                "settings.mcp" => Some("settings-mcp"),
                "settings.hooks" => Some("settings-hooks"),
                "settings.connections" => Some("settings-connections"),
                "settings.env" => Some("env-page"),
                _ => None,
            } {
                assert!(window.find(id).visible());
                assert!(window.try_find("settings-pending").is_none());
            } else {
                assert_eq!(window.find("settings-pending").label(), Some(page.label));
                assert!(window.find(format!("settings-page-{}", page.id)).visible());
            }
        }
        window.click("settings.usage", cx);
        assert!(window.find("usage-page").visible());
        assert!(window.try_find("about-page").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn page_navigation_keeps_shared_directory_and_page_state(cx: &mut TestAppContext) {
    let handle = open_expanded(cx);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let directory_width = window.find("chat-directory").bounds().size.width;
        window.click("nav-layers", cx);
        assert!(window.find("skills-page").visible());
        assert_eq!(
            window.find("chat-directory").bounds().size.width,
            directory_width
        );
        window.click("skills-market", cx);
        assert_eq!(window.find("skills-content").label(), Some("技能市场"));
        window.click("nav-book", cx);
        assert!(window.find("knowledge-page").visible());
        window.click("knowledge-list", cx);
        window.click("toggle-directory", cx);
        window.click("nav-layers", cx);
        assert_eq!(window.find("skills-content").label(), Some("技能市场"));
        assert!(window.try_find("chat-directory").is_none());
        window.click("nav-book", cx);
        assert_eq!(window.find("knowledge-content").label(), Some("列表"));
        window.click("toggle-directory", cx);
        window.click("nav-chat", cx);
        assert!(window.find("chat-page").visible());
        assert_eq!(
            window.find("chat-directory").bounds().size.width,
            directory_width
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn new_chat_is_an_action_that_focuses_start_and_preserves_unsent_draft(cx: &mut TestAppContext) {
    let handle = open_expanded(cx);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click_at("chat-composer", gpui_kit::point(px(30.), px(30.)), cx);
        window.input("尚未发送的草稿", cx);
        let draft = window.focused_input(cx).expect("draft focused");
        window.click("nav-book", cx);
        window.click("nav-new", cx);
        assert!(window.find("chat-page").visible());
        assert_eq!(window.focused_input(cx), Some(draft.clone()));
        assert_eq!(draft.value(cx).as_ref(), "尚未发送的草稿");
        window.click("directory-new-chat", cx);
        assert_eq!(window.focused_input(cx), Some(draft));
        assert_eq!(window.find("composer-send").disabled(), Some(true));
    })
    .unwrap();
}

#[gpui_kit::test]
async fn automation_compose_is_a_host_action_and_prefills_original_prompt_without_sending(
    cx: &mut TestAppContext,
) {
    let (handle, host) = open_with_host(cx, 900.);
    cx.update_window(handle, |_, w, cx| {
        host.update(cx, |host, cx| host.select("automation", w, cx));
        w.render_frame(cx);
        w.click("automation-new", cx);
        w.within("popup-menu").click(0usize, cx);
    })
    .unwrap();
    use gpui_kit::test::TestAppContextExt;
    cx.wait_for(handle, std::time::Duration::from_secs(5), |_, cx| {
        host.read(cx).active_id == "chat"
    })
    .await;
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(host.read(cx).active_id, "chat");
        let input = w.focused_input(cx).expect("original prompt focused");
        let original: serde_json::Value =
            serde_json::from_str(include_str!("../../../desktop/src/locales/zh.json")).unwrap();
        assert_eq!(
            input.value(cx).as_ref(),
            original["automationView"]["chatPrompt"].as_str().unwrap()
        );
        assert_eq!(w.find("composer-send").disabled(), Some(true));
    })
    .unwrap();
}

#[gpui_kit::test]
async fn search_is_a_modal_with_fresh_query_and_focus_restore(cx: &mut TestAppContext) {
    use gpui_kit::test::TestAppContextExt;
    use std::time::Duration;
    let handle = open(cx);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("nav-book", cx);
        window.click("nav-search", cx);
        assert!(window.find("session-search-dialog").visible());
        assert!(window.find("knowledge-page").visible());
        let query = window.focused_input(cx).expect("search auto focuses");
        window.input("查找内容", cx);
        assert_eq!(query.value(cx).as_ref(), "查找内容");
        window.press("escape", cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(1), |window, _| {
        window.try_find("session-search-dialog").is_none()
    })
    .await;
    cx.update_window(handle, |_, window, cx| {
        assert!(window.find("knowledge-page").visible());
        assert_eq!(window.find("nav-search").focused(), Some(true));
        window.click("nav-search", cx);
        assert_eq!(
            window
                .focused_input(cx)
                .expect("search reopens focused")
                .value(cx)
                .as_ref(),
            ""
        );
        window.click_at("knowledge-page", gpui_kit::point(px(20.), px(20.)), cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(1), |window, _| {
        window.try_find("session-search-dialog").is_none()
    })
    .await;
}

#[gpui_kit::test]
async fn overflow_menu_routes_pages_and_dismisses(cx: &mut TestAppContext) {
    use gpui_kit::test::TestAppContextExt;
    use std::time::Duration;
    let handle = open(cx);
    for (index, label, id) in [
        (0usize, "插件", "plugins-page"),
        (1, "自动化", "automation-page"),
        (3, "远程连接", "remote-page"),
    ] {
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.click("nav-more", cx);
        })
        .unwrap();
        cx.wait_for(handle, Duration::from_secs(1), |window, _| {
            window.try_find("popup-menu").is_some()
        })
        .await;
        cx.update_window(handle, |_, window, cx| {
            let menu = window.find("popup-menu").bounds();
            assert!(menu.left() >= window.find("nav-more").bounds().right());
            assert_eq!(window.within("popup-menu").find(index).label(), Some(label));
            window.within("popup-menu").click(index, cx);
            assert!(window.find(id).visible());
        })
        .unwrap();
        cx.wait_for(handle, Duration::from_secs(1), |window, _| {
            window.try_find("popup-menu").is_none()
        })
        .await;
    }
    cx.update_window(handle, |_, window, cx| {
        window.click("toggle-directory", cx);
        assert!(window.try_find("remote-directory").is_none());
        window.click("toggle-directory", cx);
        assert!(window.find("remote-directory").visible());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn canvas_opens_one_separate_window_and_reopens_after_close(cx: &mut TestAppContext) {
    use gpui_kit::test::TestAppContextExt;
    use std::time::Duration;
    let main = open(cx);
    let mut original_canvas = None;
    for opening in 0..3 {
        cx.update_window(main, |_, window, cx| {
            window.render_frame(cx);
            window.click("nav-more", cx);
        })
        .unwrap();
        cx.wait_for(main, Duration::from_secs(1), |window, _| {
            window.try_find("popup-menu").is_some()
        })
        .await;
        cx.update_window(main, |_, window, cx| {
            window.within("popup-menu").click(2usize, cx);
            assert!(
                window.find("chat-page").visible(),
                "opening canvas preserves main route"
            );
        })
        .unwrap();
        cx.wait_for(main, Duration::from_secs(1), |window, _| {
            window.try_find("popup-menu").is_none()
        })
        .await;
        let windows = cx.update(|cx| cx.windows());
        assert_eq!(windows.len(), 2);
        let canvas = *windows.iter().find(|window| **window != main).unwrap();
        cx.update_window(canvas, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.find("canvas-page").visible());
        })
        .unwrap();
        if opening == 0 {
            original_canvas = Some(canvas);
        }
        if opening == 1 {
            assert_eq!(
                Some(canvas),
                original_canvas,
                "reuse the already-open canvas window"
            );
            cx.update_window(canvas, |_, window, _| window.remove_window())
                .unwrap();
            cx.run_until_parked();
        }
        if opening == 2 {
            assert_ne!(Some(canvas), original_canvas);
        }
    }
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
        assert!(window.find("usage-page").visible());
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
    let handle = open_expanded(cx);
    let resized = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.click("nav-settings", cx);
            window.within("popup-menu").click(2usize, cx);
            window.click("settings.general", cx);
            let expanded_width = window.find("general-page").bounds().size.width;
            window.click("toggle-directory", cx);
            assert!(
                window.try_find("settings-categories").is_none(),
                "title bar must collapse the settings sidebar"
            );
            assert_eq!(window.find("settings-frame").label(), Some("常规"));
            assert!(window.find("general-page").bounds().size.width > expanded_width + px(200.));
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
