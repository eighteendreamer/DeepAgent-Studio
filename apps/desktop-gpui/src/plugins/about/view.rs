use gpui_kit::{
    base::StyledExt as _,
    component::{button::Button, ActiveTheme},
    prelude::*,
    *,
};

use crate::host::actions::{dispatch, HostAction};

pub struct AboutPage;

impl Render for AboutPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        div()
            .id("about-page")
            .size_full()
            .overflow_y_scroll()
            .p_10()
            .child(
                div()
                    .max_w(px(700.))
                    .mx_auto()
                    .flex()
                    .flex_col()
                    .gap_6()
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .justify_between()
                            .gap_4()
                            .child(div().text_2xl().font_semibold().child("DeepAgent Studio"))
                            .child(
                                div()
                                    .id("about-version")
                                    .test_support()
                                    .aria_label(concat!("v", env!("DEEPAGENT_PRODUCT_VERSION")))
                                    .text_xs()
                                    .text_color(muted)
                                    .child(concat!("v", env!("DEEPAGENT_PRODUCT_VERSION"))),
                            ),
                    )
                    .child(
                        div()
                            .text_lg()
                            .font_semibold()
                            .child(env!("DEEPAGENT_ABOUT_TITLE")),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(muted)
                            .child(env!("DEEPAGENT_ABOUT_DESCRIPTION")),
                    )
                    .child(div().text_lg().font_semibold().child("当前预览技术栈"))
                    .children(
                        [
                            ("GPUI Kit", "0.11.0 · 原生界面"),
                            ("Rust", "stable · 页面插件宿主"),
                            ("DeepSeek API", "现有模型层，尚未接入本预览"),
                            ("SQLite + MCP", "现有持久化与工具扩展，尚未接入本预览"),
                        ]
                        .into_iter()
                        .map(|(name, detail)| {
                            div()
                                .flex()
                                .justify_between()
                                .gap_4()
                                .text_sm()
                                .child(name)
                                .child(div().text_xs().text_color(muted).child(detail))
                        }),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .child(
                                Button::new("about-copy-repository")
                                    .label("复制项目地址")
                                    .on_click(|_, window, cx| {
                                        dispatch(HostAction::CopyProjectUrl, window, cx)
                                    }),
                            )
                            .child(
                                Button::new("about-open-repository")
                                    .label("GitHub 项目")
                                    .on_click(|_, window, cx| {
                                        dispatch(HostAction::OpenProjectUrl, window, cx)
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .border_t_1()
                            .border_color(cx.theme().border)
                            .pt_6()
                            .text_xs()
                            .text_color(muted)
                            .child("关于页迁移中：开发者信息、联系与支持弹窗仍使用旧桌面端。"),
                    ),
            )
    }
}
