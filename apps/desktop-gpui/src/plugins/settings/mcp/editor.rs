use super::{super::controls as ui, view::McpPage};
use crate::backend::{self, mcp};
use arc_controls::{Button, ButtonSize, ButtonVariant};
use gpui_kit::{
    base::{Disableable, FocusableExt},
    component::{
        button::{Button as FooterButton, ButtonVariants},
        input::{Input, InputState},
        ActiveTheme, Sizable,
    },
    prelude::*,
    *,
};
pub struct Editor {
    pub(super) value: mcp::Server,
    pub(super) name: Entity<InputState>,
    pub(super) command: Entity<InputState>,
    pub(super) url: Entity<InputState>,
    pub(super) args: Vec<Entity<InputState>>,
    pub(super) env: Vec<(Entity<InputState>, Entity<InputState>)>,
    parent: WeakEntity<McpPage>,
    pub(super) busy: bool,
    error: Option<String>,
    result: Option<mcp::Status>,
}
impl Editor {
    pub(super) fn result_clear(&mut self) {
        self.result = None;
    }
    pub fn new(
        value: mcp::Server,
        parent: WeakEntity<McpPage>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let name = Self::input(&value.name, w, cx);
        let command = Self::input(value.command.as_deref().unwrap_or(""), w, cx);
        let url = Self::input(value.url.as_deref().unwrap_or(""), w, cx);
        let args = value.args.iter().map(|s| Self::input(s, w, cx)).collect();
        let env = value
            .env
            .iter()
            .map(|(k, v)| (Self::input(k, w, cx), Self::input(v, w, cx)))
            .collect();
        Self {
            value,
            name,
            command,
            url,
            args,
            env,
            parent,
            busy: false,
            error: None,
            result: None,
        }
    }
    pub(super) fn input(value: &str, w: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        let input = cx.new(|cx| InputState::new(w, cx).default_value(value));
        cx.observe(&input, |p, _, cx| {
            p.result = None;
            cx.notify();
        })
        .detach();
        input
    }
    fn payload(&self, cx: &App) -> backend::Result<mcp::Server> {
        let mut value = self.value.clone();
        value.name = self.name.read(cx).value().trim().to_string();
        value.command =
            (value.transport == "stdio").then(|| self.command.read(cx).value().to_string());
        value.url = (value.transport != "stdio").then(|| self.url.read(cx).value().to_string());
        value.args = self
            .args
            .iter()
            .map(|s| s.read(cx).value().to_string())
            .filter(|s| !s.trim().is_empty())
            .collect();
        value.env.clear();
        for (k, v) in &self.env {
            let key = k.read(cx).value().trim().to_string();
            if !key.is_empty()
                && value
                    .env
                    .insert(key.clone(), v.read(cx).value().to_string())
                    .is_some()
            {
                return Err(format!("环境变量 {key} 重复"));
            }
        }
        value.source = "user".into();
        value.source_plugin_id = None;
        value.source_plugin_name = None;
        value.declared_name = None;
        value.source_path = None;
        value.read_only = false;
        value.conflict = None;
        Ok(value)
    }
    fn submit(&mut self, test: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let value = match self.payload(cx) {
            Ok(v) => v,
            Err(e) => {
                self.error = Some(e);
                cx.notify();
                return;
            }
        };
        self.busy = true;
        self.error = None;
        if test {
            backend::run(
                w,
                cx,
                move |s| mcp::test(s, value),
                |p, r, _, _| {
                    p.busy = false;
                    match r {
                        Ok(s) => p.result = Some(s),
                        Err(e) => p.error = Some(e),
                    }
                },
            );
        } else {
            backend::run(
                w,
                cx,
                move |s| mcp::save(s, value),
                |p, r, w, cx| {
                    p.busy = false;
                    match r {
                        Ok(_) => {
                            crate::feedback::success("MCP 服务器已保存", w, cx);
                            let _ = p.parent.update(cx, |p, cx| {
                                p.editor = None;
                                p.statuses.clear();
                                p.load(w, cx);
                            });
                        }
                        Err(e) => p.error = Some(e),
                    }
                },
            );
        }
        cx.notify();
    }
}
impl Render for Editor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let enabled = !self.busy
            && !self.name.read(cx).value().trim().is_empty()
            && if self.value.transport == "stdio" {
                !self.command.read(cx).value().trim().is_empty()
            } else {
                !self.url.read(cx).value().trim().is_empty()
            };
        let mut body = ui::body()
            .max_w(px(700.))
            .gap_6()
            .text_size(px(13.))
            .child(
                Button::new("mcp-back")
                    .size(ButtonSize::Sm)
                    .variant(ButtonVariant::Ghost)
                    .anchors_layer(true)
                    .label("← 返回 MCP 服务器")
                    .disabled(self.busy)
                    .on_click(cx.listener(|p, _, _, cx| {
                        let _ = p.parent.update(cx, |p, cx| {
                            p.editor = None;
                            cx.notify();
                        });
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .mb_2()
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("连接自定义 MCP 服务器"),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(cx.theme().muted_foreground)
                            .child(super::super::copy::text("settings.mcp.connectCustomDesc")),
                    ),
            )
            .child(
                div().flex().flex_col().gap_2().child("服务器名称").child(
                    Input::new(&self.name)
                        .small()
                        .focus_bordered(false)
                        .disabled(self.busy),
                ),
            )
            .child(ui::segmented(
                "mcp-transport",
                &self.value.transport,
                &[
                    ("stdio", "STDIO".into()),
                    ("http", "Streaming HTTP".into()),
                    ("sse", "SSE".into()),
                    ("ws", "WebSocket".into()),
                ],
                self.busy,
                cx,
                |p, v, _, cx| {
                    p.value.transport = v.into();
                    p.result = None;
                    cx.notify();
                },
            ));
        if self.value.transport == "stdio" {
            body = body
                .child(
                    div().flex().flex_col().gap_2().child("启动命令").child(
                        Input::new(&self.command)
                            .small()
                            .focus_bordered(false)
                            .disabled(self.busy),
                    ),
                )
                .child(self.arguments(cx));
        } else {
            body = body.child(
                div().flex().flex_col().gap_2().child("服务器 URL").child(
                    Input::new(&self.url)
                        .small()
                        .focus_bordered(false)
                        .disabled(self.busy),
                ),
            );
        }
        body = body.child(self.environment(cx));
        if let Some(e) = &self.error {
            body = body.child(div().text_color(cx.theme().danger).child(e.clone()));
        }
        if let Some(r) = &self.result {
            let mut card = ui::card(cx).p_4().gap_2().child(format!(
                "{} · {} 个工具",
                r.status,
                r.tools.len()
            ));
            if let Some(e) = &r.error {
                card = card.child(e.clone());
            }
            for t in &r.tools {
                card = card.child(format!("{} — {}", t.name, t.description));
            }
            body = body.child(card);
        }
        body = body.child(
            div()
                .flex()
                .gap_3()
                .pt_4()
                .pb(px(80.))
                .items_center()
                .justify_end()
                .child(
                    FooterButton::new("mcp-test")
                        .outline()
                        .focus_ring(false)
                        .h(px(32.))
                        .px(px(20.))
                        .rounded_full()
                        .text_size(px(13.))
                        .label(if self.busy {
                            "处理中…"
                        } else {
                            "测试连接"
                        })
                        .disabled(!enabled)
                        .on_click(cx.listener(|p, _, w, cx| p.submit(true, w, cx))),
                )
                .child(
                    FooterButton::new("mcp-save")
                        .primary()
                        .focus_ring(false)
                        .h(px(32.))
                        .px(px(20.))
                        .rounded_full()
                        .text_size(px(13.))
                        .bg(cx.theme().foreground)
                        .text_color(cx.theme().background)
                        .label("保存")
                        .disabled(!enabled)
                        .on_click(cx.listener(|p, _, w, cx| p.submit(false, w, cx))),
                ),
        );
        div()
            .id("settings-mcp-editor")
            .test_support()
            .size_full()
            .overflow_y_scroll()
            .p_8()
            .child(body)
    }
}
