use super::{model, view::KnowledgePage};
use gpui_kit::{
    assets::IconName,
    base::{Disableable as _, FocusableExt as _, StyledExt as _},
    component::{
        button::{Button, ButtonVariants},
        text::TextView,
        ActiveTheme,
    },
    prelude::*,
    *,
};
impl KnowledgePage {
    pub(super) fn detail(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut header = div()
            .p_4()
            .border_b_1()
            .border_color(cx.theme().border)
            .flex()
            .items_start()
            .gap_2();
        let mut body = div().flex_1().min_h_0().flex().flex_col();
        let editing = self.editor.is_some();
        let title = if editing {
            if self.selected.is_some() {
                "编辑条目".into()
            } else {
                "新建条目".into()
            }
        } else {
            self.selected
                .as_ref()
                .map_or_else(String::new, |e| e.title.clone())
        };
        let mut heading = div().flex_1().min_w_0().child(
            div()
                .text_size(px(16.))
                .font_semibold()
                .child(title.clone()),
        );
        if let Some(e) = self.selected.clone().filter(|_| !editing) {
            heading = heading.child(
                div()
                    .mt_1()
                    .text_size(px(12.))
                    .text_color(cx.theme().muted_foreground)
                    .child(format!(
                        "{} · {}",
                        model::kind(&e.kind),
                        model::scope(&e.scope)
                    )),
            );
            header = header
                .child(heading)
                .child(
                    Button::new("knowledge-edit")
                        .ghost()
                        .focus_ring(false)
                        .icon(IconName::SquarePen)
                        .accessibility_label("编辑")
                        .disabled(self.busy)
                        .on_click(
                            cx.listener(move |p, _, w, cx| p.edit(p.selected.clone(), w, cx)),
                        ),
                )
                .child(
                    Button::new("knowledge-delete")
                        .ghost()
                        .focus_ring(false)
                        .icon(IconName::Trash)
                        .accessibility_label("删除")
                        .disabled(self.busy)
                        .on_click(cx.listener(|p, _, w, cx| super::dialogs::delete(p, w, cx))),
                );
            let mut content = div()
                .id("knowledge-detail-scroll")
                .test_support()
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p_4();
            if !e.tags.is_empty() {
                let mut tags = div().flex().flex_wrap().gap(px(6.)).mb_4();
                for tag in e.tags {
                    tags = tags.child(
                        div()
                            .rounded_full()
                            .border_1()
                            .border_color(cx.theme().border)
                            .px_2()
                            .py(px(2.))
                            .max_w_full()
                            .text_size(px(12.))
                            .child(format!("#{tag}")),
                    );
                }
                content = content.child(tags);
            }
            // Escape as text in <pre>: old frontend shows source, not rendered Markdown.
            let escaped = e
                .body
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            content = content
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(cx.theme().muted_foreground)
                        .mb_2()
                        .child("正文"),
                )
                .child(
                    TextView::html("knowledge-detail-body", format!("<pre>{escaped}</pre>"))
                        .selectable(true)
                        .scrollable(false),
                );
            body = body.child(content);
        } else {
            header = header.child(heading);
            if let Some(editor) = &self.editor {
                body = body.child(editor.clone());
            }
        }
        header = header.child(
            Button::new("knowledge-detail-close")
                .ghost()
                .focus_ring(false)
                .icon(IconName::X)
                .accessibility_label("关闭")
                .track_focus(&self.detail_focus)
                .disabled(self.busy)
                .on_click(cx.listener(|p, _, _, cx| p.close(cx))),
        );
        let p = cx.entity().downgrade();
        let outside = p.clone();
        arc_controls::Drawer::new("knowledge-detail", title, header, body, move |_, cx| {
            let _ = p.update(cx, |p, cx| p.close(cx));
        })
        .open(self.drawer_open)
        .on_interact_outside(move |event, _, cx| {
            let _ = outside.update(cx, |p, cx| {
                if p.body_bounds
                    .is_some_and(|bounds| bounds.contains(&event.position))
                {
                    p.close(cx);
                }
            });
        })
        .width(if self.width < 640. { self.width } else { 480. })
        .colors(crate::theme::viewport(cx), cx.theme().border)
    }
}
