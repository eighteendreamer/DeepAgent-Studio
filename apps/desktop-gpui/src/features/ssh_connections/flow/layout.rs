use super::*;
use arc_controls::{Button, ButtonVariant};
use arc_gpui::ui::{Checkbox, CheckboxState};
use gpui_kit::{base::StyledExt as _, component::ActiveTheme, prelude::*};

fn time(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms)
        .map(|t| {
            t.to_zoned(jiff::tz::TimeZone::system())
                .strftime("%Y/%m/%d %H:%M:%S")
                .to_string()
        })
        .unwrap_or_else(|_| "时间不可用".into())
}
impl Render for Flow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = div()
            .id("ssh-connection-challenge")
            .test_support()
            .flex()
            .flex_col()
            .gap(px(16.));
        let Some(step) = &self.step else {
            return body;
        };
        let disabled = self.busy || self.closed || step.expires() <= now();
        if self.busy {
            body = body.child(div().text_sm().child("正在提交，请稍候…"));
        }
        match step {
            Step::Host(c) => {
                let route = match c.route {
                    "direct" => "直连",
                    "jump" => "SSH 跳板",
                    "http_connect" => "HTTP CONNECT 代理",
                    "socks5" => "SOCKS5 代理",
                    _ => "未知路由",
                };
                let role = if c.role == "jump" {
                    "跳板主机"
                } else {
                    "目标主机"
                };
                body = body
                    .when_some(c.proxy.as_ref(), |d, p| {
                        d.child(format!("代理：{}:{}", p.host, p.port))
                    })
                    .when_some(c.jump.as_ref(), |d, j| {
                        d.child(format!("跳板：{}@{}:{}", j.username, j.host, j.port))
                    })
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(cx.theme().muted_foreground)
                            .child(format!("{route} · {role}")),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_medium()
                            .child(format!("{}@{}:{}", c.username, c.host, c.port)),
                    )
                    .child(
                        div()
                            .w_full()
                            .p(px(12.))
                            .rounded(px(12.))
                            .border_1()
                            .border_color(cx.theme().border)
                            .flex()
                            .flex_col()
                            .gap_2()
                            .text_size(px(12.))
                            .child(c.algorithm.clone())
                            .child(
                                div()
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .child(c.fingerprint.clone()),
                            )
                            .child(format!("本次挑战有效期至 {}", time(c.expires_at_ms))),
                    )
                    .child(
                        Checkbox::new("ssh-host-ack")
                            .label("我已通过独立可信渠道核验此目标的主机指纹。")
                            .checked(self.ack)
                            .disabled(disabled)
                            .on_checked_change(cx.listener(|p, on: &CheckboxState, _, cx| {
                                p.ack = *on == CheckboxState::Checked;
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .justify_end()
                            .gap_2()
                            .child(
                                Button::new("ssh-flow-close")
                                    .variant(ButtonVariant::Secondary)
                                    .label("拒绝并取消")
                                    .disabled(self.busy)
                                    .on_click(cx.listener(|p, _, w, cx| p.cancel(w, cx))),
                            )
                            .child(
                                Button::new("ssh-trust-once")
                                    .variant(ButtonVariant::Secondary)
                                    .label("仅本次连接")
                                    .disabled(disabled || !self.ack)
                                    .on_click(cx.listener(|p, _, w, cx| {
                                        p.respond(Some(SshHostKeyDecision::Once), w, cx)
                                    })),
                            )
                            .when(c.can_save, |d| {
                                d.child(
                                    Button::new("ssh-trust-save")
                                        .label("保存并连接")
                                        .disabled(disabled || !self.ack)
                                        .on_click(cx.listener(|p, _, w, cx| {
                                            p.respond(Some(SshHostKeyDecision::Save), w, cx)
                                        })),
                                )
                            }),
                    );
            }
            Step::Authentication(c) => {
                body = body
                    .child(format!(
                        "{}@{}:{} · {}",
                        c.username,
                        c.host,
                        c.port,
                        if c.role == SshConnectionRole::Jump {
                            "跳板主机"
                        } else {
                            "目标主机"
                        }
                    ))
                    .when(!c.name.is_empty(), |d| d.child(c.name.clone()))
                    .when(!c.instructions.is_empty(), |d| {
                        d.child(c.instructions.clone())
                    });
                for (i, prompt) in c.prompts.iter().enumerate() {
                    if let Some(field) = self.responses.get(i) {
                        let focus = field.clone();
                        body = body.child(
                            div()
                                .id(("ssh-auth-response", i))
                                .test_support()
                                .on_mouse_down(MouseButton::Left, move |_, w, cx| {
                                    if !disabled {
                                        focus.read(cx).focus_handle(cx).focus(w, cx);
                                    }
                                })
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(if c.kind == SshAuthenticationKind::PrivateKey {
                                    "私钥口令".to_string()
                                } else {
                                    prompt.prompt.clone()
                                })
                                .child(
                                    arc_gpui::ui::Input::new(("ssh-auth-input", i), "", field)
                                        .disabled(disabled),
                                ),
                        );
                    }
                }
                body = body.child(
                    div()
                        .flex()
                        .justify_end()
                        .gap_2()
                        .child(
                            Button::new("ssh-flow-close")
                                .variant(ButtonVariant::Secondary)
                                .label("取消连接")
                                .disabled(self.busy)
                                .on_click(cx.listener(|p, _, w, cx| p.cancel(w, cx))),
                        )
                        .child(
                            Button::new("ssh-auth-submit")
                                .label("提交并继续")
                                .disabled(disabled)
                                .on_click(cx.listener(|p, _, w, cx| p.respond(None, w, cx))),
                        ),
                );
            }
        }
        body
    }
}
