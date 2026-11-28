use super::{super::controls as ui, view::McpPage};
use crate::backend::mcp;
use gpui_kit::{
    base::Disableable,
    component::{
        button::{Button, ButtonVariants},
        switch::Switch,
        ActiveTheme, WindowExt,
    },
    prelude::*,
    *,
};
impl McpPage {
    pub(super) fn list(&self, cx: &mut Context<Self>) -> Div {
        let mut body = ui::body()
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new("mcp-add")
                            .primary()
                            .label("添加服务器")
                            .disabled(self.busy)
                            .on_click(cx.listener(|p, _, w, cx| p.open(mcp::empty(), w, cx))),
                    )
                    .child(
                        Button::new("mcp-reload")
                            .outline()
                            .label("刷新列表")
                            .disabled(self.busy)
                            .on_click(cx.listener(|p, _, w, cx| p.load(w, cx))),
                    )
                    .child(
                        Button::new("mcp-status")
                            .outline()
                            .label("刷新连接状态")
                            .disabled(self.busy)
                            .tooltip("连接启用的服务器并发现工具")
                            .on_click(cx.listener(|p, _, w, cx| p.refresh_status(w, cx))),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("插件服务器由插件管理。刷新连接状态会探测服务器；首次打开仅加载配置。"),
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
            let mut card = ui::card(cx)
                .p_4()
                .gap_3()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(
                            div()
                                .flex_1()
                                .child(format!("{} · {}", s.name, s.transport))
                                .child(div().text_xs().child(source)),
                        )
                        .child(
                            Switch::new(("mcp-enabled", i))
                                .checked(s.enabled)
                                .disabled(self.busy || s.read_only)
                                .on_click(cx.listener(move |p, on, w, cx| {
                                    p.change(toggle.clone(), Some(*on), w, cx)
                                })),
                        )
                        .child(
                            Button::new(("mcp-edit", i))
                                .outline()
                                .label("编辑")
                                .disabled(self.busy || s.read_only)
                                .on_click(
                                    cx.listener(move |p, _, w, cx| p.open(server.clone(), w, cx)),
                                ),
                        )
                        .child(
                            Button::new(("mcp-remove", i))
                                .ghost()
                                .label("删除")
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
                        ),
                )
                .child(
                    status
                        .map(|s| {
                            format!(
                                "{}{}",
                                label(&s.status),
                                s.error
                                    .as_ref()
                                    .map(|e| format!(" · {e}"))
                                    .unwrap_or_default()
                            )
                        })
                        .unwrap_or_else(|| {
                            if s.enabled {
                                "状态尚未检查".into()
                            } else {
                                "已停用".into()
                            }
                        }),
                );
            if let Some(conflict) = &s.conflict {
                card = card.child(format!("配置冲突：{conflict}"));
            }
            let expanded = self.expanded.contains(&s.name);
            card = card.child(
                Button::new(("mcp-tools", i))
                    .ghost()
                    .label(format!(
                        "{} 工具 ({})",
                        if expanded { "收起" } else { "展开" },
                        status.map(|s| s.tools.len()).unwrap_or(0)
                    ))
                    .on_click(cx.listener(move |p, _, _, cx| {
                        if !p.expanded.remove(&name) {
                            p.expanded.insert(name.clone());
                        }
                        cx.notify();
                    })),
            );
            if expanded {
                if let Some(status) = status {
                    for tool in &status.tools {
                        card = card.child(
                            div()
                                .text_sm()
                                .child(tool.name.clone())
                                .child(div().text_xs().child(tool.description.clone())),
                        );
                    }
                }
            }
            body = body.child(card);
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
