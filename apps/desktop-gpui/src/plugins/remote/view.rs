use super::{empty_state, sidebar};
use gpui_kit::{component::resizable::ResizableState, prelude::*, *};

pub struct RemotePage {
    sidebar_open: bool,
    split: Entity<ResizableState>,
    select_focus: FocusHandle,
}
impl RemotePage {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            sidebar_open: true,
            split: cx.new(|_| ResizableState::default()),
            select_focus: cx.focus_handle(),
        }
    }
    pub fn toggle_directory(&mut self, cx: &mut Context<Self>) {
        self.sidebar_open = !self.sidebar_open;
        cx.notify();
    }
}
impl Render for RemotePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().id("remote-page").test_support().size_full().child(
            crate::ui::sidebar_layout::SidebarLayout {
                id: "remote-split",
                state: self.split.clone(),
                open: self.sidebar_open,
                initial_width: px(240.),
                width_range: px(200.)..px(420.),
                min_content_width: px(240.),
                sidebar: sidebar::render(&self.select_focus, cx).into_any_element(),
                content: empty_state::render(cx).into_any_element(),
            },
        )
    }
}
