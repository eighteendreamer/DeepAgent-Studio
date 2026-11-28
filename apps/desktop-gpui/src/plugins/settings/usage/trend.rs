//! Kit draws the series and hover; this page places the value axis on the right,
//! matching the original Arc chart without changing the locked Kit dependency.
use super::{
    format,
    model::{self, Counts, Point},
    presentation as ui,
};
use crate::plugins::settings::copy;
use gpui_kit::{
    component::{chart::AreaChart, ActiveTheme},
    prelude::*,
    *,
};

const PLOT_HEIGHT: f32 = 160.;
const AXIS_WIDTH: f32 = 48.;

pub(super) fn panel(
    points: &[Point],
    monthly: bool,
    total: &Counts,
    rows: Vec<(String, Counts)>,
    cx: &App,
) -> impl IntoElement {
    let data = model::trend(points, monthly);
    let max = data.iter().map(|(_, v)| *v).fold(0., f64::max);
    let ceiling = format::axis_ceiling(max);
    let labels = data
        .iter()
        .enumerate()
        .filter(|(i, _)| {
            *i == data.len() - 1 || *i % (data.len().saturating_sub(1).div_ceil(5).max(1)) == 0
        })
        .map(|(i, (key, _))| (i, format::axis(key)))
        .collect::<Vec<_>>();
    let last = data.len().saturating_sub(1).max(1);
    let stroke = cx.theme().foreground;
    let chart = AreaChart::new(data)
        .id("usage-trend-chart")
        .x(|p: &(String, f64)| p.0.clone())
        .y(|p| p.1)
        .linear()
        .stroke(stroke)
        .fill(stroke.opacity(0.07))
        .y_domain(0., ceiling)
        .y_padding(0., 0.)
        .x_axis(false)
        .y_axis(false)
        .y_tick_count(5)
        .grid_columns(0)
        .grid_dashed(false)
        .tooltip_title(|p| p.0.clone().into())
        .tooltip_value(|_, _, v| {
            format!("{} Token", format::tokens(v.max(0.).round() as u64)).into()
        });
    let value_axis = div()
        .id("usage-trend-value-axis")
        .test_support()
        .relative()
        .w(px(AXIS_WIDTH))
        .h(px(PLOT_HEIGHT))
        .flex_shrink_0()
        .children((0..5).map(|i| {
            ui::muted(
                format::tokens((ceiling * (4 - i) as f64 / 4.).round() as u64),
                cx,
            )
            .absolute()
            .left(px(10.))
            .top(px(PLOT_HEIGHT * i as f32 / 4. - 6.))
        }));
    ui::panel(cx)
        .id("usage-trend-panel")
        .test_support()
        .flex_1()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .mb(px(20.))
                .child(ui::heading(
                    copy::text("settings.usage.trend"),
                    if monthly {
                        "每月总 Token 用量"
                    } else {
                        "每日总 Token 用量"
                    },
                    cx,
                ))
                .child(ui::muted(
                    format!("{} Token", format::tokens(total.total())),
                    cx,
                )),
        )
        .child(
            div()
                .flex()
                .w_full()
                .h(px(PLOT_HEIGHT))
                .child(
                    div()
                        .id("usage-trend-plot")
                        .test_support()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .child(chart),
                )
                .child(value_axis),
        )
        .child(
            div()
                .relative()
                .mr(px(AXIS_WIDTH))
                .mt(px(8.))
                .h(px(20.))
                .children(labels.into_iter().map(|(i, label)| {
                    ui::muted(label, cx)
                        .absolute()
                        .top_0()
                        .when(i == 0, |d| d.left_0())
                        .when(i == last, |d| d.right_0())
                        .when(i > 0 && i < last, |d| {
                            d.left(relative(i as f32 / last as f32)).ml(px(-20.))
                        })
                })),
        )
        .child(ui::model_table(rows, cx))
}
