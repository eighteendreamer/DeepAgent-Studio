use super::{
    super::controls as ui,
    credentials::{auth_key, methods, Credentials},
    fields as f,
};
use deepagent_ssh::*;
use gpui_kit::{
    base::Disableable,
    component::{
        button::{Button, ButtonVariants},
        input::Textarea,
    },
    prelude::*,
    *,
};
impl Render for Credentials {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let disabled = self.lock.get() || self.probing;
        let method = auth_key(self.auth);
        let mut body = div()
            .flex()
            .flex_col()
            .gap_3()
            .child("认证方式")
            .child(ui::dropdown(
                "ssh-auth-type",
                method,
                methods(self.factor),
                disabled,
                cx,
                |p, v, w, cx| {
                    if let Ok(auth) = serde_json::from_value(serde_json::Value::String(v)) {
                        p.change_auth(auth, w, cx);
                    }
                },
            ));
        match self.auth {
            SshAuthType::Password => {
                body = body.child(f::field(
                    if self.saved_password {
                        "密码（留空保留已保存密码）"
                    } else {
                        "密码"
                    },
                    &self.password,
                    disabled,
                ))
            }
            SshAuthType::KeyFile => {
                body = body
                    .child(f::path("身份文件路径", &self.key, disabled, cx))
                    .child(
                        Button::new("ssh-default-identities")
                            .outline()
                            .label("查看默认身份文件")
                            .disabled(disabled || self.probing)
                            .on_click(cx.listener(|p, _, w, cx| p.discover(w, cx))),
                    );
                for (i, identity) in self.defaults.iter().enumerate() {
                    let path = identity.path.clone();
                    body = body.child(
                        Button::new(("ssh-default-identity", i))
                            .outline()
                            .label(format!(
                                "{} · {:?}{}",
                                identity.name,
                                identity.state,
                                identity
                                    .reason
                                    .as_ref()
                                    .map(|s| format!(" · {s}"))
                                    .unwrap_or_default()
                            ))
                            .disabled(
                                disabled || identity.state != SshDefaultIdentityState::Available,
                            )
                            .on_click(cx.listener(move |p, _, w, cx| {
                                p.key.update(cx, |s, cx| s.set_value(path.clone(), w, cx));
                                p.password.update(cx, |s, cx| s.set_value("", w, cx));
                                p.certificate.update(cx, |s, cx| s.set_value("", w, cx));
                                p.saved_passphrase = false;
                                p.clear_passphrase = true;
                                cx.notify();
                            })),
                    );
                }
            }
            SshAuthType::KeyContent => {
                body = body
                    .child(if self.saved_key {
                        "私钥内容（已保存；留空保留）"
                    } else {
                        "私钥内容"
                    })
                    .child(Textarea::new(&self.content).h(px(120.)).disabled(disabled));
            }
            SshAuthType::Chain => {
                for (i, factor) in self.factors.iter().enumerate() {
                    let len = self.factors.len();
                    body = body.child(
                        ui::card(cx)
                            .p_3()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .child(format!("认证因素 {}", i + 1))
                                    .child(
                                        div()
                                            .flex()
                                            .gap_1()
                                            .child(
                                                Button::new(("factor-up", i))
                                                    .ghost()
                                                    .label("上移")
                                                    .disabled(disabled || i == 0)
                                                    .on_click(cx.listener(move |p, _, _, cx| {
                                                        p.factors.swap(i, i - 1);
                                                        cx.notify();
                                                    })),
                                            )
                                            .child(
                                                Button::new(("factor-down", i))
                                                    .ghost()
                                                    .label("下移")
                                                    .disabled(disabled || i + 1 == len)
                                                    .on_click(cx.listener(move |p, _, _, cx| {
                                                        p.factors.swap(i, i + 1);
                                                        cx.notify();
                                                    })),
                                            )
                                            .child(
                                                Button::new(("factor-remove", i))
                                                    .ghost()
                                                    .label("移除")
                                                    .disabled(disabled)
                                                    .on_click(cx.listener(move |p, _, _, cx| {
                                                        p.factors.remove(i);
                                                        cx.notify();
                                                    })),
                                            ),
                                    ),
                            )
                            .child(factor.clone()),
                    );
                }
                body = body.child(
                    Button::new("factor-add")
                        .outline()
                        .label("添加认证因素")
                        .disabled(disabled || self.factors.len() >= MAX_AUTHENTICATION_FACTORS)
                        .on_click(cx.listener(|p, _, w, cx| p.add_factor(w, cx))),
                );
            }
            SshAuthType::Agent | SshAuthType::OpenSshAgent | SshAuthType::Pageant => {
                body = body
                    .child(f::field(
                        "身份指纹（留空自动选择）",
                        &self.fingerprint,
                        disabled,
                    ))
                    .child(
                        Button::new("ssh-agent-probe")
                            .outline()
                            .label("检查 SSH Agent")
                            .disabled(disabled || self.probing)
                            .on_click(cx.listener(|p, _, w, cx| p.probe(w, cx))),
                    );
                for (i, probe) in self.probes.iter().enumerate() {
                    body = body.child(format!(
                        "{:?} · {:?}{}",
                        probe.provider,
                        probe.state,
                        probe
                            .reason
                            .as_ref()
                            .map(|s| format!(" · {s}"))
                            .unwrap_or_default()
                    ));
                    for (j, key) in probe.identities.iter().enumerate() {
                        let fingerprint = key.fingerprint.clone();
                        body = body.child(
                            Button::new(format!("agent-identity-{i}-{j}"))
                                .outline()
                                .label(format!("{} · {}", key.algorithm, key.fingerprint))
                                .disabled(disabled)
                                .on_click(cx.listener(move |p, _, w, cx| {
                                    p.fingerprint
                                        .update(cx, |s, cx| s.set_value(fingerprint.clone(), w, cx))
                                })),
                        );
                    }
                }
            }
            SshAuthType::AutoPublicKey => {
                body = body
                    .child("连接时通过原认证协商器发现默认公钥身份；此处不会读取私钥或发起连接。")
            }
        }
        if self.private_key() {
            body = body
                .child(f::field(
                    if self.saved_passphrase {
                        "私钥口令（留空保留已保存值）"
                    } else {
                        "私钥口令"
                    },
                    &self.password,
                    disabled,
                ))
                .child(f::path("用户证书", &self.certificate, disabled, cx));
            if self.factor && self.saved_passphrase {
                body = body.child(
                    Button::new("ssh-clear-passphrase")
                        .ghost()
                        .label("清除已保存口令")
                        .disabled(disabled)
                        .on_click(cx.listener(|p, _, w, cx| {
                            p.password.update(cx, |s, cx| s.set_value("", w, cx));
                            p.clear_passphrase = true;
                            p.saved_passphrase = false;
                            cx.notify();
                        })),
                );
            }
        }
        if let Some(error) = &self.error {
            body = body.child(error.clone());
        }
        body
    }
}
