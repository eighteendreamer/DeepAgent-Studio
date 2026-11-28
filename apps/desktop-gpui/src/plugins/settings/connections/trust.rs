//! Explicit management of the original route-bound host trust store.
use deepagent_ssh::*;
use gpui_kit::{
    base::Disableable,
    component::{
        button::{Button, ButtonVariants},
        switch::Switch,
        WindowExt,
    },
    prelude::*,
    *,
};
mod report;
pub(super) fn open(connection: SshConnectionDto, w: &mut Window, cx: &mut App) {
    let panel = cx.new(|cx| {
        let mut p = TrustPanel {
            connection,
            records: Vec::new(),
            inspection: None,
            file: None,
            rotation: None,
            audit: None,
            receipt: None,
            ack: false,
            busy: false,
            error: None,
        };
        p.run(Action::Load, w, cx);
        p
    });
    w.open_dialog(cx, move |dialog, _, cx| {
        let panel_close = panel.downgrade();
        crate::theme::dialog(dialog, cx)
            .title("主机信任管理")
            .width(px(640.))
            .overlay_closable(false)
            .keyboard(!panel.read(cx).busy)
            .close_button(!panel.read(cx).busy)
            .on_close(move |_, w, cx| {
                let _ = panel_close.update(cx, |p, cx| p.cancel_rotation(w, cx));
            })
            .child(panel.clone())
    });
}
pub(super) struct TrustPanel {
    connection: SshConnectionDto,
    records: Vec<SshHostKeyRecord>,
    inspection: Option<SshHostTrustInspection>,
    file: Option<SshKnownHostsImportPreview>,
    rotation: Option<SshHostKeyRotationPreview>,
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
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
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
            |p, r, w, cx| {
                p.busy = false;
                p.ack = false;
                match r {
                    Err(e) => {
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
                        p.receipt = Some("撤销已提交，相关连接将失效".into());
                        p.run(Action::Load, w, cx);
                    }
                    Ok(Report::Audit(v)) => p.audit = Some(v),
                    Ok(Report::Rotation(v)) => {
                        p.rotation = Some(v);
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
                        p.run(Action::Load, w, cx);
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
impl Render for TrustPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = div()
            .id("ssh-trust-content")
            .test_support()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .gap_3()
            .child(format!(
                "{}:{} · {}",
                self.connection.host,
                self.connection.port,
                if self.connection.jump.is_some() {
                    "SSH 跳板"
                } else if self.connection.proxy.is_some() {
                    "代理"
                } else {
                    "直连"
                }
            ));
        if let Some(e) = &self.error {
            body = body.child(e.clone());
        }
        if let Some(r) = &self.receipt {
            body = body.child(r.clone());
        }
        for (i, r) in self.records.iter().enumerate() {
            let fp = r.fingerprint.clone();
            body = body.child(
                crate::plugins::settings::controls::card(cx)
                    .p_3()
                    .gap_2()
                    .child(format!(
                        "{} · {}\n{}\n{} · 信任于 {} · 上次使用 {:?}",
                        r.algorithm,
                        if r.revoked { "已撤销" } else { "已信任" },
                        r.fingerprint,
                        r.source,
                        r.trusted_at_ms,
                        r.last_used_at_ms
                    ))
                    .child(
                        Button::new(("ssh-revoke", i))
                            .outline()
                            .label("撤销信任")
                            .disabled(self.busy || r.revoked)
                            .on_click(cx.listener(move |_, _, w, cx| {
                                let parent = cx.entity().downgrade();
                                let fp = fp.clone();
                                w.open_dialog(cx, move |dialog, _, cx| {
                                    let parent = parent.clone();
                                    let fp = fp.clone();
                                    crate::theme::dialog(dialog, cx)
                                        .title("撤销主机信任")
                                        .child(format!("撤销 {fp} 将使相关活动连接失效。"))
                                        .footer(
                                            crate::plugins::settings::controls::confirmation_footer(
                                            ),
                                        )
                                        .on_ok(move |_, w, cx| {
                                            let _ = parent.update(cx, |p, cx| {
                                                p.run(Action::Revoke(fp.clone()), w, cx)
                                            });
                                            true
                                        })
                                });
                            })),
                    ),
            );
        }
        if self.records.is_empty() {
            body = body.child("尚无应用信任记录");
        }
        body = body.child(self.reports(cx));
        let reviewing = self.rotation.is_some();
        body = body.child(
            Switch::new("ssh-trust-management-ack")
                .label("我已核对目标、路由及指纹，并确认执行所选操作")
                .checked(self.ack)
                .disabled(self.busy)
                .on_click(cx.listener(|p, on, _, cx| {
                    p.ack = *on;
                    cx.notify();
                })),
        );
        body.child(
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .child(
                    Button::new("ssh-trust-inspect")
                        .outline()
                        .label("预览当前主机信任来源")
                        .disabled(self.busy || reviewing)
                        .on_click(cx.listener(|p, _, w, cx| p.run(Action::Inspect, w, cx))),
                )
                .child(
                    Button::new("ssh-trust-file-preview")
                        .outline()
                        .label("预览 known_hosts 文件导入")
                        .disabled(self.busy || reviewing)
                        .on_click(cx.listener(|p, _, w, cx| p.run(Action::PreviewFile, w, cx))),
                )
                .child(
                    Button::new("ssh-trust-audit")
                        .outline()
                        .label("审计记录")
                        .disabled(self.busy || reviewing)
                        .on_click(cx.listener(|p, _, w, cx| p.run(Action::Audit, w, cx))),
                )
                .child(
                    Button::new("ssh-trust-rotation")
                        .outline()
                        .label("预览主机密钥轮换")
                        .tooltip("仅探测服务器主机密钥，不进行用户认证")
                        .disabled(self.busy || reviewing)
                        .on_click(cx.listener(|p, _, w, cx| p.run(Action::Rotate, w, cx))),
                )
                .child(
                    Button::new("ssh-trust-reload")
                        .ghost()
                        .label("刷新")
                        .disabled(self.busy || reviewing)
                        .on_click(cx.listener(|p, _, w, cx| p.run(Action::Load, w, cx))),
                ),
        )
    }
}
