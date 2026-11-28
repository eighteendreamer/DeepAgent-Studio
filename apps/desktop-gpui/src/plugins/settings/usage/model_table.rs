//! Responsive Kit table. Native scroll handles own both axes; no wheel-delta emulation.
use super::{format, model::Counts, presentation::muted};
use gpui_kit::{
    component::{
        table::{Table, TableBody, TableCell, TableHead, TableHeader, TableRow},
        Sizable,
    },
    prelude::*,
    *,
};

const WIDTHS: [f32; 8] = [160., 95., 90., 90., 110., 105., 100., 100.];

#[derive(Clone, Default)]
struct ScrollState {
    horizontal: ScrollHandle,
    vertical: ScrollHandle,
}

#[derive(IntoElement)]
pub(super) struct ModelTable {
    rows: Vec<(String, Counts)>,
}
impl ModelTable {
    pub fn new(rows: Vec<(String, Counts)>) -> Self {
        Self { rows }
    }
}
impl RenderOnce for ModelTable {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let rows = self.rows;
        let state = window
            .use_keyed_state("usage-model-scroll", cx, |_, _| ScrollState::default())
            .read(cx)
            .clone();
        let vertical = state.vertical.clone();
        let width: f32 = WIDTHS.iter().sum();
        let header = Table::new()
            .small()
            .bg(crate::theme::card(cx))
            .text_size(px(11.))
            .child(
                TableHeader::new().bg(crate::theme::card(cx)).child(
                    TableRow::new().children(
                        [
                            "当前范围模型",
                            "Token 用量",
                            "输入 Token",
                            "输出 Token",
                            "其中缓存命中",
                            "缓存未命中",
                            "缓存命中率",
                            "预估成本 (USD)",
                        ]
                        .into_iter()
                        .enumerate()
                        .map(|(i, label)| {
                            TableHead::new()
                                .w(relative(WIDTHS[i] / width))
                                .min_w(px(WIDTHS[i]))
                                .px(px(6.))
                                .py(px(10.))
                                .when(i > 0, |c| c.text_right())
                                .child(label)
                        }),
                    ),
                ),
            );
        let empty = rows.is_empty();
        let body =
            TableBody::new().children(rows.into_iter().enumerate().map(|(row, (name, c))| {
                TableRow::new()
                    .id(("usage-model-row", row))
                    .border_0()
                    .children(
                        [
                            name,
                            format::tokens(c.total()),
                            format::tokens(c.input),
                            format::tokens(c.output),
                            format::tokens(c.cache_read),
                            format::tokens(c.cache_miss),
                            c.rate(),
                            c.cost_text(),
                        ]
                        .into_iter()
                        .enumerate()
                        .map(|(i, value)| {
                            TableCell::new()
                                .w(relative(WIDTHS[i] / width))
                                .min_w(px(WIDTHS[i]))
                                .px(px(6.))
                                .py(px(8.))
                                .when(i > 0, |c| c.text_right())
                                .child(
                                    div()
                                        .id(("usage-model-value", row * 8 + i))
                                        .test_support()
                                        .truncate()
                                        .child(value),
                                )
                        }),
                    )
            }));
        // One horizontal scroller keeps the fixed header and vertically scrolling rows aligned.
        div()
            .id("usage-model-table")
            .test_support()
            .mt(px(18.))
            .w_full()
            .min_w_0()
            .overflow_x_scroll()
            .restrict_scroll_to_axis()
            .track_scroll(&state.horizontal)
            .on_scroll(move |event, w, cx| {
                if !event.delta.pixel_delta(w.line_height()).x.is_zero() {
                    cx.stop_propagation();
                }
            })
            .child(
                div()
                    .w_full()
                    .min_w(px(width))
                    .id("usage-model-content")
                    .test_support()
                    .flex()
                    .flex_col()
                    .child(div().id("usage-model-header").test_support().child(header))
                    .child(
                        div()
                            .id("usage-model-rows")
                            .test_support()
                            .max_h(px(250.))
                            .overflow_y_scroll()
                            .restrict_scroll_to_axis()
                            .track_scroll(&state.vertical)
                            .on_scroll(move |event, w, cx| {
                                // A scrollable body consumes its vertical wheel without
                                // also moving the outer page or the horizontal viewport.
                                // With no vertical overflow, let the page receive it.
                                if !event.delta.pixel_delta(w.line_height()).y.is_zero()
                                    && vertical.max_offset().y > px(0.)
                                {
                                    cx.stop_propagation();
                                }
                            })
                            .child(
                                Table::new()
                                    .small()
                                    .accessibility_label("当前范围各模型 Token 用量与成本")
                                    .bg(crate::theme::card(cx))
                                    .text_size(px(11.))
                                    .child(body),
                            ),
                    )
                    .when(empty, |d| {
                        d.child(muted("当前范围暂无模型用量记录", cx).py_4())
                    }),
            )
    }
}
