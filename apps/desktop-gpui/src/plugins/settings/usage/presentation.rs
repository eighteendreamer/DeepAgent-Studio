//! Usage-only dashboard layout, following UsageSettings.css. No settings host policy.
use super::{
    format,
    model::{Counts, Point},
};
use crate::plugins::settings::{controls, copy};
use gpui_kit::{
    component::{
        table::{Table, TableBody, TableCell, TableHead, TableHeader, TableRow},
        ActiveTheme, Sizable,
    },
    prelude::*,
    *,
};
use jiff::civil::Date;

pub(super) fn muted(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_size(px(11.))
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

pub(super) fn panel(cx: &App) -> Div {
    controls::card(cx).min_w_0().p(px(20.)).flex_shrink_0()
}

pub(super) fn heading(
    title: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
    cx: &App,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title.into()),
        )
        .child(muted(subtitle, cx))
}

pub(super) fn summary(total: &Counts, points: &[Point], cx: &App) -> impl IntoElement {
    let active = points.iter().filter(|p| p.counts.total() > 0).count();
    let average = (total.total() as f64 / points.len().max(1) as f64).round() as u64;
    div()
        .id("usage-summary")
        .test_support()
        .flex()
        .items_end()
        .justify_between()
        .flex_wrap()
        .gap(px(24.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .child(muted(copy::text("settings.usage.rangeTotal"), cx))
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(7.))
                        .child(
                            div()
                                .id("usage-range-total")
                                .test_support()
                                .aria_label(total.total().to_string())
                                .text_size(px(39.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(format::tokens(total.total())),
                        )
                        .child(muted("Token", cx)),
                ),
        )
        .child(
            div().flex().flex_wrap().gap(px(32.)).pb(px(4.)).children(
                [
                    ("活跃天数", format!("{active} 天")),
                    ("日均消耗", format::tokens(average)),
                    ("缓存命中率", total.rate()),
                    ("预估成本 (USD)", total.cost_text()),
                ]
                .map(|(label, value)| {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(7.))
                        .child(muted(label, cx))
                        .child(
                            div()
                                .text_size(px(23.))
                                .font_weight(FontWeight::MEDIUM)
                                .child(value),
                        )
                }),
            ),
        )
}

pub(super) fn day_panel(date: Date, counts: &Counts, width: f32, cx: &App) -> impl IntoElement {
    let mut rows = div().flex().flex_col().gap(px(14.));
    for (key, value) in [
        ("input", format::tokens(counts.input)),
        ("output", format::tokens(counts.output)),
        ("dayCache", format::tokens(counts.cache_read)),
        ("cacheRate", counts.rate()),
        ("cacheMiss", format::tokens(counts.cache_miss)),
        ("cacheWrite", format::tokens(counts.cache_write)),
        ("estimatedCost", counts.cost_text()),
    ] {
        rows = rows.child(
            div()
                .flex()
                .justify_between()
                .gap_2()
                .child(muted(copy::text(&format!("settings.usage.{key}")), cx))
                .child(
                    div()
                        .text_size(px(11.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(value),
                ),
        );
    }
    let mut tint = cx.theme().foreground;
    tint.a = 0.03;
    div()
        .id("usage-day-panel")
        .test_support()
        .w(px(width))
        .flex_shrink_0()
        .min_w_0()
        .rounded_xl()
        .bg(tint)
        .p(px(21.))
        .flex()
        .flex_col()
        .child(
            div()
                .id("usage-selected-day")
                .test_support()
                .aria_label(date.to_string())
                .child(muted(format::date(date), cx)),
        )
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(px(7.))
                .mt(px(9.))
                .mb(px(22.))
                .child(
                    div()
                        .text_size(px(28.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(format::tokens(counts.total())),
                )
                .child(muted("Token", cx)),
        )
        .child(rows)
        .child(
            muted(
                copy::text(if counts.total() > 0 {
                    "settings.usage.dayHint"
                } else {
                    "settings.usage.emptyDay"
                }),
                cx,
            )
            .mt(px(20.))
            .text_size(px(10.)),
        )
}

const WIDTHS: [f32; 8] = [160., 95., 90., 90., 110., 105., 100., 100.];

pub(super) fn model_table(rows: Vec<(String, Counts)>, cx: &App) -> impl IntoElement {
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
                            .w(px(WIDTHS[i]))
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
    let body = TableBody::new().children(rows.into_iter().enumerate().map(|(i, (name, c))| {
        TableRow::new()
            .id(("usage-model-row", i))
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
                        .w(px(WIDTHS[i]))
                        .min_w(px(WIDTHS[i]))
                        .px(px(6.))
                        .py(px(8.))
                        .when(i > 0, |c| c.text_right())
                        .child(div().truncate().child(value))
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
        .child(
            div()
                .w(px(width))
                .flex()
                .flex_col()
                .child(header)
                .child(
                    div()
                        .id("usage-model-rows")
                        .max_h(px(250.))
                        .overflow_y_scroll()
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
