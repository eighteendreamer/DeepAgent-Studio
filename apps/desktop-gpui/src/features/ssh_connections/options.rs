use super::fields as f;
use crate::ui::form_layout as ui;
use arc_controls::{Button, ButtonVariant};
use arc_gpui::ui::Switch;
use deepagent_ssh::*;
use gpui_kit::{component::input::InputState, prelude::*, *};
use std::{cell::Cell, rc::Rc};
pub(super) struct OptionsForm {
    agent: Entity<super::agent_manager::AgentManager>,
    connect: Entity<InputState>,
    idle: Entity<InputState>,
    interval: Entity<InputState>,
    max: Entity<InputState>,
    advanced: SshAdvancedOptions,
    display: Entity<InputState>,
    authority: Entity<InputState>,
    lock: Rc<Cell<bool>>,
    report: Option<String>,
    busy: bool,
}
impl OptionsForm {
    pub fn new(
        dto: Option<&SshConnectionDto>,
        lock: Rc<Cell<bool>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let timing = dto.map(|d| d.timing).unwrap_or_default();
        let advanced = dto.map(|d| d.advanced.clone()).unwrap_or_default();
        Self {
            agent: cx.new(|cx| {
                super::agent_manager::AgentManager::new(
                    advanced.agent_provider,
                    lock.clone(),
                    w,
                    cx,
                )
            }),
            connect: f::input(timing.connect_timeout_secs.to_string(), false, w, cx),
            idle: f::input(
                timing
                    .inactivity_timeout_secs
                    .map(|v| v.to_string())
                    .unwrap_or_default(),
                false,
                w,
                cx,
            ),
            interval: f::input(
                timing
                    .keepalive_interval_secs
                    .map(|v| v.to_string())
                    .unwrap_or_default(),
                false,
                w,
                cx,
            ),
            max: f::input(timing.keepalive_max.to_string(), false, w, cx),
            display: f::input(
                advanced
                    .x11
                    .as_ref()
                    .map(|x| x.display.as_str())
                    .unwrap_or("127.0.0.1:0"),
                false,
                w,
                cx,
            ),
            authority: f::input(
                advanced
                    .x11
                    .as_ref()
                    .and_then(|x| x.xauthority_path.as_deref())
                    .unwrap_or(""),
                false,
                w,
                cx,
            ),
            advanced,
            lock,
            report: None,
            busy: false,
        }
    }
    pub fn timing(&self, cx: &App) -> crate::backend::Result<SshConnectionTiming> {
        Ok(SshConnectionTiming {
            connect_timeout_secs: f::number(&self.connect, "连接超时", cx)?,
            inactivity_timeout_secs: if f::value(&self.idle, cx).trim().is_empty() {
                None
            } else {
                Some(f::number(&self.idle, "空闲超时", cx)?)
            },
            keepalive_interval_secs: if f::value(&self.interval, cx).trim().is_empty() {
                None
            } else {
                Some(f::number(&self.interval, "保活间隔", cx)?)
            },
            keepalive_max: f::number(&self.max, "保活次数", cx)?,
        })
    }
    pub fn advanced(&self, cx: &App) -> SshAdvancedOptions {
        let mut v = self.advanced.clone();
        if v.x11.is_some() {
            v.x11 = Some(SshX11Options {
                display: f::value(&self.display, cx),
                xauthority_path: f::optional(&self.authority, cx),
            });
        }
        v
    }
}
impl Render for OptionsForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let disabled = self.lock.get() || self.busy || self.agent.read(cx).busy;
        let mut body = div()
            .w_full()
            .flex()
            .flex_col()
            .gap_3()
            .child("连接时序")
            .child(
                div()
                    .flex()
                    .gap(px(12.))
                    .child(div().flex_1().min_w_0().child(f::field(
                        "连接超时（秒）",
                        &self.connect,
                        disabled,
                    )))
                    .child(div().flex_1().min_w_0().child(f::field(
                        "空闲超时（秒，留空禁用）",
                        &self.idle,
                        disabled,
                    ))),
            )
            .child(
                div()
                    .flex()
                    .gap(px(12.))
                    .child(div().flex_1().min_w_0().child(f::field(
                        "保活间隔（秒，留空禁用）",
                        &self.interval,
                        disabled,
                    )))
                    .child(div().flex_1().min_w_0().child(f::field(
                        "保活最大无响应次数",
                        &self.max,
                        disabled,
                    ))),
            );
        body = body
            .child(ui::row(
                "允许旧算法",
                "仅为兼容旧服务器显式开启；弱算法有安全风险",
                Switch::new("ssh-legacy")
                    .checked(self.advanced.allow_legacy_algorithms)
                    .disabled(disabled)
                    .on_checked_change(cx.listener(|p, on: &bool, _, cx| {
                        p.advanced.allow_legacy_algorithms = *on;
                        cx.notify();
                    })),
                cx,
            ))
            .child(ui::row(
                "转发 SSH Agent",
                "远程主机可在连接期间请求本地 Agent 签名",
                Switch::new("ssh-forward-agent")
                    .checked(self.advanced.forward_agent)
                    .disabled(disabled)
                    .on_checked_change(cx.listener(|p, on: &bool, _, cx| {
                        p.advanced.forward_agent = *on;
                        cx.notify();
                    })),
                cx,
            ))
            .child(f::dropdown(
                "ssh-forward-provider",
                serde_json::to_value(self.advanced.agent_provider)
                    .unwrap()
                    .as_str()
                    .unwrap()
                    .into(),
                [
                    ("auto", "自动"),
                    ("open_ssh", "OpenSSH"),
                    ("pageant", "Pageant"),
                ]
                .into_iter()
                .map(|(k, v)| (k.into(), v.into()))
                .collect(),
                disabled,
                cx,
                |p, v, w, cx| {
                    if let Ok(provider) = serde_json::from_value(serde_json::Value::String(v)) {
                        p.advanced.agent_provider = provider;
                        p.agent.update(cx, |a, cx| a.provider(provider, w, cx));
                    }
                    cx.notify();
                },
            ))
            .child(ui::row(
                "X11 转发",
                "仅连接本机显示服务，使用原 Cookie 校验",
                Switch::new("ssh-x11")
                    .checked(self.advanced.x11.is_some())
                    .disabled(disabled)
                    .on_checked_change(cx.listener(|p, on: &bool, _, cx| {
                        p.advanced.x11 = on.then(|| SshX11Options {
                            display: "127.0.0.1:0".into(),
                            xauthority_path: None,
                        });
                        p.report = None;
                        cx.notify();
                    })),
                cx,
            ));
        if self.advanced.x11.is_some() {
            body = body
                .child(f::field("X11 Display", &self.display, disabled))
                .child(f::path("Xauthority 文件", &self.authority, disabled, cx))
                .child(
                    Button::new("ssh-x11-probe")
                        .variant(ButtonVariant::Secondary)
                        .label("检查 X11")
                        .disabled(disabled)
                        .on_click(cx.listener(|p, _, w, cx| {
                            let Some(options) = p.advanced(cx).x11 else {
                                return;
                            };
                            p.busy = true;
                            crate::backend::run(
                                w,
                                cx,
                                move |s| Ok(s.async_runtime.block_on(probe_x11(options))),
                                |p, r, _, _| {
                                    p.busy = false;
                                    p.report = Some(match r {
                                        Ok(r) => {
                                            if r.available {
                                                "本机 X11 可用".into()
                                            } else {
                                                r.reason.unwrap_or_else(|| "不可用".into())
                                            }
                                        }
                                        Err(e) => e,
                                    });
                                },
                            );
                            cx.notify();
                        })),
                )
                .when_some(self.report.clone(), |d, r| d.child(r));
        }
        body.child(self.agent.clone())
    }
}
