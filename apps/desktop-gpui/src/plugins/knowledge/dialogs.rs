use super::view::KnowledgePage;
use crate::backend::{self, knowledge};
use arc_controls::{Button, ButtonVariant};
use deepagent_app_core::KnowledgeDto;
use gpui_kit::{
    base::{Disableable as _, FocusableExt as _, StyledExt as _},
    component::{switch::Switch, ActiveTheme, WindowExt},
    prelude::*,
    *,
};

impl KnowledgePage {
    pub(super) fn settings(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut content = div()
            .id("knowledge-settings-content")
            .test_support()
            .w(px(240.))
            .p_3()
            .flex()
            .flex_col()
            .gap_3()
            .text_size(px(13.))
            .child(div().font_medium().child("知识库设置"));
        if let Some(data) = &self.data {
            for (id, label, hint, value, capture) in [
                (
                    "knowledge-passive",
                    "自动注入",
                    "开启后，每轮对话会自动带入相关的知识条目。",
                    data.passive,
                    false,
                ),
                (
                    "knowledge-capture",
                    "自动沉淀",
                    "会话结束后判断并保存可复用经验。",
                    data.capture,
                    true,
                ),
            ] {
                content = content.child(
                    div()
                        .flex()
                        .items_start()
                        .gap_3()
                        .child(
                            div().flex_1().child(label).child(
                                div()
                                    .mt_1()
                                    .text_size(px(11.))
                                    .text_color(cx.theme().muted_foreground)
                                    .child(hint),
                            ),
                        )
                        .child(
                            Switch::new(id)
                                .checked(value)
                                .focus_ring(false)
                                .disabled(self.busy)
                                .accessibility_label(label)
                                .on_change(cx.listener(move |p, v, w, cx| {
                                    let Some(service) = p.data.as_ref().map(|d| d.service.clone())
                                    else {
                                        return;
                                    };
                                    p.busy = true;
                                    let next = *v;
                                    backend::run(
                                        w,
                                        cx,
                                        move |_| {
                                            if capture {
                                                service.set_auto_capture(next);
                                            } else {
                                                service.set_passive_enabled(next);
                                            }
                                            Ok(knowledge::snapshot(service))
                                        },
                                        |p, r, _, _| {
                                            p.busy = false;
                                            match r {
                                                Ok(data) => p.data = Some(data),
                                                Err(e) => p.error = Some(e),
                                            }
                                        },
                                    );
                                    cx.notify();
                                })),
                        ),
                );
            }
        }
        content
    }
}

pub(super) fn drafts(p: &mut KnowledgePage, w: &mut Window, cx: &mut Context<KnowledgePage>) {
    let Some(data) = p.data.clone() else {
        return;
    };
    p.dialog_open = true;
    let owner = cx.entity().downgrade();
    let close = owner.clone();
    let view = cx.new(|_| Drafts {
        page: owner,
        data,
        busy: false,
        error: None,
    });
    w.open_dialog(cx, move |d, _, cx| {
        crate::theme::dialog(d, cx)
            .centered()
            .title(format!("待确认草稿（{}）", view.read(cx).data.drafts.len()))
            .width(px(560.))
            .keyboard(!view.read(cx).busy)
            .overlay_closable(!view.read(cx).busy)
            .close_button(!view.read(cx).busy)
            .on_close({
                let close = close.clone();
                move |_, _, cx| {
                    let _ = close.update(cx, |p, cx| {
                        p.dialog_open = false;
                        cx.notify();
                    });
                }
            })
            .child(view.clone())
    });
    cx.notify();
}
struct Drafts {
    page: WeakEntity<KnowledgePage>,
    data: knowledge::Snapshot,
    busy: bool,
    error: Option<String>,
}
impl Drafts {
    fn apply(&mut self, entry: KnowledgeDto, accept: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let service = self.data.service.clone();
        self.busy = true;
        self.error = None;
        backend::run(
            w,
            cx,
            move |_| {
                if accept {
                    service.accept_draft(&entry.id).map_err(|e| e.to_string())?;
                } else {
                    service
                        .discard_draft(&entry.id)
                        .map_err(|e| e.to_string())?;
                }
                Ok(knowledge::snapshot(service))
            },
            |d, r, _, cx| {
                d.busy = false;
                match r {
                    Ok(data) => {
                        d.data = data.clone();
                        let _ = d.page.update(cx, |p, cx| {
                            p.data = Some(data);
                            cx.notify();
                        });
                    }
                    Err(e) => d.error = Some(e),
                }
            },
        );
        cx.notify();
    }
}
impl Render for Drafts {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = div()
            .id("knowledge-drafts-dialog")
            .test_support()
            .max_h(px(560.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_2();
        if self.data.drafts.is_empty() {
            body = body.child(
                div()
                    .py_6()
                    .text_center()
                    .text_size(px(13.))
                    .child("暂无待确认草稿。"),
            );
        }
        for (i, entry) in self.data.drafts.iter().enumerate() {
            let accept = entry.clone();
            let discard = entry.clone();
            body = body.child(
                div()
                    .p_3()
                    .rounded_lg()
                    .border_1()
                    .border_color(cx.theme().border)
                    .child(
                        div()
                            .font_medium()
                            .text_size(px(14.))
                            .child(entry.title.clone()),
                    )
                    .child(div().my_2().text_size(px(12.)).child(entry.body.clone()))
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                Button::new(("knowledge-draft-discard", i))
                                    .variant(ButtonVariant::Ghost)
                                    .label("丢弃")
                                    .disabled(self.busy)
                                    .on_click(cx.listener(move |d, _, w, cx| {
                                        d.apply(discard.clone(), false, w, cx)
                                    })),
                            )
                            .child(
                                Button::new(("knowledge-draft-accept", i))
                                    .label("采纳")
                                    .foreground(rgb(0xffffff).into())
                                    .disabled(self.busy)
                                    .on_click(cx.listener(move |d, _, w, cx| {
                                        d.apply(accept.clone(), true, w, cx)
                                    })),
                            ),
                    ),
            );
        }
        body.when_some(self.error.clone(), |d, e| {
            d.child(div().text_color(cx.theme().danger).child(e))
        })
    }
}

pub(super) fn delete(p: &mut KnowledgePage, w: &mut Window, cx: &mut Context<KnowledgePage>) {
    let (Some(entry), Some(data)) = (p.selected.clone(), p.data.clone()) else {
        return;
    };
    p.dialog_open = true;
    let close = cx.entity().downgrade();
    let dialog = cx.new(|_| Delete {
        page: close.clone(),
        entry,
        data,
        busy: false,
        error: None,
    });
    w.open_dialog(cx, move |d, _, cx| {
        crate::theme::dialog(d, cx)
            .centered()
            .title("删除知识条目？")
            .width(px(420.))
            .keyboard(!dialog.read(cx).busy)
            .close_button(!dialog.read(cx).busy)
            .overlay_closable(!dialog.read(cx).busy)
            .on_close({
                let close = close.clone();
                move |_, _, cx| {
                    let _ = close.update(cx, |p, cx| {
                        p.dialog_open = false;
                        cx.notify();
                    });
                }
            })
            .child(dialog.clone())
    });
    cx.notify();
}
struct Delete {
    page: WeakEntity<KnowledgePage>,
    entry: KnowledgeDto,
    data: knowledge::Snapshot,
    busy: bool,
    error: Option<String>,
}
impl Delete {
    fn submit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        let service = self.data.service.clone();
        let id = self.entry.id.clone();
        backend::run(
            w,
            cx,
            move |_| {
                service.delete(&id).map_err(|e| e.to_string())?;
                Ok(knowledge::snapshot(service))
            },
            |d, r, w, cx| {
                d.busy = false;
                match r {
                    Ok(data) => {
                        let _ = d.page.update(cx, |p, cx| {
                            p.data = Some(data);
                            p.selected = None;
                            p.drawer_open = false;
                            p.editor = None;
                            cx.notify();
                        });
                        w.close_dialog(cx);
                        crate::feedback::success("条目已删除", w, cx);
                    }
                    Err(e) => d.error = Some(format!("删除失败：{e}")),
                }
            },
        );
        cx.notify();
    }
}
impl Render for Delete {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("knowledge-delete-dialog")
            .test_support()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .text_size(px(13.))
                    .child(format!("「{}」将被永久删除。", self.entry.title)),
            )
            .when_some(self.error.clone(), |d, e| {
                d.child(div().text_color(cx.theme().danger).child(e))
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("knowledge-delete-cancel")
                            .variant(ButtonVariant::Secondary)
                            .label("取消")
                            .disabled(self.busy)
                            .on_click(|_, w, cx| {
                                w.close_dialog(cx);
                            }),
                    )
                    .child(
                        Button::new("knowledge-delete-confirm")
                            .variant(ButtonVariant::Danger)
                            .label(if self.busy { "删除中…" } else { "删除" })
                            .disabled(self.busy)
                            .on_click(cx.listener(|d, _, w, cx| d.submit(w, cx))),
                    ),
            )
    }
}
