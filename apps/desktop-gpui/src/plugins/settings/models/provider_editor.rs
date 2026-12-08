use super::{logo, view::ModelsPage};
use crate::{backend, plugins::settings::controls as ui};
use deepagent_app_core::harness_model_service::{HarnessProviderInput, HarnessProviderView};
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
pub struct ProviderEditor {
    id: Option<String>,
    fields: [Entity<InputState>; 4],
    logo: String,
    protocol: String,
    balance: String,
    enabled: bool,
    busy: bool,
    error: Option<String>,
    parent: WeakEntity<ModelsPage>,
}
impl ProviderEditor {
    pub fn new(
        provider: Option<HarnessProviderView>,
        parent: WeakEntity<ModelsPage>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let values = provider
            .as_ref()
            .map(|p| {
                [
                    p.channel.clone(),
                    p.model_url.clone(),
                    p.website_url.clone(),
                    String::new(),
                ]
            })
            .unwrap_or_default();
        let fields = std::array::from_fn(|i| {
            cx.new(|cx| {
                InputState::new(w, cx)
                    .default_value(values[i].clone())
                    .masked(i == 3)
                    .placeholder(if i == 3 {
                        if provider.as_ref().is_some_and(|p| p.has_api_key) {
                            "已保存，留空保持不变"
                        } else {
                            "输入 API Key"
                        }
                    } else {
                        ""
                    })
            })
        });
        for f in &fields {
            cx.observe(f, |_, _, cx| cx.notify()).detach();
        }
        Self {
            id: provider.as_ref().map(|p| p.id.clone()),
            fields,
            logo: provider
                .as_ref()
                .map(|p| p.logo.clone())
                .unwrap_or_default(),
            protocol: provider
                .as_ref()
                .map(|p| p.protocol.clone())
                .unwrap_or_else(|| "chat_completions".into()),
            balance: provider
                .as_ref()
                .map(|p| p.balance_kind.clone())
                .unwrap_or_else(|| "auto".into()),
            enabled: provider.as_ref().is_none_or(|p| p.enabled),
            busy: false,
            error: None,
            parent,
        }
    }
    pub fn is_new(&self) -> bool {
        self.id.is_none()
    }
    pub fn busy(&self) -> bool {
        self.busy
    }
    fn save(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let [channel, model_url, website, key] = self
            .fields
            .each_ref()
            .map(|f| f.read(cx).value().trim().to_owned());
        if channel.is_empty() || model_url.is_empty() {
            self.error = Some("请填写供应商名称与 API 地址".into());
            cx.notify();
            return;
        }
        let input = HarnessProviderInput {
            id: self.id.clone(),
            channel,
            model_url,
            website_url: Some(website),
            api_key: (!key.is_empty()).then_some(key),
            logo: self.logo.clone(),
            protocol: self.protocol.clone(),
            balance_kind: self.balance.clone(),
            enabled: self.enabled,
        };
        self.busy = true;
        self.error = None;
        backend::run(
            w,
            cx,
            move |s| s.models.save_provider(input).map_err(|e| e.to_string()),
            |p, r, w, cx| {
                p.busy = false;
                match r {
                    Ok(saved) => {
                        p.fields[3].update(cx, |s, cx| s.set_value("", w, cx));
                        let _ = p.parent.update(cx, |parent, cx| {
                            parent.provider_saved(saved, w, cx);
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
    fn upload(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择 1 MB 以内的 PNG、JPEG、WebP 或 GIF 图片".into()),
        });
        cx.spawn_in(w, async move |view, cx| {
            let result = picker.await;
            let _ = view.update_in(cx, |p, w, cx| match result {
                Ok(Ok(Some(paths))) => {
                    if let Some(path) = paths.into_iter().next() {
                        p.busy = true;
                        backend::run(
                            w,
                            cx,
                            move |_| logo::load(&path),
                            |p, r, w, cx| {
                                p.busy = false;
                                match r {
                                    Ok(logo) => {
                                        p.logo = logo;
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
                }
                Ok(Ok(None)) => {}
                _ => crate::feedback::error("无法打开图片选择窗口", w, cx),
            });
        })
        .detach();
    }
}
impl Render for ProviderEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let name = self.fields[0].read(cx).value().to_string();
        let protocol = ui::dropdown(
            "provider-protocol",
            self.protocol.clone(),
            [
                ("responses", "Responses"),
                ("chat_completions", "Chat Completions"),
                ("messages", "Messages (Anthropic)"),
            ]
            .map(|(k, l)| (k.into(), l.into()))
            .into(),
            self.busy,
            cx,
            |p, s, _, cx| {
                p.protocol = s;
                cx.notify();
            },
        );
        let balance = ui::dropdown(
            "provider-balance",
            self.balance.clone(),
            [
                ("auto", "自动探测"),
                ("none", "不查询"),
                ("official", "官方接口"),
                ("new_api", "New API"),
                ("sub2api", "sub2api"),
            ]
            .map(|(k, l)| (k.into(), l.into()))
            .into(),
            self.busy,
            cx,
            |p, s, _, cx| {
                p.balance = s;
                cx.notify();
            },
        );
        div()
            .id("provider-editor")
            .test_support()
            .max_h(px(650.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_2()
            .text_size(px(13.))
            .when_some(self.error.clone(), |d, e| {
                d.child(div().text_color(cx.theme().danger).child(e))
            })
            .child(
                div()
                    .flex()
                    .gap_3()
                    .items_center()
                    .child(
                        Button::new("provider-logo-upload")
                            .ghost()
                            .h(px(76.))
                            .disabled(self.busy)
                            .child(logo::render(&self.logo, &name, 64., cx))
                            .tooltip("上传供应商图标")
                            .on_click(cx.listener(|p, _, w, cx| p.upload(w, cx))),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child("供应商名称")
                            .child(
                                Input::new(&self.fields[0])
                                    .id("provider-name")
                                    .focus_bordered(false)
                                    .disabled(self.busy),
                            ),
                    ),
            )
            .child(div().mt_2().child("API 地址"))
            .child(
                Input::new(&self.fields[1])
                    .id("provider-api-url")
                    .focus_bordered(false)
                    .disabled(self.busy),
            )
            .child(
                div()
                    .flex()
                    .gap_4()
                    .mt_2()
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child("协议")
                            .child(protocol),
                    )
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child("余额查询")
                            .child(balance),
                    ),
            )
            .child(div().mt_2().child("API Key"))
            .child(
                Input::new(&self.fields[3])
                    .id("provider-api-key")
                    .focus_bordered(false)
                    .disabled(self.busy),
            )
            .child(div().mt_2().child("官网"))
            .child(
                Input::new(&self.fields[2])
                    .id("provider-website")
                    .focus_bordered(false)
                    .disabled(self.busy),
            )
            .child(ui::row(
                "启用此供应商",
                "",
                Switch::new("provider-enabled")
                    .checked(self.enabled)
                    .disabled(self.busy)
                    .on_click(cx.listener(|p, on, _, cx| {
                        p.enabled = *on;
                        cx.notify();
                    })),
                cx,
            ))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .mt_3()
                    .pt_4()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .gap_2()
                    .child(
                        Button::new("provider-cancel")
                            .outline()
                            .label("取消")
                            .disabled(self.busy)
                            .on_click(|_, w, cx| w.close_dialog(cx)),
                    )
                    .child(
                        Button::new("provider-save")
                            .primary()
                            .label(if self.busy { "保存中…" } else { "保存" })
                            .disabled(
                                self.busy
                                    || name.trim().is_empty()
                                    || self.fields[1].read(cx).value().trim().is_empty(),
                            )
                            .on_click(cx.listener(|p, _, w, cx| p.save(w, cx))),
                    ),
            )
    }
}
