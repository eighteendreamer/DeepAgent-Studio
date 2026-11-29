use super::{detail::Detail, presentation as ui};
use arc_controls::{Button, ButtonVariant};
use deepagent_app_core::{plugin::model::DiagnosticSeverity, PluginDto};
use gpui_kit::{component::ActiveTheme, prelude::*, *};

pub(super) fn metrics(p: &PluginDto, cx: &App) -> Div {
    div().mb_8().flex().flex_wrap().gap_2().children(
        [
            ("技能", p.skill_count),
            ("MCP", p.mcp_server_count),
            ("钩子", p.hook_count),
            ("命令", p.command_count),
            ("应用", p.app_count),
            ("样式", p.output_style_count),
        ]
        .into_iter()
        .map(|(label, value)| {
            div()
                .w(px(102.))
                .h(px(56.))
                .px_3()
                .py_2()
                .rounded_lg()
                .border_1()
                .border_color(cx.theme().border)
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(cx.theme().muted_foreground)
                        .child(label),
                )
                .child(
                    div()
                        .text_size(px(16.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(value.to_string()),
                )
        }),
    )
}
fn value(v: Option<&str>) -> String {
    v.filter(|s| !s.is_empty()).unwrap_or("-").to_owned()
}
pub(super) fn info(p: &PluginDto, cx: &App) -> Div {
    let mut fields = vec![
        ("ID", p.id.clone()),
        ("来源", ui::origin(&p.origin).to_owned()),
        ("方言", value(Some(&p.dialect))),
        ("开发者", value(p.developer.as_deref())),
        ("版本", value(p.version.as_deref())),
        (
            "分类",
            ui::category(p.category.as_deref().unwrap_or("Other")).to_owned(),
        ),
        ("生命周期", ui::state(p.state).0.to_owned()),
        ("健康状态", ui::health(p.health_status).0.to_owned()),
        ("执行类型", ui::execution(p.execution_kind).0.to_owned()),
        ("许可证", ui::license(p.license_status).0.to_owned()),
        (
            "运行时要求",
            if p.runtime_required {
                "需要"
            } else {
                "不需要"
            }
            .into(),
        ),
        (
            "运行时可用",
            if p.runtime_available {
                "可用"
            } else {
                "不可用"
            }
            .into(),
        ),
        ("入口", value(Some(&p.entrypoints.join(", ")))),
        (
            "运行时载荷",
            if p.has_runtime_payload { "有" } else { "无" }.into(),
        ),
        ("最近健康检查", value(p.last_health_check.as_deref())),
        ("健康错误", value(p.health_error.as_deref())),
        ("能力", value(Some(&p.capabilities.join(", ")))),
        ("权限", value(Some(&p.permissions.join(", ")))),
        ("路径", value(p.path.as_deref())),
        ("数据目录", value(Some(&p.data_dir))),
        ("Manifest", value(p.manifest_path.as_deref())),
    ];
    if let Some(v) = &p.overridden_by {
        fields.push(("被覆盖", v.clone()));
    }
    div()
        .mb_8()
        .child(ui::heading("信息"))
        .children(fields.into_iter().map(|(label, value)| {
            div()
                .flex()
                .gap_8()
                .mb_4()
                .text_size(px(13.))
                .line_height(px(20.))
                .child(
                    div()
                        .w(px(150.))
                        .flex_none()
                        .text_color(cx.theme().muted_foreground)
                        .child(label),
                )
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .child(ui::plain(format!("plugin-info-{label}"), &value)),
                )
        }))
}
pub(super) fn dependents(p: &PluginDto, cx: &App) -> Div {
    if p.required_by.is_empty() {
        return div();
    }
    div()
        .mb_8()
        .child(ui::heading("受影响的插件"))
        .children(p.required_by.iter().map(|d| {
            div()
                .mb_2()
                .p_3()
                .rounded_lg()
                .bg(rgb(0xfef3c7))
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .child(div().text_size(px(13.)).child(d.display_name.clone()))
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(cx.theme().muted_foreground)
                                .child(d.id.clone()),
                        ),
                )
                .child(ui::badge("依赖此插件", ui::Tone::Warn, cx))
        }))
}
pub(super) fn diagnostics(p: &PluginDto, cx: &App) -> Div {
    if p.errors.is_empty() {
        return div();
    }
    let mut errors = p.errors.iter().collect::<Vec<_>>();
    errors.sort_by_key(|e| std::cmp::Reverse(e.severity));
    div()
        .child(ui::heading(
            if errors
                .iter()
                .any(|e| e.severity == DiagnosticSeverity::Error)
            {
                "加载错误"
            } else {
                "加载诊断"
            },
        ))
        .children(errors.into_iter().map(|e| {
            let (label, tone) = match e.severity {
                DiagnosticSeverity::Error => ("错误", ui::Tone::Danger),
                DiagnosticSeverity::Warning => ("已跳过", ui::Tone::Warn),
                DiagnosticSeverity::Info => ("提示", ui::Tone::Neutral),
            };
            div()
                .mb_2()
                .p_3()
                .rounded_lg()
                .border_1()
                .border_color(cx.theme().border)
                .text_size(px(12.))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_2()
                        .child(e.kind.clone())
                        .child(ui::badge(label, tone, cx))
                        .when_some(e.component.clone(), |d, c| {
                            d.child(ui::badge(c, ui::Tone::Neutral, cx))
                        }),
                )
                .child(div().mt_1().child(e.message.clone()))
                .when_some(e.path.clone(), |d, path| {
                    d.child(div().mt_1().text_size(px(11.)).child(path))
                })
        }))
}
impl Detail {
    pub(super) fn output_styles(&self, cx: &mut Context<Self>) -> Div {
        if self.styles.is_empty() {
            return div();
        }
        let mut body = div().mb_8().child(ui::heading("Output Styles"));
        for (i, style) in self.styles.iter().enumerate() {
            body = body.child(
                div()
                    .mb_3()
                    .p_4()
                    .rounded_lg()
                    .border_1()
                    .border_color(cx.theme().border)
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap_2()
                            .items_center()
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(style.name.clone()),
                            )
                            .when_some(style.force_for_plugin, |d, force| {
                                d.child(ui::badge(
                                    if force { "Forced" } else { "Optional" },
                                    if force {
                                        ui::Tone::Ok
                                    } else {
                                        ui::Tone::Neutral
                                    },
                                    cx,
                                ))
                            }),
                    )
                    .child(
                        div()
                            .mt_1()
                            .text_size(px(12.))
                            .text_color(cx.theme().muted_foreground)
                            .child(style.description.clone()),
                    )
                    .when_some(style.source_path.clone(), |d, path| {
                        d.child(
                            div()
                                .mt_1()
                                .text_size(px(11.))
                                .text_color(cx.theme().muted_foreground)
                                .child(path),
                        )
                    })
                    .child(
                        div().mt_3().child(
                            Button::new(SharedString::from(format!("plugin-style-preview-{i}")))
                                .variant(ButtonVariant::Ghost)
                                .label("Preview prompt")
                                .on_click(cx.listener(move |d, _, _, cx| {
                                    if !d.expanded.remove(&i) {
                                        d.expanded.insert(i);
                                    }
                                    cx.notify();
                                })),
                        ),
                    )
                    .when(self.expanded.contains(&i), |d| {
                        d.child(
                            div()
                                .mt_2()
                                .p_3()
                                .bg(cx.theme().muted)
                                .rounded_md()
                                .text_size(px(12.))
                                .line_height(px(24.))
                                .child(ui::plain(
                                    format!("plugin-style-prompt-{i}"),
                                    &style.prompt,
                                )),
                        )
                    }),
            );
        }
        body
    }
}
