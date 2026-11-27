use super::{empty_state, sidebar};
use arc_resizable::ResizableState;
use gpui_kit::{prelude::*, *};

pub struct RemotePage {
    split: Entity<ResizableState>,
    select_focus: FocusHandle,
}
impl RemotePage {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            split: cx.new(ResizableState::new),
            select_focus: cx.focus_handle(),
        }
    }
    pub fn toggle_directory(&mut self, cx: &mut Context<Self>) {
        self.split.update(cx, |state, cx| state.toggle(0, cx));
        cx.notify();
    }
}
impl Render for RemotePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().id("remote-page").test_support().size_full().child(
            crate::ui::sidebar_layout::SidebarLayout {
                id: "remote-split",
                state: self.split.clone(),
                initial_width: px(240.),
                default_collapsed: false,
                width_range: px(200.)..px(420.),
                min_content_width: px(240.),
                sidebar: sidebar::render(&self.select_focus, cx).into_any_element(),
                content: empty_state::render(cx).into_any_element(),
            },
        )
    }
}
