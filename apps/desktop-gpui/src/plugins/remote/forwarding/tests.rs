use super::{parse, Panel};
use crate::backend::{
    self,
    forwarding::{self, Kind},
};
use crate::test_support::ssh_terminal::Server;
use gpui_kit::{
    px, size,
    test::{TestAppContextExt, TestWindowExt},
    AppContext, Bounds, TestAppContext, WindowBounds, WindowOptions,
};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
#[test]
fn native_forwarding_form_retains_explicit_network_and_port_rules() {
    assert!(parse(Kind::Local, "127.0.0.1", "0", "host", "22", false).is_ok());
    assert!(parse(Kind::Local, "::1", "65535", "host", "1", false).is_ok());
    for port in ["-1", "65536", "+1", "1.0", ""] {
        assert!(parse(Kind::Local, "127.0.0.1", port, "host", "22", false).is_err());
    }
    assert!(parse(Kind::Remote, "0.0.0.0", "0", "host", "22", false).is_err());
    assert!(parse(Kind::Remote, "0.0.0.0", "0", "host", "22", true).is_ok());
    assert!(parse(Kind::Local, "localhost", "0", "host", "22", false).is_err());
    assert!(parse(Kind::Local, "127.0.0.1", "0", "host", "0", false).is_err());
    assert!(parse(Kind::Local, "127.0.0.1", "0", "bad host", "22", false).is_err());
    let dynamic = parse(
        Kind::Dynamic,
        "127.0.0.1",
        "0",
        "ignored",
        "not a port",
        false,
    )
    .unwrap();
    assert!(dynamic.target_host.is_none() && dynamic.target_port.is_none());
}
fn fixture(s: &backend::Services) -> (Server, tempfile::TempDir, (String, u64)) {
    let server = s.async_runtime.block_on(Server::start());
    let dir = tempfile::tempdir().unwrap();
    let c = server.seed(s, dir.path());
    let generation = s.async_runtime.block_on(async {
        s.ext.ssh().connect(&c.id).await.unwrap();
        s.ext
            .ssh()
            .connection_details(&c.id)
            .await
            .unwrap()
            .transport_generation
    });
    (server, dir, (c.id, generation))
}
async fn exchange(mut stream: tokio::net::TcpStream) {
    stream.write_all(b"fixture-forward").await.unwrap();
    let mut bytes = [0; 15];
    stream.read_exact(&mut bytes).await.unwrap();
    assert_eq!(&bytes, b"fixture-forward");
    stream.shutdown().await.unwrap();
    assert!(stream.read_to_end(&mut Vec::new()).await.is_ok());
}
#[gpui_kit::test]
async fn native_forwarding_real_local_socks_and_remote_transport_generation(
    cx: &mut TestAppContext,
) {
    cx.dispatcher.allow_parking();
    let (s, server, _dir, key) = cx.update(|cx| {
        let s = backend::test_services(cx);
        let (server, dir, key) = fixture(&s);
        (s, server, dir, key)
    });
    let local = forwarding::start(
        &s,
        key.0.clone(),
        key.1,
        parse(
            Kind::Local,
            "127.0.0.1",
            "0",
            "only.fixture.invalid",
            "22",
            false,
        )
        .unwrap(),
    )
    .unwrap();
    s.async_runtime.block_on(async {
        tokio::time::timeout(
            Duration::from_secs(10),
            exchange(
                tokio::net::TcpStream::connect(("127.0.0.1", local.bind_port))
                    .await
                    .unwrap(),
            ),
        )
        .await
        .unwrap();
    });
    assert!(server
        .counts
        .forward_requests
        .lock()
        .unwrap()
        .iter()
        .any(|(h, p)| h == "only.fixture.invalid" && *p == 22));
    s.async_runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(3), async {
            loop {
                let tasks = s.ext.ssh().list_forwards(&key.0, key.1).await.unwrap();
                if tasks.iter().any(|t| {
                    t.id == local.id && t.bytes_to_target == 15 && t.bytes_from_target == 15
                }) {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
    });
    let stopped = forwarding::stop(&s, key.0.clone(), key.1, local.id).unwrap();
    assert_eq!(stopped.status, forwarding::Status::Stopped);
    let socks = forwarding::start(
        &s,
        key.0.clone(),
        key.1,
        parse(Kind::Dynamic, "127.0.0.1", "0", "", "", false).unwrap(),
    )
    .unwrap();
    s.async_runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(10), async {
            let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", socks.bind_port))
                .await
                .unwrap();
            stream.write_all(&[5, 1, 0]).await.unwrap();
            let mut method = [0; 2];
            stream.read_exact(&mut method).await.unwrap();
            assert_eq!(method, [5, 0]);
            let host = b"only.fixture.invalid";
            let mut request = vec![5, 1, 0, 3, host.len() as u8];
            request.extend(host);
            request.extend(22u16.to_be_bytes());
            stream.write_all(&request).await.unwrap();
            let mut response = [0; 10];
            stream.read_exact(&mut response).await.unwrap();
            assert_eq!(response[1], 0);
            exchange(stream).await;
        })
        .await
        .unwrap();
    });
    forwarding::stop(&s, key.0.clone(), key.1, socks.id).unwrap();
    let echo = s.async_runtime.block_on(async {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let task = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let (mut read, mut write) = socket.split();
            tokio::io::copy(&mut read, &mut write).await.unwrap();
        });
        (port, task)
    });
    let remote = forwarding::start(
        &s,
        key.0.clone(),
        key.1,
        parse(
            Kind::Remote,
            "127.0.0.1",
            "0",
            "127.0.0.1",
            &echo.0.to_string(),
            false,
        )
        .unwrap(),
    )
    .unwrap();
    s.async_runtime.block_on(async {
        tokio::time::timeout(
            Duration::from_secs(10),
            exchange(
                tokio::net::TcpStream::connect(("127.0.0.1", remote.bind_port))
                    .await
                    .unwrap(),
            ),
        )
        .await
        .unwrap();
    });
    forwarding::stop(&s, key.0.clone(), key.1, remote.id).unwrap();
    echo.1.abort();
    assert!(forwarding::start(
        &s,
        key.0.clone(),
        key.1 + 1,
        parse(Kind::Local, "127.0.0.1", "0", "host", "22", false).unwrap()
    )
    .is_err());
    let snapshot = forwarding::read(&s, key.0.clone(), key.1).unwrap();
    assert_eq!(snapshot.tasks.len(), 3);
    assert!(snapshot
        .tasks
        .iter()
        .all(|t| t.status == forwarding::Status::Stopped));
    assert!(snapshot
        .tasks
        .iter()
        .any(|t| t.bytes_to_target > 0 && t.bytes_from_target > 0));
    s.async_runtime
        .block_on(s.ext.ssh().disconnect(&key.0))
        .unwrap();
    assert!(forwarding::read(&s, key.0, key.1).is_err());
}
#[gpui_kit::test]
async fn native_forwarding_ui_start_stop_validation_events_and_hidden_page(
    cx: &mut TestAppContext,
) {
    cx.dispatcher.allow_parking();
    let (server, dir, key) = cx.update(|cx| {
        gpui_kit::init(cx);
        crate::theme::init(cx);
        cx.set_reduce_motion(true);
        let s = backend::test_services(cx);
        fixture(&s)
    });
    let (h, p) = cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(320.), px(1000.)),
                    cx,
                ))),
                ..Default::default()
            },
            cx,
            |w, cx| {
                cx.new(|cx| {
                    let mut p = Panel::new(key.clone(), w, cx);
                    p.visible(true, w, cx);
                    p
                })
            },
        )
        .unwrap()
    });
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        p.read(cx).snapshot.is_some()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.click("ssh-forward-bind", cx);
        w.press("ctrl-a", cx);
        w.input("0.0.0.0", cx);
        assert_eq!(w.find("ssh-forward-start").disabled(), Some(true));
        w.click("ssh-forward-expose", cx);
        assert!(p.read(cx).expose);
        w.click("ssh-forward-bind", cx);
        w.press("ctrl-a", cx);
        w.input("127.0.0.1", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(3), |_, cx| !p.read(cx).expose)
        .await;
    cx.update_window(h, |_, w, cx| {
        w.click("ssh-forward-start", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        p.read(cx)
            .snapshot
            .as_ref()
            .is_some_and(|s| !s.tasks.is_empty())
            && !p.read(cx).busy
    })
    .await;
    let task = cx.update(|cx| p.read(cx).snapshot.as_ref().unwrap().tasks[0].clone());
    cx.update_window(h, |_, w, cx| {
        w.click(format!("ssh-forward-events-{}", task.id), cx);
        assert!(p.read(cx).expanded.contains(&task.id));
        w.click(format!("ssh-forward-stop-{}", task.id), cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        p.read(cx).snapshot.as_ref().unwrap().tasks[0].status == forwarding::Status::Stopped
            && !p.read(cx).busy
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        p.update(cx, |p, cx| p.visible(false, w, cx));
    })
    .unwrap();
    let ticket = cx.update(|cx| p.read(cx).poll_ticket);
    cx.executor().timer(Duration::from_millis(5100)).await;
    cx.update(|cx| {
        assert_eq!(
            p.read(cx).poll_ticket,
            ticket,
            "hidden panel must stop polling"
        )
    });
    cx.update_window(h, |_, w, cx| p.update(cx, |p, cx| p.visible(true, w, cx)))
        .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| !p.read(cx).reading)
        .await;
    cx.update(|cx| p.update(cx, |p, _| p.retire()));
    drop((server, dir));
}
