use gpui_kit::{
    assets::IconName,
    base::StyledExt as _,
    component::{ActiveTheme, Icon},
    prelude::*,
    *,
};

use crate::features::ssh_connections::ConnectionPhase;
use arc_controls::{Button, ButtonVariant};
pub fn render(
    selected: Option<&deepagent_ssh::SshConnectionDto>,
    phase: ConnectionPhase,
    error: Option<String>,
    cx: &mut Context<super::view::RemotePage>,
) -> impl IntoElement {
    let title = match phase {
        ConnectionPhase::Idle => "未选择连接",
        ConnectionPhase::Connecting => "正在连接…",
        ConnectionPhase::HostVerification => "等待核验主机身份",
        ConnectionPhase::Authentication => "等待身份认证",
        ConnectionPhase::Connected => "连接成功",
        ConnectionPhase::Failed => "连接失败",
        ConnectionPhase::Cancelled => "已取消连接",
        ConnectionPhase::Disconnected => "连接已断开",
    };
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
                .aria_label(title)
                .mt_4()
                .mb_1p5()
                .text_size(px(15.))
                .font_medium()
                .child(title),
        )
        .when_some(selected, |d, connection| {
            d.child(
                div()
                    .id("remote-connection-name")
                    .test_support()
                    .aria_label(connection.name.clone())
                    .text_sm()
                    .child(format!(
                        "{} · {}@{}:{}",
                        connection.name, connection.username, connection.host, connection.port
                    )),
            )
        })
        .child(
            div()
                .text_size(px(13.))
                .text_center()
                .text_color(cx.theme().muted_foreground)
                .child(if phase == ConnectionPhase::Connected {
                    "SSH 已连接，终端与文件工作台将在后续阶段接入"
                } else if selected.is_some() {
                    ""
                } else {
                    "从左侧选择一个 SSH 连接，或新建连接开始浏览远程文件"
                }),
        )
        .when_some(error, |d, error| {
            d.child(
                div()
                    .id("remote-connection-error")
                    .test_support()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(error),
            )
        })
        .when(phase.pending(), |d| {
            d.child(
                div().w_full().mt_3().flex().justify_center().child(
                    Button::new("remote-cancel-connection")
                        .variant(ButtonVariant::Secondary)
                        .label("取消连接")
                        .on_click(cx.listener(|p, _, w, cx| p.cancel(w, cx))),
                ),
            )
        })
        .when(
            matches!(
                phase,
                ConnectionPhase::Failed
                    | ConnectionPhase::Cancelled
                    | ConnectionPhase::Disconnected
            ),
            |d| {
                d.child(
                    div().w_full().mt_3().flex().justify_center().child(
                        Button::new("remote-retry-connection")
                            .label("重新连接")
                            .on_click(cx.listener(|p, _, w, cx| p.retry(w, cx))),
                    ),
                )
            },
        )
}
