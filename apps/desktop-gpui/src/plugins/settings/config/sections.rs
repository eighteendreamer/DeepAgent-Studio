use super::{
    super::{controls as ui, copy},
    controls::{CompactButton, CompactButtonKind, CompactSwitch, SelectAlign, SelectItem},
    model::Change,
    view::{ConfigPage, PickSpec},
};
use deepagent_app_core::{SandboxMode, ToolSearchMode};
use gpui_kit::{
    assets::IconName,
    component::{input::Input, ActiveTheme, Icon, Sizable},
    prelude::*,
    *,
};

fn code_chip(label: &'static str, cx: &App) -> Div {
    div()
        .px_1()
        .py(px(1.))
        .rounded_xs()
        .bg(cx.theme().muted)
        .font_family(cx.theme().mono_font_family.clone())
        .text_xs()
        .text_color(cx.theme().foreground)
        .child(label)
}

fn number_field(
    id: &'static str,
    state: &Entity<gpui_kit::component::input::InputState>,
    disabled: bool,
    cx: &App,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .flex_shrink_0()
        .child(
            div()
                .w(px(96.))
                .font_family(cx.theme().mono_font_family.clone())
                .child(
                    Input::new(state)
                        .id(id)
                        .small()
                        .h(px(28.))
                        .text_size(px(12.))
                        .focus_bordered(false)
                        .disabled(disabled),
                ),
        )
        .child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child("chars"),
        )
}

impl ConfigPage {
    pub(super) fn custom(&self, cx: &mut Context<Self>) -> Div {
        let v = self.value.as_ref().unwrap();
        let approval_options = [
            ("untrusted", "untrusted", "untrustedDesc"),
            ("onFailure", "onFailure", "onFailureDesc"),
            ("onDemand", "onDemand", "onDemandDesc"),
            ("never", "never", "neverDesc"),
        ]
        .into_iter()
        .map(|(k, title, desc)| {
            SelectItem::new(k, copy::text(&format!("settings.config.{title}")))
                .description(copy::text(&format!("settings.config.{desc}")))
        })
        .collect();
        let approval = self.pick(
            PickSpec {
                id: "config-approval",
                label: copy::text("settings.config.approvalStrategy"),
                value: v.ui.approval.clone(),
                options: approval_options,
                trigger_width: Some(196.),
                panel_width: 300.,
                align: SelectAlign::End,
                disabled: false,
            },
            cx,
            |v, s| {
                let mut ui = v.ui.clone();
                ui.approval = s;
                Change::Ui(ui)
            },
        );
        let sandbox_options = [
            ("read_only", "readOnly", "readOnlyDesc"),
            ("workspace_write", "workspaceWrite", "workspaceWriteDesc"),
            ("full_access", "fullAccess", "fullAccessDesc"),
        ]
        .into_iter()
        .map(|(k, title, desc)| {
            SelectItem::new(k, copy::text(&format!("settings.config.{title}")))
                .description(copy::text(&format!("settings.config.{desc}")))
        })
        .collect();
        let sandbox = self.pick(
            PickSpec {
                id: "config-sandbox",
                label: copy::text("settings.config.sandboxSettings"),
                value: v.sandbox.label().into(),
                options: sandbox_options,
                trigger_width: Some(196.),
                panel_width: 300.,
                align: SelectAlign::End,
                disabled: false,
            },
            cx,
            |_, s| {
                Change::Sandbox(match s.as_str() {
                    "read_only" => SandboxMode::ReadOnly,
                    "full_access" => SandboxMode::FullAccess,
                    _ => SandboxMode::WorkspaceWrite,
                })
            },
        );
        div()
            .flex()
            .flex_col()
            .child(ui::section_header(
                copy::text("settings.config.customSettings"),
                None,
                cx,
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .mb_4()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_3()
                            .py(px(6.))
                            .rounded_lg()
                            .bg(cx.theme().muted)
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(cx.theme().foreground)
                            .child(copy::text("settings.config.userConfig"))
                            .child(
                                Icon::new(IconName::ChevronDown)
                                    .size(px(12.))
                                    .text_color(cx.theme().muted_foreground),
                            ),
                    )
                    .child(
                        div()
                            .id("config-open")
                            .flex()
                            .items_center()
                            .gap_1()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(copy::text("settings.config.openConfig"))
                            .child(
                                Icon::new(IconName::ExternalLink)
                                    .size(px(12.))
                                    .text_color(cx.theme().muted_foreground),
                            ),
                    ),
            )
            .child(
                ui::card(cx)
                    .child(ui::row(
                        copy::text("settings.config.approvalStrategy"),
                        copy::text("settings.config.approvalDesc"),
                        approval,
                        cx,
                    ))
                    .child(ui::last_row(
                        copy::text("settings.config.sandboxSettings"),
                        copy::text("settings.config.sandboxDesc"),
                        sandbox,
                        cx,
                    )),
            )
    }

    pub(super) fn tools(&self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let v = self.value.as_ref().unwrap();
        let mode = match v.tool_mode {
            ToolSearchMode::Disabled => "disabled",
            ToolSearchMode::Enabled => "enabled",
            ToolSearchMode::Auto => "auto",
        };
        let tool_options = vec![
            SelectItem::new("disabled", "Disabled").description("全部工具立即可调（默认；最稳定）"),
            SelectItem::new("enabled", "Enabled")
                .description("MCP 工具默认隐藏，按需用 tool_search 检索"),
            SelectItem::new("auto", "Auto").description("超阈值时启用懒加载"),
        ];
        let menu = self.pick(
            PickSpec {
                id: "config-tool-mode",
                label: "tool-search 模式".into(),
                value: mode.into(),
                options: tool_options,
                trigger_width: Some(180.),
                panel_width: 300.,
                align: SelectAlign::End,
                disabled: false,
            },
            cx,
            |_, s| {
                Change::ToolMode(match s.as_str() {
                    "enabled" => ToolSearchMode::Enabled,
                    "auto" => ToolSearchMode::Auto,
                    _ => ToolSearchMode::Disabled,
                })
            },
        );
        let auto_active = v.tool_mode == ToolSearchMode::Auto;
        let threshold_opacity = Self::row_opacity("config-threshold-row", auto_active, w, cx);
        div()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .mb_4()
                    .child(
                        div()
                            .text_size(px(15.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(cx.theme().foreground)
                            .child("工具懒加载"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_y(px(2.))
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("MCP 工具默认逐请求全量下发会占用提示词空间。开启后 MCP 工具仅以名字暴露，模型通过 ")
                            .child(code_chip("tool_search", cx))
                            .child(" 按需获取 schema。"),
                    ),
            )
            .child(
                ui::card(cx)
                    .child(ui::row(
                        "tool-search 模式",
                        "Disabled：完全等价于改前；Enabled：始终延迟；Auto：超阈值才延迟。",
                        menu,
                        cx,
                    ))
                    .child(
                        ui::last_row(
                            "Auto 阈值（字符）",
                            "延迟工具的 schema 总字符数 ≥ 此值时启用懒加载。建议 8000–24000；空着会回到默认值 8000。",
                            number_field(
                                "config-threshold",
                                &self.threshold,
                                self.testing.is_some() || !auto_active,
                                cx,
                            ),
                            cx,
                        )
                        .opacity(threshold_opacity),
                    ),
            )
    }

    pub(super) fn skills(&self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let v = self.value.as_ref().unwrap();
        let mut models = vec![
            SelectItem::new("", "默认（跟随 chat 模型）").description("复审跟随当前 chat 模型")
        ];
        models.extend(
            v.models.iter().map(|s| {
                SelectItem::new(s.clone(), s.clone()).description(format!("固定使用 {s}"))
            }),
        );
        let menu = self.pick(
            PickSpec {
                id: "config-review-model",
                label: "复审使用的模型".into(),
                value: v.review_model.clone().unwrap_or_default(),
                options: models,
                trigger_width: Some(196.),
                panel_width: 300.,
                align: SelectAlign::End,
                disabled: !v.review,
            },
            cx,
            |_, s| Change::ReviewModel((!s.is_empty()).then_some(s)),
        );
        let budget_opacity = Self::row_opacity("config-budget-row", v.catalog, w, cx);
        let review_model_opacity = Self::row_opacity("config-review-model-row", v.review, w, cx);
        let catalog_row = div()
            .px_4()
            .py_3()
            .flex()
            .items_center()
            .justify_between()
            .gap_4()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .child("技能目录 reminder"),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .gap_y(px(2.))
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("关闭后系统消息不再注入 ")
                            .child(code_chip("<available-skills>", cx))
                            .child(" 块，SkillTool 仍可被模型主动调用。"),
                    ),
            )
            .child(
                CompactSwitch::new("config-catalog")
                    .checked(v.catalog)
                    .disabled(self.testing.is_some())
                    .accessibility_label("技能目录 reminder")
                    .on_checked_change(cx.listener(|p, on: &bool, w, cx| {
                        p.save(Change::Catalog(*on), w, cx);
                    })),
            );
        div()
            .flex()
            .flex_col()
            .child(ui::section_header(
                "技能",
                Some(
                    "控制 skill 目录 reminder 的注入与字符预算，以及第三方 skill 安装前的 AI 安全复审。"
                        .into(),
                ),
                cx,
            ))
            .child(
                ui::card(cx)
                    .child(catalog_row)
                    .child(
                        ui::row(
                            "字符预算",
                            "目录 reminder 总字符上限。范围 0 - 32000；设为 0 等价于关闭 reminder。建议 4000 - 16000。",
                            number_field(
                                "config-budget",
                                &self.budget,
                                self.testing.is_some() || !v.catalog,
                                cx,
                            ),
                            cx,
                        )
                        .opacity(budget_opacity),
                    )
                    .child(ui::row(
                        "安装前 AI 安全复审",
                        "从市场安装第三方 skill 时，在静态扫描之外额外调一次 LLM 评估风险。关闭后只看扫描报告。",
                        CompactSwitch::new("config-review")
                            .checked(v.review)
                            .disabled(self.testing.is_some())
                            .accessibility_label("安装前 AI 安全复审")
                            .on_checked_change(cx.listener(|p, on: &bool, w, cx| {
                                p.save(Change::Review(*on), w, cx);
                            })),
                        cx,
                    ))
                    .child(
                        ui::last_row(
                            "复审使用的模型",
                            "选择默认时，AI 复审跟随当前 chat 模型；否则固定使用所选模型。",
                            menu,
                            cx,
                        )
                        .opacity(review_model_opacity),
                    ),
            )
    }

    pub(super) fn dependencies(&self, cx: &mut Context<Self>) -> Div {
        let v = self.value.as_ref().unwrap();
        let version: serde_json::Value =
            serde_json::from_str(include_str!("../../../../../desktop/package.json"))
                .expect("package JSON");
        let card = ui::card(cx)
            .child(ui::row(
                "当前版本",
                "",
                div()
                    .text_size(px(13.))
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("v{}", version["version"].as_str().unwrap_or(""))),
                cx,
            ))
            .child(ui::row(
                copy::text("settings.config.workspaceTools.enable"),
                copy::text("settings.config.workspaceTools.enableHint"),
                CompactSwitch::new("config-dependencies")
                    .checked(v.ui.dependencies)
                    .disabled(self.testing.is_some())
                    .accessibility_label(copy::text("settings.config.workspaceTools.enable"))
                    .on_checked_change(cx.listener(|p, on: &bool, w, cx| {
                        if let Some(v) = &p.value {
                            let mut ui = v.ui.clone();
                            ui.dependencies = *on;
                            p.save(Change::Ui(ui), w, cx);
                        }
                    })),
                cx,
            ))
            .child(ui::row(
                copy::text("settings.config.workspaceTools.check"),
                copy::text("settings.config.workspaceTools.checkHint"),
                CompactButton::new(
                    "config-diagnose",
                    copy::text("settings.config.workspaceTools.diagnose"),
                )
                .kind(CompactButtonKind::Secondary)
                .icon(IconName::Search),
                cx,
            ))
            .child(ui::last_row(
                copy::text("settings.config.workspaceTools.reinstallTitle"),
                copy::text("settings.config.workspaceTools.reinstallHint"),
                CompactButton::new(
                    "config-reinstall",
                    copy::text("settings.config.workspaceTools.reinstall"),
                )
                .kind(CompactButtonKind::Danger)
                .icon(IconName::Download),
                cx,
            ));
        div()
            .flex()
            .flex_col()
            .child(ui::section_header(
                copy::text("settings.config.workspaceTools.title"),
                None,
                cx,
            ))
            .child(card)
    }
}
