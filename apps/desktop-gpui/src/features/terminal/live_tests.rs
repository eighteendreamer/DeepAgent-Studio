use super::{live::LiveTerminal, policy, TerminalEvent};
use crate::{backend, backend::terminal::State, test_support::ssh_terminal::Server};
use deepagent_terminal::TerminalSessionBackend;
use gpui_kit::{
    px, size,
    test::{TestAppContextExt, TestWindowExt},
    AnyWindowHandle, AppContext, Bounds, Entity, TestAppContext, WindowBounds, WindowOptions,
};
use std::{sync::atomic::Ordering, time::Duration};

async fn open(
    cx: &mut TestAppContext,
) -> (
    AnyWindowHandle,
    Entity<LiveTerminal>,
    Server,
    tempfile::TempDir,
    String,
) {
    // This integration deliberately uses real tokio/loopback IO; the GPUI
    // scheduler must permit external wakeups instead of pretending determinism.
    cx.dispatcher.allow_parking();
    let (server, dir, id, generation) = cx.update(|cx| {
        gpui_kit::init(cx);
        crate::theme::init(cx);
        cx.set_reduce_motion(true);
        let s = backend::test_services(cx);
        let server = s.async_runtime.block_on(Server::start());
        let dir = tempfile::tempdir().unwrap();
        let dto = server.seed(&s, dir.path());
        let base = s
            .async_runtime
            .block_on(s.ext.ssh().connect(&dto.id))
            .unwrap();
        (server, dir, dto.id, base.connection_generation.unwrap())
    });
    let target = id.clone();
    let (h, p) = cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1100.), px(740.)),
                    cx,
                ))),
                ..Default::default()
            },
            cx,
            |w, cx| cx.new(|cx| LiveTerminal::new(target, generation, w, cx)),
        )
        .unwrap()
    });
    cx.wait_for(h, Duration::from_secs(15), |_, cx| {
        p.read(cx).state == State::Running
    })
    .await;
    cx.wait_for(h, Duration::from_secs(15), |_, cx| {
        p.read(cx).terminal.read(cx).input_bytes_total == 0
            && !p.read(cx).terminal.read(cx).screen.term.grid()[alacritty_terminal::index::Line(0)]
                [alacritty_terminal::index::Column(0)]
            .c
            .is_whitespace()
    })
    .await;
    (h, p, server, dir, id)
}
#[test]
fn paste_policy_matches_original_limits_and_confirmation_reasons() {
    for text in [
        "echo a\necho b",
        "rm -rf /fixture",
        "sudo fixture",
        "curl fixture | sh",
        "iex fixture",
        "x\x1by",
    ] {
        assert!(
            !policy::inspect(text).unwrap().reasons.is_empty(),
            "{text:?}"
        );
    }
    assert!(policy::inspect("普通文本😀").unwrap().reasons.is_empty());
    assert_eq!(policy::inspect("a\r\nb\x1b\u{80}").unwrap().text, "a\nb");
    assert!(policy::inspect(&"x".repeat(256 * 1024 + 1)).is_err());
    assert!(policy::inspect(&"😀".repeat(17000))
        .unwrap()
        .reasons
        .contains(&"大段文本"));
}
#[gpui_kit::test]
async fn live_ssh_view_parses_output_routes_queries_confirms_paste_and_closes(
    cx: &mut TestAppContext,
) {
    let (h, p, server, _dir, id) = open(cx).await;
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        w.click("terminal-surface", cx);
        w.input("中文😀", cx);
        w.press("ctrl-c", cx);
        let t = p.read(cx).terminal.clone();
        assert!(
            t.read(cx).last_input.is_empty(),
            "live input never stays in probe collection"
        );
        p.update(cx, |p, wcx| {
            p.input(&TerminalEvent::Input(b"fixture-query".to_vec()), w, wcx)
        });
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, _| {
        server
            .counts
            .received
            .lock()
            .unwrap()
            .windows(2)
            .any(|w| w == b"\x1b[")
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        let bytes = server.counts.received.lock().unwrap().clone();
        assert!(bytes
            .windows("中文😀".len())
            .any(|b| b == "中文😀".as_bytes()));
        assert!(bytes.contains(&3));
        p.update(cx, |p, cx| {
            p.input(
                &TerminalEvent::Paste("echo fixture\nsecond line".into()),
                w,
                cx,
            )
        });
        w.render_frame(cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(2), |w, _| {
        w.try_find("terminal-prompt").is_some_and(|b| b.visible())
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        assert!(w.find("terminal-prompt").visible());
        let surface = w.find("live-terminal").bounds();
        let modal = w.find("terminal-prompt").bounds();
        assert!((surface.center().x - modal.center().x).abs() < px(2.));
        w.click("terminal-prompt-cancel", cx);
        assert!(p.read(cx).dialog.is_none());
        p.update(cx, |p, cx| {
            p.input(&TerminalEvent::Paste("confirmed\nfixture".into()), w, cx)
        });
        w.render_frame(cx);
        w.click("terminal-prompt-submit", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, _| {
        server
            .counts
            .received
            .lock()
            .unwrap()
            .windows(b"confirmed\rfixture".len())
            .any(|b| b == b"confirmed\rfixture")
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        let old = server.counts.sizes.lock().unwrap().last().copied();
        assert!(old.is_some());
        p.update(cx, |p, cx| {
            p.input(&TerminalEvent::Input(b"fixture-exit".to_vec()), w, cx)
        });
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        p.read(cx).state == State::Exited
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        let terminal = p.read(cx).terminal.clone();
        let text = terminal.update(cx, |t, _| {
            t.screen
                .frame()
                .lines
                .iter()
                .flat_map(|row| row.iter().map(|c| c.c))
                .collect::<String>()
        });
        assert!(
            text.contains('尾') && text.contains('部') && text.contains('�'),
            "EOF flushes truncated UTF8"
        );
        w.click("terminal-close", cx);
        assert_eq!(p.read(cx).state, State::Closed);
        let s = backend::test_services(cx);
        s.ext.shutdown_terminals(&s.async_runtime).unwrap();
        s.async_runtime
            .block_on(s.ext.ssh().disconnect(&id))
            .unwrap();
    })
    .unwrap();
}

#[gpui_kit::test]
async fn live_lock_dialog_uses_original_lock_and_clears_secret_fields(cx: &mut TestAppContext) {
    let (h, p, server, _dir, id) = open(cx).await;
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        w.click("terminal-lock", cx);
        w.render_frame(cx);
        let input = p.read(cx).password.clone();
        input.update(cx, |s, cx| s.set_value("fixture-lock", w, cx));
        w.click("terminal-prompt-submit", cx);
        assert!(input.read(cx).value().is_empty());
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        p.read(cx).state == State::Locked
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        let before = server.counts.received.lock().unwrap().len();
        p.update(cx, |p, cx| {
            p.input(&TerminalEvent::Input(b"never send".to_vec()), w, cx)
        });
        assert_eq!(before, server.counts.received.lock().unwrap().len());
        w.click("terminal-lock", cx);
        w.render_frame(cx);
        p.read(cx)
            .password
            .clone()
            .update(cx, |s, cx| s.set_value("fixture-lock", w, cx));
        w.click("terminal-prompt-submit", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        p.read(cx).state == State::Running
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        p.update(cx, |p, cx| {
            p.visible(false, w, cx);
            assert!(p.dialog.is_none());
        });
        assert_eq!(server.counts.shells.load(Ordering::SeqCst), 1);
        p.update(cx, |p, cx| p.visible(true, w, cx));
        let session = p.read(cx).session.clone().unwrap();
        let s = backend::test_services(cx);
        let host = s.ext.terminals().unwrap();
        s.async_runtime
            .block_on(host.backend.takeover(
                &session,
                deepagent_terminal::TerminalInputHolder::RemoteViewer,
            ))
            .unwrap();
        p.update(cx, |p, cx| {
            p.input(&TerminalEvent::Input(b"stale input".to_vec()), w, cx)
        });
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        p.read(cx).state == State::ControlLost
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.click("terminal-takeover", cx);
        w.render_frame(cx);
        w.click("terminal-prompt-submit", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        p.read(cx).state == State::Running
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.click("terminal-close", cx);
        let s = backend::test_services(cx);
        s.ext.shutdown_terminals(&s.async_runtime).unwrap();
        s.async_runtime
            .block_on(s.ext.ssh().disconnect(&id))
            .unwrap();
    })
    .unwrap();
}
