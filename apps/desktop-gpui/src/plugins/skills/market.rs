use super::view::SkillsPage;
use crate::backend;
use deepagent_app_core::MarketSkill;
use gpui_kit::base::{Disableable as _, StyledExt as _};
use gpui_kit::{
    assets::IconName,
    component::{
        button::{Button, ButtonVariants},
        ActiveTheme, Icon,
    },
    prelude::*,
    *,
};
impl SkillsPage {
    pub(super) fn search_market(&mut self, more: bool, w: &mut Window, cx: &mut Context<Self>) {
        if more && self.market_busy {
            return;
        }
        self.market_busy = true;
        self.market_error = None;
        self.market_epoch += 1;
        let epoch = self.market_epoch;
        let q = self.search.read(cx).value().trim().to_string();
        let page = if more { self.market_page + 1 } else { 1 };
        if !more {
            self.market_items.clear();
            self.has_next = false;
        }
        backend::run(
            w,
            cx,
            move |s| s.skills.search(s, q, page),
            move |p, r, _, _| p.apply_market(epoch, r),
        );
        cx.notify();
    }
    pub(super) fn apply_market(
        &mut self,
        epoch: u64,
        result: backend::Result<deepagent_app_core::MarketSearchData>,
    ) {
        if self.market_epoch != epoch || !self.market {
            return;
        }
        self.market_busy = false;
        match result {
            Ok(data) => {
                self.market_page = data.pagination.page;
                self.has_next = data.pagination.has_next;
                for skill in data.skills {
                    if !self.market_items.iter().any(|s| s.id == skill.id) {
                        self.market_items.push(skill);
                    }
                }
            }
            Err(e) => self.market_error = Some(e),
        }
    }
    pub(super) fn market_list(&self, cx: &mut Context<Self>) -> Div {
        let mut body = div().w_full().max_w(px(1152.)).mx_auto().pb_8();
        if let Some(error) = &self.market_error {
            body = body.child(
                div()
                    .p_3()
                    .rounded_lg()
                    .border_1()
                    .border_color(cx.theme().border)
                    .text_size(px(14.))
                    .text_color(cx.theme().danger)
                    .child(error.clone())
                    .child(
                        Button::new("skills-market-retry")
                            .ghost()
                            .label("重试")
                            .on_click(cx.listener(|p, _, w, cx| p.search_market(false, w, cx))),
                    ),
            );
        }
        if self.market_items.is_empty() && self.market_error.is_none() {
            body = body.child(
                div()
                    .py_10()
                    .text_size(px(14.))
                    .text_center()
                    .text_color(cx.theme().muted_foreground)
                    .child(if self.market_busy {
                        "正在加载技能市场…"
                    } else {
                        "没有匹配的技能"
                    }),
            );
        }
        let cols = if self.width < 460. {
            1
        } else if self.width < 900. {
            2
        } else {
            3
        };
        for row in self.market_items.chunks(cols) {
            let mut cells = div().flex().gap_4().mb_4();
            for skill in row {
                cells = cells.child(self.market_card(skill, cx));
            }
            for _ in row.len()..cols {
                cells = cells.child(div().flex_1().min_w_0());
            }
            body = body.child(cells);
        }
        if self.has_next {
            body = body.child(
                div().mt_6().flex().justify_center().child(
                    Button::new("skills-market-more")
                        .outline()
                        .border_color(cx.theme().border)
                        .label(if self.market_busy {
                            "正在加载…".into()
                        } else {
                            // SkillsMP can report a total below the number it
                            // actually returns. Display only the observed count.
                            format!("加载更多（已加载 {} 项）", self.market_items.len())
                        })
                        .disabled(self.market_busy)
                        .on_click(cx.listener(|p, _, w, cx| p.search_market(true, w, cx))),
                ),
            );
        }
        body
    }
    fn market_card(&self, s: &MarketSkill, cx: &mut Context<Self>) -> impl IntoElement {
        let installed = self
            .items
            .iter()
            .any(|i| i.id.eq_ignore_ascii_case(&s.id) || i.name.eq_ignore_ascii_case(&s.name));
        let skill = s.clone();
        let page = cx.entity().downgrade();
        div()
            .id(SharedString::from(format!("market-card-{}", s.id)))
            .test_support()
            .flex_1()
            .min_w_0()
            .p_4()
            .border_1()
            .border_color(cx.theme().border)
            .rounded_xl()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .font_medium()
                                    .text_size(px(14.))
                                    .truncate()
                                    .child(s.name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(cx.theme().muted_foreground)
                                    .mt_1()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .child(Icon::new(IconName::Github).size(px(10.)))
                                    .child(s.author.clone()),
                            ),
                    )
                    .child(if installed {
                        div()
                            .text_size(px(10.))
                            .text_color(cx.theme().muted_foreground)
                            .child("已安装")
                            .into_any_element()
                    } else {
                        Button::new(SharedString::from(format!("market-install-{}", s.id)))
                            .outline()
                            .border_color(cx.theme().border)
                            .icon(IconName::Plus)
                            .rounded_full()
                            .w(px(28.))
                            .h(px(28.))
                            .accessibility_label(format!("安装 {}", s.name))
                            .on_click(move |_, w, cx| {
                                super::install::open_market(skill.clone(), page.clone(), w, cx)
                            })
                            .into_any_element()
                    }),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .line_height(px(20.))
                    .text_color(cx.theme().muted_foreground)
                    .h(px(60.))
                    .line_clamp(3)
                    .overflow_hidden()
                    .child(s.description.clone()),
            )
            .child(
                div()
                    .pt_3()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .flex()
                    .justify_between()
                    .text_size(px(11.))
                    .text_color(cx.theme().muted_foreground)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(
                                Icon::new(IconName::Star)
                                    .size(px(12.))
                                    .text_color(rgb(0xeab308)),
                            )
                            .child(stars(s.stars)),
                    )
                    .child(updated(s.updated_at)),
            )
    }
}
fn stars(n: u64) -> String {
    if n >= 1000 {
        format!("{:.1}k", n as f64 / 1000.)
    } else {
        n.to_string()
    }
}
fn updated(n: i64) -> String {
    jiff::Timestamp::from_second(n)
        .ok()
        .map(|t| {
            t.to_zoned(jiff::tz::TimeZone::system())
                .strftime("%Y年%m月%d日")
                .to_string()
        })
        .unwrap_or_default()
}
