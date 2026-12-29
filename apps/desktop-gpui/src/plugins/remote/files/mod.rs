mod conflicts;
mod context_menu;
mod decision_view;
mod editor_view;
mod model;
mod operations;
mod panel;
mod task_row;
#[cfg(test)]
mod tests;
mod transfer_actions;
mod transfer_view;
mod view;
use crate::backend::{self, files::FileEndpoint};
use deepagent_app_core::{external_editor::EditorSession, file_transfer_service::TransferTask};
use gpui_kit::{prelude::*, *};
use operations::{Action, OperationDialog};
use panel::FilePanel;

#[derive(Clone, Copy)]
pub(super) enum PanelAction {
    CopyRight,
    CopyLeft,
    Properties,
    Extract,
    Editor,
}
pub(super) struct Requested(pub PanelAction);
pub(super) struct PanelInteracted;
#[derive(Clone)]
pub(super) enum Decision {
    File(
        String,
        deepagent_app_core::file_transfer_service::FileConflictResponse,
    ),
    Directory(
        String,
        deepagent_app_core::file_transfer_service::DirectoryConflictResponse,
    ),
    Retry(
        String,
        deepagent_ssh::FileConflictPolicy,
        deepagent_ssh::DirectoryConflictPolicy,
    ),
    Editor(String, &'static str),
}

pub struct OpenTerminal {
    pub id: String,
    pub generation: u64,
    pub cwd: String,
}
pub(super) struct FileWorkspace {
    left: Entity<FilePanel>,
    right: Entity<FilePanel>,
    split: Entity<arc_resizable::ResizableState>,
    dialog: Option<Entity<OperationDialog>>,
    observation: Option<backend::file_ops::Observation>,
    tasks: Vec<TransferTask>,
    editors: Vec<EditorSession>,
    expanded: bool,
    visible: bool,
    retired: bool,
    queue_busy: bool,
    queue_error: Option<String>,
    decision: Option<Decision>,
    decision_open: bool,
    modal_previous: Option<FocusHandle>,
    decision_path: Entity<gpui_kit::component::input::InputState>,
    decision_focus: FocusHandle,
    remaining: std::collections::BTreeSet<String>,
    dirty_listings: bool,
    observed: bool,
}
impl EventEmitter<OpenTerminal> for FileWorkspace {}
impl FileWorkspace {
    pub fn new(id: String, w: &mut Window, cx: &mut Context<Self>) -> Self {
        let left = cx.new(|cx| FilePanel::new("left", FileEndpoint::Local, w, cx));
        let right =
            cx.new(|cx| FilePanel::new("right", FileEndpoint::Ssh { connection_id: id }, w, cx));
        for panel in [&left, &right] {
            cx.subscribe(panel, |_, _, event: &OpenTerminal, cx| {
                cx.emit(OpenTerminal {
                    id: event.id.clone(),
                    generation: event.generation,
                    cwd: event.cwd.clone(),
                })
            })
            .detach();
        }
        for (panel, from_left) in [(&left, true), (&right, false)] {
            cx.subscribe(panel, move |p, _, _: &PanelInteracted, cx| {
                let other = if from_left { &p.right } else { &p.left };
                other.update(cx, |p, cx| {
                    if p.context_row.take().is_some() {
                        cx.notify();
                    }
                });
            })
            .detach();
            cx.subscribe_in(panel, w, move |p, _, e: &Requested, w, cx| {
                p.request(from_left, e.0, w, cx)
            })
            .detach();
        }
        let panels = [left.clone(), right.clone()];
        backend::run(
            w,
            cx,
            backend::connections::list,
            move |_, result, w, cx| match result {
                Ok(list) => {
                    for panel in panels {
                        panel.update(cx, |p, cx| {
                            p.connections = list.clone();
                            cx.notify();
                        });
                    }
                }
                Err(e) => crate::feedback::error(e, w, cx),
            },
        );
        backend::run(
            w,
            cx,
            backend::file_ops::observe,
            |p, result, w, cx| match result {
                Ok((observation, events)) if !p.retired => {
                    p.observation = Some(observation);
                    cx.spawn_in(w, async move |view, cx| {
                        while let Ok(event) = events.recv().await {
                            if view
                                .update_in(cx, |p, w, cx| p.apply_update(event, w, cx))
                                .is_err()
                            {
                                break;
                            }
                        }
                    })
                    .detach();
                }
                Ok(_) => {}
                Err(e) => {
                    p.queue_error = Some(e.clone());
                    crate::feedback::error(e, w, cx);
                }
            },
        );
        Self {
            left,
            right,
            split: cx.new(arc_resizable::ResizableState::new),
            dialog: None,
            observation: None,
            tasks: vec![],
            editors: vec![],
            expanded: false,
            visible: true,
            retired: false,
            queue_busy: false,
            queue_error: None,
            decision: None,
            decision_open: false,
            modal_previous: None,
            decision_path: cx.new(|cx| gpui_kit::component::input::InputState::new(w, cx)),
            decision_focus: cx.focus_handle(),
            remaining: Default::default(),
            dirty_listings: false,
            observed: false,
        }
    }
    pub fn retire(&mut self, cx: &mut Context<Self>) {
        self.retired = true;
        self.observation = None;
        self.dialog = None;
        for p in [&self.left, &self.right] {
            p.update(cx, |p, cx| p.retire(cx));
        }
    }
    pub fn visible(&mut self, visible: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.visible = visible;
        if visible {
            self.refresh_changed(w, cx);
            cx.notify();
        }
    }
}
impl Render for FileWorkspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use arc_resizable::{ResizablePanel, ResizablePanels};
        div()
            .id("remote-file-workspace")
            .test_support()
            .size_full()
            .relative()
            .min_w_0()
            .min_h_0()
            .p_2()
            .flex()
            .flex_col()
            .child(
                div().flex_1().min_h_0().child(
                    ResizablePanels::new("remote-file-panels")
                        .fill()
                        .with_state(&self.split)
                        .panel(
                            ResizablePanel::new("left", "左侧文件", 50., self.left.clone())
                                .min_size(260.),
                        )
                        .panel(
                            ResizablePanel::new("right", "右侧文件", 50., self.right.clone())
                                .min_size(260.),
                        ),
                ),
            )
            .child(self.transfers(cx))
            .child(self.editor_sessions(window, cx))
            .children(self.dialog.clone())
            .when(self.decision.is_some(), |d| {
                d.child(self.decision_dialog(cx))
            })
    }
}
