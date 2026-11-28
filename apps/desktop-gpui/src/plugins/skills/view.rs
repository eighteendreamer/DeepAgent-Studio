use crate::backend::{self, skills};
use deepagent_app_core::{MarketSkill, SkillDto};
use gpui_kit::{
    component::{
        input::{InputEvent, InputState},
        ActiveTheme,
    },
    prelude::*,
    *,
};
use std::time::Duration;

pub struct SkillsPage {
    pub(super) market: bool,
    pub(super) search: Entity<InputState>,
    pub(super) items: Vec<SkillDto>,
    pub(super) busy: bool,
    pub(super) error: Option<String>,
    pub(super) width: f32,
    pub(super) selected: Option<SkillDto>,
    pub(super) drawer_open: bool,
    pub(super) detail_body: Option<String>,
    pub(super) detail_error: Option<String>,
    pub(super) detail_epoch: u64,
    pub(super) market_items: Vec<MarketSkill>,
    pub(super) market_busy: bool,
    pub(super) market_error: Option<String>,
    pub(super) market_page: u32,
    pub(super) has_next: bool,
    pub(super) market_epoch: u64,
    pub(super) provider: Entity<super::provider::Provider>,
    search_task: Option<Task<()>>,
}
impl SkillsPage {
    pub fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = cx.new(|cx| InputState::new(w, cx).placeholder("搜索技能…"));
        cx.subscribe_in(&search, w, |p, _, e, w, cx| {
            if matches!(e, InputEvent::Change) {
                if p.market {
                    p.schedule_search(w, cx);
                }
                cx.notify();
            }
        })
        .detach();
        let provider = cx.new(|cx| super::provider::Provider::new(w, cx));
        let mut p = Self {
            market: false,
            search,
            provider,
            items: Vec::new(),
            busy: false,
            error: None,
            width: 1000.,
            selected: None,
            drawer_open: false,
            detail_body: None,
            detail_error: None,
            detail_epoch: 0,
            market_items: Vec::new(),
            market_busy: false,
            market_error: None,
            market_page: 0,
            has_next: false,
            market_epoch: 0,
            search_task: None,
        };
        p.load(false, w, cx);
        p
    }
    pub(super) fn load(&mut self, reload: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        backend::run(
            w,
            cx,
            move |s| skills::list(s, reload),
            |p, r, _, cx| {
                p.busy = false;
                match r {
                    Ok(items) => {
                        p.items = items;
                        p.error = None;
                    }
                    Err(e) => p.error = Some(e),
                }
                cx.notify();
            },
        );
        cx.notify();
    }
    pub(super) fn switch_tab(&mut self, market: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.market == market {
            return;
        }
        self.market = market;
        self.close_detail(cx);
        self.search_task = None;
        self.market_epoch += 1;
        self.market_busy = false;
        if market {
            self.search_market(false, w, cx);
        }
        cx.notify();
    }
    fn schedule_search(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.market_epoch += 1;
        self.market_busy = true;
        self.search_task = Some(cx.spawn_in(w, async move |page, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(300))
                .await;
            let _ = page.update_in(cx, |p, w, cx| {
                if p.market {
                    p.search_market(false, w, cx);
                }
            });
        }));
    }
    pub(super) fn close_detail(&mut self, cx: &mut Context<Self>) {
        self.drawer_open = false;
        self.detail_epoch += 1;
        cx.notify();
    }
    pub(super) fn select(&mut self, skill: SkillDto, w: &mut Window, cx: &mut Context<Self>) {
        self.selected = Some(skill.clone());
        self.drawer_open = true;
        self.detail_body = None;
        self.detail_error = None;
        self.detail_epoch += 1;
        let epoch = self.detail_epoch;
        backend::run(
            w,
            cx,
            move |s| skills::activate(s, &skill.id),
            move |p, r, _, _| {
                if !p.drawer_open || p.detail_epoch != epoch {
                    return;
                }
                match r {
                    Ok(body) => p.detail_body = Some(body),
                    Err(e) => p.detail_error = Some(e),
                }
            },
        );
        cx.notify();
    }
}
impl Render for SkillsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = cx.entity().downgrade();
        let probe = canvas(
            move |bounds, _, cx| {
                let _ = page.update(cx, |p, cx| {
                    let width = f32::from(bounds.size.width);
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
        let padding = if self.width < 460. {
            16.
        } else if self.width < 720. {
            24.
        } else {
            48.
        };
        let mut body = div()
            .id("skills-scroll")
            .size_full()
            .overflow_y_scroll()
            .px(px(padding))
            .py(px(if self.width < 720. { 24. } else { 40. }))
            .child(self.header(cx))
            .child(self.toolbar(cx));
        if let Some(error) = &self.error {
            body = body.child(
                div()
                    .max_w(px(1024.))
                    .mx_auto()
                    .mb_4()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(error.clone()),
            );
        }
        body = body.child(
            div()
                .id("skills-content")
                .test_support()
                .aria_label(if self.market {
                    "技能市场"
                } else {
                    "已安装"
                })
                .w_full()
                .child(if self.market {
                    self.market_list(cx).into_any_element()
                } else {
                    self.installed_list(cx).into_any_element()
                }),
        );
        div()
            .id("skills-page")
            .test_support()
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(crate::theme::workspace(cx))
            .text_color(cx.theme().foreground)
            .child(probe)
            .child(body)
            .child(self.detail(cx))
    }
}
