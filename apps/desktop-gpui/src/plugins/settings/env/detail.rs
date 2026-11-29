use super::{layout, view::EnvironmentPage};
use crate::plugins::settings::copy;
use arc_controls::{Button, ButtonVariant};
use deepagent_app_core::dto::ProjectDto;
use gpui_kit::{
    assets::IconName,
    base::StyledExt as _,
    component::{ActiveTheme, Icon},
    prelude::*,
    *,
};

pub(super) fn project(project: &ProjectDto, cx: &App) -> Div {
    layout::card(cx)
        .p(px(12.))
        .flex()
        .items_center()
        .gap(px(12.))
        .child(
            Icon::new(IconName::Folder)
                .size(px(14.))
                .text_color(cx.theme().muted_foreground),
        )
        .child(
            div()
                .min_w_0()
                .flex_1()
                .child(
                    div()
                        .text_size(px(13.))
                        .font_medium()
                        .child(project.name.clone()),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(cx.theme().muted_foreground)
                        .child(project.path.clone()),
                ),
        )
}
impl EnvironmentPage {
    pub(super) fn detail(&self, cx: &mut Context<Self>) -> Div {
        let Some(selected) = &self.selected else {
            return div();
        };
        let environment = if let Some(value) = &self.snapshot.value {
            div()
                .text_size(px(13.))
                .child(div().font_medium().child(value.name.clone()))
                .child(
                    div()
                        .mt(px(4.))
                        .text_color(cx.theme().muted_foreground)
                        .child(format!(
                            "启动与清理脚本 · {} 项自定义操作",
                            value.actions.len()
                        )),
                )
        } else {
            div()
                .text_size(px(13.))
                .text_color(cx.theme().muted_foreground)
                .child(copy::text("settings.env.noLocalEnv"))
        };
        let retry = selected.clone();
        div()
            .flex()
            .flex_col()
            .gap(px(32.))
            .child(
                div()
                    .child(layout::heading("settings.env.project"))
                    .child(div().mt(px(8.)).child(project(selected, cx))),
            )
            .child(
                div()
                    .child(layout::heading("settings.env.envDetails"))
                    .when(!self.busy && self.error.is_none(), |d| {
                        d.child(layout::card(cx).mt(px(8.)).p(px(16.)).child(environment))
                    })
                    .when(self.busy, |d| {
                        d.child(div().mt(px(8.)).text_size(px(13.)).child("加载中…"))
                    })
                    .child(
                        div()
                            .mt(px(16.))
                            .flex()
                            .justify_end()
                            .when(self.error.is_none(), |d| {
                                d.child(
                                    Button::new("env-create")
                                        .variant(ButtonVariant::Primary)
                                        .foreground(rgb(0xffffff).into())
                                        .label(if self.snapshot.value.is_some() {
                                            "编辑本地环境".into()
                                        } else {
                                            copy::text("settings.env.createLocalEnv")
                                        })
                                        .disabled(self.busy)
                                        .on_click(cx.listener(|p, _, w, cx| p.begin_edit(w, cx))),
                                )
                            })
                            .when(self.error.is_some(), |d| {
                                d.child(
                                    Button::new("env-detail-retry")
                                        .variant(ButtonVariant::Secondary)
                                        .label("重试")
                                        .disabled(self.busy)
                                        .on_click(cx.listener(move |p, _, w, cx| {
                                            p.select(retry.clone(), w, cx)
                                        })),
                                )
                            }),
                    ),
            )
    }
}
