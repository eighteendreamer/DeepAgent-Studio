use gpui_kit::{
    assets::IconName,
    component::{
        resizable::{h_resizable, resizable_panel, ResizableState},
        ActiveTheme,
    },
    prelude::*,
    *,
};
pub struct RemotePage {
    sidebar_open: bool,
    split: Entity<ResizableState>,
}
impl RemotePage {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            sidebar_open: true,
            split: cx.new(|_| ResizableState::default()),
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
            h_resizable("remote-split")
                .with_state(&self.split)
                .child(
                    resizable_panel()
                        .visible(self.sidebar_open)
                        .size(px(240.))
                        .fixed()
                        .size_range(px(200.)..px(420.))
                        .child(
                            div()
                                .id("remote-directory")
                                .test_support()
                                .size_full()
                                .bg(cx.theme().sidebar)
                                .flex()
                                .flex_col()
                                .p_4()
                                .gap_4()
                                .child("远程连接")
                                .child(crate::ui::unavailable(
                                    "remote-manage",
                                    "管理连接",
                                    IconName::Settings,
                                ))
                                .child(
                                    div()
                                        .text_sm()
                                        .text_color(cx.theme().muted_foreground)
                                        .child("连接列表尚未接入"),
                                ),
                        ),
                )
                .child(
                    resizable_panel().size_range(px(240.)..Pixels::MAX).child(
                        crate::ui::pending(
                            IconName::Server,
                            "远程连接尚未接入，请使用原桌面端。",
                            cx,
                        )
                        .size_full(),
                    ),
                ),
        )
    }
}
