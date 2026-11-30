use super::{Prompt, Workspace};
use crate::{
    backend,
    features::terminal::{
        layout::{Direction, Node},
        live::LiveTerminal,
        TerminalEvent,
    },
    test_support::ssh_terminal::Server,
};
use gpui_kit::{
    component::WindowExt,
    px, size,
    test::{TestAppContextExt, TestEventExt, TestWindowExt},
    AnyWindowHandle, AppContext, Bounds, Entity, TestAppContext, WindowBounds, WindowOptions,
};
use std::{sync::atomic::Ordering, time::Duration};
async fn open(
    cx: &mut TestAppContext,
) -> (
    AnyWindowHandle,
    Entity<Workspace>,
    Server,
    tempfile::TempDir,
    (String, u64),
) {
    cx.dispatcher.allow_parking();
    let (server, dir, key) = cx.update(|cx| {
        gpui_kit::init(cx);
        crate::theme::init(cx);
        cx.set_reduce_motion(true);
        let s = backend::test_services(cx);
        let server = s.async_runtime.block_on(Server::start());
        let dir = tempfile::tempdir().unwrap();
        let c = server.seed(&s, dir.path());
        let generation = s
            .async_runtime
            .block_on(s.ext.ssh().connect(&c.id))
            .unwrap()
            .connection_generation
            .unwrap();
        (server, dir, (c.id, generation))
    });
    let (h, p) = cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1200.), px(760.)),
                    cx,
                ))),
                ..Default::default()
            },
            cx,
            |w, cx| cx.new(|cx| Workspace::new(key.clone(), w, cx)),
        )
        .unwrap()
    });
    cx.wait_for(h, Duration::from_secs(15), |_, cx| {
        p.read(cx).ready
            && p.read(cx)
                .tabs
                .values()
                .all(|v| v.read(cx).state() == backend::terminal::State::Running)
    })
    .await;
    (h, p, server, dir, key)
}
fn send(
    view: &Entity<LiveTerminal>,
    text: &[u8],
    w: &mut gpui_kit::Window,
    cx: &mut gpui_kit::App,
) {
    view.update(cx, |p, cx| {
        p.input(&TerminalEvent::Input(text.to_vec()), w, cx)
    });
}
#[gpui_kit::test]
async fn native_terminal_workspace_tag_close_buttons_preserve_other_sessions_and_allow_empty(
    cx: &mut TestAppContext,
) {
    let (h, p, server, _dir, _) = open(cx).await;
    let first = cx
        .update_window(h, |_, w, cx| {
            let first = p.read(cx).focused.clone();
            p.update(cx, |p, cx| p.add(None, w, cx));
            first
        })
        .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        p.read(cx)
            .tabs
            .values()
            .all(|t| t.read(cx).state() == backend::terminal::State::Running)
    })
    .await;
    let survivor = cx.update(|cx| p.read(cx).focused.clone());
    cx.update_window(h, |_, w, cx| {
        w.click(format!("terminal-tab-close-{first}"), cx);
        assert_eq!(
            p.read(cx).focused,
            survivor,
            "closing a background tab must not activate it"
        );
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(3), |w, _| {
        w.try_find("terminal-workspace-dialog")
            .is_some_and(|d| d.visible())
    })
    .await;
    cx.update_window(h, |_, w, cx| w.click("terminal-workspace-cancel", cx))
        .unwrap();
    cx.wait_for(h, Duration::from_secs(3), |_, cx| {
        p.read(cx).prompt.is_none()
    })
    .await;
    assert_eq!(server.counts.shell_closed.load(Ordering::SeqCst), 0);
    for tab in [first, survivor] {
        cx.update_window(h, |_, w, cx| {
            w.click(format!("terminal-tab-close-{tab}"), cx)
        })
        .unwrap();
        cx.wait_for(h, Duration::from_secs(3), |w, _| {
            w.try_find("terminal-workspace-dialog")
                .is_some_and(|d| d.visible())
        })
        .await;
        cx.update_window(h, |_, w, cx| w.click("terminal-workspace-confirm", cx))
            .unwrap();
        cx.wait_for(h, Duration::from_secs(3), |_, cx| {
            p.read(cx).prompt.is_none()
        })
        .await;
    }
    cx.wait_for(h, Duration::from_secs(10), |w, cx| {
        p.read(cx).tabs.is_empty()
            && w.try_find("terminal-empty").is_some()
            && server.counts.shell_closed.load(Ordering::SeqCst) == 2
            && !p.read(cx).saving
            && p.read(cx).persisted.as_ref().is_some_and(|body| {
                serde_json::from_str::<crate::features::terminal::layout::Saved>(body)
                    .unwrap()
                    .tabs
                    .is_empty()
            })
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        let pane = p.read(cx).layout.id().to_string();
        w.click(format!("terminal-new-{pane}"), cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        p.read(cx).tabs.len() == 1
            && p.read(cx)
                .tabs
                .values()
                .all(|t| t.read(cx).state() == backend::terminal::State::Running)
    })
    .await;
    assert_eq!(server.counts.shells.load(Ordering::SeqCst), 3);
    cx.update_window(h, |_, w, cx| p.update(cx, |p, cx| p.retire(w, cx)))
        .unwrap();
}
#[gpui_kit::test]
async fn native_terminal_workspace_tabs_splits_move_preserve_sessions_and_query_routes(
    cx: &mut TestAppContext,
) {
    let (h, p, server, _dir, _key) = open(cx).await;
    let (a, first) = cx
        .update_window(h, |_, w, cx| {
            let a = p.read(cx).focused.clone();
            let first = p.read(cx).tabs[&a].clone();
            p.update(cx, |p, cx| p.add(None, w, cx));
            (a, first)
        })
        .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        p.read(cx).tabs.len() == 2
            && p.read(cx)
                .tabs
                .values()
                .all(|t| t.read(cx).state() == backend::terminal::State::Running)
    })
    .await;
    let (b, second) = cx
        .update_window(h, |_, w, cx| {
            let b = p.read(cx).focused.clone();
            let second = p.read(cx).tabs[&b].clone();
            send(&first, b"tab-A", w, cx);
            send(&second, b"tab-B", w, cx);
            p.update(cx, |p, cx| p.add(Some(Direction::Right), w, cx));
            (b, second)
        })
        .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        p.read(cx).tabs.len() == 3
            && p.read(cx)
                .tabs
                .values()
                .all(|t| t.read(cx).state() == backend::terminal::State::Running)
    })
    .await;
    cx.wait_for(h, Duration::from_secs(10), |_, _| {
        let channels = server.counts.per_channel_received.lock().unwrap();
        channels
            .values()
            .any(|b| b.windows(5).any(|b| b == b"tab-A"))
            && channels
                .values()
                .any(|b| b.windows(5).any(|b| b == b"tab-B"))
    })
    .await;
    cx.update_window(h, |_, w, cx| send(&first, b"fixture-query", w, cx))
        .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, _| {
        server
            .counts
            .per_channel_received
            .lock()
            .unwrap()
            .values()
            .any(|b| b.windows(2).any(|b| b == b"\x1b["))
    })
    .await;
    let channels = server.counts.per_channel_received.lock().unwrap().clone();
    let a_bytes = channels
        .values()
        .find(|b| b.windows(5).any(|b| b == b"tab-A"))
        .unwrap();
    let b_bytes = channels
        .values()
        .find(|b| b.windows(5).any(|b| b == b"tab-B"))
        .unwrap();
    assert!(!a_bytes.windows(5).any(|b| b == b"tab-B"));
    assert!(
        !b_bytes.windows(2).any(|b| b == b"\x1b["),
        "emulator replies must never cross sessions"
    );
    cx.update_window(h, |_, w, cx| {
        assert_eq!(server.counts.shells.load(Ordering::SeqCst), 3);
        let right = p
            .read(cx)
            .layout
            .pane_for(&p.read(cx).focused)
            .unwrap()
            .to_string();
        p.update(cx, |p, cx| p.move_tab(&b, &right, None, w, cx));
        assert_eq!(p.read(cx).tabs[&a].entity_id(), first.entity_id());
        assert_eq!(p.read(cx).tabs[&b].entity_id(), second.entity_id());
        let panes = p
            .read(cx)
            .layout
            .panes()
            .iter()
            .map(|n| n.id().to_string())
            .collect::<Vec<_>>();
        w.render_frame(cx);
        let left = w.find(format!("terminal-pane-{}", panes[0])).bounds();
        let right = w.find(format!("terminal-pane-{}", panes[1])).bounds();
        assert!(left.right() <= right.left() + px(2.));
        w.drag(
            gpui_kit::point(left.right(), left.center().y),
            gpui_kit::point(left.right() + px(90.), left.center().y),
            cx,
        );
        assert!(
            w.find(format!("terminal-pane-{}", panes[0]))
                .bounds()
                .size
                .width
                > left.size.width + px(60.)
        );
        assert_eq!(
            server.counts.shells.load(Ordering::SeqCst),
            3,
            "moving and resizing must not reopen a Shell"
        );
        p.update(cx, |p, cx| p.visible(false, w, cx));
        p.update(cx, |p, cx| p.visible(true, w, cx));
        assert_eq!(server.counts.shells.load(Ordering::SeqCst), 3);
        p.update(cx, |p, cx| p.focus_tab(&a, w, cx));
        p.update(cx, |p, cx| p.request_close(a.clone(), w, cx));
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(3), |w, _| {
        w.try_find("terminal-workspace-dialog")
            .is_some_and(|d| d.visible())
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        let page = w.find("remote-terminal-workspace").bounds();
        let modal = w.find("terminal-workspace-dialog").bounds();
        assert!((page.center().x - modal.center().x).abs() < px(2.));
        w.click("terminal-workspace-cancel", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(3), |_, cx| {
        p.read(cx).prompt.is_none()
    })
    .await;
    assert_eq!(server.counts.shell_closed.load(Ordering::SeqCst), 0);
    cx.update_window(h, |_, w, cx| {
        p.update(cx, |p, cx| p.request_close(a.clone(), w, cx))
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(3), |w, _| {
        w.try_find("terminal-workspace-dialog")
            .is_some_and(|d| d.visible())
    })
    .await;
    cx.update_window(h, |_, w, cx| w.click("terminal-workspace-confirm", cx))
        .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, _| {
        server.counts.shell_closed.load(Ordering::SeqCst) == 1
    })
    .await;
    cx.update(|cx| {
        assert_eq!(p.read(cx).layout.panes().len(), 1);
        assert_eq!(p.read(cx).tabs.len(), 2);
    });
    cx.wait_for(h, Duration::from_secs(3), |w, cx| {
        p.read(cx).prompt.is_none()
            && p.read(cx).tabs[&p.read(cx).focused]
                .read(cx)
                .focus_handle(cx)
                .is_focused(w)
    })
    .await;
    cx.update_window(h, |_, w, cx| w.input("focus-survivor", cx))
        .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, _| {
        server
            .counts
            .per_channel_received
            .lock()
            .unwrap()
            .values()
            .any(|b| b.windows(14).any(|b| b == b"focus-survivor"))
    })
    .await;
    cx.update_window(h, |_, w, cx| p.update(cx, |p, cx| p.retire(w, cx)))
        .unwrap();
}
#[gpui_kit::test]
async fn native_terminal_workspace_persists_and_restores_only_after_explicit_confirmation(
    cx: &mut TestAppContext,
) {
    let (h, p, server, _dir, key) = open(cx).await;
    cx.update_window(h, |_, w, cx| {
        p.update(cx, |p, cx| p.add(Some(Direction::Bottom), w, cx))
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        p.read(cx).tabs.len() == 2
            && p.read(cx)
                .tabs
                .values()
                .all(|t| t.read(cx).state() == backend::terminal::State::Running)
            && p.read(cx).persisted.is_some()
            && !p.read(cx).saving
    })
    .await;
    let saved = cx.update(|cx| {
        let s = backend::test_services(cx);
        backend::terminal_layout::load(&s, key.0.clone())
            .unwrap()
            .saved
            .unwrap()
    });
    assert_eq!(saved.layout.panes().len(), 2);
    cx.update_window(h, |_, w, cx| p.update(cx, |p, cx| p.retire(w, cx)))
        .unwrap();
    let (h2, p2) = cx.update(|cx| {
        gpui_kit::open_window(WindowOptions::default(), cx, |w, cx| {
            cx.new(|cx| Workspace::new(key.clone(), w, cx))
        })
        .unwrap()
    });
    cx.wait_for(h2, Duration::from_secs(10), |_, cx| {
        p2.read(cx).ready
            && p2.read(cx).saved.is_some()
            && p2
                .read(cx)
                .tabs
                .values()
                .all(|t| t.read(cx).state() == backend::terminal::State::Running)
    })
    .await;
    assert_eq!(
        server.counts.shells.load(Ordering::SeqCst),
        3,
        "restoration must not silently recreate saved shells"
    );
    cx.update_window(h2, |_, w, cx| {
        p2.update(cx, |p, cx| p.open_prompt(Prompt::Restore, w, cx))
    })
    .unwrap();
    cx.wait_for(h2, Duration::from_secs(3), |w, _| {
        w.try_find("terminal-workspace-dialog")
            .is_some_and(|d| d.visible())
    })
    .await;
    cx.update_window(h2, |_, w, cx| w.click("terminal-workspace-confirm", cx))
        .unwrap();
    cx.wait_for(h2, Duration::from_secs(15), |_, cx| {
        p2.read(cx).tabs.len() == 2
            && !p2.read(cx).busy
            && p2
                .read(cx)
                .tabs
                .values()
                .all(|t| t.read(cx).state() == backend::terminal::State::Running)
    })
    .await;
    assert_eq!(server.counts.shells.load(Ordering::SeqCst), 5);
    cx.update(|cx| {
        let p = p2.read(cx);
        assert!(p.saved.is_none());
        assert!(p
            .specs
            .iter()
            .all(|t| !saved.tabs.iter().any(|old| old.id == t.id)));
        assert!(matches!(p.layout, Node::Split { .. }));
    });
    cx.update_window(h2, |_, w, cx| p2.update(cx, |p, cx| p.retire(w, cx)))
        .unwrap();
}

#[gpui_kit::test]
async fn native_terminal_workspace_arc_menu_split_and_drag_controls(cx: &mut TestAppContext) {
    use gpui_kit::{ElementId, MouseButton};
    let (h, p, server, _dir, _key) = open(cx).await;
    let first = cx.update(|cx| p.read(cx).focused.clone());
    cx.update_window(h, |_, w, cx| {
        w.click("terminal-surface", cx);
        assert!(
            w.try_find(ElementId::NamedChild(
                ElementId::from(format!("terminal-menu-{first}")).into(),
                "menu".into()
            ))
            .is_none(),
            "ordinary terminal clicks must not open a menu"
        );
        let trigger = w
            .find(format!("terminal-menu-trigger-{first}"))
            .bounds()
            .center();
        w.pointer_down(trigger, MouseButton::Right, cx);
        w.pointer_up(trigger, MouseButton::Right, cx);
    })
    .unwrap();
    let item = ElementId::NamedChild(
        ElementId::from(format!("terminal-menu-{first}")).into(),
        "item-right".into(),
    );
    cx.wait_for(h, Duration::from_secs(3), |w, _| {
        w.try_find(item.clone()).is_some_and(|e| e.visible())
    })
    .await;
    cx.update_window(h, |_, w, cx| w.click(item.clone(), cx))
        .unwrap();
    cx.wait_for(h, Duration::from_secs(15), |_, cx| {
        p.read(cx).tabs.len() == 2
            && p.read(cx)
                .tabs
                .values()
                .all(|v| v.read(cx).state() == backend::terminal::State::Running)
    })
    .await;
    cx.wait_for(h, Duration::from_secs(3), |w, _| {
        w.try_find(item.clone()).is_none()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        let destination = p
            .read(cx)
            .layout
            .pane_for(&p.read(cx).focused)
            .unwrap()
            .to_string();
        let tab = w.find(format!("terminal-tab-{first}")).bounds();
        let source = gpui_kit::point(tab.left() + px(10.), tab.center().y);
        let target = w
            .find(format!("terminal-pane-{destination}"))
            .bounds()
            .center();
        w.drag(source, target, cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(3), |_, cx| {
        p.read(cx).layout.panes().len() == 1
    })
    .await;
    assert_eq!(server.counts.shells.load(Ordering::SeqCst), 2);
    cx.update_window(h, |_, w, cx| {
        let ended = p.read(cx).tabs[&first].clone();
        ended.update(cx, |t, cx| t.close(w, cx));
        w.click(format!("terminal-menu-trigger-{first}"), cx);
    })
    .unwrap();
    let reopen = ElementId::NamedChild(
        ElementId::from(format!("terminal-menu-{first}")).into(),
        "item-reopen".into(),
    );
    cx.wait_for(h, Duration::from_secs(3), |w, _| {
        w.try_find(reopen.clone()).is_some_and(|e| e.visible())
    })
    .await;
    cx.update_window(h, |_, w, cx| w.click(reopen.clone(), cx))
        .unwrap();
    cx.wait_for(h, Duration::from_secs(15), |_, cx| {
        server.counts.shells.load(Ordering::SeqCst) == 3
            && p.read(cx).tabs[&first].read(cx).state() == backend::terminal::State::Running
    })
    .await;
    cx.update_window(h, |_, w, cx| p.update(cx, |p, cx| p.retire(w, cx)))
        .unwrap();
}

#[gpui_kit::test]
async fn native_terminal_workspace_failed_restore_keeps_shell_and_save_conflict_requires_reload(
    cx: &mut TestAppContext,
) {
    let (h, p, server, _dir, key) = open(cx).await;
    let first = cx.update(|cx| p.read(cx).tabs[&p.read(cx).focused].entity_id());
    cx.update_window(h, |_, w, cx| {
        p.update(cx, |p, cx| {
            let mut saved = p.snapshot();
            saved.tabs[0].connection_id = "missing-fixture".into();
            p.saved = Some(saved);
            p.open_prompt(Prompt::Restore, w, cx);
        });
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(3), |w, _| {
        w.try_find("terminal-workspace-dialog")
            .is_some_and(|d| d.visible())
    })
    .await;
    cx.update_window(h, |_, w, cx| w.click("terminal-workspace-confirm", cx))
        .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        !p.read(cx).busy && p.read(cx).error.is_some()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        assert_eq!(p.read(cx).tabs.len(), 1);
        assert_eq!(p.read(cx).tabs[&p.read(cx).focused].entity_id(), first);
        assert_eq!(server.counts.shells.load(Ordering::SeqCst), 1);
        assert_eq!(server.counts.shell_closed.load(Ordering::SeqCst), 0);
        p.update(cx, |p, cx| p.close_prompt(w, cx));
        w.clear_notifications(cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(3), |_, cx| {
        p.read(cx).prompt.is_none()
    })
    .await;
    let competitor = cx.update(|cx| {
        backend::terminal_layout::save(
            &backend::test_services(cx),
            key.0.clone(),
            p.read(cx).snapshot(),
            None,
        )
        .unwrap()
    });
    cx.update_window(h, |_, w, cx| p.update(cx, |p, cx| p.add(None, w, cx)))
        .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        !p.read(cx).ready && !p.read(cx).saving && p.read(cx).error.is_some()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        assert_eq!(
            backend::terminal_layout::load(&backend::test_services(cx), key.0.clone())
                .unwrap()
                .body,
            Some(competitor)
        );
        w.clear_notifications(cx);
        w.click("terminal-layout-retry", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| p.read(cx).ready)
        .await;
    cx.update_window(h, |_, w, cx| p.update(cx, |p, cx| p.add(None, w, cx)))
        .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        !p.read(cx).saving
            && p.read(cx).ready
            && p.read(cx).persisted.as_ref().is_some_and(|body| {
                serde_json::from_str::<crate::features::terminal::layout::Saved>(body)
                    .unwrap()
                    .tabs
                    .len()
                    == 3
            })
    })
    .await;
    cx.update_window(h, |_, w, cx| p.update(cx, |p, cx| p.retire(w, cx)))
        .unwrap();
}
