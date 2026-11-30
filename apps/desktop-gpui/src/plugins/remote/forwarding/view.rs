use super::*;
use crate::backend::forwarding::Status;
use arc_controls::{Button, ButtonSize, ButtonVariant, CompactInput, Select, SelectOption};
use gpui_kit::{assets::IconName, component::ActiveTheme};
impl Panel {
    fn field(
        &self,
        id: &'static str,
        label: &'static str,
        state: &Entity<InputState>,
    ) -> AnyElement {
        div()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_1()
            .child(label)
            .child(CompactInput::new(id, label, state).disabled(self.busy))
            .into_any_element()
    }
    fn task(&self, task: &Task, cx: &Context<Self>) -> AnyElement {
        let job = task.clone();
        let id = task.id.clone();
        let expanded = self.expanded.contains(&id);
        div()
            .id(format!("ssh-forward-task-{}", task.id))
            .test_support()
            .flex()
            .flex_col()
            .gap_1()
            .border_b_1()
            .border_color(cx.theme().border)
            .pb_2()
            .child(
                div()
                    .flex()
                    .justify_between()
                    .child(kind_label(task.kind))
                    .child(status_label(task.status)),
            )
            .child(format!(
                "{}:{} {}",
                task.bind_host,
                task.bind_port,
                task.target_host
                    .as_ref()
                    .map(|h| format!("→ {h}:{}", task.target_port.unwrap_or(0)))
                    .unwrap_or("· SOCKS5".into())
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(format!("通道：{}", task.active_channels))
                    .when(
                        matches!(task.status, Status::Running | Status::Error),
                        |d| {
                            d.child(
                                Button::new(format!("ssh-forward-stop-{}", task.id))
                                    .variant(ButtonVariant::Ghost)
                                    .size(ButtonSize::Sm)
                                    .icon(IconName::Square)
                                    .label("停止")
                                    .disabled(self.busy || self.snapshot.is_none())
                                    .on_click(
                                        cx.listener(move |p, _, w, cx| p.stop(job.clone(), w, cx)),
                                    ),
                            )
                        },
                    ),
            )
            .child(format!(
                "↑ {} B   ↓ {} B",
                task.bytes_to_target, task.bytes_from_target
            ))
            .when(!task.events.is_empty(), |d| {
                d.child(
                    Button::new(format!("ssh-forward-events-{}", task.id))
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Sm)
                        .label(if expanded {
                            "收起事件 ▴"
                        } else {
                            "事件 ▾"
                        })
                        .on_click(cx.listener(move |p, _, _, cx| {
                            if !p.expanded.remove(&id) {
                                p.expanded.insert(id.clone());
                            }
                            cx.notify();
                        })),
                )
            })
            .when(expanded, |d| {
                d.children(task.events.iter().map(|e| {
                    div()
                        .text_color(cx.theme().muted_foreground)
                        .child(e.clone())
                }))
            })
            .into_any_element()
    }
}
impl Render for Panel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = div()
            .id("remote-forwarding")
            .test_support()
            .text_size(px(11.))
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("连接信息与转发"),
            );
        if let Some(s) = &self.snapshot {
            let mut info = div()
                .id("remote-negotiation")
                .test_support()
                .flex()
                .flex_col()
                .gap_2();
            if let Some(a) = &s.details.algorithms {
                for (label, value) in [
                    ("密钥交换", a.kex.as_str()),
                    ("主机密钥", a.host_key.as_str()),
                    ("加密", a.cipher.as_str()),
                    ("上行 MAC", a.client_mac.as_str()),
                    ("下行 MAC", a.server_mac.as_str()),
                ] {
                    info = info.child(
                        div()
                            .child(div().text_color(cx.theme().muted_foreground).child(label))
                            .child(value.to_string()),
                    );
                }
            }
            body = body.child(
                info.child(format!(
                    "Agent 转发：{}",
                    if s.details.agent_forwarding_enabled {
                        "已启用"
                    } else {
                        "未启用"
                    }
                ))
                .child(format!(
                    "X11 转发：{}",
                    if s.details.x11_forwarding_enabled {
                        "已启用"
                    } else {
                        "未启用"
                    }
                )),
            );
            body = body.child(
                div()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .pt_3()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child("活动转发")
                    .when(s.tasks.is_empty(), |d| {
                        d.child(
                            div()
                                .text_color(cx.theme().muted_foreground)
                                .child("暂无转发任务"),
                        )
                    })
                    .children(s.tasks.iter().map(|t| self.task(t, cx))),
            );
        } else if self.reading {
            body = body.child("正在读取连接信息…");
        }
        if let Some(e) = &self.error {
            body = body.child(div().text_color(cx.theme().danger).child(e.clone()));
            if self.snapshot.is_none() {
                body = body.child(
                    Button::new("ssh-forward-retry")
                        .variant(ButtonVariant::Secondary)
                        .size(ButtonSize::Sm)
                        .label("重试")
                        .disabled(self.reading)
                        .on_click(cx.listener(|p, _, w, cx| p.refresh(w, cx))),
                );
            }
        }
        let valid = self.request(cx).is_ok();
        let mut form = div()
            .border_t_1()
            .border_color(cx.theme().border)
            .pt_3()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                Select::new("ssh-forward-kind", "转发类型")
                    .value(kind_key(self.kind))
                    .options([
                        SelectOption::new("local", "本地转发"),
                        SelectOption::new("remote", "远程转发"),
                        SelectOption::new("dynamic", "动态 SOCKS5"),
                    ])
                    .disabled(self.busy)
                    .on_value_change(cx.listener(|p, value: &SharedString, _, cx| {
                        p.kind = match value.as_ref() {
                            "remote" => Kind::Remote,
                            "dynamic" => Kind::Dynamic,
                            _ => Kind::Local,
                        };
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(self.field(
                        "ssh-forward-bind",
                        "监听地址",
                        &self.bind,
                    )))
                    .child(div().w(px(62.)).child(self.field(
                        "ssh-forward-port",
                        "端口",
                        &self.port,
                    ))),
            );
        if self.kind != Kind::Dynamic {
            form = form.child(
                div()
                    .flex()
                    .gap_2()
                    .child(div().flex_1().min_w_0().child(self.field(
                        "ssh-forward-target",
                        "目标主机",
                        &self.target,
                    )))
                    .child(div().w(px(62.)).child(self.field(
                        "ssh-forward-target-port",
                        "端口",
                        &self.target_port,
                    ))),
            );
        }
        body.child(
            form.child(
                arc_gpui::ui::Checkbox::new("ssh-forward-expose")
                    .label("允许非回环监听（会暴露给网络）")
                    .checked(self.expose)
                    .disabled(self.busy)
                    .on_checked_change(cx.listener(|p, v, _, cx| {
                        p.expose = *v == arc_gpui::ui::CheckboxState::Checked;
                        cx.notify();
                    })),
            )
            .child(
                Button::new("ssh-forward-start")
                    .size(ButtonSize::Sm)
                    .icon(IconName::Play)
                    .label("启动转发")
                    .disabled(self.busy || !valid || self.snapshot.is_none())
                    .on_click(cx.listener(|p, _, w, cx| p.start(w, cx))),
            ),
        )
    }
}
fn kind_key(kind: Kind) -> &'static str {
    match kind {
        Kind::Local => "local",
        Kind::Remote => "remote",
        Kind::Dynamic => "dynamic",
    }
}
fn kind_label(kind: Kind) -> &'static str {
    match kind {
        Kind::Local => "本地转发",
        Kind::Remote => "远程转发",
        Kind::Dynamic => "动态 SOCKS5",
    }
}
fn status_label(status: Status) -> &'static str {
    match status {
        Status::Starting => "启动中",
        Status::Running => "运行中",
        Status::Stopped => "已停止",
        Status::Error => "错误",
    }
}
