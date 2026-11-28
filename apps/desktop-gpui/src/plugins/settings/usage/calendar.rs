use super::{format, model::Point, view::UsagePage};
use gpui_kit::{
    base::Button,
    component::{tooltip::Tooltip, ActiveTheme},
    prelude::*,
    *,
};
use jiff::{civil::Date, ToSpan};

impl UsagePage {
    pub(super) fn calendar(
        &mut self,
        points: &[Point],
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let start = Date::new(self.year, 1, 1).unwrap();
        let offset = start.weekday().to_monday_zero_offset() as usize;
        let days = start.days_in_year() as usize;
        let max = points.iter().map(|p| p.counts.total()).max().unwrap_or(0);
        let counts: std::collections::BTreeMap<_, _> = points
            .iter()
            .map(|p| (p.date.as_str(), p.counts.total()))
            .collect();
        let weeks = (days + offset).div_ceil(7);
        let available = (self.content_width - 50.).max(650.);
        let cell = (available - 24. - (weeks - 1) as f32 * 4.) / weeks as f32;
        // Calendar geometry is known: avoid nested flex intrinsic-size passes
        // while the surrounding Arc sidebar changes width on every frame.
        let width = weeks as f32 * (cell + 4.) - 4.;
        let mut grid = div().relative().w(px(width)).h(px(7. * cell + 6. * 4.));
        for week in 0..weeks {
            for day in 0..7 {
                let index = week * 7 + day;
                if index < offset || index - offset >= days {
                    continue;
                }
                let date = start.checked_add(((index - offset) as i32).days()).unwrap();
                let amount = counts.get(date.to_string().as_str()).copied().unwrap_or(0);
                let level = if amount == 0 {
                    0
                } else {
                    ((amount as f64 / max.max(1) as f64 * 4.).ceil() as u8).min(4)
                };
                let color = level_color(level, cx);
                let focus = self
                    .day_focus
                    .entry(date)
                    .or_insert_with(|| cx.focus_handle())
                    .clone();
                let highlight = self.preview.or(self.pinned);

                grid = grid.child(
                    Button::new(("usage-day", index))
                        .absolute()
                        .left(px(week as f32 * (cell + 4.)))
                        .top(px(day as f32 * (cell + 4.)))
                        .size(px(cell))
                        .rounded(px(2.5))
                        .border_1()
                        .border_color(if self.selected == date {
                            cx.theme().foreground
                        } else {
                            gpui_kit::transparent_black()
                        })
                        .bg(color)
                        .track_focus(&focus)
                        .tab_stop(date == self.focused.unwrap_or(self.selected))
                        .opacity(if highlight.is_some_and(|v| v != level) {
                            0.16
                        } else if date > self.today {
                            0.35
                        } else {
                            1.
                        })
                        .selected(self.selected == date)
                        .accessibility_label(format!("{date}：{amount} Token"))
                        .tooltip({
                            let text: SharedString = format!(
                                "{} · {} Token",
                                format::full_date(date),
                                format::tokens(amount)
                            )
                            .into();
                            move |w, cx| Tooltip::new(text.clone()).build(w, cx)
                        })
                        .hover(|s| s.border_color(cx.theme().foreground))
                        .focus_visible(|s| s.border_color(cx.theme().foreground))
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
        }
        let months = div()
            .relative()
            .ml(px(24.))
            .w(px(width))
            .h(px(20.))
            .children((1..=12).map(|month| {
                let first = Date::new(self.year, month, 1).unwrap();
                let column = (first.day_of_year() as usize - 1 + offset) / 7;
                div()
                    .absolute()
                    .left(px(column as f32 * (cell + 4.)))
                    .text_size(px(10.))
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("{month}月"))
            }));
        let grid = grid
            .id("usage-calendar-grid")
            .test_support()
            .on_key_down(cx.listener(|p, event: &KeyDownEvent, w, cx| {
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
            }));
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
            .text_size(px(10.))
            .text_color(cx.theme().muted_foreground)
            .child("少")
            .children((0u8..5).map(|level| {
                let color = level_color(level, cx);
                div()
                    .id(("usage-level-hover", level as usize))
                    .on_hover(cx.listener(move |p, over: &bool, _, cx| {
                        p.preview = over.then_some(level);
                        cx.notify();
                    }))
                    .child(
                        Button::new(("usage-level", level as usize))
                            .size(px(10.))
                            .rounded(px(2.5))
                            .bg(color)
                            .selected(self.pinned == Some(level))
                            .accessibility_label(format!(
                                "强度 {level} · {} 天",
                                levels[level as usize]
                            ))
                            .tooltip({
                                let text: SharedString =
                                    format!("强度 {level} · {} 天", levels[level as usize]).into();
                                move |w, cx| Tooltip::new(text.clone()).build(w, cx)
                            })
                            .border_1()
                            .border_color(if self.pinned == Some(level) {
                                cx.theme().foreground
                            } else {
                                transparent_black()
                            })
                            .focus_visible(|s| s.border_color(cx.theme().foreground))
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
            .gap(px(4.))
            .min_w(px(650.))
            .w_full()
            .child(months)
            .child(
                div()
                    .flex()
                    .gap(px(4.))
                    .child(
                        div()
                            .w(px(20.))
                            .flex_shrink_0()
                            .flex()
                            .flex_col()
                            .gap(px(4.))
                            .children(
                                ["一", "", "三", "", "五", "", "日"]
                                    .map(|label| div().h(px(cell)).text_size(px(9.)).child(label)),
                            ),
                    )
                    .child(grid),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .flex_wrap()
                    .gap_3()
                    .mt(px(12.))
                    .text_size(px(10.))
                    .text_color(cx.theme().muted_foreground)
                    .child(if let Some(level) = self.preview.or(self.pinned) {
                        format!("强度 {level} · {} 天", levels[level as usize])
                    } else {
                        let value = counts
                            .get(self.selected.to_string().as_str())
                            .copied()
                            .unwrap_or(0);
                        format!(
                            "{} · {} Token",
                            format::full_date(self.selected),
                            format::tokens(value)
                        )
                    })
                    .child(legend),
            )
    }
}

fn level_color(level: u8, cx: &App) -> Hsla {
    let green: Hsla = rgb(0x82a38f).into();
    let base = crate::theme::surface(cx);
    match level {
        0 => base.blend(cx.theme().foreground.opacity(0.06)),
        1 => base.blend(green.opacity(0.23)),
        2 => base.blend(green.opacity(0.49)),
        3 => green,
        _ => cx.theme().foreground.blend(green.opacity(0.55)),
    }
}
