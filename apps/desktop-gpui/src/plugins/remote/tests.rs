use gpui_kit::{
    component::WindowExt,
    px,
    test::{TestAppContextExt, TestQueryExt, TestWindowExt},
    AppContext, TestAppContext,
};
use std::time::Duration;

#[gpui_kit::test]
async fn original_remote_frame_collapses_selects_and_returns_to_origin(cx: &mut TestAppContext) {
    let handle = crate::host::tests::open_expanded(cx);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("nav-layers", cx);
        window.click("skills-market", cx);
        window.click("nav-more", cx);
        window.within("popup-menu").click(3usize, cx);
        assert!(
            window.try_find("remote-connection-dialog").is_some(),
            "entering remote opens the real selector"
        );
        window.press("escape", cx);
        assert_eq!(window.find("remote-back").label(), Some("返回主窗口"));
        let select = window.find("remote-select-connection").bounds();
        assert!(select.size.height <= px(36.));
        assert!(select.top() < window.find("remote-directory").bounds().top() + px(100.));
        assert_eq!(
            window.find("remote-select-connection").label(),
            Some("选择连接")
        );
        assert_eq!(
            window.find("remote-empty-title").label(),
            Some("未选择连接")
        );
        let sidebar = window.find("remote-directory").bounds();
        let content = window.find("remote-empty-state").bounds();
        window.drag(
            gpui_kit::point(sidebar.right(), sidebar.center().y),
            gpui_kit::point(sidebar.right() + px(45.), sidebar.center().y),
            cx,
        );
        let resized = window.find("remote-directory").bounds().size.width;
        assert!(resized > sidebar.size.width + px(30.));
        window.click("toggle-directory", cx);
        assert!(window.try_find("remote-directory").is_none());
        assert!(
            window.find("remote-empty-state").bounds().size.width > content.size.width + px(200.)
        );
        assert_eq!(window.find("navigation-rail").bounds().size.width, px(64.));
        window.click("toggle-directory", cx);
        assert!((window.find("remote-directory").bounds().size.width - resized).abs() <= px(2.));
        window.click("remote-select-connection", cx);
        assert!(window.find("remote-connection-dialog").visible());
        // Loading temporarily disables mutation; real enabled controls are covered below.
        window.press("escape", cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(1), |window, _| {
        window.try_find("remote-connection-dialog").is_none()
    })
    .await;
    cx.update_window(handle, |_, window, cx| {
        assert_eq!(
            window.find("remote-select-connection").focused(),
            Some(true)
        );
        window.click("remote-back", cx);
    })
    .unwrap();
    // GPUI dispatches typed actions through its deferred event queue.
    cx.wait_for(handle, Duration::from_secs(1), |window, _| {
        window.try_find("skills-page").is_some()
    })
    .await;
    cx.update_window(handle, |_, window, _| {
        assert!(window.find("skills-page").visible());
        assert_eq!(window.find("skills-content").label(), Some("技能市场"));
        assert!(window.find("chat-directory").visible());
    })
    .unwrap();
}

fn enter(w: &mut gpui_kit::Window, id: &'static str, value: &str, cx: &mut gpui_kit::App) {
    w.click(id, cx);
    w.press("ctrl-a", cx);
    w.input(value, cx);
}

fn go_remote(w: &mut gpui_kit::Window, cx: &mut gpui_kit::App) {
    w.click("nav-more", cx);
    w.within("popup-menu").click(3usize, cx);
}

async fn picker_ready(cx: &mut TestAppContext, h: gpui_kit::AnyWindowHandle) {
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find("remote-new-connection")
            .is_some_and(|b| b.disabled() != Some(true))
    })
    .await;
}

#[gpui_kit::test]
async fn authenticated_remote_mounts_one_retained_terminal_and_reopens_after_close(
    cx: &mut TestAppContext,
) {
    cx.dispatcher.allow_parking();
    let h = crate::host::tests::open_with_height(cx, 1000.);
    let (server, dir) = cx.update(|cx| {
        let s = crate::backend::test_services(cx);
        let server = s
            .async_runtime
            .block_on(crate::test_support::ssh_terminal::Server::start());
        let dir = tempfile::tempdir().unwrap();
        server.seed(&s, dir.path());
        (server, dir)
    });
    cx.update_window(h, |_, w, cx| go_remote(w, cx)).unwrap();
    picker_ready(cx, h).await;
    cx.update_window(h, |_, w, cx| w.click(("remote-connection", 0usize), cx))
        .unwrap();
    cx.wait_for(h, Duration::from_secs(20), |w, _| {
        w.try_find("live-terminal").is_some()
            && w.try_find("terminal-state").is_none()
            && w.find_all_by_role(gpui_kit::Role::Dialog).is_empty()
    })
    .await;
    // The success toast occupies the top-right toolbar area. Dismiss it before
    // exercising controls beneath it, rather than clicking through the overlay.
    cx.update_window(h, |_, w, cx| w.clear_notifications(cx))
        .unwrap();
    cx.wait_for(h, Duration::from_secs(2), |w, _| {
        w.try_find("notification").is_none()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        assert!(w.find("remote-negotiation").visible());
        assert!(
            w.find("remote-files-tab").bounds().bottom()
                <= w.find("terminal-surface").bounds().top(),
            "terminal surface must not overlap the workbench toolbar"
        );
        w.click("remote-files-tab", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(2), |w, _| {
        w.try_find("terminal-surface").is_none()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.click("remote-terminal-tab", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(2), |w, _| {
        w.try_find("terminal-surface").is_some_and(|b| b.visible())
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.click("remote-back", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find("chat-page").is_some()
    })
    .await;
    cx.update_window(h, |_, w, cx| go_remote(w, cx)).unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find("live-terminal").is_some() && w.try_find("popup-menu").is_none()
    })
    .await;
    assert_eq!(
        server
            .counts
            .shells
            .load(std::sync::atomic::Ordering::SeqCst),
        1
    );
    cx.update_window(h, |_, w, cx| {
        let close = w.find("terminal-close");
        let content = w.find("remote-content").bounds();
        assert!(close.visible());
        assert!(close.bounds().right() <= content.right());
        assert_ne!(close.disabled(), Some(true));
        assert!(
            close.bounds().bottom() <= w.find("terminal-surface").bounds().top(),
            "terminal surface overlaps its controls: {:?}",
            w.find("terminal-surface").bounds()
        );
        w.click("terminal-close", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find("remote-reopen-terminal").is_some()
    })
    .await;
    cx.update_window(h, |_, w, cx| w.click("remote-reopen-terminal", cx))
        .unwrap();
    cx.wait_for(h, Duration::from_secs(15), |_, _| {
        server
            .counts
            .shells
            .load(std::sync::atomic::Ordering::SeqCst)
            == 2
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.click("terminal-close", cx);
        let s = crate::backend::test_services(cx);
        s.ext.shutdown_terminals(&s.async_runtime).unwrap();
    })
    .unwrap();
    drop(dir);
}

#[gpui_kit::test]
async fn remote_picker_and_settings_share_real_configuration_and_forms(cx: &mut TestAppContext) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let h = crate::host::tests::open_with_height(cx, 1000.);
    cx.update(|cx| {
        crate::backend::test_services(cx);
    });
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        go_remote(w, cx);
    })
    .unwrap();
    picker_ready(cx, h).await;
    cx.update_window(h, |_, w, cx| {
        assert!(w.find("remote-connections-empty").visible());
        let content = w.find("remote-content").bounds();
        let modal = w
            .find_all_by_role(gpui_kit::Role::Dialog)
            .pop()
            .unwrap()
            .bounds();
        assert!((modal.center().x - content.center().x).abs() < px(1.));
        assert_eq!(w.find_by_label("连接页面弹窗遮罩").bounds(), content);
        w.click("remote-new-connection", cx);
        assert!(w.try_find("remote-connection-dialog").is_none());
        assert_eq!(w.find_all_by_role(gpui_kit::Role::Dialog).len(), 1);
        w.click("ssh-editor-cancel", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find("ssh-editor-fields").is_none()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        assert!(w.find("remote-connection-dialog").visible());
        w.click("remote-new-connection", cx);
        for (id, value) in [
            ("ssh-field-主机显示名称", "共享远程配置"),
            ("ssh-field-主机地址", "127.0.0.1"),
            ("ssh-field-用户名", "fixture"),
            ("ssh-field-密码", "fixture-only-secret"),
        ] {
            enter(w, id, value, cx);
        }
        enter(w, "ssh-field-端口", &port.to_string(), cx);
        w.click("ssh-editor-save", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find("ssh-editor-fields").is_none() && w.try_find("remote-retry-connection").is_some()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        let items = crate::backend::connections::list(&crate::backend::test_services(cx)).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].name, "共享远程配置");
        assert!(w.find("remote-retry-connection").visible());
        assert!(!serde_json::to_string(&items)
            .unwrap()
            .contains("fixture-only-secret"));
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find("remote-connection-dialog").is_none()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        assert_eq!(w.find("remote-empty-title").label(), Some("连接失败"));
        let content = w.find("remote-content").bounds();
        let retry = w.find("remote-retry-connection").bounds();
        assert!(
            (content.center().x - retry.center().x).abs() < px(1.),
            "retry must align with the centered connection state"
        );
        w.click("remote-back", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find("chat-page").is_some()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.click("nav-settings", cx);
        w.within("popup-menu").click(2usize, cx);
        w.click("settings.connections", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find(("ssh-more", 0usize)).is_some()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.click(("ssh-more", 0usize), cx);
        w.click(("ssh-edit", 0usize), cx);
        enter(w, "ssh-field-主机显示名称", "从设置更新", cx);
        enter(w, "ssh-field-密码", "fixture-only-secret", cx);
        w.click("ssh-editor-save", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find("ssh-editor-fields").is_none()
    })
    .await;
    cx.update_window(h, |_, w, cx| go_remote(w, cx)).unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.find("remote-connection-name").label() == Some("从设置更新")
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        assert!(
            w.try_find("remote-connection-dialog").is_none(),
            "retained selection does not reopen"
        );
        w.click("remote-select-connection", cx);
    })
    .unwrap();
    picker_ready(cx, h).await;
    cx.update_window(h, |_, w, cx| {
        w.click(("ssh-more", 0usize), cx);
        w.click(("ssh-delete", 0usize), cx);
        assert_eq!(
            crate::backend::connections::list(&crate::backend::test_services(cx))
                .unwrap()
                .len(),
            1
        );
        assert!(w.find(("ssh-delete", 0usize)).visible());
        w.click(("ssh-delete", 0usize), cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find("remote-connections-empty").is_some()
    })
    .await;
    cx.update_window(h, |_, w, _| {
        assert_eq!(w.find("remote-empty-title").label(), Some("未选择连接"));
    })
    .unwrap();
}

#[gpui_kit::test]
async fn remote_import_cancel_apply_and_activation_preserve_picker_lifecycle(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let config = dir.path().join("config");
    std::fs::write(
        &config,
        format!("Host offline\n HostName 127.0.0.1\n User fixture\n Port {port}\n"),
    )
    .unwrap();
    let h = crate::host::tests::open_with_height(cx, 900.);
    cx.update(|cx| {
        crate::backend::test_services(cx);
    });
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        go_remote(w, cx);
    })
    .unwrap();
    picker_ready(cx, h).await;
    cx.update_window(h, |_, w, cx| {
        w.click("remote-import-connections", cx);
        assert!(w.try_find("remote-connection-dialog").is_none());
        assert_eq!(w.find_all_by_role(gpui_kit::Role::Dialog).len(), 1);
        enter(
            w,
            "ssh-path-导入 OpenSSH 配置",
            config.to_str().unwrap(),
            cx,
        );
        enter(w, "ssh-field-Host 别名", "offline", cx);
        w.click("ssh-import-preview", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find("ssh-import-apply").is_some()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.click("ssh-import-apply", cx);
        assert!(w.try_find("remote-connection-dialog").is_none());
        assert!(w.find("ssh-editor-fields").visible());
        w.click("ssh-editor-save", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find("ssh-editor-fields").is_none() && w.try_find("remote-retry-connection").is_some()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        let items = crate::backend::connections::list(&crate::backend::test_services(cx)).unwrap();
        assert_eq!(items[0].host, "127.0.0.1");
        assert_eq!(items[0].port, port);
        w.click("remote-select-connection", cx);
        w.press("escape", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find("remote-connection-dialog").is_none()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        assert!(
            w.try_find("remote-connection-dialog").is_none(),
            "cancel must not reopen on render"
        );
        assert_eq!(w.find("remote-select-connection").focused(), Some(true));
        w.click("remote-back", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find("chat-page").is_some()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        go_remote(w, cx);
        w.click("remote-select-connection", cx);
    })
    .unwrap();
    picker_ready(cx, h).await;
    cx.update_window(h, |_, w, cx| {
        assert!(w.find(("remote-connection", 0usize)).visible());
        w.click("toggle-directory", cx);
        let page = w.find("remote-content").bounds();
        let modal = w
            .find_all_by_role(gpui_kit::Role::Dialog)
            .pop()
            .unwrap()
            .bounds();
        assert!((modal.center().x - page.center().x).abs() < px(1.));
        assert_eq!(w.find_by_label("连接页面弹窗遮罩").bounds(), page);
    })
    .unwrap();
}
