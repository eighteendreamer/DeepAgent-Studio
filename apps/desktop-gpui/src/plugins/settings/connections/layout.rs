use super::{fields as f, flow, form, importer, trust, view::ConnectionsPage};
use arc_controls::{Button, ButtonSize, ButtonVariant};
use arc_gpui::ui::{Badge, BadgeSize, BadgeTone};
use deepagent_ssh::{SshConnectionDto, SshStatus};
use gpui_kit::{
    assets::IconName,
    base::StyledExt as _,
    component::{ActiveTheme, Icon},
    prelude::*,
    *,
};

impl ConnectionsPage {
    fn connection(
        &self,
        i: usize,
        c: &SshConnectionDto,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let edit = c.clone();
        let trust = c.clone();
        let id = c.id.clone();
        let remove = c.id.clone();
        let testing = self.testing.as_ref() == Some(&c.id);
        let (label, tone) = match c.status {
            SshStatus::Connected => ("在线", BadgeTone::Success),
            SshStatus::Connecting => ("检查中", BadgeTone::Warning),
            SshStatus::Error => ("未在线", BadgeTone::Danger),
            SshStatus::Disconnected => ("未知", BadgeTone::Neutral),
        };
        f::card(cx)
            .id(("ssh-connection", i))
            .test_support()
            .p(px(16.))
            .gap(px(12.))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_between()
                    .items_start()
                    .gap(px(16.))
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(160.))
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .child(
                                div()
                                    .size(px(32.))
                                    .flex_shrink_0()
                                    .rounded(px(8.))
                                    .bg(cx.theme().muted)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(Icon::new(IconName::Server).size(px(16.))),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(
                                        div()
                                            .text_size(px(13.))
                                            .font_medium()
                                            .child(c.name.clone()),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .text_color(cx.theme().muted_foreground)
                                            .child(format!("{}@{}:{}", c.username, c.host, c.port)),
                                    )
                                    .when_some(c.last_error.clone(), |d, e| {
                                        d.child(
                                            div()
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
                                Badge::new(
                                    ("ssh-status", i),
                                    if testing { "检查中" } else { label },
                                )
                                .tone(if testing { BadgeTone::Warning } else { tone })
                                .size(BadgeSize::Sm)
                                .pill(true),
                            )
                            .child(
                                Button::new(("ssh-test", i))
                                    .size(ButtonSize::Sm)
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
                            .child(
                                Button::new(("ssh-edit", i))
                                    .size(ButtonSize::Sm)
                                    .variant(ButtonVariant::Secondary)
                                    .label("编辑")
                                    .disabled(self.busy || testing)
                                    .on_click(cx.listener(move |p, _, w, cx| {
                                        form::open(
                                            Some(edit.clone()),
                                            cx.entity().downgrade(),
                                            p.dialogs.clone(),
                                            w,
                                            cx,
                                        )
                                    })),
                            )
                            .child(
                                Button::new(("ssh-delete", i))
                                    .size(ButtonSize::Sm)
                                    .variant(ButtonVariant::Danger)
                                    .label("删除")
                                    .disabled(self.busy || testing)
                                    .on_click(cx.listener(move |p, _, w, cx| {
                                        p.remove(remove.clone(), w, cx)
                                    })),
                            ),
                    ),
            )
            .child(
                Button::new(("ssh-trust", i))
                    .variant(ButtonVariant::Secondary)
                    .label("主机信任")
                    .disabled(self.busy || testing)
                    .on_click(cx.listener(move |p, _, w, cx| {
                        trust::open(
                            trust.clone(),
                            cx.entity().downgrade(),
                            p.dialogs.clone(),
                            w,
                            cx,
                        )
                    })),
            )
    }
}
impl Render for ConnectionsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut list = div().flex().flex_col().gap(px(12.));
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
                                    .mb(px(16.))
                                    .text_size(px(13.))
                                    .font_medium()
                                    .child("SSH 连接"),
                            )
                            .when_some(self.error.clone(), |d, e| {
                                d.child(
                                    div()
                                        .mb(px(12.))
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
                            .when(self.items.is_empty(), |d| {
                                d.child(
                                    f::card(cx)
                                        .p(px(40.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(8.))
                                                .child(Icon::new(IconName::Laptop))
                                                .child(if self.busy {
                                                    "读取中…"
                                                } else {
                                                    "…"
                                                })
                                                .child(Icon::new(IconName::Server)),
                                        ),
                                )
                            })
                            .child(list)
                            .child(
                                div()
                                    .mt(px(12.))
                                    .flex()
                                    .flex_wrap()
                                    .gap(px(8.))
                                    .child(
                                        Button::new("ssh-create")
                                            .label("新建 SSH 连接")
                                            .disabled(self.busy)
                                            .on_click(cx.listener(|p, _, w, cx| {
                                                form::open(
                                                    None,
                                                    cx.entity().downgrade(),
                                                    p.dialogs.clone(),
                                                    w,
                                                    cx,
                                                )
                                            })),
                                    )
                                    .child(
                                        Button::new("ssh-import")
                                            .variant(ButtonVariant::Ghost)
                                            .label("导入 OpenSSH 配置")
                                            .disabled(self.busy)
                                            .on_click(cx.listener(|p, _, w, cx| {
                                                importer::open(
                                                    cx.entity().downgrade(),
                                                    p.dialogs.clone(),
                                                    w,
                                                    cx,
                                                )
                                            })),
                                    ),
                            ),
                    ),
            )
            .child(self.dialogs.clone())
    }
}
