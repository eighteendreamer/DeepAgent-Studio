use super::{model, view::KnowledgePage};
use crate::backend::{self, knowledge};
use arc_controls::{Button, ButtonVariant, Select, SelectOption};
use deepagent_app_core::{KnowledgeDraftDto, KnowledgeDto};
use gpui_kit::{
    component::{
        input::{Input, InputEvent, InputState, Textarea, TextareaState},
        ActiveTheme,
    },
    prelude::*,
    *,
};

pub(super) struct Editor {
    page: WeakEntity<KnowledgePage>,
    pub(super) title: Entity<InputState>,
    pub(super) tags: Entity<InputState>,
    pub(super) body: Entity<TextareaState>,
    kind: String,
    scope: String,
    original: Option<KnowledgeDto>,
    saving: bool,
    error: Option<String>,
}
impl Editor {
    pub(super) fn new(
        page: WeakEntity<KnowledgePage>,
        original: Option<KnowledgeDto>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let title = cx.new(|cx| {
            InputState::new(w, cx)
                .placeholder("一个具体、可检索的标题")
                .default_value(original.as_ref().map_or("", |e| e.title.as_str()))
        });
        let tags = cx.new(|cx| {
            InputState::new(w, cx)
                .placeholder("用逗号分隔的标签")
                .default_value(
                    original
                        .as_ref()
                        .map_or_else(String::new, |e| e.tags.join(", ")),
                )
        });
        let body = cx.new(|cx| {
            TextareaState::new(w, cx)
                .placeholder("记录这个坑/解决方法/命令/配置是什么，以及如何应用。")
                .default_value(original.as_ref().map_or("", |e| e.body.as_str()))
        });
        for input in [&title, &tags] {
            cx.subscribe(input, |_, _, e, cx| {
                if matches!(e, InputEvent::Change) {
                    cx.notify();
                }
            })
            .detach();
        }
        cx.subscribe(&body, |_, _, e, cx| {
            if matches!(e, InputEvent::Change) {
                cx.notify();
            }
        })
        .detach();
        Self {
            page,
            title,
            tags,
            body,
            kind: original.as_ref().map_or("note", |e| &e.kind).to_owned(),
            scope: original.as_ref().map_or("global", |e| &e.scope).to_owned(),
            original,
            saving: false,
            error: None,
        }
    }
    fn ready(&self, cx: &App) -> bool {
        !self.saving
            && !self.title.read(cx).value().trim().is_empty()
            && !self.body.read(cx).value().trim().is_empty()
    }
    pub(super) fn submit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if !self.ready(cx) {
            return;
        }
        let Some(page) = self.page.upgrade() else {
            return;
        };
        if page.read(cx).busy {
            return;
        }
        let Some(service) = page.read(cx).data.as_ref().map(|d| d.service.clone()) else {
            return;
        };
        let draft = KnowledgeDraftDto {
            title: self.title.read(cx).value().to_string(),
            body: self.body.read(cx).value().to_string(),
            kind: Some(self.kind.clone()),
            scope: Some(self.scope.clone()),
            tags: model::tags(&self.tags.read(cx).value()),
            source_session: self
                .original
                .as_ref()
                .and_then(|e| e.source_session.clone()),
            tier: self.original.as_ref().and_then(|e| e.tier.clone()),
            importance: self.original.as_ref().and_then(|e| e.importance),
        };
        self.saving = true;
        self.error = None;
        page.update(cx, |p, cx| {
            p.busy = true;
            cx.notify();
        });
        backend::run(
            w,
            cx,
            move |_| {
                let saved = knowledge::save(&service, draft)?;
                Ok((saved, knowledge::snapshot(service)))
            },
            |d, result, w, cx| {
                d.saving = false;
                let _ = d.page.update(cx, |p, cx| {
                    p.busy = false;
                    cx.notify();
                });
                match result {
                    Ok((saved, snapshot)) => {
                        let _ = d.page.update(cx, |p, cx| {
                            p.data = Some(snapshot);
                            p.selected = Some(saved);
                            p.editor = None;
                            p.error = None;
                            p.detail_focus.focus(w, cx);
                            cx.notify();
                        });
                        crate::feedback::success("条目已保存", w, cx);
                    }
                    Err(e) => d.error = Some(format!("保存失败：{e}")),
                }
            },
        );
        cx.notify();
    }
}
impl Render for Editor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ready = self.ready(cx);
        let width = self.page.upgrade().map_or(480., |p| {
            let width = p.read(cx).width;
            if width < 640. {
                width
            } else {
                480.
            }
        });
        div()
            .id("knowledge-editor")
            .test_support()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("knowledge-editor-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_4()
                    .child(field(
                        "标题",
                        "knowledge-field-title",
                        Input::new(&self.title)
                            .accessibility_id("knowledge-field-title")
                            .aria_label("标题")
                            .focus_bordered(false)
                            .border_1()
                            .border_color(cx.theme().border)
                            .rounded_md()
                            .disabled(self.saving),
                    ))
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .child(
                                Select::new("knowledge-field-kind", "类型")
                                    .width(px((width - 44.) / 2.))
                                    .options(
                                        model::KINDS.iter().map(|(v, l)| SelectOption::new(*v, *l)),
                                    )
                                    .value(self.kind.clone())
                                    .disabled(self.saving)
                                    .on_value_change(cx.listener(|d, v: &SharedString, _, cx| {
                                        d.kind = v.to_string();
                                        cx.notify();
                                    })),
                            )
                            .child(
                                Select::new("knowledge-field-scope", "作用域")
                                    .width(px((width - 44.) / 2.))
                                    .options([
                                        SelectOption::new("global", "全局"),
                                        SelectOption::new("project", "项目"),
                                    ])
                                    .value(self.scope.clone())
                                    .disabled(self.original.is_some() || self.saving)
                                    .on_value_change(cx.listener(|d, v: &SharedString, _, cx| {
                                        d.scope = v.to_string();
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(field(
                        "标签",
                        "knowledge-field-tags",
                        Input::new(&self.tags)
                            .accessibility_id("knowledge-field-tags")
                            .aria_label("标签")
                            .focus_bordered(false)
                            .border_1()
                            .border_color(cx.theme().border)
                            .rounded_md()
                            .disabled(self.saving),
                    ))
                    .child(field(
                        "正文",
                        "knowledge-field-body",
                        Textarea::new(&self.body)
                            .accessibility_id("knowledge-field-body")
                            .aria_label("正文")
                            .appearance(false)
                            .border_1()
                            .border_color(cx.theme().border)
                            .rounded_md()
                            .h(px(192.))
                            .disabled(self.saving),
                    ))
                    .when_some(self.error.clone(), |d, e| {
                        d.child(
                            div()
                                .text_size(px(12.))
                                .text_color(cx.theme().danger)
                                .child(e),
                        )
                    }),
            )
            .child(
                div()
                    .flex_none()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .p_3()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("knowledge-editor-cancel")
                            .variant(ButtonVariant::Ghost)
                            .label("取消")
                            .disabled(self.saving)
                            .on_click(cx.listener(|d, _, w, cx| {
                                let _ = d.page.update(cx, |p, cx| p.cancel_edit(w, cx));
                            })),
                    )
                    .child(
                        Button::new("knowledge-editor-save")
                            .label(if self.saving {
                                "保存中…"
                            } else {
                                "保存"
                            })
                            .foreground(rgb(0xffffff).into())
                            .disabled(!ready)
                            .on_click(cx.listener(|d, _, w, cx| d.submit(w, cx))),
                    ),
            )
    }
}
fn field(label: &'static str, id: &'static str, input: impl IntoElement) -> Div {
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(6.))
        .text_size(px(12.))
        .child(label)
        .child(div().id(id).test_support().child(input))
}
