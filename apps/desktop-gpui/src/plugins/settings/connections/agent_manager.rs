//! Adding an identity is a separate, reviewed action; saving a connection never invokes it.
use super::fields as f;
use arc_controls::{Button, ButtonVariant};
use arc_gpui::ui::{Checkbox, CheckboxState};
use deepagent_ssh::*;
use gpui_kit::{
    component::input::{InputEvent, InputState},
    prelude::*,
    *,
};
use std::{cell::Cell, rc::Rc};
pub(super) struct AgentManager {
    pub provider: SshAgentProvider,
    path: Entity<InputState>,
    passphrase: Entity<InputState>,
    lifetime: Entity<InputState>,
    identity: Option<SshAgentIdentity>,
    authorized: bool,
    pub(super) busy: bool,
    status: Option<String>,
    lock: Rc<Cell<bool>>,
}
impl AgentManager {
    pub fn new(
        provider: SshAgentProvider,
        lock: Rc<Cell<bool>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let path = f::input("", false, w, cx);
        let passphrase = f::input("", true, w, cx);
        let lifetime = f::input("3600", false, w, cx);
        for field in [&path, &passphrase, &lifetime] {
            cx.subscribe(field, |p, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    p.identity = None;
                    p.authorized = false;
                    p.status = None;
                    cx.notify();
                }
            })
            .detach();
        }
        Self {
            provider,
            path,
            passphrase,
            lifetime,
            identity: None,
            authorized: false,
            busy: false,
            status: None,
            lock,
        }
    }
    pub fn provider(&mut self, provider: SshAgentProvider, w: &mut Window, cx: &mut Context<Self>) {
        self.provider = provider;
        self.identity = None;
        self.authorized = false;
        self.status = None;
        self.passphrase.update(cx, |s, cx| s.set_value("", w, cx));
        cx.notify();
    }
    fn request(&self, cx: &App) -> crate::backend::Result<SshAgentAddRequest> {
        let lifetime_secs: u32 = f::number(&self.lifetime, "身份有效期", cx)?;
        if !(1..=86400).contains(&lifetime_secs) {
            return Err("身份有效期必须为 1～86400 秒".into());
        }
        Ok(SshAgentAddRequest {
            provider: self.provider,
            key_path: f::optional(&self.path, cx),
            key_content: None,
            passphrase: f::optional(&self.passphrase, cx),
            lifetime_secs,
            expected_fingerprint: self
                .identity
                .as_ref()
                .map(|i| i.fingerprint.clone())
                .unwrap_or_default(),
            authorized: self.authorized,
        })
    }
    fn run(&mut self, add: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.lock.get() || add && (!self.authorized || self.identity.is_none()) {
            return;
        }
        let request = match self.request(cx) {
            Ok(r) => r,
            Err(e) => {
                self.status = Some(e);
                cx.notify();
                return;
            }
        };
        self.busy = true;
        self.status = None;
        if add {
            crate::backend::run(
                w,
                cx,
                move |s| {
                    s.async_runtime
                        .block_on(add_ssh_agent_identity(request))
                        .map_err(|e| e.to_string())
                },
                |p, r, w, cx| {
                    p.busy = false;
                    p.authorized = false;
                    p.identity = None;
                    p.passphrase.update(cx, |s, cx| s.set_value("", w, cx));
                    p.status = Some(match r {
                        Ok(r) => {
                            if r.already_present {
                                "身份已在 Agent 中，原有限制未改变".into()
                            } else {
                                format!(
                                    "已添加身份，有效期 {} 秒",
                                    r.lifetime_secs.unwrap_or_default()
                                )
                            }
                        }
                        Err(e) => e,
                    });
                },
            );
        } else {
            self.authorized = false;
            crate::backend::run(
                w,
                cx,
                move |s| {
                    s.async_runtime
                        .block_on(preview_agent_identity(request))
                        .map_err(|e| e.to_string())
                },
                |p, r, _, _| {
                    p.busy = false;
                    match r {
                        Ok(i) => p.identity = Some(i),
                        Err(e) => {
                            p.identity = None;
                            p.status = Some(e);
                        }
                    }
                },
            );
        }
        cx.notify();
    }
}
impl Render for AgentManager {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let disabled = self.busy || self.lock.get();
        let mut body = div()
            .w_full()
            .flex()
            .flex_col()
            .border_t_1()
            .pt(px(12.))
            .gap_2()
            .child(format!("向 {:?} Agent 添加身份", self.provider))
            .child(f::path("待添加身份文件", &self.path, disabled, cx))
            .child(
                div()
                    .flex()
                    .gap(px(12.))
                    .child(div().flex_1().min_w_0().child(f::field(
                        "解锁口令",
                        &self.passphrase,
                        disabled,
                    )))
                    .child(div().flex_1().min_w_0().child(f::field(
                        "身份有效期（秒）",
                        &self.lifetime,
                        disabled,
                    ))),
            )
            .child(
                Button::new("ssh-agent-identity-preview")
                    .variant(ButtonVariant::Secondary)
                    .label("预览身份指纹")
                    .disabled(disabled || f::value(&self.path, cx).trim().is_empty())
                    .on_click(cx.listener(|p, _, w, cx| p.run(false, w, cx))),
            );
        if let Some(i) = &self.identity {
            body = body
                .child(format!("{} · {}", i.algorithm, i.fingerprint))
                .child(
                    Checkbox::new("ssh-agent-add-authorize")
                        .label("允许所选 Agent 在有效期内使用该身份签名")
                        .checked(self.authorized)
                        .disabled(disabled)
                        .on_checked_change(cx.listener(|p, on: &CheckboxState, _, cx| {
                            p.authorized = *on == CheckboxState::Checked;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("ssh-agent-identity-add")
                        .variant(ButtonVariant::Primary)
                        .label("添加身份")
                        .disabled(disabled || !self.authorized)
                        .on_click(cx.listener(|p, _, w, cx| p.run(true, w, cx))),
                );
        }
        body.when_some(self.status.clone(), |d, s| d.child(s))
    }
}
