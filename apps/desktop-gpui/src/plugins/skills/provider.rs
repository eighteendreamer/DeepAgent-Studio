use crate::backend;
use deepagent_app_core::ApiKeySource;
use gpui_kit::base::{Disableable as _, StyledExt as _};
use gpui_kit::{
    component::{
        button::{Button, ButtonVariants},
        input::{Input, InputEvent, InputState},
        ActiveTheme, WindowExt,
    },
    prelude::*,
    *,
};
pub(super) struct Provider {
    input: Entity<InputState>,
    source: Option<ApiKeySource>,
    busy: bool,
    message: Option<String>,
    error: Option<String>,
    epoch: u64,
}
impl Provider {
    pub fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| {
            InputState::new(w, cx)
                .placeholder("输入自定义 API Key")
                .masked(true)
        });
        cx.subscribe_in(&input, w, |p, _, e, w, cx| {
            if matches!(e, InputEvent::PressEnter { .. }) && !p.busy {
                p.save(false, w, cx);
            }
        })
        .detach();
        Self {
            input,
            source: None,
            busy: false,
            message: None,
            error: None,
            epoch: 0,
        }
    }
    pub fn visibility(&mut self, open: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.epoch += 1;
        let epoch = self.epoch;
        self.message = None;
        self.error = None;
        self.busy = false;
        self.input.update(cx, |s, cx| s.set_value("", w, cx));
        if open {
            self.busy = true;
            backend::run(
                w,
                cx,
                |s| s.skills.key_source(),
                move |p, r, _, _| {
                    if p.epoch != epoch {
                        return;
                    }
                    p.busy = false;
                    match r {
                        Ok(source) => p.source = Some(source),
                        Err(e) => p.error = Some(e),
                    }
                },
            );
        }
        cx.notify();
    }
    fn save(&mut self, clear: bool, w: &mut Window, cx: &mut Context<Self>) {
        let key = (!clear).then(|| self.input.read(cx).value().to_string());
        self.busy = true;
        self.error = None;
        let epoch = self.epoch;
        backend::run(
            w,
            cx,
            move |s| {
                s.skills.save_key(key)?;
                s.skills.key_source()
            },
            move |p, r, w, cx| {
                if p.epoch != epoch {
                    return;
                }
                p.busy = false;
                match r {
                    Ok(source) => {
                        p.source = Some(source);
                        p.input.update(cx, |s, cx| s.set_value("", w, cx));
                        p.message = Some(
                            if clear {
                                "已恢复默认密钥"
                            } else {
                                "API Key 已保存"
                            }
                            .into(),
                        );
                    }
                    Err(e) => p.error = Some(e),
                }
            },
        );
        cx.notify();
    }
    fn test(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.busy = true;
        self.error = None;
        self.message = None;
        let epoch = self.epoch;
        backend::run(
            w,
            cx,
            |s| s.skills.test_key(s),
            move |p, r, _, _| {
                if p.epoch != epoch {
                    return;
                }
                p.busy = false;
                match r {
                    Ok(msg) => p.message = Some(msg),
                    Err(e) => p.error = Some(e),
                }
            },
        );
        cx.notify();
    }
}
impl Render for Provider {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = div()
            .id("skills-provider-panel")
            .test_support()
            .w(px(300.))
            .p_3()
            .flex()
            .flex_col()
            .gap_3()
            .child(div().text_size(px(14.)).font_semibold().child("SkillsMP"))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(cx.theme().muted_foreground)
                    .child(match self.source {
                        Some(ApiKeySource::User) => "正在使用自定义密钥",
                        Some(ApiKeySource::Builtin) => "正在使用内置密钥",
                        Some(ApiKeySource::None) => "匿名访问",
                        None => "正在读取配置…",
                    }),
            )
            .child(
                Input::new(&self.input)
                    .accessibility_id("skills-api-key")
                    .aria_label("SkillsMP API Key")
                    .focus_bordered(false)
                    .border_color(cx.theme().border),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new("skills-key-save")
                            .outline()
                            .border_color(cx.theme().border)
                            .label("保存")
                            .disabled(self.busy || self.input.read(cx).value().trim().is_empty())
                            .on_click(cx.listener(|p, _, w, cx| p.save(false, w, cx))),
                    )
                    .child(
                        Button::new("skills-key-test")
                            .ghost()
                            .label("测试连接")
                            .disabled(self.busy)
                            .on_click(cx.listener(|p, _, w, cx| p.test(w, cx))),
                    )
                    .child(
                        Button::new("skills-key-clear")
                            .ghost()
                            .label("清除")
                            .disabled(self.busy || self.source != Some(ApiKeySource::User))
                            .on_click(cx.listener(|_, _, w, cx| {
                                let owner = cx.entity().downgrade();
                                w.open_dialog(cx, move |d, _, cx| {
                                    let owner = owner.clone();
                                    crate::theme::dialog(d, cx)
                                        .centered()
                                        .title("清除自定义密钥？")
                                        .child("恢复使用内置密钥或匿名访问。")
                                        .footer(crate::ui::confirmation_footer())
                                        .on_ok(move |_, w, cx| {
                                            let _ = owner.update(cx, |p, cx| p.save(true, w, cx));
                                            true
                                        })
                                });
                            })),
                    ),
            );
        if let Some(message) = &self.message {
            body = body.child(div().text_size(px(12.)).child(message.clone()));
        }
        if let Some(error) = &self.error {
            body = body.child(
                div()
                    .text_size(px(12.))
                    .text_color(cx.theme().danger)
                    .child(error.clone()),
            );
        }
        body.child(
            div()
                .flex()
                .gap_2()
                .child(
                    Button::new("skills-key-login")
                        .link()
                        .label("获取 API Key")
                        .on_click(|_, _, cx| cx.open_url("https://skillsmp.com/auth/login")),
                )
                .child(
                    Button::new("skills-key-docs")
                        .link()
                        .label("API 文档")
                        .on_click(|_, _, cx| cx.open_url("https://skillsmp.com/docs/api")),
                ),
        )
    }
}
