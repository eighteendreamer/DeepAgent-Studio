use super::{super::controls as ui, flow, form, importer, trust};
use crate::backend::{self, connections};
use deepagent_ssh::SshConnectionDto;
use gpui_kit::{
    base::Disableable,
    component::{
        button::{Button, ButtonVariants},
        ActiveTheme, WindowExt,
    },
    prelude::*,
    *,
};
pub struct ConnectionsPage {
    items: Vec<SshConnectionDto>,
    busy: bool,
    error: Option<String>,
}
impl ConnectionsPage {
    pub fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut p = Self {
            items: Vec::new(),
            busy: false,
            error: None,
        };
        p.load(w, cx);
        p
    }
    pub(super) fn load(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.busy = true;
        backend::run(w, cx, connections::list, |p, r, _, _| {
            p.busy = false;
            match r {
                Ok(items) => {
                    p.items = items;
                    p.error = None;
                }
                Err(e) => p.error = Some(e),
            }
        });
        cx.notify();
    }
    fn remove(&mut self, id: String, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        backend::run(
            w,
            cx,
            move |s| {
                s.async_runtime
                    .block_on(s.ext.ssh().remove_connection(&id))
                    .map_err(|e| e.to_string())?;
                connections::list(s)
            },
            |p, r, w, cx| {
                p.busy = false;
                match r {
                    Ok(items) => {
                        p.items = items;
                        p.error = None;
                        crate::feedback::success("SSH 连接已删除", w, cx);
                    }
                    Err(e) => p.error = Some(e),
                }
            },
        );
        cx.notify();
    }
}
impl Render for ConnectionsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = ui::body().child("SSH 连接");
        if self.items.is_empty() {
            body = body.child(ui::card(cx).p_8().child(if self.busy {
                "正在读取…"
            } else {
                "本机 … 远程主机"
            }));
        }
        for (i, connection) in self.items.iter().enumerate() {
            let edit = connection.clone();
            let trust_connection = connection.clone();
            let id = connection.id.clone();
            let remove = id.clone();
            body = body.child(
                ui::card(cx)
                    .p_4()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div().flex_1().child(connection.name.clone()).child(
                                    div()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(format!(
                                            "{}@{}:{} · {}",
                                            connection.username,
                                            connection.host,
                                            connection.port,
                                            status(connection.status)
                                        )),
                                ),
                            )
                            .child(
                                Button::new(("ssh-test", i))
                                    .primary()
                                    .label("测试")
                                    .disabled(self.busy)
                                    .on_click(cx.listener(move |_, _, w, cx| {
                                        flow::open(id.clone(), cx.entity().downgrade(), w, cx)
                                    })),
                            )
                            .child(
                                Button::new(("ssh-edit", i))
                                    .outline()
                                    .label("编辑")
                                    .disabled(self.busy)
                                    .on_click(cx.listener(move |_, _, w, cx| {
                                        form::open(
                                            Some(edit.clone()),
                                            cx.entity().downgrade(),
                                            w,
                                            cx,
                                        )
                                    })),
                            )
                            .child(
                                Button::new(("ssh-delete", i))
                                    .ghost()
                                    .label("删除")
                                    .disabled(self.busy)
                                    .on_click(cx.listener(move |_, _, w, cx| {
                                        let parent = cx.entity().downgrade();
                                        let id = remove.clone();
                                        w.open_dialog(cx, move |dialog, _, cx| {
                                            let parent = parent.clone();
                                            let id = id.clone();
                                            crate::theme::dialog(dialog, cx)
                                                .title("删除 SSH 连接")
                                                .child("已保存的连接和凭据将删除；活动连接会断开。")
                                                .footer(ui::confirmation_footer())
                                                .on_ok(move |_, w, cx| {
                                                    let _ = parent.update(cx, |p, cx| {
                                                        p.remove(id.clone(), w, cx)
                                                    });
                                                    true
                                                })
                                        });
                                    })),
                            ),
                    )
                    .when_some(connection.last_error.clone(), |d, e| {
                        d.child(div().text_color(cx.theme().danger).child(e))
                    })
                    .child(
                        Button::new(("ssh-trust", i))
                            .outline()
                            .label("主机信任管理")
                            .disabled(self.busy)
                            .on_click(move |_, w, cx| trust::open(trust_connection.clone(), w, cx)),
                    ),
            );
        }
        body = body.child(
            div()
                .flex()
                .gap_2()
                .child(
                    Button::new("ssh-create")
                        .primary()
                        .label("新建 SSH 连接")
                        .disabled(self.busy)
                        .on_click(cx.listener(|_, _, w, cx| {
                            form::open(None, cx.entity().downgrade(), w, cx)
                        })),
                )
                .child(
                    Button::new("ssh-import")
                        .outline()
                        .label("导入 SSH 配置")
                        .disabled(self.busy)
                        .on_click(cx.listener(|_, _, w, cx| {
                            importer::open(cx.entity().downgrade(), w, cx)
                        })),
                )
                .child(
                    Button::new("ssh-refresh")
                        .ghost()
                        .label("刷新")
                        .disabled(self.busy)
                        .on_click(cx.listener(|p, _, w, cx| p.load(w, cx))),
                ),
        );
        if let Some(e) = &self.error {
            body = body.child(div().text_color(cx.theme().danger).child(e.clone()));
        }
        ui::page("settings-connections", "连接", cx).child(body)
    }
}

fn status(value: deepagent_ssh::SshStatus) -> &'static str {
    match value {
        deepagent_ssh::SshStatus::Connected => "在线",
        deepagent_ssh::SshStatus::Connecting => "检查中",
        deepagent_ssh::SshStatus::Error => "离线",
        deepagent_ssh::SshStatus::Disconnected => "未知",
    }
}
