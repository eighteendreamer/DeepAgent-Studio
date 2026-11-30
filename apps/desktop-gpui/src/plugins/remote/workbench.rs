//! Remote page composition. Terminal layout/session behavior lives in terminals/.
use arc_controls::{Button, ButtonVariant};
use gpui_kit::{assets::IconName, component::ActiveTheme, prelude::*, *};
pub(super) struct Workbench {
    pub key: (String, u64),
    pub terminals: Entity<super::terminals::Workspace>,
    files: bool,
    visible: bool,
    file_workspace: Option<Entity<super::files::FileWorkspace>>,
}
impl Workbench {
    pub fn new(key: (String, u64), w: &mut Window, cx: &mut Context<Self>) -> Self {
        let terminals = cx.new(|cx| super::terminals::Workspace::new(key.clone(), w, cx));
        cx.observe(&terminals, |p, _, cx| {
            if p.visible && !p.files {
                cx.notify();
            }
        })
        .detach();
        Self {
            key,
            terminals,
            files: false,
            visible: true,
            file_workspace: None,
        }
    }
    pub fn retire(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(files) = &self.file_workspace {
            files.update(cx, |p, cx| p.retire(cx));
        }
        self.terminals.update(cx, |p, cx| p.retire(w, cx));
    }
    pub fn visible(&mut self, visible: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.visible = visible;
        self.terminals
            .update(cx, |p, cx| p.visible(visible && !self.files, w, cx));
        if let Some(files) = &self.file_workspace {
            files.update(cx, |p, cx| p.visible(visible && self.files, w, cx));
        }
        if visible {
            cx.notify();
        }
    }
    fn tab(&mut self, files: bool, w: &mut Window, cx: &mut Context<Self>) {
        if files && self.file_workspace.is_none() {
            let workspace =
                cx.new(|cx| super::files::FileWorkspace::new(self.key.0.clone(), w, cx));
            cx.subscribe_in(
                &workspace,
                w,
                |p, _, event: &super::files::OpenTerminal, w, cx| {
                    p.terminals.update(cx, |p, cx| {
                        p.add_at(
                            event.id.clone(),
                            event.generation,
                            event.cwd.clone(),
                            None,
                            w,
                            cx,
                        )
                    });
                    p.tab(false, w, cx);
                },
            )
            .detach();
            self.file_workspace = Some(workspace);
        }
        self.files = files;
        self.visible(self.visible, w, cx);
        cx.notify();
    }
}
impl Render for Workbench {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("remote-workbench")
            .test_support()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .child(
                div()
                    .h(px(34.))
                    .flex_shrink_0()
                    .flex()
                    .items_center()
                    .gap_1()
                    .px_1p5()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        Button::new("remote-files-tab")
                            .variant(if self.files {
                                ButtonVariant::Secondary
                            } else {
                                ButtonVariant::Ghost
                            })
                            .label("文件工作台")
                            .on_click(cx.listener(|p, _, w, cx| p.tab(true, w, cx))),
                    )
                    .child(
                        Button::new("remote-terminal-tab")
                            .variant(if self.files {
                                ButtonVariant::Ghost
                            } else {
                                ButtonVariant::Secondary
                            })
                            .icon(IconName::SquareTerminal)
                            .label("终端")
                            .on_click(cx.listener(|p, _, w, cx| p.tab(false, w, cx))),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .when(self.files, |d| d.children(self.file_workspace.clone()))
                    .when(!self.files, |d| d.child(self.terminals.clone())),
            )
    }
}
