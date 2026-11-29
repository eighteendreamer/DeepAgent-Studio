use super::{model, view::KnowledgePage};
use arc_controls::{Button as ArcButton, ButtonVariant};
use gpui_kit::{
    assets::IconName,
    base::{Disableable as _, FocusableExt as _, StyledExt as _},
    component::{
        button::{Button, ButtonVariants},
        input::Input,
        popover::Popover,
        ActiveTheme, Icon, Selectable,
    },
    prelude::*,
    *,
};
impl KnowledgePage {
    fn toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let editing = self.drawer_open && self.editor.is_some();
        let mut modes = div()
            .flex()
            .items_center()
            .rounded_lg()
            .bg(cx.theme().muted)
            .p(px(2.))
            .gap(px(2.));
        for (id, text, icon, graph) in [
            ("knowledge-graph", "图谱", IconName::Network, true),
            ("knowledge-list", "列表", IconName::List, false),
        ] {
            modes = modes.child(
                Button::new(id)
                    .ghost()
                    .focus_ring(false)
                    .icon(icon)
                    .label(text)
                    .selected(!graph)
                    .disabled(graph || editing || self.busy)
                    .when(graph, |b| b.tooltip("图谱待 Arc-rs 组件发布后接入"))
                    .h(px(28.))
                    .on_click(cx.listener(move |p, _, _, cx| p.mode(graph, cx))),
            );
        }
        let settings = cx.entity().downgrade();
        let drafts = self.data.as_ref().map_or(0, |d| d.drafts.len());
        div()
            .id("knowledge-toolbar")
            .test_support()
            .flex()
            .flex_none()
            .items_center()
            .flex_wrap()
            .gap_3()
            .px_4()
            .py(px(10.))
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap_2()
                    .flex_none()
                    .child(div().font_semibold().text_size(px(18.)).child("知识库"))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(cx.theme().muted_foreground)
                            .child(format!("共 {} 条", self.filtered(cx).len())),
                    ),
            )
            .child(
                div()
                    .id("knowledge-search")
                    .test_support()
                    .flex_1()
                    .min_w(px(144.))
                    .max_w(px(416.))
                    .child(
                        Input::new(&self.search)
                            .accessibility_id("knowledge-search")
                            .aria_label("搜索标题、正文或标签")
                            .prefix(Icon::new(IconName::Search).size(px(16.)))
                            .cleanable(true)
                            .focus_bordered(false)
                            .h(px(32.))
                            .bg(cx.theme().muted),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(modes)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .child(
                                Button::new("knowledge-drafts")
                                    .ghost()
                                    .focus_ring(false)
                                    .icon(IconName::Inbox)
                                    .accessibility_label(format!("待确认草稿（{drafts}）"))
                                    .tooltip("待确认草稿")
                                    .disabled(self.data.is_none() || self.busy)
                                    .h(px(32.))
                                    .w(px(32.))
                                    .when(drafts > 0, |b| {
                                        b.child(
                                            div()
                                                .text_size(px(10.))
                                                .text_color(rgb(0xb45309))
                                                .child(drafts.to_string()),
                                        )
                                    })
                                    .on_click(
                                        cx.listener(|p, _, w, cx| super::dialogs::drafts(p, w, cx)),
                                    ),
                            )
                            .child(
                                Button::new("knowledge-refresh")
                                    .ghost()
                                    .focus_ring(false)
                                    .icon(IconName::RefreshCw)
                                    .accessibility_label("刷新知识库")
                                    .tooltip("刷新")
                                    .h(px(32.))
                                    .w(px(32.))
                                    .disabled(self.loading || self.busy || editing)
                                    .on_click(cx.listener(|p, _, w, cx| p.load(true, w, cx))),
                            )
                            .child(
                                Popover::new("knowledge-settings-popover")
                                    .anchor(Anchor::TopRight)
                                    .on_open_change(cx.listener(|p, open, _, cx| {
                                        p.settings_open = *open;
                                        cx.notify();
                                    }))
                                    .trigger(
                                        Button::new("knowledge-settings")
                                            .ghost()
                                            .focus_ring(false)
                                            .icon(IconName::SlidersHorizontal)
                                            .accessibility_label("知识库设置")
                                            .disabled(self.data.is_none() || self.busy)
                                            .h(px(32.))
                                            .w(px(32.)),
                                    )
                                    .content(move |_, _, cx| {
                                        settings
                                            .upgrade()
                                            .map(|p| {
                                                p.update(cx, |p, cx| {
                                                    p.settings(cx).into_any_element()
                                                })
                                            })
                                            .unwrap_or_else(|| div().into_any_element())
                                    }),
                            )
                            .child(
                                ArcButton::new("knowledge-new")
                                    .icon(IconName::Plus)
                                    .label("新建条目")
                                    .foreground(rgb(0xffffff).into())
                                    .disabled(
                                        self.loading || self.busy || editing || self.data.is_none(),
                                    )
                                    .on_click(cx.listener(|p, _, w, cx| p.edit(None, w, cx))),
                            ),
                    ),
            )
    }
    fn results(&self, cx: &mut Context<Self>) -> AnyElement {
        let entries = self.filtered(cx);
        let root = div()
            .id("knowledge-content")
            .test_support()
            .aria_label("列表")
            .size_full()
            .min_h_0();
        if self.loading && self.data.is_none() {
            return root
                .flex()
                .items_center()
                .justify_center()
                .child("加载中…")
                .into_any_element();
        }
        if entries.is_empty() {
            let searched = !self.search.read(cx).value().trim().is_empty();
            return root.flex().flex_col().items_center().justify_center().gap_3().p_6()
                .text_size(px(13.)).text_color(cx.theme().muted_foreground)
                .child(Icon::new(if searched { IconName::Search } else { IconName::Network }).size(px(25.)))
                .child(div().max_w(px(500.)).text_center().child(if searched { "没有找到匹配的条目" } else { "暂无知识。可在此添加；开启自动沉淀后，失败后恢复的经验会自动保存。或者让智能体用 knowledge_write 主动保存。" }))
                .child(ArcButton::new("knowledge-empty-action").variant(ButtonVariant::Secondary)
                    .label(if searched { "清除搜索" } else { "新建条目" })
                    .disabled(self.busy || self.data.is_none() || (self.drawer_open && self.editor.is_some()))
                    .on_click(cx.listener(move |p, _, w, cx| {
                        if searched { p.search.update(cx, |s, cx| s.set_value("", w, cx)); }
                        else { p.edit(None, w, cx); }
                    }))).into_any_element();
        }
        let columns = model::columns(self.width);
        let mut grid = div()
            .w_full()
            .max_w(px(1024.))
            .mx_auto()
            .flex()
            .flex_col()
            .gap(px(6.));
        for row in entries.chunks(columns) {
            let mut line = div().flex().gap(px(6.)).w_full();
            for e in row {
                let (icon, bg, fg) = model::visual(&e.kind);
                let selected =
                    self.drawer_open && self.selected.as_ref().is_some_and(|s| s.id == e.id);
                let entry_id = e.id.clone();
                line = line.child(
                    Button::new(SharedString::from(format!("knowledge-entry-{}", e.id)))
                        .ghost()
                        .focus_ring(false)
                        .accessibility_label(e.title.clone())
                        .h_auto()
                        .flex_1()
                        .min_w_0()
                        .disabled(self.busy || (self.drawer_open && self.editor.is_some()))
                        .p_3()
                        .border_1()
                        .border_color(if selected {
                            cx.theme().border
                        } else {
                            gpui_kit::transparent_black()
                        })
                        .when(selected, |b| b.bg(cx.theme().muted))
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .items_center()
                                .gap_3()
                                .min_w_0()
                                .child(
                                    div()
                                        .size(px(36.))
                                        .flex_none()
                                        .rounded_lg()
                                        .bg(rgb(bg))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(Icon::new(icon).size(px(18.)).text_color(rgb(fg))),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .text_size(px(14.))
                                                .font_medium()
                                                .truncate()
                                                .child(e.title.clone()),
                                        )
                                        .child(
                                            div()
                                                .mt(px(2.))
                                                .text_size(px(12.))
                                                .font_normal()
                                                .text_color(cx.theme().muted_foreground)
                                                .truncate()
                                                .child(format!(
                                                    "{} · {}",
                                                    model::kind(&e.kind),
                                                    e.body
                                                        .chars()
                                                        .take(160)
                                                        .map(|c| if c == '\n' || c == '\r' {
                                                            ' '
                                                        } else {
                                                            c
                                                        })
                                                        .collect::<String>()
                                                )),
                                        ),
                                ),
                        )
                        .on_click(cx.listener(move |p, _, _, cx| {
                            if let Some(entry) = p
                                .data
                                .as_ref()
                                .and_then(|d| d.entries.iter().find(|e| e.id == entry_id))
                                .cloned()
                            {
                                p.select(entry, cx);
                            }
                        })),
                );
            }
            for _ in row.len()..columns {
                line = line.child(div().flex_1().min_w_0());
            }
            grid = grid.child(line);
        }
        root.overflow_y_scroll()
            .p_3()
            .child(grid)
            .into_any_element()
    }
}
impl Render for KnowledgePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = cx.entity().downgrade();
        let probe = canvas(
            move |b, _, cx| {
                let _ = page.update(cx, |p, cx| {
                    p.body_bounds = Some(b);
                    let width = f32::from(b.size.width);
                    if (p.width - width).abs() > 1. {
                        p.width = width;
                        cx.notify();
                    }
                });
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0();
        div()
            .id("knowledge-page")
            .test_support()
            .size_full()
            .overflow_hidden()
            .flex()
            .flex_col()
            .bg(crate::theme::workspace(cx))
            .text_color(cx.theme().foreground)
            .child(self.toolbar(cx))
            .when_some(self.error.clone(), |d, e| {
                d.child(
                    div()
                        .id("knowledge-error")
                        .test_support()
                        .px_4()
                        .py_2()
                        .text_size(px(12.))
                        .text_color(cx.theme().danger)
                        .child(e)
                        .child(
                            ArcButton::new("knowledge-retry")
                                .variant(ButtonVariant::Ghost)
                                .label("重试")
                                .on_click(cx.listener(|p, _, w, cx| p.load(false, w, cx))),
                        ),
                )
            })
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(probe)
                    .child(self.results(cx))
                    .child(self.detail(cx)),
            )
    }
}
