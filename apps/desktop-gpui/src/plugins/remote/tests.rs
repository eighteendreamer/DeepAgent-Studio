use gpui_kit::{
    px,
    test::{TestAppContextExt, TestWindowExt},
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
        assert_eq!(window.find("remote-back").label(), Some("返回主窗口"));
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
        assert_eq!(window.find("remote-new-connection").disabled(), Some(true));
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
