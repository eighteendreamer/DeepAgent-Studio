use super::{credentials::Credentials, fields as f};
use crate::ui::form_layout as ui;
use arc_controls::{Button, ButtonVariant};
use arc_gpui::ui::Switch;
use deepagent_ssh::*;
use gpui_kit::{
    component::input::{InputEvent, InputState},
    prelude::*,
    *,
};
use std::{cell::Cell, rc::Rc};
pub(super) struct Routing {
    pub mode: String,
    host: Entity<InputState>,
    port: Entity<InputState>,
    user: Entity<InputState>,
    password: Entity<InputState>,
    saved_password: bool,
    clear_password: bool,
    pub jump_enabled: bool,
    pub jump_host: Entity<InputState>,
    pub jump_port: Entity<InputState>,
    pub jump_user: Entity<InputState>,
    pub jump_auth: Entity<Credentials>,
    pub jump_known: Entity<InputState>,
    pub jump_policy: SshHostKeyPolicy,
    lock: Rc<Cell<bool>>,
}
impl Routing {
    pub fn new(
        dto: Option<&SshConnectionDto>,
        lock: Rc<Cell<bool>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let proxy = dto.and_then(|d| d.proxy.as_ref());
        let jump = dto.and_then(|d| d.jump.as_ref());
        let jump_auth = cx.new(|cx| {
            let mut c = Credentials::new(
                jump.map(|j| j.auth_type).unwrap_or(SshAuthType::Password),
                lock.clone(),
                w,
                cx,
            );
            if let Some(j) = jump {
                c.saved_password = j.has_password;
                c.saved_passphrase = j.has_password;
                c.restore(
                    j.key_path.as_deref(),
                    j.certificate_path.as_deref(),
                    j.agent_fingerprint.as_deref(),
                    j.has_key_content,
                    w,
                    cx,
                );
                c.factors = Credentials::factors(&j.authentication_factors, lock.clone(), w, cx);
            }
            c
        });
        let page = Self {
            mode: proxy
                .map(|p| match p.mode {
                    SshProxyType::HttpConnect => "http_connect",
                    SshProxyType::Socks5 => "socks5",
                })
                .unwrap_or("direct")
                .into(),
            host: f::input(proxy.map(|p| p.host.as_str()).unwrap_or(""), false, w, cx),
            port: f::input(
                proxy.map(|p| p.port).unwrap_or(8080).to_string(),
                false,
                w,
                cx,
            ),
            user: f::input(
                proxy.and_then(|p| p.username.as_deref()).unwrap_or(""),
                false,
                w,
                cx,
            ),
            password: f::input("", true, w, cx),
            saved_password: proxy.is_some_and(|p| p.has_password),
            clear_password: false,
            jump_enabled: jump.is_some(),
            jump_host: f::input(jump.map(|j| j.host.as_str()).unwrap_or(""), false, w, cx),
            jump_port: f::input(jump.map(|j| j.port).unwrap_or(22).to_string(), false, w, cx),
            jump_user: f::input(
                jump.map(|j| j.username.as_str()).unwrap_or(""),
                false,
                w,
                cx,
            ),
            jump_auth,
            jump_known: f::input(
                jump.and_then(|j| j.known_hosts_path.as_deref())
                    .unwrap_or(""),
                false,
                w,
                cx,
            ),
            jump_policy: jump.map(|j| j.host_key_policy).unwrap_or_default(),
            lock,
        };
        for input in [&page.host, &page.port, &page.user] {
            cx.subscribe_in(input, w, |p, _, event, w, cx| {
                if matches!(event, InputEvent::Change) {
                    p.password.update(cx, |s, cx| s.set_value("", w, cx));
                    p.saved_password = false;
                    p.clear_password = false;
                    cx.notify();
                }
            })
            .detach();
        }
        for input in [&page.jump_host, &page.jump_port, &page.jump_user] {
            cx.subscribe_in(input, w, |p, _, event, w, cx| {
                if matches!(event, InputEvent::Change) {
                    p.jump_auth
                        .update(cx, |p, cx| p.clear_endpoint_secrets(w, cx));
                    cx.notify();
                }
            })
            .detach();
        }
        cx.subscribe(&page.password, |p, _, event, cx| {
            if matches!(event, InputEvent::Change) {
                p.clear_password = false;
                cx.notify();
            }
        })
        .detach();
        page
    }
    pub fn proxy_request(&self, cx: &App) -> crate::backend::Result<SshProxyRequest> {
        if self.mode == "direct" {
            return Ok(SshProxyRequest::Direct);
        }
        let settings = SshProxySettingsRequest {
            host: f::value(&self.host, cx).trim().into(),
            port: f::number(&self.port, "代理端口", cx)?,
            username: f::optional(&self.user, cx),
            password: if self.clear_password {
                Some(String::new())
            } else {
                f::optional(&self.password, cx)
            },
        };
        Ok(if self.mode == "socks5" {
            SshProxyRequest::Socks5(settings)
        } else {
            SshProxyRequest::HttpConnect(settings)
        })
    }
    pub fn jump_request(&self, cx: &App) -> crate::backend::Result<SshJumpRequest> {
        if !self.jump_enabled {
            return Ok(SshJumpRequest::Direct);
        }
        let auth = self.jump_auth.read(cx);
        let factor = auth.factor_request(cx);
        Ok(SshJumpRequest::Ssh(Box::new(SshJumpSettingsRequest {
            host: f::value(&self.jump_host, cx).trim().into(),
            port: f::number(&self.jump_port, "跳板端口", cx)?,
            username: f::value(&self.jump_user, cx).trim().into(),
            auth_type: auth.auth,
            agent_fingerprint: Some(f::value(&auth.fingerprint, cx)),
            key_path: factor.key_path,
            key_content: factor.key_content,
            certificate_path: factor.certificate_path,
            password: if auth.clear_passphrase {
                Some(String::new())
            } else {
                f::optional(&auth.password, cx)
            },
            authentication_factors: auth.factor_requests(cx),
            known_hosts_path: Some(f::value(&self.jump_known, cx)),
            host_key_policy: Some(self.jump_policy),
        })))
    }
}
impl Render for Routing {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let disabled = self.lock.get();
        let mut body = div()
            .w_full()
            .flex()
            .flex_col()
            .gap_3()
            .child("连接路由")
            .child(f::dropdown(
                "ssh-proxy-mode",
                self.mode.clone(),
                [
                    ("direct", "直连"),
                    ("http_connect", "HTTP CONNECT"),
                    ("socks5", "SOCKS5"),
                ]
                .into_iter()
                .map(|(k, v)| (k.into(), v.into()))
                .collect(),
                disabled,
                cx,
                |p, v, w, cx| {
                    p.mode = v;
                    p.port.update(cx, |s, cx| {
                        s.set_value(if p.mode == "socks5" { "1080" } else { "8080" }, w, cx)
                    });
                    p.password.update(cx, |s, cx| s.set_value("", w, cx));
                    p.saved_password = false;
                    cx.notify();
                },
            ));
        if self.mode != "direct" {
            body = body
                .child(f::field("代理主机", &self.host, disabled))
                .child(f::field("代理端口", &self.port, disabled))
                .child(f::field("代理用户名", &self.user, disabled))
                .child(f::field(
                    if self.saved_password {
                        "代理密码（留空保留）"
                    } else {
                        "代理密码"
                    },
                    &self.password,
                    disabled,
                ))
                .child(
                    Button::new("proxy-clear-password")
                        .variant(ButtonVariant::Ghost)
                        .label("清除已保存代理密码")
                        .disabled(disabled || !self.saved_password)
                        .on_click(cx.listener(|p, _, w, cx| {
                            p.password.update(cx, |s, cx| s.set_value("", w, cx));
                            p.clear_password = true;
                            p.saved_password = false;
                            cx.notify();
                        })),
                );
        }
        body = body.child(ui::row(
            "SSH 跳板",
            "最多一个跳板；认证和主机信任分别验证",
            Switch::new("ssh-jump-enabled")
                .checked(self.jump_enabled)
                .disabled(disabled)
                .on_checked_change(cx.listener(|p, on: &bool, _, cx| {
                    p.jump_enabled = *on;
                    cx.notify();
                })),
            cx,
        ));
        if self.jump_enabled {
            body = body
                .child(f::field("跳板主机", &self.jump_host, disabled))
                .child(f::field("跳板端口", &self.jump_port, disabled))
                .child(f::field("跳板用户名", &self.jump_user, disabled))
                .child(self.jump_auth.clone())
                .child(f::path("跳板 known_hosts", &self.jump_known, disabled, cx))
                .child(policy(
                    "jump-host-policy",
                    self.jump_policy,
                    disabled,
                    cx,
                    |p, v, _, cx| {
                        p.jump_policy = v;
                        cx.notify();
                    },
                ));
        }
        body
    }
}
pub(super) fn policy<V: 'static>(
    id: &'static str,
    value: SshHostKeyPolicy,
    disabled: bool,
    cx: &mut Context<V>,
    change: impl Fn(&mut V, SshHostKeyPolicy, &mut Window, &mut Context<V>) + 'static,
) -> impl IntoElement {
    f::dropdown(
        id,
        if value == SshHostKeyPolicy::Strict {
            "strict"
        } else {
            "accept_new"
        }
        .into(),
        vec![
            ("strict".into(), "Strict · 严格校验（默认）".into()),
            (
                "accept_new".into(),
                "AcceptNew · 首次自动信任（TOFU）".into(),
            ),
        ],
        disabled,
        cx,
        move |p, v, w, cx| {
            change(
                p,
                if v == "strict" {
                    SshHostKeyPolicy::Strict
                } else {
                    SshHostKeyPolicy::AcceptNew
                },
                w,
                cx,
            )
        },
    )
}
#[cfg(test)]
mod tests {
    use super::Routing;
    use gpui_kit::ParentElement;
    use gpui_kit::{component::WindowExt, test::TestWindowExt, AppContext, TestAppContext};
    #[gpui_kit::test]
    fn changing_a_proxy_endpoint_does_not_reuse_a_typed_password(cx: &mut TestAppContext) {
        let h = crate::host::tests::open_with_height(cx, 1200.);
        let owner = cx
            .update_window(h, |_, w, cx| {
                let owner = cx.new(|cx| {
                    let mut p =
                        Routing::new(None, std::rc::Rc::new(std::cell::Cell::new(false)), w, cx);
                    p.mode = "http_connect".into();
                    p.password
                        .update(cx, |s, cx| s.set_value("fixture-proxy-secret", w, cx));
                    p.saved_password = true;
                    p
                });
                let child = owner.clone();
                w.open_dialog(cx, move |d, _, cx| {
                    crate::theme::dialog(d, cx)
                        .title("离线路由")
                        .child(child.clone())
                });
                owner
            })
            .unwrap();
        cx.update_window(h, |_, w, cx| {
            w.render_frame(cx);
            w.click("ssh-field-代理主机", cx);
            w.input("fixture.invalid", cx);
            w.render_frame(cx);
        })
        .unwrap();
        cx.update_window(h, |_, w, cx| {
            let p = owner.read(cx);
            assert!(p.password.read(cx).value().is_empty());
            assert!(!p.saved_password);
            owner.update(cx, |p, _| p.clear_password = true);
            w.click("ssh-field-代理密码", cx);
            w.input("fixture-new-proxy-secret", cx);
            w.render_frame(cx);
        })
        .unwrap();
        cx.update_window(h, |_, w, cx| {
            assert!(!owner.read(cx).clear_password);
            w.close_dialog(cx);
        })
        .unwrap();
    }
}
