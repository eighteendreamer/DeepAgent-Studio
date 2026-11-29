use super::{now, Step};
use crate::features::ssh_connections::{connection_tests, ConnectionPhase};
use deepagent_ssh::{SshConnectionAttempt, SshHostKeyDecision};
use gpui_kit::{
    test::{TestAppContextExt, TestWindowExt},
    AppContext, TestAppContext,
};
use std::time::Duration;

#[gpui_kit::test]
async fn expired_and_invalid_challenges_cannot_continue_or_change_the_selected_flow(
    cx: &mut TestAppContext,
) {
    let (h, p, _server, _dir) = connection_tests::open(cx, false).await;
    cx.update_window(h, |_, w, cx| {
        let flow = p.read(cx).flow.clone().unwrap();
        flow.update(cx, |f, cx| {
            let step = f.step.as_ref().unwrap();
            assert!(step.validate("other-connection", None).is_err());
            assert!(step.validate(&f.id, Some("other-attempt")).is_err());
            let Step::Host(original) = step else {
                panic!("host challenge")
            };
            let mut invalid = original.clone();
            invalid.role = "unknown";
            assert!(Step::Host(invalid).validate(&f.id, None).is_err());
            if let Some(Step::Host(c)) = &mut f.step {
                c.expires_at_ms = now() - 1;
            }
            f.ack = true;
            f.respond(Some(SshHostKeyDecision::Save), w, cx);
        });
        assert_eq!(p.read(cx).phase(), ConnectionPhase::Failed);
        assert!(p.read(cx).live.is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn cancelled_flow_late_success_never_overwrites_a_replacement_or_opens_a_workspace(
    cx: &mut TestAppContext,
) {
    let (h, p, _server, _dir) = connection_tests::open(cx, false).await;
    let old = cx.update(|cx| p.read(cx).flow.clone().unwrap());
    cx.update_window(h, |_, w, cx| {
        p.update(cx, |p, cx| p.cancel_connection(w, cx));
        p.update(cx, |p, cx| p.retry_connection(w, cx));
        old.update(cx, |f, cx| {
            f.accept(Ok(SshConnectionAttempt::Connected), w, cx)
        });
        assert!(p.read(cx).live.is_none());
        assert_ne!(p.read(cx).phase(), ConnectionPhase::Connected);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(20), |w, _| {
        w.try_find("ssh-host-ack").is_some()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        let new = p.read(cx).flow.clone().unwrap();
        assert_ne!(old.entity_id(), new.entity_id());
        old.update(cx, |f, cx| f.accept(Err("late old error".into()), w, cx));
        assert_eq!(p.read(cx).phase(), ConnectionPhase::HostVerification);
        assert!(w.find("ssh-host-ack").visible());
    })
    .unwrap();
}
