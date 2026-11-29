use gpui_kit::{
    assets::IconName,
    component::{ActiveTheme, Icon},
    prelude::*,
    *,
};

use arc_controls::{Button, ButtonVariant};
pub fn render(
    select_focus: &FocusHandle,
    selected: Option<&deepagent_ssh::SshConnectionDto>,
    details: Option<deepagent_ssh::SshConnectionDetails>,
    cx: &mut Context<super::view::RemotePage>,
) -> impl IntoElement {
    let label = selected
        .map(|item| item.name.clone())
        .unwrap_or_else(|| "选择连接".into());
    div()
        .id("remote-directory")
        .test_support()
        .size_full()
        .bg(cx.theme().sidebar)
        .flex()
        .flex_col()
        .px_3()
        .py_4()
        .gap_4()
        .child(
            Button::new("remote-back")
                .variant(ButtonVariant::Ghost)
                .icon(IconName::ArrowLeft)
                .label("返回主窗口")
                .on_click(|_, window, cx| {
                    window.dispatch_action(Box::new(crate::host::actions::ReturnFromRemote), cx)
                }),
        )
        .child(
            div().w_full().h(px(36.)).flex_shrink_0().child(
                Button::new("remote-select-connection")
                    .variant(ButtonVariant::Ghost)
                    .full_surface()
                    .track_focus(select_focus)
                    .accessibility_label("选择连接")
                    .child(
                        div()
                            .w_full()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(Icon::new(IconName::Server).size_4())
                            .child(div().flex_1().text_left().truncate().child(label))
                            .child(Icon::new(IconName::ChevronDown).size_4()),
                    )
                    .on_click(cx.listener(|p, _, w, cx| p.open_picker(w, cx))),
            ),
        )
        .when_some(details.and_then(|d| d.algorithms), |d, a| {
            d.child(
                div()
                    .id("remote-negotiation")
                    .test_support()
                    .text_size(px(11.))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child("协商信息")
                    .child(format!("密钥交换：{}", a.kex))
                    .child(format!("主机密钥：{}", a.host_key))
                    .child(format!("加密：{}", a.cipher))
                    .child(format!("上行 MAC：{}", a.client_mac))
                    .child(format!("下行 MAC：{}", a.server_mac)),
            )
        })
}
