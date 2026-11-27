use gpui_kit::{
    component::WindowExt, point, px, test::TestWindowExt, AppContext, ElementId, TestAppContext,
};
use gpui_kit::{test::TestEventExt, MouseButton};
use std::time::Duration;

fn part(group: &'static str, name: &'static str) -> ElementId {
    ElementId::NamedChild(ElementId::from(group).into(), name.into())
}

#[gpui_kit::test]
fn panels_start_collapsed_and_first_open_restores_configured_sizes(cx: &mut TestAppContext) {
    let handle = crate::host::tests::open(cx);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        for (id, group) in [
            ("chat-directory", "chat-directory-split"),
            ("chat-right-workspace", "chat-right-split"),
            ("chat-bottom-workspace", "chat-bottom-split"),
        ] {
            assert!(window.try_find(id).is_none(), "{id} must start collapsed");
            assert!(window.find(part(group, "restore-0")).visible());
        }
        assert_eq!(window.find("navigation-rail").bounds().size.width, px(64.));
        for button in ["toggle-directory", "toggle-right", "toggle-bottom"] {
            window.click(button, cx);
            window.render_frame(cx);
        }
        for (id, expected, vertical) in [
            ("chat-directory", 280., false),
            ("chat-right-workspace", 360., false),
            ("chat-bottom-workspace", 240., true),
        ] {
            let bounds = window.find(id).bounds();
            let actual = if vertical {
                bounds.size.height
            } else {
                bounds.size.width
            };
            assert!(
                (actual - px(expected)).abs() < px(2.),
                "first-open size for {id}: {actual:?}"
            );
        }
        window.click("nav-book", cx);
        window.click("nav-chat", cx);
        for id in [
            "chat-directory",
            "chat-right-workspace",
            "chat-bottom-workspace",
        ] {
            assert!(
                window.find(id).visible(),
                "navigation preserves explicit expansion"
            );
        }
    })
    .unwrap();
}

#[gpui_kit::test]
fn arc_drag_collapse_and_restore_tabs_work_on_all_three_edges(cx: &mut TestAppContext) {
    let handle = crate::host::tests::open_expanded(cx);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        for (id, group, leading, vertical) in [
            ("chat-directory", "chat-directory-split", true, false),
            ("chat-right-workspace", "chat-right-split", false, false),
            ("chat-bottom-workspace", "chat-bottom-split", false, true),
        ] {
            window.render_frame(cx);
            let before = window.find(id).bounds();
            let (from, to) = if vertical {
                (
                    point(before.center().x, before.top()),
                    point(before.center().x, before.bottom() - px(20.)),
                )
            } else if leading {
                (
                    point(before.right(), before.center().y),
                    point(before.left() + px(20.), before.center().y),
                )
            } else {
                (
                    point(before.left(), before.center().y),
                    point(before.right() - px(20.), before.center().y),
                )
            };
            window.drag(from, to, cx);
            assert!(window.try_find(id).is_none(), "Arc drag snaps {id} closed");
            assert!(window.find(part(group, "restore-0")).visible());
            let tab = window.find(part(group, "restore-0")).bounds();
            let bounds = window.find(group).bounds();
            assert!(
                tab.left() >= bounds.left()
                    && tab.right() <= bounds.right()
                    && tab.top() >= bounds.top()
                    && tab.bottom() <= bounds.bottom(),
                "restore tab must stay inside group: {tab:?}, group={bounds:?}"
            );
            window.click(part(group, "restore-0"), cx);
            let restored = window.find(id).bounds();
            let difference = if vertical {
                restored.size.height - before.size.height
            } else {
                restored.size.width - before.size.width
            };
            assert!(difference.abs() <= px(2.), "restored size for {id}");
        }
    })
    .unwrap();
}

#[gpui_kit::test]
fn terminal_arc_divider_supports_keyboard_reset_without_stealing_composer_keys(
    cx: &mut TestAppContext,
) {
    let handle = crate::host::tests::open_expanded(cx);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let original = window.find("chat-bottom-workspace").bounds().size.height;
        window.click(part("chat-bottom-split", "handle-0"), cx);
        window.press("up", cx);
        assert!(window.find("chat-bottom-workspace").bounds().size.height > original + px(12.));
        window.press("shift-up", cx);
        assert!(window.find("chat-bottom-workspace").bounds().size.height > original + px(70.));
        window.double_click(part("chat-bottom-split", "handle-0"), cx);
        assert!(
            window.try_find("chat-bottom-workspace").is_none(),
            "reset follows collapsed default"
        );
        let upper = window.find("chat-right-split").bounds();
        let group = window.find("chat-bottom-split").bounds();
        assert!(
            (upper.bottom() - group.bottom()).abs() < px(2.),
            "closed terminal returns its space"
        );
        window.click(part("chat-bottom-split", "restore-0"), cx);
        assert!(
            (window.find("chat-bottom-workspace").bounds().size.height - original).abs() < px(2.)
        );
        window.render_frame(cx);
        window.click(part("chat-bottom-split", "handle-0"), cx);
        window.press("enter", cx);
        assert!(window.try_find("chat-bottom-workspace").is_none());
        window.press("enter", cx);
        assert!(window.find("chat-bottom-workspace").visible());
        window.click_at("chat-composer", point(px(25.), px(25.)), cx);
        window.input("草稿", cx);
        window.press("enter", cx);
        assert!(window.focused_input(cx).unwrap().value(cx).contains("草稿"));
        assert!(
            window.find("chat-bottom-workspace").visible(),
            "composer Enter must not collapse terminal"
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn arc_spring_animates_terminal_and_right_pane_and_reverses_mid_flight(cx: &mut TestAppContext) {
    let handle = crate::host::tests::open_expanded(cx);
    cx.update(|cx| cx.set_reduce_motion(false));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("toggle-bottom", cx);
        window.click("toggle-right", cx);
    })
    .unwrap();
    cx.background_executor
        .advance_clock(Duration::from_millis(90));
    let partial = cx
        .update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            let terminal = window.find("chat-bottom-workspace").bounds().size.height;
            let right = window.find("chat-right-workspace").bounds().size.width;
            assert!(
                terminal > px(0.) && terminal < px(235.),
                "terminal must have an intermediate height: {terminal:?}"
            );
            assert!(
                right > px(0.) && right < px(355.),
                "right must have an intermediate width: {right:?}"
            );
            window.click("toggle-bottom", cx);
            window.click("toggle-right", cx);
            assert!(
                (window.find("chat-bottom-workspace").bounds().size.height - terminal).abs()
                    < px(2.),
                "reversal must remain continuous"
            );
            terminal
        })
        .unwrap();
    cx.background_executor.advance_clock(Duration::from_secs(2));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.find("chat-bottom-workspace").bounds().size.height > partial);
        assert!(
            (window.find("chat-bottom-workspace").bounds().size.height - px(240.)).abs() < px(2.)
        );
        assert!(
            (window.find("chat-right-workspace").bounds().size.width - px(360.)).abs() < px(2.)
        );
    })
    .unwrap();
}

#[gpui_kit::test]
fn arc_grip_hover_and_terminal_elastic_release_use_real_motion(cx: &mut TestAppContext) {
    let handle = crate::host::tests::open_expanded(cx);
    cx.update(|cx| cx.set_reduce_motion(false));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.hover(part("chat-right-split", "handle-0"), cx);
    })
    .unwrap();
    cx.background_executor
        .advance_clock(Duration::from_millis(45));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let grip = window
            .find(part("chat-right-split", "grip-0"))
            .bounds()
            .size
            .height;
        assert!(
            grip > px(19.) && grip < px(32.),
            "hover grip grows with Arc spring: {grip:?}"
        );
        let terminal = window.find("chat-bottom-workspace").bounds();
        let start = point(terminal.left() + px(50.), terminal.top());
        let end = point(start.x, start.y - px(500.));
        window.pointer_move(start, None, cx);
        window.pointer_down(start, MouseButton::Left, cx);
        window.pointer_move(end, Some(MouseButton::Left), cx);
        let elastic = window.find("chat-bottom-workspace").bounds().size.height;
        assert!(
            elastic > px(480.) && elastic < px(524.),
            "44px bounded rubber resistance: {elastic:?}"
        );
        window.pointer_up(end, MouseButton::Left, cx);
        assert!(
            (window.find("chat-bottom-workspace").bounds().size.height - elastic).abs() < px(2.),
            "release starts at live pointer extent"
        );
    })
    .unwrap();
    cx.background_executor.advance_clock(Duration::from_secs(2));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            (window.find("chat-bottom-workspace").bounds().size.height - px(480.)).abs() < px(2.)
        );
    })
    .unwrap();
}
