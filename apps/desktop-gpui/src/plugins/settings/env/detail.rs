use super::view::{EnvironmentPage, Route};
use crate::plugins::settings::{controls as ui, copy};
use gpui_kit::{
    component::{
        button::{Button, ButtonVariants},
        ActiveTheme,
    },
    prelude::*,
    *,
};
pub(super) fn project(cx: &App) -> Div {
    ui::card(cx).child(
        div().p_4().child("▣  CodeSprout_Ai").child(
            div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("G:\\Code_Warehouse\\CodeSprout_Ai"),
        ),
    )
}
impl EnvironmentPage {
    pub(super) fn detail(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_5()
            .child(copy::text("settings.env.project"))
            .child(project(cx))
            .child(copy::text("settings.env.envDetails"))
            .child(
                ui::card(cx).child(
                    div()
                        .p_4()
                        .text_sm()
                        .child(copy::text("settings.env.noLocalEnv")),
                ),
            )
            .child(
                div().flex().justify_end().child(
                    Button::new("env-create")
                        .primary()
                        .label(copy::text("settings.env.createLocalEnv"))
                        .on_click(cx.listener(|p, _, _, cx| p.navigate(Route::Edit, cx))),
                ),
            )
    }
}
