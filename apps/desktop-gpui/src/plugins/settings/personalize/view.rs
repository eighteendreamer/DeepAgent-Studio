use super::super::{controls as ui, copy};
use crate::backend;
use deepagent_app_core::settings::{PersonalizationPatch, PersonalizationSettings};
use gpui_kit::{
    base::Disableable,
    component::{
        button::{Button, ButtonVariants},
        input::{Input, InputEvent, InputState, Textarea, TextareaState},
        switch::Switch,
        ActiveTheme, WindowExt,
    },
    prelude::*,
    *,
};

pub struct PersonalizePage {
    name: Entity<InputState>,
    instructions: Entity<TextareaState>,
    saved_name: String,
    value: Option<PersonalizationSettings>,
    busy: bool,
    error: Option<String>,
}

impl PersonalizePage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut page = Self {
            name: cx.new(|cx| {
                InputState::new(window, cx)
                    .validate(|value, _| value.encode_utf16().count() <= 32)
                    .placeholder(copy::text("settings.personalize.greetingPlaceholder"))
            }),
            instructions: cx.new(|cx| {
                TextareaState::new(window, cx).placeholder(copy::text(
                    "settings.personalize.customInstructionsPlaceholder",
                ))
            }),
            saved_name: String::new(),
            value: None,
            busy: false,
            error: None,
        };
        cx.observe(&page.name, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(&page.name, window, |p, _, e, w, cx| {
            if matches!(e, InputEvent::PressEnter { .. }) {
                p.save_name(w, cx);
            }
        })
        .detach();
        cx.observe(&page.instructions, |_, _, cx| cx.notify())
            .detach();
        page.load(window, cx);
        page
    }
    fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.busy = true;
        backend::run(
            window,
            cx,
            |s| {
                Ok((
                    s.settings.welcome_name().map_err(|e| e.to_string())?,
                    s.settings.personalization().map_err(|e| e.to_string())?,
                ))
            },
            |page, result, window, cx| {
                page.busy = false;
                match result {
                    Ok((name, value)) => {
                        page.name
                            .update(cx, |state, cx| state.set_value(name.clone(), window, cx));
                        page.instructions.update(cx, |state, cx| {
                            state.set_value(value.custom_instructions.clone(), window, cx)
                        });
                        page.saved_name = name;
                        page.value = Some(value);
                        page.error = None;
                    }
                    Err(error) => page.error = Some(error),
                }
            },
        );
    }
    fn save_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let name = self.name.read(cx).value().trim().to_owned();
        if name.is_empty() || name == self.saved_name {
            return;
        }
        self.busy = true;
        backend::run(
            window,
            cx,
            move |s| {
                s.settings
                    .set_welcome_name(&name)
                    .map_err(|e| e.to_string())
            },
            |page, result, window, cx| {
                page.busy = false;
                match result {
                    Ok(name) => {
                        page.name
                            .update(cx, |state, cx| state.set_value(name.clone(), window, cx));
                        page.saved_name = name;
                        page.error = None;
                        crate::feedback::success("已保存", window, cx);
                    }
                    Err(error) => page.error = Some(error),
                }
            },
        );
        cx.notify();
    }
    fn save(&mut self, patch: PersonalizationPatch, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || self.value.is_none() {
            return;
        }
        let saves_instructions = patch.custom_instructions.is_some();
        self.busy = true;
        backend::run(
            window,
            cx,
            move |s| {
                s.settings
                    .update_personalization(patch)
                    .map_err(|e| e.to_string())
            },
            move |page, result, window, cx| {
                page.busy = false;
                match result {
                    Ok(value) => {
                        if saves_instructions {
                            page.instructions.update(cx, |state, cx| {
                                state.set_value(value.custom_instructions.clone(), window, cx)
                            });
                        }
                        page.value = Some(value);
                        page.error = None;
                        crate::feedback::success("已保存", window, cx);
                    }
                    Err(error) => page.error = Some(error),
                }
            },
        );
        cx.notify();
    }
    fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let page = cx.entity().downgrade();
        window.open_dialog(cx, move |dialog, _, cx| {
            let page = page.clone();
            crate::theme::dialog(dialog, cx)
                .title(copy::text("settings.personalize.resetMemory"))
                .child(copy::text("settings.personalize.resetMemoryDesc"))
                .footer(
                    Button::new("personalize-reset-confirm")
                        .danger()
                        .label("重置")
                        .on_click(move |_, window, cx| {
                            let _ = page.update(cx, |page, cx| {
                                if page.busy {
                                    return;
                                }
                                page.busy = true;
                                backend::run(
                                    window,
                                    cx,
                                    |s| s.reset_memories(),
                                    |page, result, window, cx| {
                                        page.busy = false;
                                        match result {
                                            Ok(count) => crate::feedback::success(
                                                format!("已重置 {count} 条对话记忆"),
                                                window,
                                                cx,
                                            ),
                                            Err(error) => page.error = Some(error),
                                        }
                                    },
                                );
                            });
                            window.close_dialog(cx);
                        }),
                )
        });
    }
}
impl Render for PersonalizePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let value = self.value.as_ref();
        let busy = self.busy || value.is_none();
        let name = self.name.read(cx).value();
        let instructions = self.instructions.read(cx).value();
        let content = ui::body()
            .max_w(px(700.))
            .gap_8()
            .when_some(self.error.clone(), |d, error| {
                d.child(div().text_color(cx.theme().danger).child(error))
            })
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(ui::section_header(
                        copy::text("settings.personalize.greeting"),
                        Some(copy::text("settings.personalize.greetingDesc")),
                        cx,
                    ))
                    .child(
                        ui::card(cx).p_4().child(
                            div()
                                .w_full()
                                .flex()
                                .gap_2()
                                .child(
                                    Input::new(&self.name)
                                        .prefix(div().text_xs().child(copy::text(
                                            "settings.personalize.greetingPrefix",
                                        )))
                                        .id("personalize-name")
                                        .focus_bordered(false)
                                        .accessibility_id("personalize-name")
                                        .disabled(busy),
                                )
                                .child(
                                    Button::new("personalize-name-save")
                                        .primary()
                                        .label("保存")
                                        .disabled(
                                            busy || name.trim().is_empty()
                                                || name.trim() == self.saved_name,
                                        )
                                        .on_click(cx.listener(|p, _, w, cx| p.save_name(w, cx))),
                                ),
                        ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(copy::text("settings.personalize.customInstructions"))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(copy::text("settings.personalize.customInstructionsDesc")),
                    )
                    .child(
                        div().id("personalize-instructions").test_support().child(
                            Textarea::new(&self.instructions)
                                .h(px(300.))
                                .accessibility_id("personalize-instructions")
                                .disabled(busy),
                        ),
                    )
                    .child(
                        Button::new("personalize-instructions-save")
                            .self_end()
                            .primary()
                            .label("保存")
                            .disabled(
                                busy || value
                                    .is_none_or(|v| instructions.trim() == v.custom_instructions),
                            )
                            .on_click(cx.listener(|p, _, w, cx| {
                                p.save(
                                    PersonalizationPatch {
                                        custom_instructions: Some(
                                            p.instructions.read(cx).value().to_string(),
                                        ),
                                        ..Default::default()
                                    },
                                    w,
                                    cx,
                                )
                            })),
                    ),
            )
            .child(
                div()
                    .child(copy::text("settings.personalize.memory"))
                    .child(
                        div()
                            .text_xs()
                            .child(copy::text("settings.personalize.memoryDesc")),
                    ),
            )
            .child(
                ui::card(cx)
                    .child(ui::row(
                        copy::text("settings.personalize.enableMemory"),
                        copy::text("settings.personalize.enableMemoryDesc"),
                        Switch::new("personalize-memory")
                            .checked(value.is_some_and(|v| v.memory_enabled))
                            .disabled(busy)
                            .accessibility_label("启用记忆")
                            .on_click(cx.listener(|p, on, w, cx| {
                                p.save(
                                    PersonalizationPatch {
                                        memory_enabled: Some(*on),
                                        ..Default::default()
                                    },
                                    w,
                                    cx,
                                )
                            })),
                        cx,
                    ))
                    .child(ui::row(
                        copy::text("settings.personalize.skipToolMemory"),
                        copy::text("settings.personalize.skipToolMemoryDesc"),
                        Switch::new("personalize-skip-tools")
                            .checked(value.is_some_and(|v| v.skip_tool_memory))
                            .disabled(busy || value.is_none_or(|v| !v.memory_enabled))
                            .accessibility_label("跳过工具辅助对话")
                            .on_click(cx.listener(|p, on, w, cx| {
                                p.save(
                                    PersonalizationPatch {
                                        skip_tool_memory: Some(*on),
                                        ..Default::default()
                                    },
                                    w,
                                    cx,
                                )
                            })),
                        cx,
                    ))
                    .child(ui::last_row(
                        copy::text("settings.personalize.resetMemory"),
                        copy::text("settings.personalize.resetMemoryDesc"),
                        Button::new("personalize-reset")
                            .outline()
                            .label("重置")
                            .disabled(busy)
                            .on_click(cx.listener(|p, _, w, cx| p.reset(w, cx))),
                        cx,
                    )),
            );
        ui::page(
            "personalize-page",
            copy::text("settings.personalize.title"),
            cx,
        )
        .child(content)
    }
}
