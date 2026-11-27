use gpui_kit::{
    assets::IconName,
    component::{
        button::{Button, ButtonVariants},
        input::{Input, InputState},
        Selectable,
    },
    prelude::*,
    *,
};
pub struct KnowledgePage {
    graph: bool,
    search: Entity<InputState>,
}
impl KnowledgePage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            graph: true,
            search: cx.new(|cx| InputState::new(window, cx).placeholder("搜索知识库")),
        }
    }
}
impl Render for KnowledgePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut modes = div().flex().flex_wrap().gap_2();
        for (id, label, icon, graph) in [
            ("knowledge-graph", "图谱", IconName::Network, true),
            ("knowledge-list", "列表", IconName::List, false),
        ] {
            modes = modes.child(
                Button::new(id)
                    .ghost()
                    .icon(icon)
                    .label(label)
                    .selected(self.graph == graph)
                    .on_click(cx.listener(move |page, _, _, cx| {
                        page.graph = graph;
                        cx.notify();
                    })),
            );
        }
        crate::ui::page("knowledge-page", "知识库", "浏览和管理项目知识。", cx)
            .child(
                Input::new(&self.search)
                    .accessibility_id("knowledge-search")
                    .aria_label("搜索知识库"),
            )
            .child(modes)
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(crate::ui::unavailable(
                        "knowledge-drafts",
                        "待审核",
                        IconName::Inbox,
                    ))
                    .child(crate::ui::unavailable(
                        "knowledge-refresh",
                        "刷新",
                        IconName::RefreshCw,
                    ))
                    .child(crate::ui::unavailable(
                        "knowledge-settings",
                        "设置",
                        IconName::SlidersHorizontal,
                    ))
                    .child(crate::ui::unavailable(
                        "knowledge-new",
                        "新建知识",
                        IconName::Plus,
                    )),
            )
            .child(
                div()
                    .id("knowledge-content")
                    .test_support()
                    .aria_label(if self.graph { "图谱" } else { "列表" })
                    .flex_1()
                    .flex()
                    .flex_col()
                    .child(crate::ui::pending(
                        IconName::BookOpen,
                        "知识数据尚未接入，请使用原桌面端。",
                        cx,
                    )),
            )
    }
}
