//! One explicit settings test, resumed through the existing SSH challenge protocol.
use super::{fields as f, view::ConnectionsPage};
use arc_controls::{Button, ButtonVariant};
use arc_gpui::ui::{Checkbox, CheckboxState};
use deepagent_ssh::*;
use gpui_kit::{component::input::InputState, prelude::*, *};
enum Step {
    Host(SshHostKeyChallenge),
    Authentication(SshAuthenticationChallenge),
}
impl Step {
    fn ids(&self) -> (String, String) {
        match self {
            Self::Host(c) => (c.attempt_id.clone(), c.challenge_id.clone()),
            Self::Authentication(c) => (c.attempt_id.clone(), c.challenge_id.clone()),
        }
    }
    fn expires(&self) -> i64 {
        match self {
            Self::Host(c) => c.expires_at_ms,
            Self::Authentication(c) => c.expires_at_ms,
        }
    }
}
pub(super) fn start(
    id: String,
    parent: WeakEntity<ConnectionsPage>,
    dialogs: Entity<super::dialogs::Dialogs>,
    w: &mut Window,
    cx: &mut App,
) -> Entity<Flow> {
    cx.new(|cx| {
        let mut p = Flow {
            id,
            parent,
            dialogs,
            shown: false,
            step: None,
            responses: Vec::new(),
            ack: false,
            busy: false,
            closed: false,
            error: None,
            result: None,
            latency: None,
            generation: 0,
        };
        p.begin(w, cx);
        p
    })
}
pub(super) struct Flow {
    dialogs: Entity<super::dialogs::Dialogs>,
    shown: bool,
    id: String,
    parent: WeakEntity<ConnectionsPage>,
    step: Option<Step>,
    responses: Vec<Entity<InputState>>,
    ack: bool,
    busy: bool,
    closed: bool,
    error: Option<String>,
    result: Option<String>,
    latency: Option<u64>,
    generation: u64,
}
impl Flow {
    fn finish(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let _ = self.parent.update(cx, |parent, cx| {
            parent.pending_result = Some((
                self.id.clone(),
                self.error
                    .clone()
                    .map_or(Ok(self.latency.unwrap_or(0)), Err),
            ));
            parent.testing = None;
            parent.load(w, cx);
        });
        if self.shown {
            self.dialogs.update(cx, |d, cx| d.dismiss(w, cx));
        }
    }
    fn begin(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.busy = true;
        let id = self.id.clone();
        crate::backend::run(
            w,
            cx,
            move |s| {
                s.async_runtime
                    .block_on(s.ext.ssh().begin_connection(&id))
                    .map_err(|e| e.to_string())
            },
            |p, r, w, cx| p.accept(r, w, cx),
        );
    }
    fn accept(
        &mut self,
        r: crate::backend::Result<SshConnectionAttempt>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.busy = false;
        self.ack = false;
        self.responses.clear();
        self.generation += 1;
        match r {
            Err(e) => {
                self.error = Some(e.clone());
                self.cancel_pending(w, cx);
                crate::feedback::error(e, w, cx);
                self.finish(w, cx);
            }
            Ok(SshConnectionAttempt::Connected) => {
                self.step = None;
                self.busy = true;
                let id = self.id.clone();
                crate::backend::run(
                    w,
                    cx,
                    move |s| {
                        s.async_runtime
                            .block_on(async {
                                let ssh = s.ext.ssh();
                                let details = ssh.connection_details(&id).await?;
                                let handle = SshServiceHandle::new(&id, &id, 80, 24)
                                    .with_connection_generation(details.transport_generation);
                                ssh.exec(&handle, "echo ok").await
                            })
                            .map_err(|e: SshError| e.to_string())
                    },
                    |p, r, w, cx| {
                        p.busy = false;
                        match r {
                            Ok(r) if r.exit_code == 0 => {
                                p.latency = Some(r.duration_ms);
                                p.result = Some(format!("连接测试成功 · {} ms", r.duration_ms));
                                p.error = None;
                                crate::feedback::success("SSH 连接测试成功", w, cx);
                            }
                            Ok(r) => {
                                p.error = Some(format!(
                                    "SSH 测试命令退出码 {}：{}",
                                    r.exit_code, r.stderr
                                ))
                            }
                            Err(e) => p.error = Some(e),
                        }
                        if let Some(e) = &p.error {
                            crate::feedback::error(e.clone(), w, cx);
                        }
                        p.finish(w, cx);
                    },
                );
            }
            Ok(SshConnectionAttempt::ConfirmationRequired { challenge }) => {
                self.step = Some(Step::Host(*challenge))
            }
            Ok(SshConnectionAttempt::AuthenticationRequired { challenge }) => {
                for prompt in &challenge.prompts {
                    self.responses.push(f::input("", !prompt.echo, w, cx));
                }
                self.step = Some(Step::Authentication(*challenge));
            }
        }
        if self.step.is_some() && !self.shown {
            self.shown = true;
            let view = cx.entity();
            let guard = view.clone();
            let owner = view.downgrade();
            let mut spec = super::dialogs::Spec::new("确认 SSH 连接", 570.);
            spec.dim = true;
            spec.busy = std::rc::Rc::new(move |cx| guard.read(cx).busy);
            spec.close = Some(std::rc::Rc::new(move |w, cx| {
                let _ = owner.update(cx, |p, cx| {
                    p.closed = true;
                    p.cancel_pending(w, cx);
                    let _ = p.parent.update(cx, |parent, cx| {
                        parent.testing = None;
                        parent.load(w, cx);
                    });
                });
            }));
            self.dialogs.update(cx, |p, cx| p.push(view, spec, w, cx));
        }
        if let Some(step) = &self.step {
            let delay = (step.expires() - now()).max(0) as u64;
            let generation = self.generation;
            cx.spawn_in(w, async move |p, cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(delay))
                    .await;
                let _ = p.update_in(cx, |p, w, cx| {
                    if p.generation == generation && !p.busy {
                        p.error = Some("确认已过期，请关闭并重新测试".into());
                        p.responses.clear();
                        p.cancel_pending(w, cx);
                        cx.notify();
                    }
                });
            })
            .detach();
        }
        cx.notify();
    }
    fn respond(
        &mut self,
        decision: Option<SshHostKeyDecision>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        let Some(step) = &self.step else {
            return;
        };
        if step.expires() <= now() {
            self.error = Some("确认已过期".into());
            self.cancel_pending(w, cx);
            cx.notify();
            return;
        }
        let (attempt, challenge) = step.ids();
        let id = self.id.clone();
        let responses = self
            .responses
            .iter()
            .map(|s| f::value(s, cx))
            .collect::<Vec<_>>();
        for field in &self.responses {
            field.update(cx, |s, cx| s.set_value("", w, cx));
        }
        if matches!(step, Step::Host(_)) && (!self.ack || decision.is_none()) {
            return;
        }
        self.busy = true;
        crate::backend::run(
            w,
            cx,
            move |s| {
                s.async_runtime
                    .block_on(async {
                        let ssh = s.ext.ssh();
                        match decision {
                            Some(d) => ssh.respond_host_key(&id, &attempt, &challenge, d).await,
                            None => {
                                ssh.respond_keyboard_interactive(
                                    &id, &attempt, &challenge, responses,
                                )
                                .await
                            }
                        }
                    })
                    .map_err(|e| e.to_string())
            },
            |p, r, w, cx| p.accept(r, w, cx),
        );
        cx.notify();
    }
    fn cancel_pending(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(step) = self.step.take() else {
            return;
        };
        self.responses.clear();
        let (attempt, challenge) = step.ids();
        let id = self.id.clone();
        crate::backend::run(
            w,
            cx,
            move |s| {
                s.async_runtime
                    .block_on(
                        s.ext
                            .ssh()
                            .cancel_connection_attempt(&id, &attempt, &challenge),
                    )
                    .map_err(|e| e.to_string())
            },
            |p, r, w, cx| {
                if let Err(e) = r {
                    p.error = Some(e);
                    if p.closed {
                        crate::feedback::error("清理 SSH 确认失败", w, cx);
                    }
                }
            },
        );
    }
}
fn now() -> i64 {
    use deepagent_core::clock::{Clock, SystemClock};
    SystemClock.now().as_millis()
}
impl Render for Flow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = div().flex().flex_col().gap_3();
        if self.busy {
            body = body.child("正在连接或测试，请稍候…");
        }
        if let Some(step) = &self.step {
            let expired = step.expires() <= now();
            match step {
                Step::Host(c) => {
                    let can_save = c.can_save;
                    body = body
                        .child(format!(
                            "{}@{}:{} · {} · {}",
                            c.username, c.host, c.port, c.role, c.route
                        ))
                        .child(format!("{}\n{}", c.algorithm, c.fingerprint))
                        .child(format!("确认有效期至 {}", c.expires_at_ms))
                        .child(
                            Checkbox::new("ssh-host-ack")
                                .label("我已通过可信渠道核对主机指纹")
                                .checked(self.ack)
                                .disabled(self.busy || expired)
                                .on_checked_change(cx.listener(|p, on: &CheckboxState, _, cx| {
                                    p.ack = *on == CheckboxState::Checked;
                                    cx.notify();
                                })),
                        )
                        .child(
                            div()
                                .flex()
                                .gap_2()
                                .child(
                                    Button::new("ssh-trust-once")
                                        .variant(ButtonVariant::Secondary)
                                        .label("仅本次信任")
                                        .disabled(self.busy || expired || !self.ack)
                                        .on_click(cx.listener(|p, _, w, cx| {
                                            p.respond(Some(SshHostKeyDecision::Once), w, cx)
                                        })),
                                )
                                .when(can_save, |d| {
                                    d.child(
                                        Button::new("ssh-trust-save")
                                            .variant(ButtonVariant::Primary)
                                            .label("保存信任并继续")
                                            .disabled(self.busy || expired || !self.ack)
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
                            "{}@{}:{} · {:?}",
                            c.username, c.host, c.port, c.role
                        ))
                        .child(c.name.clone())
                        .child(c.instructions.clone());
                    for (i, prompt) in c.prompts.iter().enumerate() {
                        if let Some(field) = self.responses.get(i) {
                            body = body.child(
                                div()
                                    .id(("ssh-auth-response", i))
                                    .test_support()
                                    .child(f::field(
                                        if c.kind == SshAuthenticationKind::PrivateKey {
                                            "私钥口令"
                                        } else {
                                            "认证响应"
                                        },
                                        field,
                                        self.busy || expired,
                                    ))
                                    .child(prompt.prompt.clone()),
                            );
                        }
                    }
                    body = body.child(
                        Button::new("ssh-auth-submit")
                            .variant(ButtonVariant::Primary)
                            .label("提交并继续")
                            .disabled(self.busy || expired)
                            .on_click(cx.listener(|p, _, w, cx| p.respond(None, w, cx))),
                    );
                }
            }
        }
        body.when_some(self.error.clone(), |d, e| d.child(e))
            .when_some(self.result.clone(), |d, r| d.child(r))
            .child(
                Button::new("ssh-flow-close")
                    .variant(ButtonVariant::Secondary)
                    .label(if self.step.is_some() {
                        "取消连接"
                    } else {
                        "关闭"
                    })
                    .disabled(self.busy)
                    .on_click(cx.listener(|p, _, w, cx| {
                        p.cancel_pending(w, cx);
                        p.dialogs.update(cx, |d, cx| d.dismiss(w, cx));
                    })),
            )
    }
}
