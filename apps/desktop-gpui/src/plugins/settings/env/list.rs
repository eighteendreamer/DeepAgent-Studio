use super::view::{EnvironmentPage, Route};
use crate::plugins::settings::{controls as ui, copy};
use gpui_kit::{
    base::Disableable,
    component::{
        button::{Button, ButtonVariants},
        ActiveTheme,
    },
    prelude::*,
    *,
};
impl EnvironmentPage {
    pub(super) fn list(&self, cx: &mut Context<Self>) -> Div {
        let mut list = div()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child(copy::text("settings.env.desc1")),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("原版演示项目；脚本不会保存到项目或执行。"),
            )
            .child(ui::row(
                copy::text("settings.env.selectProject"),
                "",
                Button::new("env-add-project")
                    .ghost()
                    .label(copy::text("settings.env.addProject"))
                    .disabled(true)
                    .tooltip("原版未绑定添加项目操作"),
                cx,
            ));
        for (i, (name, sub)) in [
            ("CodeSprout_Ai", ""),
            ("Resume-Assistant", "eighteendreamer"),
            ("Python_selenium_test_Agent", ""),
            ("Spark_Technology_Big_Data", ""),
            ("图项目", ""),
            ("Looker-v2", ""),
            ("小红草", ""),
            ("weike", "weikei"),
        ]
        .into_iter()
        .enumerate()
        {
            list = list.child(
                ui::card(cx).child(
                    div()
                        .p_3()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(
                            Button::new(("env-project", i))
                                .ghost()
                                .label(format!("▣  {name}  {sub}"))
                                .disabled(i != 0)
                                .on_click(cx.listener(|p, _, _, cx| p.navigate(Route::Detail, cx))),
                        )
                        .child(
                            Button::new(("env-project-add", i))
                                .outline()
                                .label("+")
                                .tooltip("查看原版演示环境")
                                .on_click(cx.listener(|p, _, _, cx| p.navigate(Route::Detail, cx))),
                        ),
                ),
            );
        }
        list
    }
}
