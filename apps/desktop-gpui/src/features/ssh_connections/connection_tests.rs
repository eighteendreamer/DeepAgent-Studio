use super::{view::ConnectionManager, ConnectionPhase};
use crate::{backend, theme};
use gpui_kit::{
    px, size,
    test::{TestAppContextExt, TestWindowExt},
    AnyWindowHandle, AppContext, Bounds, Entity, TestAppContext, WindowBounds, WindowOptions,
};
use std::{sync::atomic::Ordering, time::Duration};
pub(super) mod server;

fn seed(
    s: &backend::Services,
    port: u16,
    known: &std::path::Path,
    name: &str,
) -> deepagent_ssh::SshConnectionDto {
    let request=serde_json::from_value(serde_json::json!({"name":name,"host":"127.0.0.1","port":port,"username":"fixture","auth_type":"password","password":"fixture-only-secret","known_hosts_path":known})).unwrap();
    backend::connections::save(s, None, request).unwrap()
}
pub(super) async fn open(
    cx: &mut TestAppContext,
    mfa: bool,
) -> (
    AnyWindowHandle,
    Entity<ConnectionManager>,
    server::Server,
    tempfile::TempDir,
) {
    let (services, server, dir) = cx.update(|cx| {
        gpui_kit::init(cx);
        theme::init(cx);
        cx.set_reduce_motion(true);
        let s = backend::test_services(cx);
        let server = s.async_runtime.block_on(server::Server::start(mfa));
        let dir = tempfile::tempdir().unwrap();
        seed(&s, server.port, &dir.path().join("known_hosts"), "本机测试");
        (s, server, dir)
    });
    let (h, p) = cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1100.), px(900.)),
                    cx,
                ))),
                ..Default::default()
            },
            cx,
            |w, cx| {
                theme::attach(w, cx);
                cx.new(|cx| ConnectionManager::picker(w, cx))
            },
        )
        .unwrap()
    });
    let _ = services;
    cx.wait_for(h, Duration::from_secs(10), |_, cx| !p.read(cx).busy)
        .await;
    cx.update_window(h, |_, w, cx| {
        p.update(cx, |p, cx| p.open_picker(w, cx));
        w.render_frame(cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find(("remote-connection", 0usize))
            .is_some_and(|b| b.disabled() != Some(true))
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.click(("remote-connection", 0usize), cx);
        assert_eq!(p.read(cx).phase(), ConnectionPhase::Connecting);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(20), |w, _| {
        w.try_find("ssh-host-ack").is_some()
    })
    .await;
    (h, p, server, dir)
}
#[gpui_kit::test]
async fn remote_host_once_and_mfa_connect_without_exec_or_pty(cx: &mut TestAppContext) {
    let (h, p, server, dir) = open(cx, true).await;
    cx.update_window(h, |_, w, cx| {
        assert_eq!(p.read(cx).phase(), ConnectionPhase::HostVerification);
        assert!(p.read(cx).live.is_none());
        assert_eq!(w.find("ssh-trust-once").disabled(), Some(true));
        w.click("ssh-host-ack", cx);
        w.click("ssh-trust-once", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(20), |w, _| {
        w.try_find("ssh-auth-submit").is_some()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        assert_eq!(p.read(cx).phase(), ConnectionPhase::Authentication);
        for (i, value) in [(0usize, "123456"), (1usize, "fixture")] {
            w.click(("ssh-auth-response", i), cx);
            w.input(value, cx);
        }
        w.click("ssh-auth-submit", cx);
        let flow = p.read(cx).flow.clone().unwrap();
        assert!(flow
            .read(cx)
            .response_values(cx)
            .iter()
            .all(String::is_empty));
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(20), |_, cx| {
        p.read(cx).phase() == ConnectionPhase::Connected
    })
    .await;
    cx.update_window(h, |_, _, cx| {
        assert!(p.read(cx).live.as_ref().unwrap().transport_generation > 0);
        assert_eq!(server.channels.load(Ordering::SeqCst), 0);
        assert_eq!(server.answers.load(Ordering::SeqCst), 1);
        let s = backend::test_services(cx);
        let id = p.read(cx).selected().unwrap().id.clone();
        assert!(s
            .async_runtime
            .block_on(s.ext.ssh().list_host_keys(&id))
            .unwrap()
            .is_empty());
    })
    .unwrap();
    assert!(!dir.path().join("known_hosts").exists());
}
#[gpui_kit::test]
async fn remote_host_reject_cancels_original_challenge_and_save_retries(cx: &mut TestAppContext) {
    let (h, p, server, _dir) = open(cx, false).await;
    cx.update_window(h, |_, w, cx| w.click("ssh-flow-close", cx))
        .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        p.read(cx).phase() == ConnectionPhase::Cancelled
    })
    .await;
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find("ssh-host-ack").is_none()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        p.update(cx, |p, cx| p.retry_connection(w, cx))
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(20), |w, _| {
        w.try_find("ssh-host-ack").is_some()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.click("ssh-host-ack", cx);
        w.click("ssh-trust-save", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(20), |_, cx| {
        p.read(cx).phase() == ConnectionPhase::Connected
    })
    .await;
    cx.update_window(h, |_, _, cx| {
        let s = backend::test_services(cx);
        let id = p.read(cx).selected().unwrap().id.clone();
        assert_eq!(
            s.async_runtime
                .block_on(s.ext.ssh().list_host_keys(&id))
                .unwrap()
                .len(),
            1
        );
        assert_eq!(server.channels.load(Ordering::SeqCst), 0);
    })
    .unwrap();
}

#[gpui_kit::test]
async fn private_key_passphrase_is_prompted_and_connected_transport_is_revalidated(
    cx: &mut TestAppContext,
) {
    let (h, p, _server, dir) = open(cx, false).await;
    let id = cx.update(|cx| p.read(cx).selected().unwrap().id.clone());
    cx.update_window(h, |_, w, cx| {
        p.update(cx, |p, cx| p.cancel_connection(w, cx))
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find("ssh-host-ack").is_none()
    })
    .await;
    cx.update(|cx|{
        let s=backend::test_services(cx);
        let key=russh::keys::PrivateKey::random(&mut rand::rng(),russh::keys::Algorithm::Ed25519).unwrap()
            .encrypt(&mut rand::rng(),"fixture-key-passphrase").unwrap().to_openssh(Default::default()).unwrap().to_string();
        let request=serde_json::from_value(serde_json::json!({"name":"口令测试","host":"127.0.0.1","port":_server.port,"username":"fixture","auth_type":"key_content","key_content":key,"known_hosts_path":dir.path().join("known_hosts")})).unwrap();
        backend::connections::save(&s,Some(id.clone()),request).unwrap();
    });
    cx.update_window(h, |_, w, cx| {
        p.update(cx, |p, cx| p.retry_connection(w, cx))
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(20), |w, _| {
        w.try_find("ssh-host-ack").is_some()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.click("ssh-host-ack", cx);
        w.click("ssh-trust-once", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(20), |w, _| {
        w.try_find("ssh-auth-submit").is_some()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.click(("ssh-auth-response", 0usize), cx);
        w.input("fixture-key-passphrase", cx);
        w.click("ssh-auth-submit", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(20), |_, cx| {
        p.read(cx).phase() == ConnectionPhase::Connected
    })
    .await;
    cx.update(|cx| {
        let s = backend::test_services(cx);
        s.async_runtime
            .block_on(s.ext.ssh().disconnect(&id))
            .unwrap();
    });
    cx.update_window(h, |_, w, cx| {
        p.update(cx, |p, cx| p.validate_connection(w, cx))
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        p.read(cx).phase() == ConnectionPhase::Disconnected
    })
    .await;
}

#[gpui_kit::test]
async fn leaving_remote_cancels_the_pending_host_challenge_without_reopening_it(
    cx: &mut TestAppContext,
) {
    let h = crate::host::tests::open_with_height(cx, 1000.);
    let (server, _dir) = cx.update(|cx| {
        let services = backend::test_services(cx);
        let server = services
            .async_runtime
            .block_on(server::Server::start(false));
        let dir = tempfile::tempdir().unwrap();
        seed(
            &services,
            server.port,
            &dir.path().join("known_hosts"),
            "离开页面测试",
        );
        (server, dir)
    });
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        w.click("nav-more", cx);
        w.within("popup-menu").click(3usize, cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find(("remote-connection", 0usize))
            .is_some_and(|b| b.disabled() != Some(true))
    })
    .await;
    cx.update_window(h, |_, w, cx| w.click(("remote-connection", 0usize), cx))
        .unwrap();
    cx.wait_for(h, Duration::from_secs(20), |w, _| {
        w.try_find("ssh-host-ack").is_some()
    })
    .await;
    cx.update_window(h, |_, w, cx| w.click("nav-chat", cx))
        .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find("chat-page").is_some()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.click("nav-more", cx);
        w.within("popup-menu").click(3usize, cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find("remote-empty-title")
            .is_some_and(|b| b.label() == Some("已取消连接"))
    })
    .await;
    cx.update_window(h, |_, w, _| {
        assert!(w.try_find("ssh-host-ack").is_none());
        assert!(w.try_find("remote-connection-dialog").is_none());
        assert_eq!(server.channels.load(Ordering::SeqCst), 0);
    })
    .unwrap();
}
