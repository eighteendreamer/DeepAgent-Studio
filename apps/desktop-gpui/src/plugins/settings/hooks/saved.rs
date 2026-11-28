use super::{super::controls as ui, view::HooksPage};
use crate::backend::{self, hooks};
use gpui_kit::{
    base::Disableable,
    component::{button::Button, WindowExt},
    prelude::*,
    *,
};
impl HooksPage {
    pub(super) fn saved_list(&self, cx: &mut Context<Self>) -> Div {
        let mut list = div().flex().flex_col().gap_3().child("已保存钩子");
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
                .map(|a| {
                    format!(
                        "{:?} · {}",
                        a.action_type,
                        if !a.command.is_empty() {
                            &a.command
                        } else if !a.url.is_empty() {
                            &a.url
                        } else {
                            &a.prompt
                        }
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            list = list.child(
                ui::card(cx)
                    .p_4()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .child(format!(
                                "{} · {} · {}",
                                g.event,
                                g.source,
                                g.matcher.as_deref().unwrap_or("全部匹配")
                            ))
                            .when(g.source == "user", |d| {
                                d.child(
                                    Button::new(("hook-delete", n))
                                        .outline()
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
                    .child(actions),
            );
        }
        if saved.groups.is_empty() {
            list = list.child("尚无用户或插件钩子");
        }
        for e in &saved.errors {
            list = list.child(e.clone());
        }
        list.child("内置钩子由原运行内核管理；插件钩子只读。测试结果显示生产调度的结论与耗时。")
    }
}
