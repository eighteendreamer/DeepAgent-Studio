use super::{flow, form, importer, view::ConnectionsPage};
use arc_controls::{Button, ButtonSize, ButtonVariant};
use deepagent_ssh::{SshConnectionDto, SshStatus};
use gpui_kit::{base::StyledExt as _, component::ActiveTheme, prelude::*, *};

/// Same Font Awesome paths as the original desktop, embedded in StudioAssets.
fn device_icon(name: &'static str, width: f32, height: f32, color: Hsla) -> impl IntoElement {
    svg()
        .path(format!("connection-icons/{name}.svg"))
        .w(px(width))
        .h(px(height))
        .text_color(color)
        .flex_shrink_0()
}

impl ConnectionsPage {
    fn add_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        Button::new("ssh-create")
            .size(ButtonSize::Sm)
            .label("添加")
            .disabled(self.busy)
            .on_click(cx.listener(|p, _, w, cx| {
                form::open(None, cx.entity().downgrade(), p.dialogs.clone(), w, cx)
            }))
    }

    fn import_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        Button::new("ssh-import")
            .size(ButtonSize::Sm)
            .variant(ButtonVariant::Ghost)
            .label("导入 OpenSSH 配置")
            .disabled(self.busy)
            .on_click(cx.listener(|p, _, w, cx| {
                importer::open(cx.entity().downgrade(), p.dialogs.clone(), w, cx)
            }))
    }

    fn connection(
        &self,
        i: usize,
        c: &SshConnectionDto,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let id = c.id.clone();
        let testing = self.testing.as_ref() == Some(&c.id);
        let (status, color) = match c.status {
            SshStatus::Connected => ("在线", cx.theme().success),
            SshStatus::Connecting => ("检查中", cx.theme().muted_foreground),
            SshStatus::Error => ("未在线", cx.theme().danger),
            SshStatus::Disconnected => ("未连接", cx.theme().muted_foreground),
        };
        div()
            .id(("ssh-connection", i))
            .test_support()
            .w_full()
            .py(px(16.))
            .border_b_1()
            .border_color(cx.theme().border)
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .child(
                div()
                    .flex_1()
                    .min_w(px(150.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        div()
                            .w(px(24.))
                            .flex_shrink_0()
                            .text_color(cx.theme().muted_foreground)
                            .child(device_icon("server", 18., 18., cx.theme().muted_foreground)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(13.))
                            .child(div().font_medium().child(c.name.clone()))
                            .child(
                                div()
                                    .mt(px(4.))
                                    .text_size(px(12.))
                                    .text_color(cx.theme().muted_foreground)
                                    .child(format!("{}@{}:{}", c.username, c.host, c.port)),
                            )
                            .child(
                                div()
                                    .id(("ssh-status", i))
                                    .test_support()
                                    .mt(px(3.))
                                    .text_size(px(12.))
                                    .text_color(color)
                                    .child(if testing { "检查中…" } else { status }),
                            )
                            .when_some(c.last_error.clone(), |d, e| {
                                d.child(
                                    div()
                                        .mt(px(4.))
                                        .text_size(px(11.))
                                        .text_color(cx.theme().danger)
                                        .child(e),
                                )
                            }),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        Button::new(("ssh-test", i))
                            .size(ButtonSize::Sm)
                            .variant(ButtonVariant::Secondary)
                            .label(if testing { "测试中…" } else { "测试" })
                            .disabled(self.busy || self.testing.is_some())
                            .on_click(cx.listener(move |p, _, w, cx| {
                                p.testing = Some(id.clone());
                                p.flow = Some(flow::start(
                                    id.clone(),
                                    cx.entity().downgrade(),
                                    p.dialogs.clone(),
                                    w,
                                    cx,
                                ));
                                cx.notify();
                            })),
                    )
                    .child(super::row_actions::menu(
                        i,
                        c.clone(),
                        self.busy || testing,
                        cx,
                    )),
            )
    }
}

impl Render for ConnectionsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let empty = self.items.is_empty();
        let mut list = div().w_full().flex().flex_col();
        for (i, c) in self.items.iter().enumerate() {
            list = list.child(self.connection(i, c, cx));
        }
        div()
            .id("settings-connections")
            .test_support()
            .relative()
            .size_full()
            .bg(crate::theme::workspace(cx))
            .text_color(cx.theme().foreground)
            .child(
                div()
                    .id("connections-scroll")
                    .test_support()
                    .size_full()
                    .overflow_y_scroll()
                    .p(px(32.))
                    .child(
                        div()
                            .id("connections-content")
                            .test_support()
                            .w_full()
                            .max_w(px(700.))
                            .mx_auto()
                            .pb(px(80.))
                            .child(
                                div()
                                    .mb(px(32.))
                                    .text_size(px(24.))
                                    .font_semibold()
                                    .child("连接"),
                            )
                            .child(
                                div()
                                    .id("ssh-section-header")
                                    .test_support()
                                    .w_full()
                                    .min_h(px(44.))
                                    .pb(px(12.))
                                    .border_b_1()
                                    .border_color(cx.theme().border)
                                    .flex()
                                    .flex_wrap()
                                    .justify_between()
                                    .items_center()
                                    .gap(px(12.))
                                    .child(
                                        div()
                                            .text_size(px(13.))
                                            .font_medium()
                                            .child("来自此电脑的 SSH 连接"),
                                    )
                                    .when(!empty, |d| {
                                        d.child(
                                            div()
                                                .flex()
                                                .flex_wrap()
                                                .items_center()
                                                .gap(px(8.))
                                                .child(self.import_button(cx))
                                                .child(self.add_button(cx)),
                                        )
                                    }),
                            )
                            .when_some(self.error.clone(), |d, e| {
                                d.child(
                                    div()
                                        .mt(px(12.))
                                        .text_color(cx.theme().danger)
                                        .child(e)
                                        .child(
                                            Button::new("ssh-retry")
                                                .variant(ButtonVariant::Ghost)
                                                .label("重试")
                                                .disabled(self.busy)
                                                .on_click(cx.listener(|p, _, w, cx| p.load(w, cx))),
                                        ),
                                )
                            })
                            .when(empty, |d| {
                                d.child(
                                    div()
                                        .id("ssh-empty")
                                        .test_support()
                                        .w_full()
                                        .py(px(28.))
                                        .flex()
                                        .flex_col()
                                        .items_center()
                                        .gap(px(16.))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(6.))
                                                .child(device_icon(
                                                    "laptop",
                                                    26.,
                                                    21.,
                                                    cx.theme().foreground,
                                                ))
                                                .child(
                                                    div()
                                                        .text_size(px(13.))
                                                        .text_color(cx.theme().muted_foreground)
                                                        .child("···"),
                                                )
                                                .child(device_icon(
                                                    "server",
                                                    21.,
                                                    21.,
                                                    cx.theme().foreground,
                                                )),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(13.))
                                                .text_color(cx.theme().muted_foreground)
                                                .child(if self.busy {
                                                    "读取中…"
                                                } else {
                                                    "通过 SSH 连接到远程设备"
                                                }),
                                        )
                                        .child(
                                            div()
                                                .w_full()
                                                .flex()
                                                .justify_center()
                                                .child(self.add_button(cx)),
                                        )
                                        .child(
                                            div()
                                                .w_full()
                                                .flex()
                                                .justify_center()
                                                .child(self.import_button(cx)),
                                        ),
                                )
                            })
                            .child(list),
                    ),
            )
            .child(self.dialogs.clone())
    }
}
