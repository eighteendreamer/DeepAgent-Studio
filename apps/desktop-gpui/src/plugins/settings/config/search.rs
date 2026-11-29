use super::{
    super::controls as ui,
    model::{self, Change},
    view::{ConfigPage, PickSpec},
};
use crate::backend::{self, approvals::Approval};
use arc_gpui::motion::{arc_spring, is_reduced_motion};
use arc_gpui::tokens::ActiveArcTheme as _;
use arc_gpui::ui::{
    accordion_content_sample, Button as ArcButton, ButtonSize, ButtonVariant, MorphSelectAlign,
    MorphSelectOption, Switch as ArcSwitch,
};
use deepagent_app_core::{
    WebSearchConfigState as State, WebSearchEngineId as Engine, WebSearchRankingProfile as Ranking,
    WebSearchStrategy as Strategy,
};
use gpui_kit::{
    assets::IconName,
    base::FocusableExt,
    component::{
        button::{Button as KitButton, ButtonVariants},
        input::Input,
        ActiveTheme, Icon, Sizable,
    },
    prelude::*,
    *,
};

const SEARXNG_PANEL_H: f32 = 62.0;
const ANYSEARCH_PANEL_H: f32 = 42.0;

#[derive(Clone)]
struct EngineDrag {
    id: Engine,
}
impl Render for EngineDrag {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .px_3()
            .py_2()
            .rounded_lg()
            .bg(cx.theme().secondary)
            .text_sm()
            .font_weight(FontWeight::MEDIUM)
            .child(model::label(self.id))
    }
}

fn reveal_panel(
    id: &'static str,
    open: bool,
    natural_height: f32,
    content: impl IntoElement,
    w: &mut Window,
    cx: &mut App,
) -> Option<Div> {
    let reduced = is_reduced_motion(cx);
    let target = if open { 1.0_f32 } else { 0.0_f32 };
    let progress = if reduced {
        target
    } else {
        arc_spring(
            (id, "panel-open"),
            target,
            cx.arc_theme().motion.spring.smooth,
            w,
            cx,
        )
    };
    let animated_h = (natural_height * progress).max(0.0);
    if !open && animated_h <= 0.5 {
        return None;
    }
    let (content_y, content_alpha) = accordion_content_sample(progress, reduced);
    let settled = open && progress > 0.99;
    let wrapper = div()
        .w_full()
        .when(!settled, |d| d.h(px(animated_h)).overflow_hidden())
        .child(
            div()
                .w_full()
                .mt(px(content_y))
                .opacity(if open && content_alpha < 0.01 {
                    0.01
                } else {
                    content_alpha
                })
                .child(content),
        );
    Some(wrapper)
}

impl ConfigPage {
    fn reorder(&mut self, source: Engine, target: Engine, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(v) = &self.value {
            let mut next = v.search.settings.clone();
            model::reorder(&mut next, source, target);
            self.save(Change::Search(next), w, cx);
        }
    }

    pub(super) fn test_engine(&mut self, id: Engine, w: &mut Window, cx: &mut Context<Self>) {
        if self.testing.is_some() {
            return;
        }
        if self.busy {
            self.queued_test = Some(id);
            return;
        }
        let Some(v) = &self.value else {
            return;
        };
        if !v
            .search
            .settings
            .engines
            .iter()
            .any(|e| e.id == id && e.enabled)
        {
            crate::feedback::error(format!("请先开启 {} 搜索引擎。", model::label(id)), w, cx);
            return;
        }
        let key = (id == Engine::Anysearch)
            .then(|| self.key.read(cx).value().trim().to_owned())
            .filter(|s| !s.is_empty());
        if key.is_none()
            && !v
                .search
                .engine_statuses
                .iter()
                .any(|s| s.id == id && s.state == State::Ready)
        {
            crate::feedback::error(model::hint(id), w, cx);
            return;
        }
        let run_id = format!("web_search_test_{}", deepagent_core::id::EventId::new());
        self.run_id = Some(run_id.clone());
        self.testing = Some(id);
        backend::stream(
            w,
            cx,
            move |s, send| {
                if let Some(key) = key {
                    s.settings
                        .set_anysearch_api_key(&key)
                        .map_err(|e| e.to_string())?;
                }
                let chat = s.chat.clone();
                let approval_chat = chat.clone();
                let result = s
                    .async_runtime
                    .block_on(chat.test_web_search_engine(
                        id,
                        &run_id,
                        |_| {},
                        move |r| {
                            // An unconsumed request is denied by Approval's drop guard.
                            let _ = send.try_send(Approval::new(r, approval_chat.clone()));
                        },
                    ))
                    .map_err(|e| e.to_string());
                Ok((result, model::load(s)?))
            },
            |_, request: Approval, w, cx| request.show(w, cx),
            |p, result, w, cx| {
                p.testing = None;
                p.run_id = None;
                match result {
                    Ok((result, snapshot)) => {
                        p.key.update(cx, |s, cx| s.set_value("", w, cx));
                        p.accept(Ok(snapshot), false, w, cx);
                        match result {
                            Ok(r) if r.ok => crate::feedback::success(
                                format!(
                                    "{} 测试通过：{} 条结果",
                                    model::label(r.engine),
                                    r.count.unwrap_or(0)
                                ),
                                w,
                                cx,
                            ),
                            Ok(r) => crate::feedback::error(
                                r.error.unwrap_or_else(|| "测试失败".into()),
                                w,
                                cx,
                            ),
                            Err(e) => crate::feedback::error(e, w, cx),
                        }
                    }
                    Err(e) => p.accept(Err(e), false, w, cx),
                }
            },
        );
        cx.notify();
    }

    fn cancel_test(&self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.run_id.clone() {
            backend::run(
                w,
                cx,
                move |s| s.chat.request_cancel(&id).map_err(|e| e.to_string()),
                |_, r, w, cx| {
                    if let Err(e) = r {
                        crate::feedback::error(e, w, cx);
                    }
                },
            );
        }
    }

    pub(super) fn search(&self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let v = self.value.as_ref().unwrap();
        let locked = self.testing.is_some();
        let mut card = ui::card(cx);
        let total = v.search.settings.engines.len();
        for (index, engine) in v.search.settings.engines.iter().enumerate() {
            let id = engine.id;
            let is_last = index + 1 == total;
            let status = v.search.engine_statuses.iter().find(|s| s.id == id);
            let testing = self.testing == Some(id);
            let (label, color) = if !engine.enabled {
                ("已关闭", cx.theme().muted_foreground)
            } else if testing {
                ("正在测试连接", cx.theme().primary)
            } else if status.is_none_or(|s| s.state != State::Ready) {
                ("待配置", cx.theme().warning)
            } else {
                match status.and_then(|s| s.last_test.as_ref()) {
                    Some(r) if r.ok => ("最近测试通过", cx.theme().success),
                    Some(_) => ("最近测试失败", cx.theme().danger),
                    None => ("配置完整，尚未联网验证", cx.theme().muted_foreground),
                }
            };
            let tooltip = format!(
                "{label}\n{}{}",
                status
                    .and_then(|s| s.last_test.as_ref())
                    .map(|r| format!(
                        "测试时间：{}\n",
                        jiff::Timestamp::from_millisecond(r.tested_at_ms)
                            .map(|t| t
                                .to_zoned(jiff::tz::TimeZone::system())
                                .strftime("%Y-%m-%d %H:%M:%S")
                                .to_string())
                            .unwrap_or_default()
                    ))
                    .unwrap_or_default(),
                model::hint(id)
            );
            let grip = div()
                .id(format!("config-engine-grip-{}", id.label()))
                .test_support()
                .role(Role::Button)
                .aria_label(format!("拖动调整{}优先级", model::label(id)))
                .track_focus(
                    self.engine_focus
                        .get(&id)
                        .expect("engine focus initialized"),
                )
                .tab_stop(true)
                .size(px(28.))
                .rounded_md()
                .flex()
                .items_center()
                .justify_center()
                .text_color(cx.theme().muted_foreground)
                .hover(|s| s.bg(cx.theme().muted).text_color(cx.theme().foreground))
                .when(!locked, |d| {
                    d.cursor_grab().on_click(cx.listener(move |p, _, w, cx| {
                        if let Some(focus) = p.engine_focus.get(&id) {
                            focus.focus(w, cx);
                        }
                    }))
                })
                .child(Icon::new(IconName::GripVertical).size(px(15.)));
            let handle = div()
                .id(format!("config-engine-handle-{}", id.label()))
                .on_key_down(cx.listener(move |p, e: &KeyDownEvent, w, cx| {
                    let offset = match e.keystroke.key.as_str() {
                        "up" | "arrowup" => -1isize,
                        "down" | "arrowdown" => 1,
                        _ => return,
                    };
                    if let Some(v) = &p.value {
                        if let Some(target) = index
                            .checked_add_signed(offset)
                            .and_then(|i| v.search.settings.engines.get(i))
                            .map(|e| e.id)
                        {
                            p.reorder(id, target, w, cx);
                            cx.stop_propagation();
                        }
                    }
                }))
                .when(!locked, |d| {
                    d.on_drag(EngineDrag { id }, |drag, _, _, cx| cx.new(|_| drag.clone()))
                })
                .child(grip);
            let mut row = div()
                .id(format!("config-engine-{}", id.label()))
                .p_4()
                .flex()
                .flex_col()
                .gap_3()
                .when(!is_last, |d| d.border_b_1().border_color(cx.theme().border))
                .drag_over::<EngineDrag>(|style, _, _, cx| style.bg(cx.theme().secondary))
                .on_drop(
                    cx.listener(move |p, drag: &EngineDrag, w, cx| p.reorder(drag.id, id, w, cx)),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .min_w_0()
                                .child(handle)
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.))
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(cx.theme().foreground)
                                                .child(format!(
                                                    "{}. {}",
                                                    index + 1,
                                                    model::label(id)
                                                )),
                                        )
                                        .child(div().size(px(6.)).rounded_full().bg(color))
                                        .child(
                                            KitButton::new(("config-engine-info", index))
                                                .focus_ring(false)
                                                .ghost()
                                                .xsmall()
                                                .icon(
                                                    Icon::new(IconName::Info)
                                                        .size(px(14.))
                                                        .text_color(cx.theme().muted_foreground),
                                                )
                                                .tooltip(tooltip),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .flex_shrink_0()
                                .when(id == Engine::Anysearch && engine.enabled, |d| {
                                    d.child(
                                        ArcButton::new("config-anysearch-website")
                                            .variant(ButtonVariant::Ghost)
                                            .size(ButtonSize::Sm)
                                            .label("访问官网")
                                            .icon_end(IconName::ExternalLink)
                                            .on_click(|_, _, cx| {
                                                cx.open_url("https://www.anysearch.com/")
                                            }),
                                    )
                                })
                                .child(
                                    ArcButton::new(("config-engine-test", index))
                                        .variant(ButtonVariant::Secondary)
                                        .size(ButtonSize::Sm)
                                        .label(if testing { "测试中…" } else { "测试" })
                                        .loading(testing)
                                        .disabled(locked)
                                        .on_click(
                                            cx.listener(move |p, _, w, cx| {
                                                p.test_engine(id, w, cx)
                                            }),
                                        ),
                                )
                                .child(
                                    ArcSwitch::new(("config-engine-enabled", index))
                                        .checked(engine.enabled)
                                        .disabled(locked)
                                        .accessibility_label(format!(
                                            "{}搜索开关",
                                            model::label(id)
                                        ))
                                        .on_checked_change(cx.listener(
                                            move |p, on: &bool, w, cx| {
                                                if let Some(v) = &p.value {
                                                    let mut next = v.search.settings.clone();
                                                    if let Some(e) =
                                                        next.engines.iter_mut().find(|e| e.id == id)
                                                    {
                                                        e.enabled = *on;
                                                    }
                                                    p.save(Change::Search(next), w, cx);
                                                }
                                            },
                                        )),
                                ),
                        ),
                );
            if id == Engine::Searxng {
                let panel = reveal_panel(
                    "config-searxng-panel",
                    engine.enabled,
                    SEARXNG_PANEL_H,
                    div()
                        .pl(px(36.))
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child("实例地址"),
                        )
                        .child(
                            div()
                                .font_family(cx.theme().mono_font_family.clone())
                                .child(
                                    Input::new(&self.url)
                                        .id("config-searxng-url")
                                        .focus_bordered(false)
                                        .disabled(locked),
                                ),
                        ),
                    w,
                    cx,
                );
                if let Some(panel) = panel {
                    row = row.child(panel);
                }
            }
            if id == Engine::Anysearch {
                let panel = reveal_panel(
                    "config-anysearch-panel",
                    engine.enabled,
                    ANYSEARCH_PANEL_H,
                    div()
                        .pl(px(36.))
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .flex_shrink_0()
                                .child("API Key"),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .font_family(cx.theme().mono_font_family.clone())
                                .child(
                                    Input::new(&self.key)
                                        .id("config-anysearch-key")
                                        .focus_bordered(false)
                                        .disabled(locked),
                                ),
                        )
                        .child(
                            ArcButton::new("config-key-clear")
                                .variant(ButtonVariant::Secondary)
                                .size(ButtonSize::Sm)
                                .label("清除")
                                .disabled(locked || !v.has_key)
                                .on_click(
                                    cx.listener(|p, _, w, cx| p.save(Change::ClearKey, w, cx)),
                                ),
                        ),
                    w,
                    cx,
                );
                if let Some(panel) = panel {
                    row = row.child(panel);
                }
            }
            card = card.child(row);
        }
        let strategy = self.pick(
            PickSpec {
                id: "config-search-strategy",
                label: "策略".into(),
                value: match v.search.settings.strategy {
                    Strategy::Fallback => "fallback",
                    Strategy::Verify => "verify",
                }
                .into(),
                options: vec![
                    MorphSelectOption::new("fallback", "按序兜底"),
                    MorphSelectOption::new("verify", "多源核验（并行）"),
                ],
                panel_width: 200.,
                align: MorphSelectAlign::Start,
                disabled: false,
            },
            cx,
            |v, s| {
                let mut next = v.search.settings.clone();
                next.strategy = if s == "verify" {
                    Strategy::Verify
                } else {
                    Strategy::Fallback
                };
                Change::Search(next)
            },
        );
        let ranking = self.pick(
            PickSpec {
                id: "config-search-ranking",
                label: "系统排序".into(),
                value: match v.search.settings.ranking.profile {
                    Ranking::Balanced => "balanced",
                    Ranking::Timely => "timely",
                }
                .into(),
                options: vec![
                    MorphSelectOption::new("balanced", "均衡"),
                    MorphSelectOption::new("timely", "时效性"),
                ],
                panel_width: 160.,
                align: MorphSelectAlign::Start,
                disabled: false,
            },
            cx,
            |v, s| {
                let mut next = v.search.settings.clone();
                next.ranking.profile = if s == "timely" {
                    Ranking::Timely
                } else {
                    Ranking::Balanced
                };
                Change::Search(next)
            },
        );
        div()
            .flex()
            .flex_col()
            .child(ui::section_header(
                "web_search",
                Some("一个工具，按配置调用四个独立搜索引擎；聊天模型不会选择引擎。".into()),
                cx,
            ))
            .child(card)
            .child(
                div()
                    .mt_4()
                    .flex()
                    .items_center()
                    .gap_4()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child("策略")
                            .child(strategy),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child("系统排序")
                            .child(ranking),
                    )
                    .when(self.testing.is_some(), |d| {
                        d.child(
                            ArcButton::new("config-test-cancel")
                                .variant(ButtonVariant::Secondary)
                                .size(ButtonSize::Sm)
                                .label("取消测试")
                                .on_click(cx.listener(|p, _, w, cx| p.cancel_test(w, cx))),
                        )
                    }),
            )
            .child(
                div()
                    .mt_2()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(
                        "多源核验会增加请求数、耗时及可能费用；多个已开启引擎并行，共享现有 120 秒总预算。",
                    ),
            )
    }
}
