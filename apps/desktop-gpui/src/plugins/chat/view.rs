use arc_resizable::{ResizablePanel, ResizablePanels, ResizableState};
use gpui_kit::{
    assets::IconName,
    component::{
        button::{Button, ButtonVariants},
        input::TextareaState,
        Selectable,
    },
    prelude::*,
    *,
};

use super::{composer, workspaces};

/// UI-only workspace state. Resizable owns constraints, dragging and remembered sizes.
pub struct ChatPage {
    right_split: Entity<ResizableState>,
    bottom_split: Entity<ResizableState>,
    draft: Entity<TextareaState>,
}

impl ChatPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            right_split: cx.new(ResizableState::new),
            bottom_split: cx.new(ResizableState::new),
            draft: cx.new(|cx| TextareaState::new(window, cx).placeholder("尽管问…")),
        }
    }

    pub fn focus_composer(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.draft.update(cx, |draft, cx| draft.focus(window, cx));
    }
    pub fn compose_automation(&self, w: &mut Window, cx: &mut Context<Self>) {
        let copy: serde_json::Value =
            serde_json::from_str(include_str!("../../../../desktop/src/locales/zh.json"))
                .expect("existing locale");
        let prompt = copy["automationView"]["chatPrompt"]
            .as_str()
            .expect("original automation prompt");
        self.draft.update(cx, |draft, cx| {
            draft.set_value(prompt, w, cx);
            draft.focus(w, cx);
        });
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
                    .selected(self.right_split.read(cx).is_open(1))
                    .tooltip("展开 / 收起右侧工作区")
                    .on_click(cx.listener(|page, _, _, cx| {
                        page.right_split.update(cx, |state, cx| state.toggle(1, cx));
                        cx.notify();
                    })),
            )
            .child(
                Button::new("toggle-bottom")
                    .ghost()
                    .icon(IconName::PanelBottom)
                    .selected(self.bottom_split.read(cx).is_open(1))
                    .tooltip("展开 / 收起底部区域")
                    .on_click(cx.listener(|page, _, _, cx| {
                        page.bottom_split
                            .update(cx, |state, cx| state.toggle(1, cx));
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
                    ResizablePanels::new("chat-right-split")
                        .fill()
                        .with_state(&self.right_split)
                        .panel(
                            ResizablePanel::new(
                                "conversation",
                                "对话",
                                70.,
                                composer::surface(&self.draft, cx),
                            )
                            .min_size(280.),
                        )
                        .panel(
                            ResizablePanel::new("right", "右侧工作区", 30., workspaces::right(cx))
                                .size_pixels(360.)
                                .min_size(240.)
                                .max_size(560.)
                                .collapsible(true)
                                .default_collapsed(true),
                        ),
                ),
            )
    }
}

impl Render for ChatPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bottom = workspaces::bottom(cx).child(
            Button::new("bottom-close")
                .ghost()
                .icon(IconName::X)
                .absolute()
                .right_2()
                .top_1()
                .tooltip("收起底部区域")
                .on_click(cx.listener(|page, _, _, cx| {
                    page.bottom_split
                        .update(cx, |state, cx| state.set_open(1, false, cx));
                    cx.notify();
                })),
        );
        div()
            .id("chat-page")
            .test_support()
            .size_full()
            .bg(crate::theme::workspace(cx))
            .child(
                ResizablePanels::new("chat-bottom-split")
                    .vertical()
                    .fill()
                    .with_state(&self.bottom_split)
                    .panel(
                        ResizablePanel::new(
                            "upper",
                            "对话与右侧工作区",
                            70.,
                            self.main_workspace(cx),
                        )
                        .min_size(220.),
                    )
                    .panel(
                        ResizablePanel::new("terminal", "底部终端", 30., bottom)
                            .size_pixels(240.)
                            .min_size(140.)
                            .max_size(480.)
                            .collapsible(true)
                            .default_collapsed(true),
                    ),
            )
    }
}
