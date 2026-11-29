use crate::features::terminal::live::LiveTerminal;
use arc_controls::{Button, ButtonVariant};
use gpui_kit::{assets::IconName, component::ActiveTheme, prelude::*, *};

pub(super) struct Workbench {
    pub key: (String, u64),
    pub terminal: Entity<LiveTerminal>,
    files: bool,
    visible: bool,
    panels: Entity<arc_resizable::ResizableState>,
}
impl Workbench {
    pub fn retire(&mut self, w: &mut Window, cx: &mut Context<Self>) {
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
            key,
            terminal,
            files: false,
            visible: true,
            panels: cx.new(arc_resizable::ResizableState::new),
        }
    }
    pub fn visible(&mut self, visible: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.visible = visible;
        self.terminal
            .update(cx, |p, cx| p.visible(visible && !self.files, w, cx));
        if visible {
            cx.notify();
        }
    }
    fn tab(&mut self, files: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.files = files;
        self.terminal
            .update(cx, |p, cx| p.visible(!files && self.visible, w, cx));
        cx.notify();
    }
    fn reopen(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.terminal.read(cx).stopped() {
            return;
        }
        let next = cx.new(|cx| LiveTerminal::new(self.key.0.clone(), self.key.1, w, cx));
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
                    .when(self.files, |d| {
                        d.child(crate::ui::pending(
                            IconName::Folder,
                            "文件工作台待下一阶段迁移",
                            cx,
                        ))
                    })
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
    }
}
