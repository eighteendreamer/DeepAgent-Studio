use super::*;
impl TrustPanel {
    pub(super) fn reports(&self, cx: &mut Context<Self>) -> Div {
        let mut body = div().flex().flex_col().gap_3();
        let disabled = self.busy || !self.ack;
        if let Some(p) = &self.inspection {
            let expected = p.clone();
            body = body.child(format!(
                "{}:{} · {}\n{}",
                p.host, p.port, p.route, p.known_hosts_path
            ));
            for key in &p.keys {
                body = body.child(format!(
                    "行 {} · {} · {}",
                    key.line_number, key.algorithm, key.fingerprint
                ));
            }
            body = body.child(self.acknowledgement(cx)).child(
                Button::new("ssh-trust-import")
                    .variant(ButtonVariant::Primary)
                    .label("确认导入当前主机")
                    .disabled(disabled || p.keys.is_empty())
                    .on_click(cx.listener(move |p, _, w, cx| {
                        p.run(Action::Import(expected.clone()), w, cx)
                    })),
            );
            body = body.child(
                Button::new("ssh-trust-import-cancel")
                    .variant(ButtonVariant::Secondary)
                    .label("取消")
                    .disabled(self.busy)
                    .on_click(cx.listener(|p, _, _, cx| {
                        p.inspection = None;
                        p.ack = false;
                        cx.notify();
                    })),
            );
        }
        if let Some(p) = &self.file {
            let expected = p.clone();
            body = body.child(format!(
                "{}\n文件 SHA256：{}\n可导入 {} · 跳过 {}。请核对整份报告中的所有主机。",
                p.known_hosts_path, p.source_sha256, p.importable, p.skipped
            ));
            for (i, row) in p
                .rows
                .iter()
                .skip(self.file_page * 100)
                .take(100)
                .enumerate()
            {
                body = body.child(
                    div()
                        .id(("ssh-file-record", i))
                        .test_support()
                        .child(format!(
                            "行 {} · {}:{} · {} · {} · {:?}",
                            row.line_number,
                            row.host.as_deref().unwrap_or("—"),
                            row.port.unwrap_or(22),
                            row.algorithm.as_deref().unwrap_or("—"),
                            row.fingerprint.as_deref().unwrap_or("—"),
                            row.status
                        )),
                );
            }
            if p.rows.len() > 100 {
                let pages = p.rows.len().div_ceil(100);
                let page = self.file_page;
                body = body.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            Button::new("ssh-file-previous")
                                .variant(ButtonVariant::Secondary)
                                .label("上一页")
                                .disabled(page == 0 || self.busy)
                                .on_click(cx.listener(|p, _, _, cx| {
                                    p.file_page = p.file_page.saturating_sub(1);
                                    cx.notify();
                                })),
                        )
                        .child(format!("{} / {}", page + 1, pages))
                        .child(
                            Button::new("ssh-file-next")
                                .variant(ButtonVariant::Secondary)
                                .label("下一页")
                                .disabled(page + 1 >= pages || self.busy)
                                .on_click(cx.listener(|p, _, _, cx| {
                                    p.file_page += 1;
                                    cx.notify();
                                })),
                        ),
                );
            }
            body = body.child(self.acknowledgement(cx)).child(
                Button::new("ssh-trust-import-file")
                    .variant(ButtonVariant::Primary)
                    .label("确认导入文件中的可用记录")
                    .disabled(disabled || p.importable == 0)
                    .on_click(cx.listener(move |p, _, w, cx| {
                        p.run(Action::ImportFile(expected.clone()), w, cx)
                    })),
            );
            body = body.child(
                Button::new("ssh-trust-file-cancel")
                    .variant(ButtonVariant::Secondary)
                    .label("取消")
                    .disabled(self.busy)
                    .on_click(cx.listener(|p, _, _, cx| {
                        p.file = None;
                        p.ack = false;
                        cx.notify();
                    })),
            );
        }
        if self.rotation_view {
            body=body.child("主机密钥轮换会撤销旧信任并关闭相关会话。请先通过独立可信渠道核验新指纹；探测不进行用户认证。");
        }
        if let Some(p) = &self.rotation {
            let expected = p.clone();
            let c = &p.challenge;
            body = body
                .child("轮换会撤销之前的主机密钥。请通过可信渠道核对新指纹。")
                .child(format!(
                    "{}:{} · {} · {}\n新密钥 {} · {}\n有效期至 {}",
                    c.host, c.port, c.role, c.route, c.algorithm, c.fingerprint, c.expires_at_ms
                ));
            for key in &p.previous_keys {
                body = body.child(format!("原密钥 {} · {}", key.algorithm, key.fingerprint));
            }
            body = body.child(self.acknowledgement(cx)).child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new("ssh-trust-confirm-rotation")
                            .variant(ButtonVariant::Primary)
                            .label("确认轮换")
                            .disabled(disabled || c.expires_at_ms <= now())
                            .on_click(cx.listener(move |p, _, w, cx| {
                                p.run(Action::ConfirmRotation(expected.clone()), w, cx)
                            })),
                    )
                    .child(
                        Button::new("ssh-trust-cancel-rotation")
                            .variant(ButtonVariant::Secondary)
                            .label("取消轮换")
                            .disabled(self.busy)
                            .on_click(cx.listener(|p, _, w, cx| {
                                p.back(w, cx);
                            })),
                    ),
            );
        }
        if let Some(audit) = &self.audit {
            body = body.child(format!(
                "审计版本 {} · 最近成功认证：{}",
                audit.revision,
                audit
                    .last_used_at_ms
                    .map(layout::time)
                    .unwrap_or_else(|| "暂无可用记录".into())
            ));
            if let Some(e) = &audit.activity_error {
                body = body.child(e.clone());
            }
            if audit.records.is_empty() {
                body = body.child("暂无主机信任审计记录");
            }
            for (i, row) in audit
                .records
                .iter()
                .rev()
                .skip(self.audit_page * 10)
                .take(10)
                .enumerate()
            {
                let action = match row.action {
                    SshHostTrustAction::TrustVerified => "核验后信任",
                    SshHostTrustAction::Revoke => "撤销",
                    SshHostTrustAction::AcceptNew => "首次连接确认",
                    SshHostTrustAction::KnownHostsImport => "known_hosts 导入",
                    SshHostTrustAction::ExplicitHostKeyRotation => "主机密钥轮换",
                };
                body = body.child(
                    div()
                        .id(("ssh-audit-record", i))
                        .test_support()
                        .child(format!(
                            "版本 {} · {} · {}",
                            row.revision,
                            layout::time(row.at_ms),
                            action
                        )),
                );
                body = body.child(format!(
                    "信任：{}\n撤销：{}",
                    row.trusted_fingerprints.join(", "),
                    row.revoked_fingerprints.join(", ")
                ));
                if let Some(key) = &row.replacement {
                    body = body.child(format!("新密钥 {} · {}", key.algorithm, key.fingerprint));
                }
            }
            if audit.records.len() > 10 {
                let pages = audit.records.len().div_ceil(10);
                let page = self.audit_page;
                body = body.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            Button::new("ssh-audit-previous")
                                .variant(ButtonVariant::Secondary)
                                .label("上一页")
                                .disabled(page == 0 || self.busy)
                                .on_click(cx.listener(|p, _, _, cx| {
                                    p.audit_page = p.audit_page.saturating_sub(1);
                                    cx.notify();
                                })),
                        )
                        .child(format!("{} / {}", page + 1, pages))
                        .child(
                            Button::new("ssh-audit-next")
                                .variant(ButtonVariant::Secondary)
                                .label("下一页")
                                .disabled(page + 1 >= pages || self.busy)
                                .on_click(cx.listener(|p, _, _, cx| {
                                    p.audit_page += 1;
                                    cx.notify();
                                })),
                        ),
                );
            }
        }
        body
    }
}
