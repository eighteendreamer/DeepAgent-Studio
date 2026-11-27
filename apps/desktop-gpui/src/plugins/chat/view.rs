use gpui_kit::{
    assets::IconName,
    component::{
        button::{Button, ButtonVariants},
        input::TextareaState,
        resizable::{h_resizable, resizable_panel, v_resizable, ResizableState},
        ActiveTheme, Selectable,
    },
    prelude::*,
    *,
};

use super::{composer, directory, workspaces};

/// UI-only workspace state. Resizable owns constraints, dragging and remembered sizes.
pub struct ChatPage {
    left: bool,
    right: bool,
    bottom: bool,
    directory_split: Entity<ResizableState>,
    right_split: Entity<ResizableState>,
    bottom_split: Entity<ResizableState>,
    draft: Entity<TextareaState>,
}

impl ChatPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            left: true,
            right: true,
            bottom: true,
            directory_split: cx.new(|_| ResizableState::default()),
            right_split: cx.new(|_| ResizableState::default()),
            bottom_split: cx.new(|_| ResizableState::default()),
            draft: cx.new(|cx| TextareaState::new(window, cx).placeholder("尽管问…")),
        }
    }

    pub fn toggle_directory(&mut self, cx: &mut Context<Self>) {
        self.left = !self.left;
        cx.notify();
    }

    fn toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .h(px(40.))
            .flex_none()
            .flex()
            .justify_end()
            .items_center()
            .px_3()
            .gap_2()
            .child(
                Button::new("toggle-right")
                    .ghost()
                    .icon(IconName::PanelRight)
                    .selected(self.right)
                    .tooltip("展开 / 收起右侧工作区")
                    .on_click(cx.listener(|page, _, _, cx| {
                        page.right = !page.right;
                        cx.notify();
                    })),
            )
            .child(
                Button::new("toggle-bottom")
                    .ghost()
                    .icon(IconName::PanelBottom)
                    .selected(self.bottom)
                    .tooltip("展开 / 收起底部区域")
                    .on_click(cx.listener(|page, _, _, cx| {
                        page.bottom = !page.bottom;
                        cx.notify();
                    })),
            )
    }

    fn main_workspace(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.toolbar(cx))
            .child(
                div().flex_1().min_h_0().child(
                    h_resizable("chat-right-split")
                        .with_state(&self.right_split)
                        .child(
                            resizable_panel()
                                .size_range(px(280.)..Pixels::MAX)
                                .child(composer::surface(&self.draft, cx)),
                        )
                        .child(
                            resizable_panel()
                                .visible(self.right)
                                .size(px(360.))
                                .fixed()
                                .size_range(px(240.)..px(560.))
                                .child(workspaces::right(cx)),
                        ),
                ),
            )
    }
}

impl Render for ChatPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let left = directory::surface(cx).child(
            Button::new("directory-collapse")
                .ghost()
                .icon(IconName::PanelLeft)
                .absolute()
                .right_3()
                .top_3()
                .tooltip("收起左侧工作区")
                .on_click(cx.listener(|page, _, _, cx| page.toggle_directory(cx))),
        );
        let bottom = workspaces::bottom(cx).child(
            Button::new("bottom-close")
                .ghost()
                .icon(IconName::X)
                .absolute()
                .right_2()
                .top_1()
                .tooltip("收起底部区域")
                .on_click(cx.listener(|page, _, _, cx| {
                    page.bottom = false;
                    cx.notify();
                })),
        );
        div()
            .id("chat-page")
            .test_support()
            .size_full()
            .bg(cx.theme().background)
            .child(
                h_resizable("chat-directory-split")
                    .with_state(&self.directory_split)
                    .child(
                        resizable_panel()
                            .visible(self.left)
                            .size(px(280.))
                            .fixed()
                            .size_range(px(200.)..px(420.))
                            .child(left),
                    )
                    .child(
                        resizable_panel().size_range(px(280.)..Pixels::MAX).child(
                            v_resizable("chat-bottom-split")
                                .with_state(&self.bottom_split)
                                .child(
                                    resizable_panel()
                                        .size_range(px(220.)..Pixels::MAX)
                                        .child(self.main_workspace(cx)),
                                )
                                .child(
                                    resizable_panel()
                                        .visible(self.bottom)
                                        .size(px(240.))
                                        .fixed()
                                        .size_range(px(140.)..px(480.))
                                        .child(bottom),
                                ),
                        ),
                    ),
            )
    }
}
