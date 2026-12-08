use super::{super::controls as ui, view::McpPage};
use crate::backend::mcp;
use arc_controls::{Button, ButtonSize, ButtonVariant};
use gpui_kit::{
    base::Disableable,
    component::{switch::Switch, ActiveTheme, WindowExt},
    prelude::*,
    *,
};
impl McpPage {
    pub(super) fn list(&self, cx: &mut Context<Self>) -> Div {
        let mut body = ui::body()
            .max_w(px(700.))
            .gap_4()
            .text_size(px(13.))
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(cx.theme().muted_foreground)
                    .child(super::super::copy::text("settings.mcp.desc")),
            )
            .child(
                div()
                    .mt_4()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(div().font_weight(FontWeight::MEDIUM).child("服务器"))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                Button::new("mcp-status")
                                    .size(ButtonSize::Sm)
                                    .variant(ButtonVariant::Ghost)
                                    .anchors_layer(true)
                                    .label(if self.checking {
                                        "读取状态…"
                                    } else {
                                        "刷新状态"
                                    })
                                    .disabled(self.checking)
                                    .on_click(cx.listener(|p, _, w, cx| p.refresh_status(w, cx))),
                            )
                            .child(
                                Button::new("mcp-add")
                                    .size(ButtonSize::Sm)
                                    .variant(ButtonVariant::Ghost)
                                    .anchors_layer(true)
                                    .label("＋ 添加服务器")
                                    .disabled(self.busy)
                                    .on_click(
                                        cx.listener(|p, _, w, cx| p.open(mcp::empty(), w, cx)),
                                    ),
                            ),
                    ),
            );
        if let Some(e) = &self.error {
            body = body.child(div().text_color(cx.theme().danger).child(e.clone()));
        }
        if self.servers.is_empty() {
            body = body.child(if self.busy {
                "正在读取…"
            } else {
                "尚未配置 MCP 服务器"
            });
        }
        let mut servers = ui::card(cx).flex_shrink_0();
        for (i, s) in self.servers.iter().enumerate() {
            let server = s.clone();
            let name = s.name.clone();
            let toggle = name.clone();
            let remove = name.clone();
            let status = self.statuses.get(&s.name);
            let source = if s.source == "plugin" {
                format!(
                    "插件：{} · 只读",
                    s.source_plugin_name
                        .as_deref()
                        .or(s.source_plugin_id.as_deref())
                        .unwrap_or("unknown")
                )
            } else {
                "用户配置".into()
            };
            let can_expand = status.is_some_and(|s| s.status == "connected" && !s.tools.is_empty());
            let expanded = can_expand && self.expanded.contains(&s.name);
            let mut disclosure = div().flex().items_center().gap_2();
            if can_expand {
                disclosure = disclosure.child(
                    Button::new(("mcp-tools", i))
                        .size(ButtonSize::Sm)
                        .variant(ButtonVariant::Ghost)
                        .anchors_layer(true)
                        .label(format!(
                            "{} 工具 ({})",
                            if expanded { "⌄" } else { "›" },
                            status.map(|s| s.tools.len()).unwrap_or(0)
                        ))
                        .on_click(cx.listener(move |p, _, _, cx| {
                            if !p.expanded.remove(&name) {
                                p.expanded.insert(name.clone());
                            }
                            cx.notify();
                        })),
                );
            }
            let mut card = div().w_full().flex().flex_col().p_4().gap_2().when(i > 0, |d| d.border_t_1().border_color(cx.theme().border))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0().flex().flex_col().gap_1()
                                .child(div().flex().items_center().gap_2().child(s.name.clone()).child(div().px_2().py(px(2.)).rounded_full().bg(cx.theme().muted).text_size(px(11.)).child(status.map(|st| label(&st.status).to_string()).unwrap_or_else(|| if s.enabled { "未检查".into() } else { "已停用".into() }))).child(div().text_size(px(11.)).text_color(cx.theme().muted_foreground).child(source)))
                                .child(div().text_size(px(11.)).text_color(cx.theme().muted_foreground).child(format!("{} · {}", s.transport, if s.transport == "stdio" { s.command.as_deref().unwrap_or("") } else { s.url.as_deref().unwrap_or("") })))
                                .child(disclosure),
                        )
                        .when(!s.read_only, |row| row.child(
                            Switch::new(("mcp-enabled", i))
                                .checked(s.enabled)
                                .disabled(self.busy || s.read_only)
                                .on_click(cx.listener(move |p, on, w, cx| {
                                    p.change(toggle.clone(), Some(*on), w, cx)
                                })),
                        )
                        .child(
                            Button::new(("mcp-edit", i))
                                .size(ButtonSize::Sm).variant(ButtonVariant::Ghost).anchors_layer(true)
                                .icon(gpui_kit::assets::IconName::Settings).accessibility_label("编辑服务器")
                                .disabled(self.busy || s.read_only)
                                .on_click(
                                    cx.listener(move |p, _, w, cx| p.open(server.clone(), w, cx)),
                                ),
                        )
                        .child(
                            Button::new(("mcp-remove", i))
                                .size(ButtonSize::Sm).variant(ButtonVariant::Ghost).anchors_layer(true)
                                .label("−").accessibility_label("删除服务器")
                                .disabled(self.busy || s.read_only)
                                .on_click(cx.listener(move |_, _, w, cx| {
                                    let page = cx.entity().downgrade();
                                    let name = remove.clone();
                                    w.open_dialog(cx, move |dialog, _, cx| {
                                        let page = page.clone();
                                        let name = name.clone();
                                        crate::theme::dialog(dialog, cx)
                                            .title("删除 MCP 服务器")
                                            .child(format!("确认删除 {name}？"))
                                            .footer(crate::plugins::settings::controls::confirmation_footer())
                                .on_ok(move |_, w, cx| {
                                                let _ = page.update(cx, |p, cx| {
                                                    p.change(name.clone(), None, w, cx)
                                                });
                                                true
                                            })
                                    });
                                })),
                        ))
                        .when(s.read_only, |row| row.child(div().text_size(px(11.)).text_color(cx.theme().muted_foreground).child("在插件页管理"))),
                )
                ;
            if let Some(error) = status.and_then(|s| s.error.as_ref()) {
                card = card.child(
                    div()
                        .text_size(px(11.))
                        .text_color(cx.theme().danger)
                        .child(error.clone()),
                );
            }
            if let Some(conflict) = &s.conflict {
                card = card.child(format!("配置冲突：{conflict}"));
            }
            if expanded {
                if let Some(status) = status {
                    let mut tools = ui::card(cx).bg(cx.theme().muted);
                    for tool in &status.tools {
                        tools = tools.child(
                            div()
                                .p_2()
                                .border_b_1()
                                .border_color(cx.theme().border)
                                .text_size(px(12.))
                                .child(tool.name.clone())
                                .child(div().text_xs().child(tool.description.clone())),
                        );
                    }
                    card = card.child(tools);
                }
            }
            servers = servers.child(card);
        }
        if !self.servers.is_empty() {
            body = body.child(servers);
        }
        body
    }
}

fn label(status: &str) -> &str {
    match status {
        "connected" => "已连接",
        "failed" => "连接失败",
        "disabled" => "已停用",
        "preparing" => "准备中",
        other => other,
    }
}
