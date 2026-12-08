use super::view::HooksPage;
use crate::backend::{self, hooks};
use arc_controls::{Button, ButtonSize, ButtonVariant};
use gpui_kit::{
    component::{ActiveTheme, WindowExt},
    prelude::*,
    *,
};
impl HooksPage {
    pub(super) fn saved_list(&self, cx: &mut Context<Self>) -> Div {
        let header = div()
            .w_full()
            .flex()
            .items_center()
            .justify_between()
            .gap_3()
            .child(
                div()
                    .id("hooks-saved-title")
                    .test_support()
                    .aria_label("已保存的钩子")
                    .text_size(px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .child("已保存的钩子"),
            )
            .when_some(self.saved.as_ref(), |d, saved| {
                let count = format!("{} groups", saved.groups.len());
                d.child(
                    div()
                        .id("hooks-saved-count")
                        .test_support()
                        .aria_label(count.clone())
                        .flex_shrink_0()
                        .text_size(px(11.))
                        .text_color(cx.theme().muted_foreground)
                        .child(count),
                )
            });
        let mut list = div()
            .w_full()
            .flex()
            .flex_col()
            .gap_2()
            .text_size(px(12.))
            .child(header);
        let Some(saved) = &self.saved else {
            return list.child("正在读取…");
        };
        for (n, g) in saved.groups.iter().enumerate() {
            let expected = saved.json.clone();
            let event = g.event.clone();
            let index = g.index;
            let actions = g
                .actions
                .iter()
                .find_map(|a| {
                    if !a.command.trim().is_empty() {
                        Some(a.command.clone())
                    } else if !a.url.trim().is_empty() {
                        Some(a.url.clone())
                    } else if !a.prompt.trim().is_empty() {
                        Some(a.prompt.clone())
                    } else {
                        None
                    }
                })
                .unwrap_or_else(|| "无 action".into());
            list = list.child(
                div().w_full().flex().flex_col().py(px(10.)).gap_1().border_t_1().border_color(cx.theme().border)
                    .child(
                        div()
                            .flex()
                            .items_center().justify_between()
                            .gap_3()
                            .child(format!(
                                "{} · {} · {}",
                                g.event,
                                if g.source == "user" { "用户" } else { "插件" },
                                g.matcher.as_deref().unwrap_or("全部匹配")
                            ))
                            .child(div().text_size(px(11.)).text_color(cx.theme().muted_foreground).child(format!("{} actions", g.actions.len())))
                            .when(g.source == "user", |d| {
                                d.child(
                                    Button::new(("hook-delete", n))
                                        .size(ButtonSize::Sm).variant(ButtonVariant::Secondary).anchors_layer(true)
                                        .label("删除")
                                        .disabled(self.busy)
                                        .on_click(cx.listener(move |_, _, w, cx| {
                                            let page = cx.entity().downgrade();
                                            let expected = expected.clone();
                                            let event = event.clone();
                                            w.open_dialog(cx, move |dialog, _, cx| {
                                                let page = page.clone();
                                                let expected = expected.clone();
                                                let event = event.clone();
                                                crate::theme::dialog(dialog, cx)
                                                    .title("删除钩子分组")
                                                    .child("确认删除此分组及其中的全部动作？")
                                                    .footer(crate::plugins::settings::controls::confirmation_footer())
                                .on_ok(move |_, w, cx| {
                                                        let _ = page.update(cx, |p, cx| {
                                                            p.busy = true;
                                                            let expected = expected.clone();
                                                            let event = event.clone();
                                                            backend::run(
                                                                w,
                                                                cx,
                                                                move |s| {
                                                                    hooks::remove(
                                                                        s, expected, event, index,
                                                                    )
                                                                },
                                                                |p, r, w, cx| {
                                                                    p.apply(r, false, w, cx)
                                                                },
                                                            );
                                                        });
                                                        true
                                                    })
                                            });
                                        })),
                                )
                            }),
                    )
                    .child(div().text_size(px(12.)).text_color(cx.theme().muted_foreground).child(actions)),
            );
        }
        if saved.groups.is_empty() {
            list = list.child(
                div()
                    .id("hooks-saved-empty")
                    .test_support()
                    .aria_label("暂无保存的钩子")
                    .py_2()
                    .text_color(cx.theme().muted_foreground)
                    .child("暂无保存的钩子"),
            );
        }
        for e in &saved.errors {
            list = list.child(e.clone());
        }
        list
    }
}
