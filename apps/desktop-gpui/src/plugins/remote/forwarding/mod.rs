#[cfg(test)]
mod tests;
mod view;
use crate::backend::{
    self,
    forwarding::{self, Kind, Request, Snapshot, Task},
};
use gpui_kit::{
    component::input::{InputEvent, InputState},
    prelude::*,
    *,
};
use std::{collections::BTreeSet, time::Duration};
pub(super) struct Panel {
    key: (String, u64),
    kind: Kind,
    bind: Entity<InputState>,
    port: Entity<InputState>,
    target: Entity<InputState>,
    target_port: Entity<InputState>,
    expose: bool,
    snapshot: Option<Snapshot>,
    busy: bool,
    reading: bool,
    pending: bool,
    error: Option<String>,
    expanded: BTreeSet<String>,
    visible: bool,
    retired: bool,
    revision: u64,
    mutation: u64,
    poll_ticket: u64,
}
impl Panel {
    pub fn new(key: (String, u64), w: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut field =
            |v: &str, cx: &mut Context<Self>| cx.new(|cx| InputState::new(w, cx).default_value(v));
        let p = Self {
            key,
            kind: Kind::Local,
            bind: field("127.0.0.1", cx),
            port: field("0", cx),
            target: field("127.0.0.1", cx),
            target_port: field("22", cx),
            expose: false,
            snapshot: None,
            busy: false,
            reading: false,
            pending: false,
            error: None,
            expanded: BTreeSet::new(),
            visible: false,
            retired: false,
            revision: 0,
            mutation: 0,
            poll_ticket: 0,
        };
        cx.subscribe(&p.bind, |p, _, e, cx| {
            if matches!(e, InputEvent::Change) {
                p.expose = false;
                cx.notify();
            }
        })
        .detach();
        for input in [&p.port, &p.target, &p.target_port] {
            cx.subscribe(input, |_, _, _: &InputEvent, cx| cx.notify())
                .detach();
        }
        p
    }
    pub fn visible(&mut self, visible: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.retired || self.visible == visible {
            return;
        }
        self.visible = visible;
        self.revision += 1;
        if visible {
            self.refresh(w, cx);
        } else {
            self.pending = false;
        }
    }
    pub fn retire(&mut self) {
        self.retired = true;
        self.visible = false;
        self.revision += 1;
        self.pending = false;
    }
    fn refresh(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.retired || !self.visible {
            return;
        }
        if self.reading {
            self.pending = true;
            return;
        }
        self.poll_ticket += 1;
        self.reading = true;
        let revision = self.revision;
        let mutation = self.mutation;
        let (id, generation) = self.key.clone();
        backend::run(
            w,
            cx,
            move |s| forwarding::read(s, id, generation),
            move |p, result, w, cx| {
                p.reading = false;
                if p.retired {
                    return;
                }
                if p.revision == revision && p.visible && p.mutation == mutation {
                    match result {
                        Ok(snapshot) => {
                            p.snapshot = Some(snapshot);
                            p.error = None;
                        }
                        Err(e) => {
                            p.snapshot = None;
                            if p.error.as_ref() != Some(&e) {
                                crate::feedback::error(format!("读取转发状态失败：{e}"), w, cx);
                            }
                            p.error = Some(e);
                        }
                    }
                }
                if p.pending {
                    p.pending = false;
                    p.refresh(w, cx);
                } else if p.visible {
                    let revision = p.revision;
                    let ticket = p.poll_ticket;
                    cx.spawn_in(w, async move |p, cx| {
                        cx.background_executor().timer(Duration::from_secs(5)).await;
                        let _ = p.update_in(cx, |p, w, cx| {
                            if !p.retired
                                && p.visible
                                && p.revision == revision
                                && p.poll_ticket == ticket
                            {
                                p.refresh(w, cx);
                            }
                        });
                    })
                    .detach();
                }
            },
        );
    }
    fn request(&self, cx: &App) -> Result<Request, String> {
        parse(
            self.kind,
            &self.bind.read(cx).value(),
            &self.port.read(cx).value(),
            &self.target.read(cx).value(),
            &self.target_port.read(cx).value(),
            self.expose,
        )
    }
    fn start(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.snapshot.is_none() || self.retired {
            return;
        }
        let request = match self.request(cx) {
            Ok(r) => r,
            Err(e) => {
                crate::feedback::error(e, w, cx);
                return;
            }
        };
        let (id, generation) = self.key.clone();
        self.mutate(
            move |s| forwarding::start(s, id, generation, request),
            w,
            cx,
        );
    }
    fn stop(&mut self, task: Task, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.snapshot.is_none() || self.retired {
            return;
        }
        let id = self.key.0.clone();
        self.mutate(
            move |s| forwarding::stop(s, id, task.transport_generation, task.id),
            w,
            cx,
        );
    }
    fn mutate(
        &mut self,
        work: impl FnOnce(&backend::Services) -> backend::Result<Task> + Send + 'static,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.busy = true;
        self.mutation += 1;
        self.error = None;
        cx.notify();
        backend::run(w, cx, work, |p, result, w, cx| {
            p.busy = false;
            // Reject reads begun during the mutation as well as before it.
            p.mutation += 1;
            if p.retired {
                return;
            }
            match result {
                Ok(task) => {
                    if let Some(s) = &mut p.snapshot {
                        s.tasks.retain(|t| t.id != task.id);
                        s.tasks.push(task);
                    }
                }
                Err(e) => {
                    p.error = Some(e.clone());
                    if p.visible {
                        crate::feedback::error(e, w, cx);
                    }
                }
            }
            p.refresh(w, cx);
        });
    }
}
fn parse(
    kind: Kind,
    bind: &str,
    port: &str,
    target: &str,
    target_port: &str,
    expose: bool,
) -> Result<Request, String> {
    let bind = bind.trim();
    let address = bind
        .parse::<std::net::IpAddr>()
        .map_err(|_| "监听地址必须为明确的 IPv4 或 IPv6 地址")?;
    if !address.is_loopback() && !expose {
        return Err("请显式勾选允许非回环监听".into());
    }
    let port_number = |v: &str, zero: bool| -> Result<u16, String> {
        if v.is_empty() || !v.bytes().all(|c| c.is_ascii_digit()) {
            return Err("端口必须为十进制数字".into());
        }
        let n = v.parse::<u16>().map_err(|_| "端口范围是 0～65535")?;
        if n == 0 && !zero {
            return Err("目标端口不能为 0".into());
        }
        Ok(n)
    };
    let bind_port = port_number(port, true)?;
    let target = target.trim();
    let (target_host, target_port) = if kind == Kind::Dynamic {
        (None, None)
    } else {
        if target.is_empty()
            || target.len() > 253
            || target
                .chars()
                .any(|c| c.is_control() || c.is_whitespace() || matches!(c, '/' | '\\'))
        {
            return Err("请输入有效目标主机".into());
        }
        (Some(target.into()), Some(port_number(target_port, false)?))
    };
    Ok(Request {
        kind,
        bind_host: bind.into(),
        bind_port,
        target_host,
        target_port,
        allow_non_loopback: expose,
    })
}
