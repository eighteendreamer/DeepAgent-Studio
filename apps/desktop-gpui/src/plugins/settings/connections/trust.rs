//! Explicit management of the original route-bound host trust store.
use arc_controls::{Button, ButtonVariant};
use deepagent_ssh::*;
use gpui_kit::{prelude::*, *};
mod report;
fn now() -> i64 {
    use deepagent_core::clock::{Clock, SystemClock};
    SystemClock.now().as_millis()
}
pub(super) fn open(
    connection: SshConnectionDto,
    parent: WeakEntity<super::view::ConnectionsPage>,
    dialogs: Entity<super::dialogs::Dialogs>,
    w: &mut Window,
    cx: &mut App,
) {
    let panel = cx.new(|cx| {
        let mut p = TrustPanel {
            parent,
            connection,
            dialogs: dialogs.clone(),
            records: Vec::new(),
            inspection: None,
            file: None,
            rotation: None,
            rotation_view: false,
            audit: None,
            receipt: None,
            ack: false,
            busy: false,
            error: None,
            revoking: None,
            audit_page: 0,
            file_page: 0,
        };
        p.run(Action::Load, w, cx);
        p
    });
    let guard = panel.clone();
    let close = panel.downgrade();
    let stack = dialogs.clone();
    let mut spec = super::dialogs::Spec::new("主机信任", 620.);
    spec.dim = true;
    spec.busy = std::rc::Rc::new(move |cx| guard.read(cx).busy);
    spec.close = Some(std::rc::Rc::new(move |w, cx| {
        let _ = close.update(cx, |p, cx| p.cancel_rotation(w, cx));
    }));
    spec.footer = Some(std::rc::Rc::new(move |_| {
        let stack = stack.clone();
        div()
            .flex()
            .justify_end()
            .child(
                Button::new("ssh-trust-close")
                    .variant(ButtonVariant::Secondary)
                    .label("关闭")
                    .on_click(move |_, w, cx| stack.update(cx, |d, cx| d.close(w, cx))),
            )
            .into_any_element()
    }));
    dialogs.update(cx, |p, cx| p.push(panel, spec, w, cx));
}
pub(super) struct TrustPanel {
    parent: WeakEntity<super::view::ConnectionsPage>,
    dialogs: Entity<super::dialogs::Dialogs>,
    revoking: Option<String>,
    audit_page: usize,
    file_page: usize,
    connection: SshConnectionDto,
    records: Vec<SshHostKeyRecord>,
    inspection: Option<SshHostTrustInspection>,
    file: Option<SshKnownHostsImportPreview>,
    rotation: Option<SshHostKeyRotationPreview>,
    rotation_view: bool,
    audit: Option<SshHostTrustAudit>,
    receipt: Option<String>,
    ack: bool,
    busy: bool,
    error: Option<String>,
}
enum Action {
    Load,
    Inspect,
    PreviewFile,
    Import(SshHostTrustInspection),
    ImportFile(SshKnownHostsImportPreview),
    Revoke(String),
    Audit,
    Rotate,
    ConfirmRotation(SshHostKeyRotationPreview),
}
enum Report {
    Records(Vec<SshHostKeyRecord>),
    Inspection(SshHostTrustInspection),
    File(SshKnownHostsImportPreview),
    Imported(SshKnownHostsImportResult),
    Revoked,
    Audit(SshHostTrustAudit),
    Rotation(SshHostKeyRotationPreview),
    Rotated(SshHostKeyRotationResult),
}
impl TrustPanel {
    fn run(&mut self, action: Action, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy
            || (matches!(
                &action,
                Action::Import(_) | Action::ImportFile(_) | Action::ConfirmRotation(_)
            ) && !self.ack)
        {
            return;
        }
        self.busy = true;
        if matches!(&action,Action::ConfirmRotation(p) if p.challenge.expires_at_ms<=now()) {
            self.busy = false;
            self.error = Some("轮换确认已过期，请重新探测".into());
            cx.notify();
            return;
        }
        let mutating = matches!(
            &action,
            Action::Import(_)
                | Action::ImportFile(_)
                | Action::Revoke(_)
                | Action::ConfirmRotation(_)
        );
        self.error = None;
        let previous_rotation = if matches!(&action, Action::Rotate) {
            self.rotation.take()
        } else {
            None
        };
        if matches!(&action, Action::ConfirmRotation(_)) {
            self.rotation = None;
        }
        let id = self.connection.id.clone();
        crate::backend::run(
            w,
            cx,
            move |s| {
                s.async_runtime
                    .block_on(async {
                        let ssh = s.ext.ssh();
                        let report = match action {
                            Action::Load => Report::Records(ssh.list_host_keys(&id).await?),
                            Action::Inspect => {
                                Report::Inspection(ssh.inspect_connection_host_trust(&id).await?)
                            }
                            Action::PreviewFile => {
                                Report::File(ssh.preview_known_hosts_import(&id).await?)
                            }
                            Action::Import(expected) => {
                                Report::Records(ssh.import_host_trust(&id, expected).await?)
                            }
                            Action::ImportFile(expected) => {
                                Report::Imported(ssh.import_known_hosts(&id, expected).await?)
                            }
                            Action::Revoke(fp) => {
                                ssh.revoke_host_key(&id, &fp).await?;
                                Report::Revoked
                            }
                            Action::Audit => Report::Audit(ssh.host_trust_audit(&id).await?),
                            Action::Rotate => {
                                if let Some(previous) = previous_rotation {
                                    ssh.cancel_connection_attempt(
                                        &id,
                                        &previous.challenge.attempt_id,
                                        &previous.challenge.challenge_id,
                                    )
                                    .await?;
                                }
                                Report::Rotation(ssh.begin_host_key_rotation(&id).await?)
                            }
                            Action::ConfirmRotation(p) => Report::Rotated(
                                ssh.confirm_host_key_rotation(
                                    &id,
                                    &p.challenge.attempt_id,
                                    &p.challenge.challenge_id,
                                )
                                .await?,
                            ),
                        };
                        Ok(report)
                    })
                    .map_err(|e: SshError| e.to_string())
            },
            move |p, r, w, cx| {
                p.busy = false;
                p.ack = false;
                if mutating && r.is_ok() {
                    crate::feedback::success("主机信任更改已提交", w, cx);
                    let _ = p.parent.update(cx, |p, cx| p.load(w, cx));
                }
                match r {
                    Err(e) => {
                        crate::feedback::error(e.clone(), w, cx);
                        p.error = Some(e);
                        p.file = None;
                    }
                    Ok(Report::Records(records)) => {
                        p.records = records;
                        p.inspection = None;
                        p.file = None;
                    }
                    Ok(Report::Inspection(v)) => {
                        p.inspection = Some(v);
                        p.file = None;
                        p.audit = None;
                    }
                    Ok(Report::File(v)) => {
                        p.file = Some(v);
                        p.file_page = 0;
                        p.inspection = None;
                        p.audit = None;
                    }
                    Ok(Report::Imported(v)) => {
                        p.receipt = Some(format!(
                            "已提交：导入 {}，跳过 {}。清理失败连接：{}",
                            v.imported,
                            v.skipped,
                            v.disconnect_failed_ids.join(", ")
                        ));
                        p.file = None;
                        p.run(Action::Load, w, cx);
                    }
                    Ok(Report::Revoked) => {
                        p.revoking = None;
                        p.receipt = Some("撤销已提交，相关连接将失效".into());
                        p.run(Action::Load, w, cx);
                    }
                    Ok(Report::Audit(v)) => {
                        p.audit = Some(v);
                        p.audit_page = 0;
                        p.dialogs.update(cx, |d, cx| d.title("主机信任审计", cx));
                    }
                    Ok(Report::Rotation(v)) => {
                        let delay = (v.challenge.expires_at_ms - now()).max(0) as u64;
                        cx.spawn_in(w, async move |p, cx| {
                            cx.background_executor()
                                .timer(std::time::Duration::from_millis(delay))
                                .await;
                            let _ = p.update(cx, |_, cx| cx.notify());
                        })
                        .detach();
                        p.rotation = Some(v);
                        p.dialogs.update(cx, |d, cx| d.title("主机密钥轮换", cx));
                        p.inspection = None;
                        p.file = None;
                        p.audit = None;
                    }
                    Ok(Report::Rotated(v)) => {
                        p.receipt = Some(format!(
                            "轮换已提交，版本 {}。清理失败连接：{}",
                            v.audit.revision,
                            v.disconnect_failed_ids.join(", ")
                        ));
                        p.rotation = None;
                    }
                }
            },
        );
        cx.notify();
    }
    fn cancel_rotation(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(p) = self.rotation.take() {
            let id = self.connection.id.clone();
            crate::backend::run(
                w,
                cx,
                move |s| {
                    s.async_runtime
                        .block_on(s.ext.ssh().cancel_connection_attempt(
                            &id,
                            &p.challenge.attempt_id,
                            &p.challenge.challenge_id,
                        ))
                        .map_err(|e| e.to_string())
                },
                |_, r, w, cx| {
                    if let Err(e) = r {
                        crate::feedback::error(e, w, cx);
                    }
                },
            );
        }
    }
}
mod layout;
