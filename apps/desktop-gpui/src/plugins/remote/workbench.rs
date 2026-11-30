use crate::features::terminal::live::LiveTerminal;
use arc_controls::{Button, ButtonVariant};
use gpui_kit::{assets::IconName, component::ActiveTheme, prelude::*, *};

pub(super) struct Workbench {
    pub key: (String, u64),
    pub terminal: Entity<LiveTerminal>,
    files: bool,
    visible: bool,
    panels: Entity<arc_resizable::ResizableState>,
    file_workspace: Option<Entity<super::files::FileWorkspace>>,
    terminal_key: (String, u64),
    terminal_cwd: String,
    open_request: Option<super::files::OpenTerminal>,
    dialog_focus: FocusHandle,
}
impl Workbench {
    pub fn retire(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(files) = &self.file_workspace {
            files.update(cx, |p, cx| p.retire(cx));
        }
        self.open_request = None;
        self.terminal.update(cx, |p, cx| p.close(w, cx));
    }
    pub fn new(key: (String, u64), w: &mut Window, cx: &mut Context<Self>) -> Self {
        let terminal = cx.new(|cx| LiveTerminal::new(key.0.clone(), key.1, w, cx));
        cx.observe(&terminal, |p, _, cx| {
            if p.visible {
                cx.notify();
            }
        })
        .detach();
        Self {
            terminal_key: key.clone(),
            key,
            terminal,
            files: false,
            visible: true,
            panels: cx.new(arc_resizable::ResizableState::new),
            file_workspace: None,
            terminal_cwd: String::new(),
            open_request: None,
            dialog_focus: cx.focus_handle(),
        }
    }
    pub fn visible(&mut self, visible: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.visible = visible;
        if let Some(files) = &self.file_workspace {
            files.update(cx, |p, cx| p.visible(visible && self.files, w, cx));
        }
        if !visible {
            self.open_request = None;
        }
        self.terminal
            .update(cx, |p, cx| p.visible(visible && !self.files, w, cx));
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
                    p.open_request = Some(super::files::OpenTerminal {
                        id: event.id.clone(),
                        generation: event.generation,
                        cwd: event.cwd.clone(),
                    });
                    p.dialog_focus.focus(w, cx);
                    cx.notify();
                },
            )
            .detach();
            self.file_workspace = Some(workspace);
        }
        self.files = files;
        if let Some(workspace) = &self.file_workspace {
            workspace.update(cx, |p, cx| p.visible(self.visible && files, w, cx));
        }
        self.terminal
            .update(cx, |p, cx| p.visible(!files && self.visible, w, cx));
        cx.notify();
    }
    fn reopen(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.terminal.read(cx).stopped() {
            return;
        }
        self.replace_terminal(w, cx);
    }
    fn replace_terminal(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.terminal.update(cx, |p, cx| p.close(w, cx));
        let next = cx.new(|cx| {
            LiveTerminal::new_at(
                self.terminal_key.0.clone(),
                self.terminal_key.1,
                self.terminal_cwd.clone(),
                w,
                cx,
            )
        });
        cx.observe(&next, |p, _, cx| {
            if p.visible {
                cx.notify();
            }
        })
        .detach();
        next.update(cx, |p, cx| p.visible(self.visible && !self.files, w, cx));
        self.terminal = next;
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
                    .when(self.terminal.read(cx).stopped(), |d| {
                        d.child(
                            Button::new("remote-reopen-terminal")
                                .variant(ButtonVariant::Ghost)
                                .label("重新打开终端")
                                .on_click(cx.listener(|p, _, w, cx| p.reopen(w, cx))),
                        )
                    })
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
                    .when(!self.files, |d| {
                        d.child(
                            arc_resizable::ResizablePanels::new("remote-terminal-panels")
                                .fill()
                                .with_state(&self.panels)
                                .panel(arc_resizable::ResizablePanel::new(
                                    "terminal",
                                    "SSH 终端",
                                    100.,
                                    self.terminal.clone(),
                                )),
                        )
                    }),
            )
            .when_some(self.open_request.as_ref(), |d, request| {
                let close = cx.entity().downgrade();
                d.child(
                    arc_controls::Dialog::new(
                        "file-open-terminal-dialog",
                        "在此打开终端",
                        div()
                            .child("关闭当前单终端，并在以下目录打开新的 SSH 终端？")
                            .child(div().mt_2().child(request.cwd.clone())),
                        self.dialog_focus.clone(),
                        move |_, cx| {
                            let _ = close.update(cx, |p, cx| {
                                p.open_request = None;
                                cx.notify();
                            });
                        },
                    )
                    .footer(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                Button::new("file-open-terminal-cancel")
                                    .variant(ButtonVariant::Secondary)
                                    .label("取消")
                                    .on_click(cx.listener(|p, _, _, cx| {
                                        p.open_request = None;
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Button::new("file-open-terminal-confirm")
                                    .label("打开终端")
                                    .on_click(cx.listener(|p, _, w, cx| {
                                        if let Some(request) = p.open_request.take() {
                                            p.terminal_key = (request.id, request.generation);
                                            p.terminal_cwd = request.cwd;
                                            p.replace_terminal(w, cx);
                                            p.tab(false, w, cx);
                                        }
                                    })),
                            ),
                    ),
                )
            })
    }
}
