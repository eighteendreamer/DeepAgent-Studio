use gpui_kit::{
    assets::IconName,
    base::StyledExt as _,
    component::{ActiveTheme, Icon},
    prelude::*,
    *,
};

pub fn render(cx: &App) -> impl IntoElement {
    div()
        .id("remote-empty-state")
        .test_support()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .px_8()
        .child(
            Icon::new(IconName::Server)
                .size(px(40.))
                .text_color(cx.theme().muted_foreground.opacity(0.4)),
        )
        .child(
            div()
                .id("remote-empty-title")
                .test_support()
                .aria_label("未选择连接")
                .mt_4()
                .mb_1p5()
                .text_size(px(15.))
                .font_medium()
                .child("未选择连接"),
        )
        .child(
            div()
                .text_size(px(13.))
                .text_center()
                .text_color(cx.theme().muted_foreground)
                .child("从左侧选择一个 SSH 连接，或新建连接开始浏览远程文件"),
        )
}
