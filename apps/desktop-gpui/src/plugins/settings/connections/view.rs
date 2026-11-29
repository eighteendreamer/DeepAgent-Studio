use super::dialogs::Dialogs;
use crate::backend::{self, connections};
use deepagent_ssh::SshConnectionDto;
use gpui_kit::*;
pub struct ConnectionsPage {
    pub(super) items: Vec<SshConnectionDto>,
    pub(super) busy: bool,
    pub(super) error: Option<String>,
    pub(super) dialogs: Entity<Dialogs>,
    pub(super) testing: Option<String>,
    pub(super) flow: Option<Entity<super::flow::Flow>>,
    pub(super) pending_result: Option<(String, Result<u64, String>)>,
}
impl ConnectionsPage {
    pub fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut p = Self {
            items: Vec::new(),
            busy: false,
            error: None,
            dialogs: cx.new(|_| Dialogs::default()),
            testing: None,
            flow: None,
            pending_result: None,
        };
        p.load(w, cx);
        p
    }
    pub(super) fn load(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.busy = true;
        backend::run(w, cx, connections::list, |p, r, _, _| {
            p.busy = false;
            match r {
                Ok(mut items) => {
                    if let Some((id, result)) = p.pending_result.take() {
                        if let Some(item) = items.iter_mut().find(|c| c.id == id) {
                            match result {
                                Ok(ms) => {
                                    item.status = deepagent_ssh::SshStatus::Connected;
                                    item.latency_ms = Some(ms);
                                    item.last_error = None;
                                }
                                Err(error) => {
                                    item.status = deepagent_ssh::SshStatus::Error;
                                    item.last_error = Some(error.clone());
                                }
                            }
                        }
                    }
                    p.items = items;
                    p.error = None;
                }
                Err(e) => p.error = Some(e),
            }
        });
        cx.notify();
    }
    pub(super) fn remove(&mut self, id: String, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        backend::run(
            w,
            cx,
            move |s| {
                s.async_runtime
                    .block_on(s.ext.ssh().remove_connection(&id))
                    .map_err(|e| e.to_string())?;
                connections::list(s)
            },
            |p, r, w, cx| {
                p.busy = false;
                match r {
                    Ok(items) => {
                        p.items = items;
                        p.error = None;
                        crate::feedback::success("SSH 连接已删除", w, cx);
                    }
                    Err(e) => {
                        crate::feedback::error(e.clone(), w, cx);
                        p.error = Some(e);
                    }
                }
            },
        );
        cx.notify();
    }
}
