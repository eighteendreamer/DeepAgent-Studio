use super::{
    super::{controls as ui, copy},
    model::Change,
    view::ConfigPage,
};
use deepagent_app_core::{SandboxMode, ToolSearchMode};
use gpui_kit::{
    base::Disableable,
    component::{
        button::{Button, ButtonVariants},
        input::Input,
        switch::Switch,
    },
    prelude::*,
    *,
};

fn options(items: &[(&str, &str)]) -> Vec<(String, String)> {
    items
        .iter()
        .map(|(k, l)| (k.to_string(), l.to_string()))
        .collect()
}
impl ConfigPage {
    pub(super) fn custom(&self, cx: &mut Context<Self>) -> Div {
        let v = self.value.as_ref().unwrap();
        let approval = self.pick(
            "config-approval",
            v.ui.approval.clone(),
            ["untrusted", "onFailure", "onDemand", "never"]
                .map(|k| {
                    (
                        k.to_string(),
                        copy::text(&format!("settings.config.{k}")).to_string(),
                    )
                })
                .into(),
            false,
            cx,
            |v, s| {
                let mut ui = v.ui.clone();
                ui.approval = s;
                Change::Ui(ui)
            },
        );
        let sandbox = self.pick(
            "config-sandbox",
            v.sandbox.label().into(),
            [
                ("read_only", "readOnly"),
                ("workspace_write", "workspaceWrite"),
                ("full_access", "fullAccess"),
            ]
            .map(|(k, l)| {
                (
                    k.into(),
                    copy::text(&format!("settings.config.{l}")).to_string(),
                )
            })
            .into(),
            false,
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
            .gap_3()
            .child(copy::text("settings.config.customSettings"))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .child(copy::text("settings.config.userConfig"))
                    .child(
                        Button::new("config-open")
                            .ghost()
                            .label(copy::text("settings.config.openConfig"))
                            .disabled(true)
                            .tooltip("原版此入口尚未绑定打开动作"),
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
                    .child(ui::row(
                        copy::text("settings.config.sandboxSettings"),
                        copy::text("settings.config.sandboxDesc"),
                        sandbox,
                        cx,
                    )),
            )
    }
    pub(super) fn tools(&self, cx: &mut Context<Self>) -> Div {
        let v = self.value.as_ref().unwrap();
        let mode = match v.tool_mode {
            ToolSearchMode::Disabled => "disabled",
            ToolSearchMode::Enabled => "enabled",
            ToolSearchMode::Auto => "auto",
        };
        let menu = self.pick(
            "config-tool-mode",
            mode.into(),
            options(&[
                ("disabled", "Disabled"),
                ("enabled", "Enabled"),
                ("auto", "Auto"),
            ]),
            false,
            cx,
            |_, s| {
                Change::ToolMode(match s.as_str() {
                    "enabled" => ToolSearchMode::Enabled,
                    "auto" => ToolSearchMode::Auto,
                    _ => ToolSearchMode::Disabled,
                })
            },
        );
        div().flex().flex_col().gap_3().child("工具懒加载").child("MCP 工具默认逐请求全量下发会占用提示词空间。开启后 MCP 工具仅以名字暴露，模型通过 tool_search 按需获取 schema。")
            .child(ui::card(cx)
                .child(ui::row("tool-search 模式","Disabled：全部工具立即可调；Enabled：始终延迟；Auto：超阈值才延迟。",menu,cx))
                .child(ui::row("Auto 阈值（字符）","延迟工具的 schema 总字符数达到阈值时启用。建议 8000–24000；空着恢复默认值 8000。",div().w(px(120.)).child(Input::new(&self.threshold).id("config-threshold").disabled(self.busy||self.testing.is_some()||v.tool_mode!=ToolSearchMode::Auto)),cx)))
    }
    fn toggle(
        &self,
        id: &'static str,
        title: &'static str,
        desc: &'static str,
        on: bool,
        change: fn(bool) -> Change,
        cx: &mut Context<Self>,
    ) -> Div {
        ui::row(
            title,
            desc,
            Switch::new(id)
                .checked(on)
                .disabled(self.busy || self.testing.is_some())
                .accessibility_label(title)
                .on_click(cx.listener(move |p, on, w, cx| p.save(change(*on), w, cx))),
            cx,
        )
    }
    pub(super) fn skills(&self, cx: &mut Context<Self>) -> Div {
        let v = self.value.as_ref().unwrap();
        let mut models = vec![(String::new(), "默认（跟随 chat 模型）".into())];
        models.extend(v.models.iter().map(|s| (s.clone(), s.clone())));
        let menu = self.pick(
            "config-review-model",
            v.review_model.clone().unwrap_or_default(),
            models,
            !v.review,
            cx,
            |_, s| Change::ReviewModel((!s.is_empty()).then_some(s)),
        );
        div().flex().flex_col().gap_3().child("技能").child("控制 skill 目录 reminder 的注入与字符预算，以及第三方 skill 安装前的 AI 安全复审。")
            .child(ui::card(cx)
                .child(self.toggle("config-catalog","技能目录 reminder","关闭后系统消息不再注入 <available-skills> 块，SkillTool 仍可被模型主动调用。",v.catalog,Change::Catalog,cx))
                .child(ui::row("字符预算","目录 reminder 总字符上限。范围 0–32000；设为 0 等价于关闭 reminder。建议 4000–16000。",div().w(px(120.)).child(Input::new(&self.budget).id("config-budget").disabled(self.busy||self.testing.is_some()||!v.catalog)),cx))
                .child(self.toggle("config-review","安装前 AI 安全复审","从市场安装第三方 skill 时，在静态扫描之外额外调一次 LLM 评估风险。关闭后只看扫描报告。",v.review,Change::Review,cx))
                .child(ui::row("复审使用的模型","选择默认时跟随当前 chat 模型，否则固定使用所选模型。",menu,cx)))
    }
    pub(super) fn dependencies(&self, cx: &mut Context<Self>) -> Div {
        let v = self.value.as_ref().unwrap();
        let version: serde_json::Value =
            serde_json::from_str(include_str!("../../../../../desktop/package.json"))
                .expect("package JSON");
        let card = ui::card(cx)
            .child(ui::row(
                copy::text("settings.config.currentVersion"),
                "",
                div().child(format!("v{}", version["version"].as_str().unwrap_or(""))),
                cx,
            ))
            .child(ui::row(
                copy::text("settings.config.codexDependencies"),
                copy::text("settings.config.codexDependenciesDesc"),
                Switch::new("config-dependencies")
                    .checked(v.ui.dependencies)
                    .disabled(self.busy)
                    .on_click(cx.listener(|p, on, w, cx| {
                        if let Some(v) = &p.value {
                            let mut ui = v.ui.clone();
                            ui.dependencies = *on;
                            p.save(Change::Ui(ui), w, cx);
                        }
                    })),
                cx,
            ));
        let card = card.children(
            [
                ("config-diagnose", "diagnose", "diagnoseDesc", "diagnoseBtn"),
                (
                    "config-reinstall",
                    "resetWorkspace",
                    "resetDesc",
                    "reinstall",
                ),
            ]
            .map(|(id, title, desc, label)| {
                ui::row(
                    copy::text(&format!("settings.config.{title}")),
                    copy::text(&format!("settings.config.{desc}")),
                    Button::new(id)
                        .outline()
                        .label(copy::text(&format!("settings.config.{label}")))
                        .disabled(true)
                        .tooltip("原版此入口尚未绑定操作"),
                    cx,
                )
            }),
        );
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(copy::text("settings.config.dependencies"))
            .child(card)
    }
}
