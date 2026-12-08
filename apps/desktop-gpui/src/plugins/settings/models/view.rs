use super::{
    data::{self, Snapshot},
    logo,
    model_editor::ModelEditor,
    provider_editor::ProviderEditor,
};
use crate::backend;
use arc_controls::{Button as ArcButton, ButtonSize, ButtonVariant};
use deepagent_app_core::harness_model_service::{HarnessModelView, HarnessProviderView};
use gpui_kit::assets::IconName;
use gpui_kit::{
    base::Disableable,
    component::{
        button::{Button, ButtonVariants},
        input::{Input, InputEvent, InputState},
        switch::Switch,
        ActiveTheme, Selectable, Sizable, WindowExt,
    },
    prelude::*,
    *,
};
use std::collections::BTreeMap;

pub struct ModelsPage {
    value: Option<Snapshot>,
    selected: Option<String>,
    query: Entity<InputState>,
    scroll: BTreeMap<String, UniformListScrollHandle>,
    busy: bool,
    error: Option<String>,
}
impl ModelsPage {
    pub fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut p = Self {
            value: None,
            selected: None,
            query: cx.new(|cx| InputState::new(w, cx).placeholder("搜索模型")),
            scroll: BTreeMap::new(),
            busy: false,
            error: None,
        };
        cx.subscribe(&p.query, |p, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                if let Some(handle) = p.selected.as_ref().and_then(|id| p.scroll.get(id)) {
                    handle.scroll_to_item(0, ScrollStrategy::Top);
                }
                cx.notify();
            }
        })
        .detach();
        p.load(w, cx);
        p
    }
    fn load(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        backend::run(w, cx, data::load, |p, r, w, cx| p.accept(r, w, cx));
    }
    fn accept(
        &mut self,
        result: backend::Result<Snapshot>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.busy = false;
        match result {
            Ok(v) => {
                if !v
                    .providers
                    .iter()
                    .any(|p| Some(&p.id) == self.selected.as_ref())
                {
                    self.selected = v.providers.first().map(|p| p.id.clone());
                }
                self.value = Some(v);
                self.error = None;
            }
            Err(e) => {
                crate::feedback::error(e.clone(), w, cx);
                self.error = Some(e);
            }
        }
    }
    pub(super) fn provider_saved(
        &mut self,
        provider: HarnessProviderView,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected = Some(provider.id.clone());
        self.query.update(cx, |s, cx| s.set_value("", w, cx));
        self.load(w, cx);
    }
    pub(super) fn model_saved(&mut self, model: HarnessModelView) {
        if let Some(rows) = self
            .value
            .as_mut()
            .and_then(|v| v.models.get_mut(&model.provider_id))
        {
            if let Some(row) = rows.iter_mut().find(|r| r.model_name == model.model_name) {
                *row = model;
            }
        }
    }
    fn edit_provider(
        &self,
        provider: Option<HarnessProviderView>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let parent = cx.entity().downgrade();
        let editor = cx.new(|cx| ProviderEditor::new(provider, parent, w, cx));
        w.open_dialog(cx, move |dialog, _, cx| {
            crate::theme::dialog(dialog, cx)
                .centered()
                .w(px(520.))
                .title(if editor.read(cx).is_new() {
                    "添加供应商"
                } else {
                    "编辑供应商"
                })
                .overlay_closable(false)
                .keyboard(!editor.read(cx).busy())
                .close_button(!editor.read(cx).busy())
                .child(editor.clone())
        });
    }
    fn edit_model(&self, model: HarnessModelView, w: &mut Window, cx: &mut Context<Self>) {
        let title = model.model_name.clone();
        let parent = cx.entity().downgrade();
        let editor = cx.new(|cx| ModelEditor::new(model, parent, w, cx));
        w.open_dialog(cx, move |dialog, _, cx| {
            crate::theme::dialog(dialog, cx)
                .centered()
                .w(px(520.))
                .title(title.clone())
                .overlay_closable(false)
                .keyboard(!editor.read(cx).busy())
                .close_button(!editor.read(cx).busy())
                .child(editor.clone())
        });
    }
    fn fetch(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(id) = self.selected.clone() else {
            return;
        };
        self.busy = true;
        backend::run(
            w,
            cx,
            move |s| {
                s.async_runtime
                    .block_on(s.models.fetch_models(&id))
                    .map_err(|e| e.to_string())?;
                data::load(s)
            },
            |p, r, w, cx| p.accept(r, w, cx),
        );
        cx.notify();
    }
    fn toggle(
        &mut self,
        model: HarnessModelView,
        active: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        self.busy = true;
        backend::run(
            w,
            cx,
            move |s| {
                let found = s
                    .models
                    .set_model_active(&model.provider_id, &model.model_name, active)
                    .map_err(|e| e.to_string())?;
                if !found {
                    return Err("模型已不存在，请刷新后重试".into());
                }
                let mut saved = model;
                saved.active = active;
                Ok(saved)
            },
            |p, r, w, cx| {
                p.busy = false;
                match r {
                    Ok(saved) => {
                        p.model_saved(saved);
                        p.error = None;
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
    fn remove(&self, provider: HarnessProviderView, w: &mut Window, cx: &mut Context<Self>) {
        let parent = cx.entity().downgrade();
        w.open_dialog(cx, move |dialog, _, cx| {
            let parent = parent.clone();
            let id = provider.id.clone();
            crate::theme::dialog(dialog, cx)
                .centered()
                .w(px(520.))
                .title(format!("删除 {}？", provider.channel))
                .child("此供应商的模型与已保存的密钥会一并删除。")
                .footer(
                    Button::new("models-remove-confirm")
                        .danger()
                        .label("删除")
                        .on_click(move |_, w, cx| {
                            let _ = parent.update(cx, |p, cx| {
                                if p.busy {
                                    return;
                                }
                                p.busy = true;
                                backend::run(
                                    w,
                                    cx,
                                    {
                                        let id = id.clone();
                                        move |s| {
                                            s.models
                                                .remove_provider(&id)
                                                .map_err(|e| e.to_string())?;
                                            data::load(s)
                                        }
                                    },
                                    |p, r, w, cx| p.accept(r, w, cx),
                                );
                                cx.notify();
                            });
                            w.close_dialog(cx);
                        }),
                )
        });
    }
    fn model_row(
        &self,
        model: HarnessModelView,
        index: usize,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let edit = model.clone();
        let toggle = model.clone();
        div()
            .id(("model-row", index))
            .h(px(52.))
            .text_size(px(13.))
            .w_full()
            .border_b_1()
            .border_color(cx.theme().border)
            .flex()
            .items_center()
            .gap_3()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child(model.display_name),
            )
            .child(
                div()
                    .w(px(84.))
                    .text_xs()
                    .child(model.context_window.to_string()),
            )
            .child(
                div()
                    .w(px(74.))
                    .text_xs()
                    .child(model.output_limit.to_string()),
            )
            .child(
                Switch::new(("model-active", index))
                    .checked(model.active)
                    .disabled(self.busy)
                    .accessibility_label(format!("激活 {}", model.model_name))
                    .on_click(
                        cx.listener(move |p, on, w, cx| p.toggle(toggle.clone(), *on, w, cx)),
                    ),
            )
            .child(
                ArcButton::new(("model-edit", index))
                    .variant(ButtonVariant::Ghost)
                    .size(ButtonSize::Sm)
                    .anchors_layer(true)
                    .icon(IconName::Pencil)
                    .accessibility_label(format!("编辑 {}", model.model_name))
                    .disabled(self.busy)
                    .on_click(cx.listener(move |p, _, w, cx| p.edit_model(edit.clone(), w, cx))),
            )
    }
}
impl Render for ModelsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut sidebar = div()
            .h_full()
            .min_h_0()
            .overflow_hidden()
            .w(px(184.))
            .flex_shrink_0()
            .border_r_1()
            .border_color(cx.theme().border)
            .pr_3()
            .flex()
            .flex_col()
            .gap_2();
        if let Some(v) = &self.value {
            sidebar = sidebar
                .child(format!("供应商 {}", v.providers.len()))
                .child(
                    div()
                        .id("models-providers")
                        .overflow_y_scroll()
                        .flex_1()
                        .min_h_0()
                        .children(v.providers.iter().enumerate().map(|(i, p)| {
                            let id = p.id.clone();
                            let description = div()
                                .flex_1()
                                .min_w_0()
                                .text_left()
                                .child(div().truncate().child(p.channel.clone()))
                                .child(
                                    div().text_xs().truncate().child(
                                        if p.enabled {
                                            data::protocol_label(&p.protocol)
                                        } else {
                                            "已停用"
                                        }
                                        .to_string(),
                                    ),
                                );
                            let content = div()
                                .w_full()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(logo::render(&p.logo, &p.channel, 32., cx))
                                .child(description);
                            Button::new(("models-provider", i))
                                .ghost()
                                .w_full()
                                .h(px(62.))
                                .selected(self.selected.as_ref() == Some(&p.id))
                                .disabled(self.busy)
                                .accessibility_label(format!("选择供应商 {}", p.channel))
                                .child(content)
                                .on_click(cx.listener(move |p, _, w, cx| {
                                    if p.selected.as_ref() != Some(&id) {
                                        p.selected = Some(id.clone());
                                        p.query.update(cx, |s, cx| s.set_value("", w, cx));
                                        cx.notify();
                                    }
                                }))
                        })),
                );
        }
        let selected = self
            .value
            .as_ref()
            .and_then(|v| {
                v.providers
                    .iter()
                    .find(|p| Some(&p.id) == self.selected.as_ref())
            })
            .cloned();
        let mut content = div()
            .flex_1()
            .h_full()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .flex()
            .flex_col()
            .gap_3();
        if let Some(provider) = selected {
            let edit = provider.clone();
            let remove = provider.clone();
            let website = provider.website_url.clone();
            content = content
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(logo::render(&provider.logo, &provider.channel, 40., cx))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(provider.channel.clone())
                                .child(div().text_xs().child(if !provider.enabled {
                                    "已停用"
                                } else if provider.has_api_key {
                                    "已配置密钥"
                                } else {
                                    "未配置密钥"
                                })),
                        )
                        .child(
                            Button::new("models-provider-edit")
                                .outline()
                                .label("配置")
                                .disabled(self.busy)
                                .on_click(cx.listener(move |p, _, w, cx| {
                                    p.edit_provider(Some(edit.clone()), w, cx)
                                })),
                        )
                        .child(
                            Button::new("models-provider-remove")
                                .ghost()
                                .label("删除")
                                .disabled(self.busy)
                                .on_click(
                                    cx.listener(move |p, _, w, cx| p.remove(remove.clone(), w, cx)),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(data::protocol_label(&provider.protocol).to_owned())
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .child(provider.model_url.clone()),
                        )
                        .when(!website.is_empty(), |d| {
                            d.child(
                                Button::new("models-website")
                                    .outline()
                                    .label("访问官网 ↗")
                                    .on_click(move |_, _, cx| cx.open_url(&website)),
                            )
                        }),
                );
            let models = self
                .value
                .as_ref()
                .and_then(|v| v.models.get(&provider.id))
                .cloned()
                .unwrap_or_default();
            content = content
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(format!(
                            "模型 {} / {}",
                            models.iter().filter(|m| m.active).count(),
                            models.len()
                        ))
                        .child(
                            Button::new("models-fetch")
                                .outline()
                                .label(if self.busy {
                                    "处理中…"
                                } else {
                                    "拉取模型"
                                })
                                .disabled(self.busy || !provider.has_api_key)
                                .on_click(cx.listener(|p, _, w, cx| p.fetch(w, cx))),
                        ),
                )
                .child(
                    Input::new(&self.query)
                        .id("models-query")
                        .small()
                        .focus_bordered(false)
                        .disabled(self.busy),
                );
            let query = self.query.read(cx).value().trim().to_lowercase();
            let visible = models
                .into_iter()
                .filter(|m| {
                    format!("{} {}", m.display_name, m.model_name)
                        .to_lowercase()
                        .contains(&query)
                })
                .collect::<Vec<_>>();
            let count = visible.len();
            let weak = cx.entity().downgrade();
            let scroll = self.scroll.entry(provider.id).or_default().clone();
            content = content
                .child(
                    div()
                        .flex()
                        .text_xs()
                        .gap_3()
                        .child(div().flex_1().child("模型"))
                        .child(div().w(px(84.)).child("上下文"))
                        .child(div().w(px(74.)).child("输出上限"))
                        .child(div().w(px(90.)).child("启用 / 编辑")),
                )
                .child(
                    uniform_list("models-list", count, move |range, _, cx| {
                        weak.update(cx, |p, cx| {
                            range
                                .map(|i| p.model_row(visible[i].clone(), i, cx))
                                .collect::<Vec<_>>()
                        })
                        .unwrap_or_default()
                    })
                    .track_scroll(&scroll)
                    .flex_1()
                    .min_h_0(),
                )
                .when(count == 0, |d| {
                    d.child(if !query.is_empty() {
                        "没有匹配的模型"
                    } else if provider.has_api_key {
                        "暂无模型"
                    } else {
                        "添加 API Key 后拉取模型"
                    })
                });
        } else {
            content = content.child(if self.busy {
                "加载供应商…"
            } else {
                "添加供应商以配置模型"
            });
        }
        let page = div()
            .id("models-page")
            .test_support()
            .w_full()
            .max_w(px(960.))
            .h_full()
            .min_h_0()
            .overflow_hidden()
            .p_8()
            .flex()
            .flex_col()
            .gap_5()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("模型"),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                Button::new("models-reload")
                                    .ghost()
                                    .label("刷新")
                                    .disabled(self.busy)
                                    .on_click(cx.listener(|p, _, w, cx| p.load(w, cx))),
                            )
                            .child(
                                Button::new("models-add")
                                    .outline()
                                    .label("添加供应商")
                                    .disabled(self.busy)
                                    .on_click(
                                        cx.listener(|p, _, w, cx| p.edit_provider(None, w, cx)),
                                    ),
                            ),
                    ),
            )
            .when_some(self.error.clone(), |d, e| {
                d.child(div().text_color(cx.theme().danger).child(e))
            })
            .child(
                div()
                    .flex()
                    .gap_6()
                    .flex_1()
                    .min_h_0()
                    .child(sidebar)
                    .child(content),
            );
        // 外层占满设置内容插槽，以明确的 flex 对齐居中限宽页面。
        div()
            .size_full()
            .min_w_0()
            .min_h_0()
            .flex()
            .justify_center()
            .overflow_hidden()
            .child(page)
    }
}
