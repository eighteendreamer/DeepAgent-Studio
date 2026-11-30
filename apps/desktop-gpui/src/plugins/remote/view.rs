use super::{empty_state, sidebar};
use crate::features::ssh_connections::ConnectionManager;
use arc_resizable::ResizableState;
use gpui_kit::{prelude::*, *};

pub struct RemotePage {
    split: Entity<ResizableState>,
    select_focus: FocusHandle,
    connections: Entity<ConnectionManager>,
    workbench: Option<Entity<super::workbench::Workbench>>,
    forwarding: Option<Entity<super::forwarding::Panel>>,
    active: bool,
}
impl RemotePage {
    pub fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let connections = cx.new(|cx| ConnectionManager::picker(w, cx));
        cx.observe_in(&connections, w, |p, _, w, cx| {
            p.sync_workbench(w, cx);
            if p.active {
                cx.notify();
            }
        })
        .detach();
        let mut page = Self {
            split: cx.new(ResizableState::new),
            select_focus: cx.focus_handle(),
            connections,
            workbench: None,
            forwarding: None,
            active: true,
        };
        cx.observe_in(&page.split, w, |p, _, w, cx| {
            if let Some(panel) = &p.forwarding {
                panel.update(cx, |panel, cx| {
                    panel.visible(p.active && p.split.read(cx).is_open(0), w, cx)
                });
            }
        })
        .detach();
        page.activate(w, cx);
        page
    }
    pub fn activate(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.active = true;
        if let Some(panel) = &self.forwarding {
            panel.update(cx, |p, cx| p.visible(self.split.read(cx).is_open(0), w, cx));
        }
        if let Some(workbench) = &self.workbench {
            workbench.update(cx, |p, cx| p.visible(true, w, cx));
        }
        if self.connections.read(cx).selected().is_some() {
            self.connections.update(cx, |p, cx| {
                p.refresh(w, cx);
                p.validate_connection(w, cx);
            });
        } else {
            self.open_picker(w, cx);
        }
    }
    pub fn deactivate(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.active = false;
        if let Some(panel) = &self.forwarding {
            panel.update(cx, |p, cx| p.visible(false, w, cx));
        }
        if let Some(workbench) = &self.workbench {
            workbench.update(cx, |p, cx| p.visible(false, w, cx));
        }
        self.connections
            .update(cx, |p, cx| p.cancel_connection(w, cx));
    }
    pub(super) fn retry(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.connections
            .update(cx, |p, cx| p.retry_connection(w, cx));
    }
    pub(super) fn cancel(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.connections
            .update(cx, |p, cx| p.cancel_connection(w, cx));
    }
    pub(super) fn open_picker(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.connections.read(cx).is_managing(cx) {
            return;
        }
        self.select_focus.focus(w, cx);
        self.connections.update(cx, |p, cx| p.open_picker(w, cx));
    }
    pub fn toggle_directory(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.split.update(cx, |state, cx| state.toggle(0, cx));
        if let Some(panel) = &self.forwarding {
            panel.update(cx, |p, cx| {
                p.visible(self.active && self.split.read(cx).is_open(0), w, cx)
            });
        }
        cx.notify();
    }
    fn sync_workbench(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let manager = self.connections.read(cx);
        let key = if manager.phase() == crate::features::ssh_connections::ConnectionPhase::Connected
        {
            manager
                .selected()
                .zip(manager.live_details())
                .map(|(c, d)| (c.id.clone(), d.transport_generation))
        } else {
            None
        };
        if self.workbench.as_ref().map(|b| &b.read(cx).key) == key.as_ref() {
            return;
        }
        if let Some(old) = self.workbench.take() {
            old.update(cx, |p, cx| p.retire(w, cx));
        }
        if let Some(old) = self.forwarding.take() {
            old.update(cx, |p, _| p.retire());
        }
        if let Some(key) = key {
            let panel = cx.new(|cx| super::forwarding::Panel::new(key.clone(), w, cx));
            panel.update(cx, |p, cx| {
                p.visible(self.active && self.split.read(cx).is_open(0), w, cx)
            });
            self.forwarding = Some(panel);
            let view = cx.new(|cx| super::workbench::Workbench::new(key, w, cx));
            cx.observe(&view, |p, _, cx| {
                if p.active {
                    cx.notify();
                }
            })
            .detach();
            if !self.active {
                view.update(cx, |p, cx| p.visible(false, w, cx));
            }
            self.workbench = Some(view);
        }
    }
}
impl Render for RemotePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = self.connections.read(cx).selected().cloned();
        let phase = self.connections.read(cx).phase();
        let error = self
            .connections
            .read(cx)
            .connection_error()
            .map(str::to_string);
        let content = div()
            .id("remote-content")
            .test_support()
            .relative()
            .size_full()
            .bg(crate::theme::workspace(cx))
            .when_some(self.workbench.clone(), |d, v| d.child(v))
            .when(self.workbench.is_none(), |d| {
                d.child(empty_state::render(selected.as_ref(), phase, error, cx))
            })
            .child(self.connections.clone());
        div().id("remote-page").test_support().size_full().child(
            crate::ui::sidebar_layout::SidebarLayout {
                id: "remote-split",
                state: self.split.clone(),
                initial_width: px(240.),
                default_collapsed: false,
                width_range: px(200.)..px(420.),
                min_content_width: px(240.),
                sidebar: sidebar::render(
                    &self.select_focus,
                    selected.as_ref(),
                    self.forwarding.clone(),
                    cx,
                )
                .into_any_element(),
                content: content.into_any_element(),
            },
        )
    }
}
