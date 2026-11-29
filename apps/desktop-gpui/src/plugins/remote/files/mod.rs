mod model;
mod panel;
#[cfg(test)]
mod tests;
mod view;
use crate::backend::{self, files::FileEndpoint};
use gpui_kit::{prelude::*, *};
use panel::FilePanel;

pub struct OpenTerminal {
    pub id: String,
    pub generation: u64,
    pub cwd: String,
}
pub(super) struct FileWorkspace {
    left: Entity<FilePanel>,
    right: Entity<FilePanel>,
    split: Entity<arc_resizable::ResizableState>,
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
        Self {
            left,
            right,
            split: cx.new(arc_resizable::ResizableState::new),
        }
    }
    pub fn retire(&mut self, cx: &mut Context<Self>) {
        for p in [&self.left, &self.right] {
            p.update(cx, |p, cx| p.retire(cx));
        }
    }
}
impl Render for FileWorkspace {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        use arc_resizable::{ResizablePanel, ResizablePanels};
        div()
            .id("remote-file-workspace")
            .test_support()
            .size_full()
            .relative()
            .min_w_0()
            .min_h_0()
            .p_2()
            .child(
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
            )
    }
}
