use super::{
    super::copy,
    format,
    model::{self, Day},
    presentation as ui,
    projection::{Key, Projection},
};
use crate::backend;
use gpui_kit::{
    assets::IconName,
    base::Disableable,
    component::{
        button::{Button, ButtonVariants},
        menu::{DropdownMenu, PopupMenuItem},
        ActiveTheme, Icon, Selectable,
    },
    prelude::*,
    *,
};
use jiff::{civil::Date, ToSpan, Zoned};

pub struct UsagePage {
    pub(super) days: Vec<Day>,
    pub(super) today: Date,
    period: usize,
    model: Option<String>,
    pub(super) year: i16,
    pub(super) selected: Date,
    busy: bool,
    pub(super) content_width: f32,
    error: Option<String>,
    revision: u64,
    #[cfg(test)]
    pub(crate) renders: usize,
    #[cfg(test)]
    pub(crate) projection_builds: usize,
    projection: Option<(Key, std::rc::Rc<Projection>)>,
    pub(super) day_focus: std::collections::BTreeMap<Date, FocusHandle>,
    pub(super) focused: Option<Date>,
    pub(super) pinned: Option<u8>,
    pub(super) preview: Option<u8>,
}

impl Render for UsagePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(test)]
        {
            self.renders += 1;
        }
        let (start, end) = self.range();
        let key = Key {
            revision: self.revision,
            start,
            end,
            year: self.year,
            model: self.model.clone(),
        };
        if self.projection.as_ref().is_none_or(|(old, _)| old != &key) {
            #[cfg(test)]
            {
                self.projection_builds += 1;
            }
            let projected = std::rc::Rc::new(Projection::new(&self.days, &key));
            self.projection = Some((key, projected));
        }
        let projected = self.projection.as_ref().unwrap().1.clone();
        let points = &projected.points;
        let total = &projected.total;
        let annual = &projected.annual;
        let annual_total = &projected.annual_total;
        let selected_key = self.selected.to_string();
        let selected = annual
            .iter()
            .find(|p| p.date == selected_key)
            .map(|p| p.counts.clone())
            .unwrap_or_default();
        let models = projected.models.clone();
        let weak = cx.entity().downgrade();
        let selected_model = self.model.clone();
        let toolbar = div()
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .flex_wrap()
            .child(
                div()
                    .flex()
                    .gap(px(2.))
                    .p(px(3.))
                    .rounded(px(9.))
                    .bg(cx.theme().muted)
                    .children(
                        [
                            (7, "近 7 天"),
                            (30, "近 30 天"),
                            (90, "近 90 天"),
                            (0, "今年"),
                        ]
                        .map(|(period, label)| {
                            Button::new(("usage-period", period))
                                .ghost()
                                .h(px(29.))
                                .px_3()
                                .text_size(px(12.))
                                .label(label)
                                .selected(self.period == period)
                                .toggled(self.period == period)
                                .when(self.period == period, |b| {
                                    b.bg(crate::theme::card(cx)).shadow_sm()
                                })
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
                    .h(px(33.))
                    .icon(IconName::Boxes)
                    .dropdown_caret(true)
                    .label(self.model.clone().unwrap_or_else(|| "全部模型".into()))
                    .dropdown_menu(move |mut menu, _, _| {
                        for model in std::iter::once(None).chain(models.iter().cloned().map(Some)) {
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
        let weak = cx.entity().downgrade();
        let year = self.year;
        let today = self.today;
        let year_menu = Button::new("usage-year")
            .outline()
            .h(px(33.))
            .label(year.to_string())
            .dropdown_caret(true)
            .dropdown_menu(move |mut menu, _, _| {
                for y in [today.year(), today.year() - 1] {
                    let weak = weak.clone();
                    menu = menu.item(
                        PopupMenuItem::new(y.to_string())
                            .checked(y == year)
                            .on_click(move |_, _, cx| {
                                let _ = weak.update(cx, |p, cx| {
                                    p.year = y;
                                    p.selected = if y == today.year() {
                                        today
                                    } else {
                                        Date::new(y, 12, 31).unwrap()
                                    };
                                    p.pinned = None;
                                    p.preview = None;
                                    p.focused = None;
                                    cx.notify();
                                });
                            }),
                    );
                }
                menu
            });
        let summary = ui::summary(total, points, cx);
        let calendar = self.calendar(annual, cx);
        let totals = projected.model_totals.clone();
        // Measure the plugin's actual content slot: sidebar collapse/drag changes this independently of the window.
        let weak = cx.entity().downgrade();
        let width = self.content_width;
        let probe = canvas(
            move |bounds, _, cx| {
                let next = f32::from(bounds.size.width);
                if (next - width).abs() > 0.5 {
                    cx.defer(move |cx| {
                        let _ = weak.update(cx, |p, cx| {
                            p.content_width = next;
                            cx.notify();
                        });
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let narrow = width <= 480.;
        let day_width = if narrow {
            width
        } else if width <= 740. {
            210.
        } else {
            240.
        };
        let lower = div()
            .id("usage-lower")
            .test_support()
            .flex()
            .gap(px(if width <= 740. { 16. } else { 20. }))
            .when(narrow, |d| d.flex_col())
            .items_stretch()
            .child(ui::day_panel(self.selected, &selected, day_width, cx))
            .child(super::trend::panel(
                points,
                self.period == 0,
                total,
                totals,
                cx,
            ));
        div()
            .id("usage-page")
            .test_support()
            .size_full()
            .min_w_0()
            .overflow_y_scroll()
            .bg(crate::theme::workspace(cx))
            .p(px(40.))
            .text_size(px(12.))
            .child(
                div()
                    .relative()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(24.))
                    .pb(px(24.))
                    .child(probe)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(8.))
                            .child(
                                div()
                                    .text_size(px(24.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(copy::text("settings.usage.title")),
                            )
                            .child(
                                ui::muted(copy::text("settings.usage.description"), cx)
                                    .text_size(px(13.)),
                            ),
                    )
                    .when_some(self.error.clone(), |d, e| {
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .child(div().text_color(cx.theme().danger).child(e))
                                .child(
                                    Button::new("usage-retry")
                                        .ghost()
                                        .label("重试")
                                        .loading(self.busy)
                                        .disabled(self.busy)
                                        .on_click(cx.listener(|p, _, w, cx| p.load(w, cx))),
                                ),
                        )
                    })
                    .child(
                        div().flex().flex_col().gap(px(12.)).child(toolbar).child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap_3()
                                .child(ui::muted(
                                    format!("{} — {}", format::date(start), format::date(end)),
                                    cx,
                                ))
                                .child(
                                    ui::muted(
                                        jiff::tz::TimeZone::system().iana_name().unwrap_or("UTC"),
                                        cx,
                                    )
                                    .border_l_1()
                                    .border_color(cx.theme().border)
                                    .pl_3(),
                                ),
                        ),
                    )
                    .child(
                        ui::panel(cx)
                            .p(px(if narrow { 16. } else { 25. }))
                            .child(summary)
                            .child(
                                div()
                                    .mt(px(24.))
                                    .pt(px(22.))
                                    .border_t_1()
                                    .border_color(cx.theme().border)
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap_3()
                                            .mb(px(20.))
                                            .child(ui::heading(
                                                format!("{} 年活跃记录", self.year),
                                                format!(
                                                    "{} 年 · 活跃 {} 天 · 累计 {} Token",
                                                    self.year,
                                                    annual
                                                        .iter()
                                                        .filter(|p| p.counts.total() > 0)
                                                        .count(),
                                                    format::tokens(annual_total.total())
                                                ),
                                                cx,
                                            ))
                                            .child(year_menu),
                                    )
                                    .child(
                                        div()
                                            .id("usage-calendar")
                                            .w_full()
                                            .min_w_0()
                                            .overflow_x_scroll()
                                            .child(calendar),
                                    ),
                            )
                            .child(
                                div()
                                    .flex()
                                    .justify_between()
                                    .flex_wrap()
                                    .gap_3()
                                    .border_t_1()
                                    .border_color(cx.theme().border)
                                    .mt(px(17.))
                                    .pt(px(15.))
                                    .child(
                                        ui::muted(
                                            format!(
                                                "活跃天数 {}",
                                                annual
                                                    .iter()
                                                    .filter(|p| p.counts.total() > 0)
                                                    .count()
                                            ),
                                            cx,
                                        )
                                        .text_size(px(10.)),
                                    )
                                    .child(
                                        ui::muted(
                                            format!(
                                                "年度累计 {} Token",
                                                format::tokens(annual_total.total())
                                            ),
                                            cx,
                                        )
                                        .text_size(px(10.)),
                                    )
                                    .child(
                                        ui::muted(copy::text("settings.usage.heatmapHint"), cx)
                                            .text_size(px(10.)),
                                    ),
                            ),
                    )
                    .child(lower)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Icon::new(IconName::Info)
                                    .size(px(13.))
                                    .text_color(cx.theme().muted_foreground),
                            )
                            .child(
                                ui::muted(copy::text("settings.usage.countingNote"), cx)
                                    .text_size(px(10.)),
                            ),
                    ),
            )
    }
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
            content_width: 1000.,
            error: None,
            revision: 0,
            #[cfg(test)]
            renders: 0,
            #[cfg(test)]
            projection_builds: 0,
            projection: None,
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
                        p.revision = p.revision.wrapping_add(1);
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
}
