use super::{
    super::controls as ui,
    model::{self, Change},
    view::ConfigPage,
};
use crate::backend::{self, approvals::Approval};
use deepagent_app_core::{
    WebSearchConfigState as State, WebSearchEngineId as Engine, WebSearchRankingProfile as Ranking,
    WebSearchStrategy as Strategy,
};
use gpui_kit::{
    base::Disableable,
    component::{
        button::{Button, ButtonVariants},
        input::Input,
        switch::Switch,
        ActiveTheme,
    },
    prelude::*,
    *,
};

#[derive(Clone)]
struct EngineDrag {
    id: Engine,
}
impl Render for EngineDrag {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .p_3()
            .rounded_lg()
            .bg(cx.theme().secondary)
            .child(model::label(self.id))
    }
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
                        p.accept(Ok(snapshot), w, cx);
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
                    Err(e) => p.accept(Err(e), w, cx),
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
    pub(super) fn search(&self, cx: &mut Context<Self>) -> Div {
        let v = self.value.as_ref().unwrap();
        let disabled = self.busy || self.testing.is_some();
        let mut card = ui::card(cx);
        for (index, engine) in v.search.settings.engines.iter().enumerate() {
            let id = engine.id;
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
                .when(!disabled, |d| {
                    d.on_drag(EngineDrag { id }, |drag, _, _, cx| cx.new(|_| drag.clone()))
                })
                .child(
                    Button::new(format!("config-engine-grip-{}", id.label()))
                        .track_focus(
                            self.engine_focus
                                .get(&id)
                                .expect("engine focus initialized"),
                        )
                        .tab_stop(true)
                        .on_click(cx.listener(move |p, _, w, cx| {
                            if let Some(focus) = p.engine_focus.get(&id) {
                                focus.focus(w, cx);
                            }
                        }))
                        .ghost()
                        .label("⋮⋮")
                        .disabled(disabled)
                        .accessibility_label(format!(
                            "拖动调整{}优先级，上下键排序",
                            model::label(id)
                        )),
                );
            let mut row = div()
                .id(format!("config-engine-{}", id.label()))
                .p_4()
                .flex()
                .flex_col()
                .gap_3()
                .border_b_1()
                .border_color(cx.theme().border)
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
                                .child(handle)
                                .child(format!("{}. {}", index + 1, model::label(id)))
                                .child(div().size(px(6.)).rounded_full().bg(color))
                                .child(
                                    Button::new(("config-engine-info", index))
                                        .ghost()
                                        .label("ⓘ")
                                        .tooltip(tooltip),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .when(id == Engine::Anysearch && engine.enabled, |d| {
                                    d.child(
                                        Button::new("config-anysearch-website")
                                            .ghost()
                                            .label("访问官网 ↗")
                                            .on_click(|_, _, cx| {
                                                cx.open_url("https://www.anysearch.com/")
                                            }),
                                    )
                                })
                                .child(
                                    Button::new(("config-engine-test", index))
                                        .outline()
                                        .label(if testing { "测试中…" } else { "测试" })
                                        .disabled(self.testing.is_some())
                                        .on_click(
                                            cx.listener(move |p, _, w, cx| {
                                                p.test_engine(id, w, cx)
                                            }),
                                        ),
                                )
                                .child(
                                    Switch::new(("config-engine-enabled", index))
                                        .checked(engine.enabled)
                                        .disabled(disabled)
                                        .accessibility_label(format!(
                                            "{}搜索开关",
                                            model::label(id)
                                        ))
                                        .on_click(cx.listener(move |p, on, w, cx| {
                                            if let Some(v) = &p.value {
                                                let mut next = v.search.settings.clone();
                                                if let Some(e) =
                                                    next.engines.iter_mut().find(|e| e.id == id)
                                                {
                                                    e.enabled = *on;
                                                }
                                                p.save(Change::Search(next), w, cx);
                                            }
                                        })),
                                ),
                        ),
                );
            if id == Engine::Searxng && engine.enabled {
                row = row.child("实例地址").child(
                    Input::new(&self.url)
                        .id("config-searxng-url")
                        .disabled(disabled),
                );
            }
            if id == Engine::Anysearch && engine.enabled {
                row = row
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child("API Key")
                            .child(
                                div().flex_1().min_w_0().child(
                                    Input::new(&self.key)
                                        .id("config-anysearch-key")
                                        .disabled(disabled),
                                ),
                            )
                            .child(
                                Button::new("config-key-clear")
                                    .outline()
                                    .label("清除")
                                    .disabled(disabled || !v.has_key)
                                    .on_click(
                                        cx.listener(|p, _, w, cx| p.save(Change::ClearKey, w, cx)),
                                    ),
                            ),
                    )
                    .child(if v.has_key {
                        "已保存 API Key，输入可替换"
                    } else {
                        "尚未配置 API Key"
                    });
            }
            card = card.child(row);
        }
        let strategy = self.pick(
            "config-search-strategy",
            match v.search.settings.strategy {
                Strategy::Fallback => "fallback",
                Strategy::Verify => "verify",
            }
            .into(),
            vec![
                ("fallback".into(), "按序兜底".into()),
                ("verify".into(), "多源核验（并行）".into()),
            ],
            false,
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
            "config-search-ranking",
            match v.search.settings.ranking.profile {
                Ranking::Balanced => "balanced",
                Ranking::Timely => "timely",
            }
            .into(),
            vec![
                ("balanced".into(), "均衡".into()),
                ("timely".into(), "时效性".into()),
            ],
            false,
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
        div().flex().flex_col().gap_3().child("web_search").child("一个工具，按配置调用四个独立搜索引擎；聊天模型不会选择引擎。拖动手柄调整优先级，也可聚焦手柄按上下键排序。")
            .child(card).child(div().flex().items_center().gap_3().child("搜索策略").child(strategy).child("系统排序").child(ranking))
            .child("多源核验会增加请求数、耗时及可能费用；多个已开启引擎并行，共享现有 120 秒总预算。")
            .when(self.testing.is_some(),|d|d.child(Button::new("config-test-cancel").outline().label("取消测试").on_click(cx.listener(|p,_,w,cx|p.cancel_test(w,cx)))))
    }
}
