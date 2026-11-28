//! Usage-only dashboard layout, following UsageSettings.css. No settings host policy.
use super::{
    format,
    model::{Counts, Point},
};
use crate::plugins::settings::{controls, copy};
use gpui_kit::{component::ActiveTheme, prelude::*, *};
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

pub(super) fn model_table(rows: Vec<(String, Counts)>, _: &App) -> impl IntoElement {
    super::model_table::ModelTable::new(rows)
}
