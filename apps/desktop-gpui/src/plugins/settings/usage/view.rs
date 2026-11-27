use super::{
    super::{controls as ui, copy},
    model::{self, Counts, Day, Point},
};
use crate::backend;
use gpui_kit::{
    base::Disableable,
    component::{
        button::{Button, ButtonVariants},
        chart::LineChart,
        menu::{DropdownMenu, PopupMenuItem},
        ActiveTheme, Selectable,
    },
    prelude::*,
    *,
};
use jiff::{civil::Date, ToSpan, Zoned};

pub struct UsagePage {
    days: Vec<Day>,
    today: Date,
    period: usize,
    model: Option<String>,
    year: i16,
    selected: Date,
    busy: bool,
    error: Option<String>,
    day_focus: std::collections::BTreeMap<Date, FocusHandle>,
    focused: Option<Date>,
    pinned: Option<u8>,
    preview: Option<u8>,
}
impl UsagePage {
    pub fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let today = Zoned::now().date();
        let mut page = Self {
            days: Vec::new(),
            today,
            period: 30,
            model: None,
            year: today.year(),
            selected: today,
            busy: false,
            error: None,
            day_focus: Default::default(),
            focused: None,
            pinned: None,
            preview: None,
        };
        page.load(w, cx);
        page
    }
    pub(super) fn load(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.today = Zoned::now().date();
        if self.year < self.today.year() - 1 {
            self.year = self.today.year() - 1;
        }
        let today = self.today;
        backend::run(
            w,
            cx,
            move |s| {
                let zone = jiff::tz::TimeZone::system();
                let name = zone.iana_name().unwrap_or("UTC");
                let start = Date::new(today.year() - 1, 1, 1)
                    .map_err(|e| e.to_string())?
                    .to_zoned(zone.clone())
                    .map_err(|e| e.to_string())?
                    .timestamp()
                    .as_millisecond();
                let end = today
                    .checked_add(1.days())
                    .map_err(|e| e.to_string())?
                    .to_zoned(zone.clone())
                    .map_err(|e| e.to_string())?
                    .timestamp()
                    .as_millisecond();
                s.costs
                    .daily_usage(start, end, name)
                    .map(|rows| rows.into_iter().map(Day::from).collect())
                    .map_err(|e| e.to_string())
            },
            |p, r, _, _| {
                p.busy = false;
                match r {
                    Ok(days) => {
                        p.days = days;
                        p.pinned = None;
                        p.preview = None;
                        p.focused = None;
                        if p.model
                            .as_ref()
                            .is_some_and(|m| !model::models(&p.days).contains(m))
                        {
                            p.model = None;
                        }
                        p.error = None;
                    }
                    Err(e) => p.error = Some(e),
                }
            },
        );
    }
    fn range(&self) -> (Date, Date) {
        (
            if self.period == 0 {
                Date::new(self.today.year(), 1, 1).unwrap()
            } else {
                self.today
                    .checked_sub((self.period as i32 - 1).days())
                    .unwrap()
            },
            self.today,
        )
    }
    fn calendar(&mut self, points: &[Point], cx: &mut Context<Self>) -> impl IntoElement {
        let start = Date::new(self.year, 1, 1).unwrap();
        let offset = start.weekday().to_monday_zero_offset() as usize;
        let days = start.days_in_year() as usize;
        let max = points.iter().map(|p| p.counts.total()).max().unwrap_or(0);
        let counts: std::collections::BTreeMap<_, _> = points
            .iter()
            .map(|p| (p.date.as_str(), p.counts.total()))
            .collect();
        let mut grid = div().flex().gap(px(2.));
        for week in 0..(days + offset).div_ceil(7) {
            let mut column = div().flex().flex_col().gap(px(2.));
            for day in 0..7 {
                let index = week * 7 + day;
                if index < offset || index - offset >= days {
                    column = column.child(div().size(px(10.)));
                    continue;
                }
                let date = start.checked_add(((index - offset) as i32).days()).unwrap();
                let amount = counts.get(date.to_string().as_str()).copied().unwrap_or(0);
                let level = if amount == 0 {
                    0
                } else {
                    ((amount as f64 / max.max(1) as f64 * 4.).ceil() as u8).min(4)
                };
                let mut color = cx.theme().primary;
                color.a = if level == 0 {
                    0.08
                } else {
                    0.15 + 0.85 * level as f32 / 4.
                };
                let focus = self
                    .day_focus
                    .entry(date)
                    .or_insert_with(|| cx.focus_handle())
                    .clone();
                let highlight = self.preview.or(self.pinned);

                column = column.child(
                    Button::new(("usage-day", index))
                        .ghost()
                        .size(px(10.))
                        .rounded(px(2.))
                        .bg(color)
                        .track_focus(&focus)
                        .tab_stop(date == self.focused.unwrap_or(self.selected))
                        .opacity(if highlight.is_some_and(|v| v != level) {
                            0.25
                        } else {
                            1.
                        })
                        .selected(self.selected == date)
                        .accessibility_label(format!("{date}：{amount} Token"))
                        .tooltip(format!("{date} · {amount} Token"))
                        .disabled(date > self.today)
                        .on_click(cx.listener(move |p, _, w, cx| {
                            if let Some(focus) = p.day_focus.get(&date) {
                                focus.focus(w, cx);
                            }
                            p.focused = Some(date);
                            p.selected = date;
                            cx.notify();
                        })),
                );
            }
            grid = grid.child(column);
        }
        let width = (days + offset).div_ceil(7) as f32 * 12.;
        let months = div()
            .relative()
            .ml(px(16.))
            .w(px(width))
            .h(px(20.))
            .children((1..=12).map(|month| {
                let first = Date::new(self.year, month, 1).unwrap();
                let column = (first.day_of_year() as usize - 1 + offset) / 7;
                div()
                    .absolute()
                    .left(px(column as f32 * 12.))
                    .text_xs()
                    .child(format!("{month}月"))
            }));
        let grid = grid.id("usage-calendar-grid").on_key_down(cx.listener(
            |p, event: &KeyDownEvent, w, cx| {
                let Some(date) = p
                    .day_focus
                    .iter()
                    .find_map(|(date, focus)| focus.is_focused(w).then_some(*date))
                else {
                    return;
                };
                let days = match event.keystroke.key.as_str() {
                    "left" | "arrowleft" => -7,
                    "right" | "arrowright" => 7,
                    "up" | "arrowup" => -1,
                    "down" | "arrowdown" => 1,
                    _ => return,
                };
                if let Ok(next) = date.checked_add(days.days()) {
                    if next.year() == p.year && next <= p.today {
                        if let Some(focus) = p.day_focus.get(&next) {
                            focus.focus(w, cx);
                            p.focused = Some(next);
                            cx.notify();
                        }
                    }
                }
                w.prevent_default();
                cx.stop_propagation();
            },
        ));
        let mut levels = [0usize; 5];
        for point in points {
            let amount = point.counts.total();
            let level = if amount == 0 {
                0
            } else {
                ((amount as f64 / max.max(1) as f64 * 4.).ceil() as usize).min(4)
            };
            levels[level] += 1;
        }
        let legend = div()
            .flex()
            .items_center()
            .gap_2()
            .text_xs()
            .child("少")
            .children((0u8..5).map(|level| {
                let mut color = cx.theme().primary;
                color.a = if level == 0 {
                    0.08
                } else {
                    0.15 + 0.85 * level as f32 / 4.
                };
                div()
                    .id(("usage-level-hover", level as usize))
                    .on_hover(cx.listener(move |p, over: &bool, _, cx| {
                        p.preview = over.then_some(level);
                        cx.notify();
                    }))
                    .child(
                        Button::new(("usage-level", level as usize))
                            .ghost()
                            .size(px(12.))
                            .bg(color)
                            .selected(self.pinned == Some(level))
                            .accessibility_label(format!(
                                "强度 {level} · {} 天",
                                levels[level as usize]
                            ))
                            .tooltip(format!("强度 {level} · {} 天", levels[level as usize]))
                            .on_click(cx.listener(move |p, _, _, cx| {
                                p.pinned = if p.pinned == Some(level) {
                                    None
                                } else {
                                    Some(level)
                                };
                                cx.notify();
                            })),
                    )
            }))
            .child("多");
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(months)
            .child(
                div()
                    .flex()
                    .gap(px(4.))
                    .child(
                        div().w(px(12.)).flex().flex_col().gap(px(2.)).children(
                            ["一", "", "三", "", "五", "", "日"]
                                .map(|label| div().h(px(10.)).text_size(px(9.)).child(label)),
                        ),
                    )
                    .child(grid),
            )
            .child(legend)
    }
    fn details(counts: &Counts, cx: &App) -> Div {
        let mut result = div().flex().flex_col();
        for (key, value) in [
            ("input", counts.input.to_string()),
            ("output", counts.output.to_string()),
            ("dayCache", counts.cache_read.to_string()),
            ("cacheRate", counts.rate()),
            ("cacheMiss", counts.cache_miss.to_string()),
            ("cacheWrite", counts.cache_write.to_string()),
            ("estimatedCost", counts.cost_text()),
        ] {
            result = result.child(ui::row(
                copy::text(&format!("settings.usage.{key}")),
                "",
                div().text_sm().child(value),
                cx,
            ));
        }
        result
    }
}
impl Render for UsagePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (start, end) = self.range();
        let points = model::points(&self.days, start, end, self.model.as_deref());
        let total = model::sum(&points);
        let annual_end = if self.year == self.today.year() {
            self.today
        } else {
            Date::new(self.year, 12, 31).unwrap()
        };
        let annual = model::points(
            &self.days,
            Date::new(self.year, 1, 1).unwrap(),
            annual_end,
            self.model.as_deref(),
        );
        let annual_total = model::sum(&annual);
        let selected = annual
            .iter()
            .find(|p| p.date == self.selected.to_string())
            .map(|p| p.counts.clone())
            .unwrap_or_default();
        let models = model::models(&self.days);
        let weak = cx.entity().downgrade();
        let selected_model = self.model.clone();
        let menu_models = models.clone();
        let toolbar = div()
            .flex()
            .justify_between()
            .gap_3()
            .child(
                div().flex().gap_1().children(
                    [
                        (7, "近 7 天"),
                        (30, "近 30 天"),
                        (90, "近 90 天"),
                        (0, "今年"),
                    ]
                    .map(|(period, label)| {
                        Button::new(("usage-period", period))
                            .ghost()
                            .label(label)
                            .selected(self.period == period)
                            .on_click(cx.listener(move |p, _, _, cx| {
                                p.period = period;
                                cx.notify();
                            }))
                    }),
                ),
            )
            .child(
                Button::new("usage-model")
                    .outline()
                    .label(self.model.clone().unwrap_or_else(|| "全部模型".into()))
                    .dropdown_menu(move |mut menu, _, _| {
                        for model in
                            std::iter::once(None).chain(menu_models.iter().cloned().map(Some))
                        {
                            let page = weak.clone();
                            let label = model.clone().unwrap_or_else(|| "全部模型".into());
                            let checked = selected_model == model;
                            menu = menu.item(PopupMenuItem::new(label).checked(checked).on_click(
                                move |_, _, cx| {
                                    let _ = page.update(cx, |p, cx| {
                                        p.model = model.clone();
                                        p.pinned = None;
                                        p.preview = None;
                                        p.focused = None;
                                        cx.notify();
                                    });
                                },
                            ));
                        }
                        menu
                    }),
            );
        let calendar = self.calendar(&annual, cx);
        let trend = model::trend(&points, self.period == 0);
        let chart = LineChart::new(trend)
            .id("usage-trend-chart")
            .x(|p: &(String, f64)| p.0.clone())
            .y(|p| p.1)
            .linear()
            .stroke(cx.theme().primary)
            .tooltip_title(|p| p.0.clone().into())
            .tooltip_value(|_, v| format!("{v:.0} Token").into());
        let mut model_table = div().min_w(px(700.)).flex().flex_col().child(ui::row(
            "当前范围模型",
            "Token 用量 / 输入 / 输出 / 缓存命中 / 未命中 / 命中率 / USD",
            div(),
            cx,
        ));
        let mut totals = models
            .iter()
            .filter(|m| self.model.as_ref().is_none_or(|filter| filter == *m))
            .map(|m| {
                (
                    m.clone(),
                    model::sum(&model::points(&self.days, start, end, Some(m))),
                )
            })
            .filter(|(_, v)| v.total() > 0)
            .collect::<Vec<_>>();
        totals.sort_by_key(|(_, v)| std::cmp::Reverse(v.total()));
        for (model, count) in totals {
            model_table = model_table.child(ui::row(
                model,
                "",
                div().text_xs().child(format!(
                    "{} / {} / {} / {} / {} / {} / {}",
                    count.total(),
                    count.input,
                    count.output,
                    count.cache_read,
                    count.cache_miss,
                    count.rate(),
                    count.cost_text()
                )),
                cx,
            ));
        }
        ui::page("usage-page", copy::text("settings.usage.title"), cx).child(
            ui::body()
                .child(copy::text("settings.usage.description"))
                .when_some(self.error.clone(), |d, e| {
                    d.child(div().text_color(cx.theme().danger).child(e))
                })
                .child(toolbar)
                .child(div().text_xs().child(format!(
                    "{start} — {end} · {}",
                    jiff::tz::TimeZone::system().iana_name().unwrap_or("UTC")
                )))
                .child(
                    ui::card(cx)
                        .p_4()
                        .gap_4()
                        .child(
                            div()
                                .text_xs()
                                .child(copy::text("settings.usage.rangeTotal")),
                        )
                        .child(
                            div()
                                .id("usage-range-total")
                                .test_support()
                                .aria_label(total.total().to_string())
                                .text_2xl()
                                .font_weight(FontWeight::BOLD)
                                .child(format!("{} Token", total.total())),
                        )
                        .child(div().text_sm().child(format!(
                            "活跃 {} 天 · 日均 {:.0} · 命中率 {} · 预估成本 {}",
                            points.iter().filter(|p| p.counts.total() > 0).count(),
                            total.total() as f64 / points.len().max(1) as f64,
                            total.rate(),
                            total.cost_text()
                        )))
                        .child(
                            div()
                                .flex()
                                .justify_between()
                                .items_center()
                                .child(format!("{} 年活跃记录", self.year))
                                .child(div().flex().gap_2().children(
                                    [self.today.year(), self.today.year() - 1].map(|year| {
                                        Button::new(("usage-year", year as usize))
                                            .ghost()
                                            .label(year.to_string())
                                            .selected(year == self.year)
                                            .on_click(cx.listener(move |p, _, _, cx| {
                                                p.year = year;
                                                p.pinned = None;
                                                p.preview = None;
                                                p.focused = None;
                                                p.selected = if year == p.today.year() {
                                                    p.today
                                                } else {
                                                    Date::new(year, 12, 31).unwrap()
                                                };
                                                cx.notify();
                                            }))
                                    }),
                                )),
                        )
                        .child(
                            div()
                                .id("usage-calendar")
                                .overflow_x_scroll()
                                .child(calendar),
                        )
                        .child(div().text_xs().child(format!(
                            "少 — 多 · 活跃 {} 天 · 年度累计 {} Token",
                            annual.iter().filter(|p| p.counts.total() > 0).count(),
                            annual_total.total()
                        )))
                        .child(
                            div()
                                .text_xs()
                                .child(copy::text("settings.usage.heatmapHint")),
                        ),
                )
                .child(
                    ui::card(cx)
                        .p_4()
                        .child(
                            div()
                                .id("usage-selected-day")
                                .test_support()
                                .aria_label(self.selected.to_string())
                                .child(format!("{} · {} Token", self.selected, selected.total())),
                        )
                        .child(Self::details(&selected, cx))
                        .child(div().text_xs().child(copy::text(if selected.total() > 0 {
                            "settings.usage.dayHint"
                        } else {
                            "settings.usage.emptyDay"
                        }))),
                )
                .child(
                    ui::card(cx)
                        .p_4()
                        .gap_3()
                        .child(copy::text("settings.usage.trend"))
                        .child(div().h(px(220.)).child(chart))
                        .child(
                            div()
                                .id("usage-model-table")
                                .overflow_x_scroll()
                                .child(model_table),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .child(copy::text("settings.usage.countingNote")),
                )
                .child(
                    Button::new("usage-reload")
                        .ghost()
                        .label("刷新")
                        .disabled(self.busy)
                        .on_click(cx.listener(|p, _, w, cx| p.load(w, cx))),
                ),
        )
    }
}
