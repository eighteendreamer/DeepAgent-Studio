use super::dialogs::Dialogs;
use crate::backend::{self, connections};
use deepagent_ssh::SshConnectionDto;
use gpui_kit::*;
pub struct ConnectionManager {
    pub(super) items: Vec<SshConnectionDto>,
    pub(super) busy: bool,
    pub(super) error: Option<String>,
    pub(super) dialogs: Entity<Dialogs>,
    pub(super) testing: Option<String>,
    pub(super) flow: Option<Entity<super::flow::Flow>>,
    pub(super) pending_result: Option<(String, Result<u64, String>)>,
    pub(super) picker_only: bool,
    selected_id: Option<String>,
    pub(super) confirming_delete: Option<String>,
    pub(super) phase: super::ConnectionPhase,
    pub(super) live: Option<deepagent_ssh::SshConnectionDetails>,
    pub(super) connection_error: Option<String>,
}
impl Render for ConnectionManager {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.picker_only {
            div()
                .absolute()
                .inset_0()
                .child(self.dialogs.clone())
                .into_any_element()
        } else {
            self.settings_layout(cx)
        }
    }
}
impl ConnectionManager {
    pub fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut p = Self {
            items: Vec::new(),
            busy: false,
            error: None,
            dialogs: cx.new(|_| Dialogs::default()),
            testing: None,
            flow: None,
            pending_result: None,
            picker_only: false,
            selected_id: None,
            confirming_delete: None,
            phase: Default::default(),
            live: None,
            connection_error: None,
        };
        p.load(w, cx);
        p
    }
    pub fn picker(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut manager = Self::new(w, cx);
        manager.picker_only = true;
        manager
    }
    pub fn selected(&self) -> Option<&SshConnectionDto> {
        self.items
            .iter()
            .find(|item| Some(&item.id) == self.selected_id.as_ref())
    }
    pub fn refresh(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.busy && self.testing.is_none() && !self.phase.pending() {
            self.load(w, cx);
        }
    }
    pub fn open_picker(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.dialogs.read(cx).is_open() {
            return;
        }
        self.refresh(w, cx);
        super::picker::open(cx.entity().downgrade(), self.dialogs.clone(), w, cx);
    }
    pub fn is_managing(&self, cx: &App) -> bool {
        self.dialogs.read(cx).is_open()
    }
    pub(super) fn saved(
        &mut self,
        connection: SshConnectionDto,
        created: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = connection.id.clone();
        self.error = None;
        if let Some(row) = self.items.iter_mut().find(|row| row.id == id) {
            *row = connection;
        } else {
            self.items.push(connection);
        }
        if self.picker_only && created {
            self.select(&id, w, cx);
        } else {
            if self.picker_only && self.selected_id.as_ref() == Some(&id) {
                self.live = None;
                self.phase = super::ConnectionPhase::Disconnected;
            }
            self.load(w, cx);
        }
        cx.notify();
    }
    pub(super) fn select(&mut self, id: &str, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.error.is_some() || !self.items.iter().any(|item| item.id == id) {
            return;
        }
        self.selected_id = Some(id.to_string());
        self.dialogs.update(cx, |d, cx| d.close(w, cx));
        self.connect(id.to_string(), w, cx);
        cx.notify();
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
                    if p.selected().is_none() {
                        p.selected_id = None;
                        p.live = None;
                        p.phase = Default::default();
                    }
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
                        if p.selected().is_none() {
                            p.selected_id = None;
                            p.live = None;
                            p.phase = Default::default();
                        }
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
