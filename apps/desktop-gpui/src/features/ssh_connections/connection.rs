//! View state only. SshService remains the transport, trust and cancellation authority.
use super::{flow, view::ConnectionManager};
use gpui_kit::*;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ConnectionPhase {
    #[default]
    Idle,
    Connecting,
    HostVerification,
    Authentication,
    Connected,
    Failed,
    Cancelled,
    Disconnected,
}
impl ConnectionPhase {
    pub fn pending(self) -> bool {
        matches!(
            self,
            Self::Connecting | Self::HostVerification | Self::Authentication
        )
    }
}
impl ConnectionManager {
    pub fn live_details(&self) -> Option<&deepagent_ssh::SshConnectionDetails> {
        self.live.as_ref()
    }
    pub fn phase(&self) -> ConnectionPhase {
        self.phase
    }
    pub fn connection_error(&self) -> Option<&str> {
        self.connection_error.as_deref()
    }
    pub fn cancel_connection(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.phase.pending() {
            return;
        }
        if let Some(flow) = self.flow.take() {
            flow.update(cx, |p, cx| p.stop(w, cx));
        }
        self.phase = ConnectionPhase::Cancelled;
        self.testing = None;
        self.live = None;
        self.connection_error = None;
        cx.notify();
    }
    pub fn retry_connection(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.phase.pending() || self.busy {
            return;
        }
        if let Some(id) = self.selected().map(|c| c.id.clone()) {
            self.connect(id, w, cx);
        }
    }
    pub(super) fn connect(&mut self, id: String, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(previous) = self.flow.take() {
            previous.update(cx, |p, cx| p.stop(w, cx));
        }
        self.phase = ConnectionPhase::Connecting;
        self.live = None;
        self.connection_error = None;
        self.flow = Some(flow::start(
            id,
            true,
            cx.entity().downgrade(),
            self.dialogs.clone(),
            w,
            cx,
        ));
        cx.notify();
    }
    pub fn validate_connection(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.phase != ConnectionPhase::Connected {
            return;
        }
        let Some(id) = self.selected().map(|c| c.id.clone()) else {
            return;
        };
        let expected = self.live.as_ref().map(|d| d.transport_generation);
        let expected_id = id.clone();
        crate::backend::run(
            w,
            cx,
            move |s| {
                s.async_runtime
                    .block_on(s.ext.ssh().connection_details(&id))
                    .map_err(|e| e.to_string())
            },
            move |p, result, _, _| {
                if p.phase != ConnectionPhase::Connected
                    || p.selected().is_none_or(|c| c.id != expected_id)
                    || p.live.as_ref().map(|d| d.transport_generation) != expected
                {
                    return;
                }
                match result {
                    Ok(details) if Some(details.transport_generation) == expected => {
                        p.live = Some(details)
                    }
                    _ => {
                        p.phase = ConnectionPhase::Disconnected;
                        p.live = None;
                    }
                }
            },
        );
    }
}
