use super::{
    credentials::{auth_key, methods, Credentials},
    fields as f,
};
use crate::ui::form_layout as ui;
use arc_controls::{Button, ButtonVariant};
use deepagent_ssh::*;
use gpui_kit::{base::StyledExt as _, prelude::*, *};
impl Render for Credentials {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let disabled = self.lock.get() || self.probing;
        let method = auth_key(self.auth);
        let method_field = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(div().text_size(px(14.)).font_medium().child("认证方式"))
            .child(
                arc_controls::Select::new("ssh-auth-type", "认证方式")
                    .hide_label(true)
                    .height(arc_gpui::tokens::ControlHeights::MD)
                    .menu_min_width(px(280.))
                    .value(method)
                    .options(
                        methods(self.factor)
                            .into_iter()
                            .map(|(k, v)| arc_controls::SelectOption::new(k, v)),
                    )
                    .disabled(disabled)
                    .on_value_change(cx.listener(|p, v: &SharedString, w, cx| {
                        if let Ok(auth) =
                            serde_json::from_value(serde_json::Value::String(v.to_string()))
                        {
                            p.change_auth(auth, w, cx);
                        }
                    })),
            );
        let mut method_row = div().w_full().flex().items_end().gap(px(12.));
        if let Some(user) = &self.leading {
            method_row = method_row.child(div().flex_1().min_w_0().child(f::field(
                "用户名",
                user,
                disabled,
            )));
        }
        let mut body = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(method_row.child(method_field));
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
                            .variant(ButtonVariant::Secondary)
                            .label("查看默认身份文件")
                            .disabled(disabled || self.probing)
                            .on_click(cx.listener(|p, _, w, cx| p.discover(w, cx))),
                    );
                let options = self
                    .defaults
                    .iter()
                    .filter(|v| v.state == SshDefaultIdentityState::Available)
                    .map(|v| (v.path.clone(), format!("{} · {}", v.name, v.path)))
                    .collect::<Vec<_>>();
                if !options.is_empty() {
                    body = body.child(f::dropdown(
                        "ssh-default-identity",
                        f::value(&self.key, cx),
                        options,
                        disabled,
                        cx,
                        |p, path, w, cx| {
                            p.key.update(cx, |s, cx| s.set_value(path, w, cx));
                            p.password.update(cx, |s, cx| s.set_value("", w, cx));
                            p.certificate.update(cx, |s, cx| s.set_value("", w, cx));
                            p.saved_passphrase = false;
                            p.clear_passphrase = true;
                            cx.notify();
                        },
                    ));
                }
                for identity in self
                    .defaults
                    .iter()
                    .filter(|v| v.state == SshDefaultIdentityState::Unavailable)
                {
                    body = body.child(format!(
                        "{}：{}",
                        identity.name,
                        identity.reason.as_deref().unwrap_or("文件不可用")
                    ));
                }
            }

            SshAuthType::KeyContent => {
                body = body
                    .child(if self.saved_key {
                        "私钥内容（已保存；留空保留）"
                    } else {
                        "私钥内容"
                    })
                    .child(
                        arc_gpui::ui::Textarea::new("ssh-key-content", "", &self.content)
                            .disabled(disabled),
                    );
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
                                                    .variant(ButtonVariant::Ghost)
                                                    .label("上移")
                                                    .disabled(disabled || i == 0)
                                                    .on_click(cx.listener(move |p, _, _, cx| {
                                                        p.factors.swap(i, i - 1);
                                                        cx.notify();
                                                    })),
                                            )
                                            .child(
                                                Button::new(("factor-down", i))
                                                    .variant(ButtonVariant::Ghost)
                                                    .label("下移")
                                                    .disabled(disabled || i + 1 == len)
                                                    .on_click(cx.listener(move |p, _, _, cx| {
                                                        p.factors.swap(i, i + 1);
                                                        cx.notify();
                                                    })),
                                            )
                                            .child(
                                                Button::new(("factor-remove", i))
                                                    .variant(ButtonVariant::Ghost)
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
                        .variant(ButtonVariant::Secondary)
                        .label("添加认证因素")
                        .disabled(disabled || self.factors.len() >= MAX_AUTHENTICATION_FACTORS)
                        .on_click(cx.listener(|p, _, w, cx| p.add_factor(w, cx))),
                );
            }
            SshAuthType::Agent | SshAuthType::OpenSshAgent | SshAuthType::Pageant => {
                body = body
                    .child(f::dropdown(
                        "ssh-agent-provider",
                        match self.auth {
                            SshAuthType::Pageant => "pageant",
                            SshAuthType::OpenSshAgent => "openssh_agent",
                            _ => "agent",
                        }
                        .into(),
                        [
                            ("agent", "自动"),
                            ("openssh_agent", "OpenSSH Agent"),
                            ("pageant", "Pageant"),
                        ]
                        .into_iter()
                        .map(|(k, v)| (k.into(), v.into()))
                        .collect(),
                        disabled,
                        cx,
                        |p, v, w, cx| {
                            if let Ok(auth) = serde_json::from_value(serde_json::Value::String(v)) {
                                p.change_auth(auth, w, cx);
                            }
                        },
                    ))
                    .child(div().child("身份指纹").child(f::dropdown(
                        "ssh-agent-identity",
                        {
                            let fp = f::value(&self.fingerprint, cx);
                            if fp.is_empty() {
                                "automatic".into()
                            } else {
                                fp
                            }
                        },
                        {
                            let mut options = vec![("automatic".into(), "自动选择可用身份".into())];
                            for probe in &self.probes {
                                for key in &probe.identities {
                                    if !options.iter().any(|(fp, _)| fp == &key.fingerprint) {
                                        options.push((
                                            key.fingerprint.clone(),
                                            format!("{} · {}", key.algorithm, key.fingerprint),
                                        ));
                                    }
                                }
                            }
                            let selected = f::value(&self.fingerprint, cx);
                            if !selected.is_empty()
                                && !options.iter().any(|(fp, _)| fp == &selected)
                            {
                                options.push((selected.clone(), selected));
                            }
                            options
                        },
                        disabled,
                        cx,
                        |p, fp, w, cx| {
                            p.fingerprint.update(cx, |s, cx| {
                                s.set_value(
                                    if fp == "automatic" { String::new() } else { fp },
                                    w,
                                    cx,
                                )
                            });
                            cx.notify();
                        },
                    )))
                    .child(
                        Button::new("ssh-agent-probe")
                            .variant(ButtonVariant::Secondary)
                            .label(if self.probing {
                                "检查中…"
                            } else {
                                "刷新 SSH Agent"
                            })
                            .disabled(disabled)
                            .on_click(cx.listener(|p, _, w, cx| p.probe(w, cx))),
                    );
                for probe in &self.probes {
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
                    for key in &probe.identities {
                        body = body.child(format!("{} · {}", key.algorithm, key.fingerprint));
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
                .when(self.show_certificate, |d| {
                    d.child(f::path("用户证书", &self.certificate, disabled, cx))
                });
            if self.factor && self.saved_passphrase {
                body = body.child(
                    Button::new("ssh-clear-passphrase")
                        .variant(ButtonVariant::Ghost)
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
