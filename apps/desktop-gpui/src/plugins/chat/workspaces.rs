use gpui_kit::{
    assets::IconName,
    base::Disableable as _,
    component::{
        button::{Button, ButtonVariants},
        ActiveTheme, Icon,
    },
    prelude::*,
    *,
};

pub fn right(cx: &App) -> impl IntoElement {
    div()
        .id("chat-right-workspace")
        .text_color(cx.theme().foreground)
        .test_support()
        .size_full()
        .overflow_y_scroll()
        .px_6()
        .py_8()
        .flex()
        .flex_col()
        .gap_4()
        .children(
            [
                ("browser", IconName::Compass, "浏览器", "Ctrl+T"),
                ("files", IconName::Folder, "文件", "Ctrl+P"),
                ("recording", IconName::Mic, "会议记录", ""),
                ("office", IconName::FileText, "Office Preview", ""),
                ("map", IconName::Network, "项目地图", ""),
                (
                    "side-chat",
                    IconName::MessageSquare,
                    "侧边聊天",
                    "Ctrl+Alt+S",
                ),
                ("terminal", IconName::SquareTerminal, "终端", ""),
                ("canvas", IconName::LayoutGrid, "工作画布", ""),
            ]
            .into_iter()
            .map(|(id, icon, title, shortcut)| {
                Button::new(id)
                    .ghost()
                    .h(px(38.))
                    .w_full()
                    .disabled(true)
                    .text_color(cx.theme().muted_foreground)
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .gap_4()
                            .child(Icon::new(icon).size_5())
                            .child(title)
                            .child(div().flex_1())
                            .child(div().text_xs().child(shortcut)),
                    )
                    .tooltip("工作区插槽已建立，功能待迁移")
            }),
        )
}

pub fn bottom(cx: &App) -> impl IntoElement + ParentElement {
    div()
        .id("chat-bottom-workspace")
        .test_support()
        .relative()
        .size_full()
        .flex()
        .flex_col()
        .child(
            div()
                .h(px(36.))
                .flex_none()
                .border_b_1()
                .border_color(cx.theme().border)
                .px_3()
                .flex()
                .items_center()
                .gap_2()
                .child(Icon::new(IconName::SquareTerminal).size_4())
                .child(div().text_sm().child("终端")),
        )
        .child(
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("终端区域 · 尚未接入终端会话"),
        )
}
