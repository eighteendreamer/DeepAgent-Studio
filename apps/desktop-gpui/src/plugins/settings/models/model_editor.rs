use super::view::ModelsPage;
use crate::{backend, plugins::settings::controls as ui};
use deepagent_app_core::harness_model_service::{HarnessModelInput, HarnessModelView};
use deepagent_models::thinking::{ReasoningEfforts, ThinkingFormat, ThinkingLevel as Level};
use gpui_kit::{
    base::Disableable,
    component::{
        button::{Button, ButtonVariants},
        input::{Input, InputState},
        switch::Switch,
        ActiveTheme, WindowExt,
    },
    prelude::*,
    *,
};
use std::collections::BTreeMap;
pub struct ModelEditor {
    model: HarnessModelView,
    parent: WeakEntity<ModelsPage>,
    fields: [Entity<InputState>; 3],
    mode: String,
    protocol: String,
    format: String,
    default: Level,
    enabled: [bool; 5],
    wires: [Entity<InputState>; 5],
    busy: bool,
    error: Option<String>,
}
impl ModelEditor {
    pub fn new(
        model: HarnessModelView,
        parent: WeakEntity<ModelsPage>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let initial = model
            .reasoning_efforts
            .as_ref()
            .unwrap_or(&model.effective_reasoning_efforts);
        let levels = match initial {
            ReasoningEfforts::Levels(map) => map.clone(),
            _ => BTreeMap::from([
                (Level::Off, None),
                (Level::Low, Some("low".into())),
                (Level::Medium, Some("medium".into())),
                (Level::High, Some("high".into())),
            ]),
        };
        let default = model
            .default_reasoning_effort
            .or(model.effective_default_reasoning_effort)
            .unwrap_or_else(|| {
                Level::ALL
                    .into_iter()
                    .find(|l| *l != Level::Off && levels.contains_key(l))
                    .unwrap_or(Level::High)
            });
        let fields = std::array::from_fn(|i| {
            cx.new(|cx| {
                InputState::new(w, cx).default_value(match i {
                    0 => model.display_name.clone(),
                    1 => model.context_window.to_string(),
                    _ => model.output_limit.to_string(),
                })
            })
        });
        let enabled = Level::ALL.map(|l| levels.contains_key(&l));
        let wires = Level::ALL.map(|l| {
            cx.new(|cx| {
                InputState::new(w, cx)
                    .default_value(levels.get(&l).cloned().flatten().unwrap_or_default())
                    .placeholder(if l == Level::Off {
                        "省略参数"
                    } else {
                        l.label()
                    })
            })
        });
        let mode = match model.reasoning_efforts {
            None => "inherit",
            Some(ReasoningEfforts::Disabled) => "disabled",
            _ => "custom",
        }
        .into();
        let format = model
            .thinking_format
            .map(|f| {
                serde_json::to_value(f)
                    .unwrap()
                    .as_str()
                    .unwrap()
                    .to_owned()
            })
            .unwrap_or_else(|| "auto".into());
        Self {
            protocol: model.protocol.clone().unwrap_or_default(),
            model,
            parent,
            fields,
            mode,
            format,
            default,
            enabled,
            wires,
            busy: false,
            error: None,
        }
    }
    pub fn busy(&self) -> bool {
        self.busy
    }
    fn offered(&self) -> Vec<Level> {
        match self.mode.as_str() {
            "custom" => Level::ALL
                .into_iter()
                .enumerate()
                .filter_map(|(i, l)| self.enabled[i].then_some(l))
                .collect(),
            "inherit" => match &self.model.effective_reasoning_efforts {
                ReasoningEfforts::Levels(map) => map.keys().copied().collect(),
                _ => vec![],
            },
            _ => vec![],
        }
    }
    fn input(&self, cx: &App) -> backend::Result<HarnessModelInput> {
        let [display_name, context, output] = self
            .fields
            .each_ref()
            .map(|s| s.read(cx).value().trim().to_owned());
        let context_window = context
            .parse::<i64>()
            .ok()
            .filter(|v| *v > 0 && *v <= 9_007_199_254_740_991);
        let output_limit = output
            .parse::<i64>()
            .ok()
            .filter(|v| *v > 0 && u32::try_from(*v).is_ok());
        let (Some(context_window), Some(output_limit)) = (context_window, output_limit) else {
            return Err("填写模型名称与有效的正整数容量".into());
        };
        if display_name.is_empty() {
            return Err("填写模型名称与有效的正整数容量".into());
        }
        let reasoning_efforts = match self.mode.as_str() {
            "inherit" => None,
            "disabled" => Some(ReasoningEfforts::Disabled),
            _ => {
                let mut map = BTreeMap::new();
                for (i, level) in Level::ALL.into_iter().enumerate() {
                    if self.enabled[i] {
                        let wire = self.wires[i].read(cx).value().trim().to_owned();
                        map.insert(level, (!wire.is_empty()).then_some(wire));
                    }
                }
                // Use the existing declaration validator, including off -> omitted wire.
                let value = serde_json::to_value(map).map_err(|e| e.to_string())?;
                Some(
                    serde_json::from_value::<ReasoningEfforts>(value).map_err(|_| {
                        "至少配置一个思考档位，API 参数值不能为空；关闭档位留空表示省略参数"
                    })?,
                )
            }
        };
        if self.mode != "disabled" && !self.offered().contains(&self.default) {
            return Err("默认档位必须是已启用的思考档位".into());
        }
        let thinking_format = if self.format == "auto" {
            None
        } else {
            Some(
                serde_json::from_value::<ThinkingFormat>(serde_json::Value::String(
                    self.format.clone(),
                ))
                .map_err(|e| e.to_string())?,
            )
        };
        Ok(HarnessModelInput {
            provider_id: self.model.provider_id.clone(),
            model_name: self.model.model_name.clone(),
            display_name,
            protocol: (!self.protocol.is_empty()).then(|| self.protocol.clone()),
            context_window,
            output_limit,
            // Preserve settings managed by other clients when editing this model.
            use_full_context: self.model.use_full_context,
            catalog_model_id: self.model.catalog_model_id.clone(),
            inline_thinking_tags: self.model.inline_thinking_tags,
            reasoning_efforts,
            default_reasoning_effort: (self.mode != "disabled").then_some(self.default),
            thinking_format,
        })
    }
    fn save(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let input = match self.input(cx) {
            Ok(v) => v,
            Err(e) => {
                self.error = Some(e);
                cx.notify();
                return;
            }
        };
        self.busy = true;
        self.error = None;
        backend::run(
            w,
            cx,
            move |s| s.models.save_model(input).map_err(|e| e.to_string()),
            |p, r, w, cx| {
                p.busy = false;
                match r {
                    Ok(model) => {
                        let _ = p.parent.update(cx, |parent, cx| {
                            parent.model_saved(model);
                            cx.notify();
                        });
                        w.close_dialog(cx);
                    }
                    Err(e) => {
                        crate::feedback::error(e.clone(), w, cx);
                        p.error = Some(e);
                    }
                }
            },
        );
        cx.notify();
    }
}
impl Render for ModelEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let protocol = ui::dropdown(
            "model-protocol",
            self.protocol.clone(),
            [
                ("", "继承供应商"),
                ("responses", "Responses"),
                ("chat_completions", "Chat Completions"),
                ("messages", "Messages"),
            ]
            .map(|(k, l)| (k.into(), l.into()))
            .into(),
            self.busy,
            cx,
            |p, v, _, cx| {
                p.protocol = v;
                cx.notify();
            },
        );
        let mode = ui::dropdown(
            "model-reasoning-mode",
            self.mode.clone(),
            [
                ("inherit", "自动匹配能力"),
                ("disabled", "无思考控件"),
                ("custom", "自定义档位"),
            ]
            .map(|(k, l)| (k.into(), l.into()))
            .into(),
            self.busy,
            cx,
            |p, v, _, cx| {
                p.mode = v;
                cx.notify();
            },
        );
        let format = ui::dropdown(
            "model-format",
            self.format.clone(),
            [
                ("auto", "自动匹配协议"),
                ("effort_only", "仅强度参数"),
                ("enabled", "启用思考与强度参数"),
                ("adaptive", "自适应思考与强度参数"),
                ("budget", "思考 Token 预算"),
            ]
            .map(|(k, l)| (k.into(), l.into()))
            .into(),
            self.busy,
            cx,
            |p, v, _, cx| {
                p.format = v;
                cx.notify();
            },
        );
        let default = ui::dropdown(
            "model-default",
            self.default.label().into(),
            self.offered()
                .into_iter()
                .map(|l| (l.label().to_owned(), l.label().to_owned()))
                .collect(),
            self.busy,
            cx,
            |p, v, _, cx| {
                if let Some(level) = Level::ALL.into_iter().find(|l| l.label() == v) {
                    p.default = level;
                    cx.notify();
                }
            },
        );
        let mut content = div()
            .id("model-editor")
            .test_support()
            .max_h(px(650.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_3()
            .when_some(self.error.clone(), |d, e| {
                d.child(div().text_color(cx.theme().danger).child(e))
            })
            .child("显示名称")
            .child(
                Input::new(&self.fields[0])
                    .id("model-name")
                    .disabled(self.busy),
            )
            .child(ui::row("协议", "", protocol, cx))
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(
                        div().flex_1().child("上下文窗口").child(
                            Input::new(&self.fields[1])
                                .id("model-context")
                                .disabled(self.busy),
                        ),
                    )
                    .child(
                        div().flex_1().child("输出上限").child(
                            Input::new(&self.fields[2])
                                .id("model-output")
                                .disabled(self.busy),
                        ),
                    ),
            )
            .child(ui::row("思考强度", "", mode, cx));
        if self.mode != "disabled" {
            content = content.child(ui::row("参数格式", "", format, cx));
        }
        if self.mode == "custom" {
            content = content.child("档位 / API 参数值").children(
                Level::ALL.into_iter().enumerate().map(|(i, level)| {
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(
                            Switch::new(("model-level", i))
                                .checked(self.enabled[i])
                                .disabled(self.busy)
                                .accessibility_label(level.label())
                                .on_click(cx.listener(move |p, on, _, cx| {
                                    p.enabled[i] = *on;
                                    cx.notify();
                                })),
                        )
                        .child(div().w(px(65.)).child(level.label()))
                        .child(
                            div().flex_1().min_w_0().child(
                                Input::new(&self.wires[i])
                                    .id(("model-wire", i))
                                    .disabled(self.busy || !self.enabled[i]),
                            ),
                        )
                }),
            );
        }
        if self.mode != "disabled" {
            content = content.child(ui::row("默认档位", "", default, cx));
        }
        content.child(
            div()
                .flex()
                .justify_end()
                .gap_2()
                .child(
                    Button::new("model-cancel")
                        .outline()
                        .label("取消")
                        .disabled(self.busy)
                        .on_click(|_, w, cx| w.close_dialog(cx)),
                )
                .child(
                    Button::new("model-save")
                        .primary()
                        .label(if self.busy { "保存中…" } else { "保存" })
                        .disabled(self.busy)
                        .on_click(cx.listener(|p, _, w, cx| p.save(w, cx))),
                ),
        )
    }
}
