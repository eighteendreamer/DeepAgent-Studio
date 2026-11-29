use gpui_kit::{
    assets::IconName,
    base::StyledExt as _,
    component::{ActiveTheme, Icon},
    prelude::*,
    *,
};

pub fn render(selected: Option<&deepagent_ssh::SshConnectionDto>, cx: &App) -> impl IntoElement {
    let title = selected
        .map(|item| format!("已选择 {}", item.name))
        .unwrap_or_else(|| "未选择连接".into());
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
                .aria_label(title.clone())
                .mt_4()
                .mb_1p5()
                .text_size(px(15.))
                .font_medium()
                .child(title),
        )
        .child(
            div()
                .text_size(px(13.))
                .text_center()
                .text_color(cx.theme().muted_foreground)
                .child(if selected.is_some() {
                    "连接配置已选择，主机核验与终端工作台将在下一阶段接入"
                } else {
                    "从左侧选择一个 SSH 连接，或新建连接开始浏览远程文件"
                }),
        )
}
