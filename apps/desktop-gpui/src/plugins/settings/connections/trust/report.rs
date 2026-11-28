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
            body = body.child(
                Button::new("ssh-trust-import")
                    .primary()
                    .label("确认导入当前主机")
                    .disabled(disabled || p.keys.is_empty())
                    .on_click(cx.listener(move |p, _, w, cx| {
                        p.run(Action::Import(expected.clone()), w, cx)
                    })),
            );
        }
        if let Some(p) = &self.file {
            let expected = p.clone();
            body = body.child(format!(
                "{}\n文件 SHA256：{}\n可导入 {} · 跳过 {}。请核对整份报告中的所有主机。",
                p.known_hosts_path, p.source_sha256, p.importable, p.skipped
            ));
            for row in &p.rows {
                body = body.child(format!(
                    "行 {} · {}:{} · {} · {} · {:?}",
                    row.line_number,
                    row.host.as_deref().unwrap_or("—"),
                    row.port.unwrap_or(22),
                    row.algorithm.as_deref().unwrap_or("—"),
                    row.fingerprint.as_deref().unwrap_or("—"),
                    row.status
                ));
            }
            body = body.child(
                Button::new("ssh-trust-import-file")
                    .primary()
                    .label("确认导入文件中的可用记录")
                    .disabled(disabled || p.importable == 0)
                    .on_click(cx.listener(move |p, _, w, cx| {
                        p.run(Action::ImportFile(expected.clone()), w, cx)
                    })),
            );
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
            body = body.child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new("ssh-trust-confirm-rotation")
                            .primary()
                            .label("确认轮换")
                            .disabled(disabled || c.expires_at_ms <= now())
                            .on_click(cx.listener(move |p, _, w, cx| {
                                p.run(Action::ConfirmRotation(expected.clone()), w, cx)
                            })),
                    )
                    .child(
                        Button::new("ssh-trust-cancel-rotation")
                            .outline()
                            .label("取消轮换")
                            .disabled(self.busy)
                            .on_click(cx.listener(|p, _, w, cx| {
                                p.cancel_rotation(w, cx);
                                cx.notify();
                            })),
                    ),
            );
        }
        if let Some(audit) = &self.audit {
            body = body.child(format!(
                "审计版本 {} · 上次使用 {:?}",
                audit.revision, audit.last_used_at_ms
            ));
            if let Some(e) = &audit.activity_error {
                body = body.child(e.clone());
            }
            for row in &audit.records {
                body = body.child(format!(
                    "版本 {} · {} · {:?}\n信任：{}\n撤销：{}",
                    row.revision,
                    row.at_ms,
                    row.action,
                    row.trusted_fingerprints.join(", "),
                    row.revoked_fingerprints.join(", ")
                ));
            }
        }
        body
    }
}
fn now() -> i64 {
    use deepagent_core::clock::{Clock, SystemClock};
    SystemClock.now().as_millis()
}
