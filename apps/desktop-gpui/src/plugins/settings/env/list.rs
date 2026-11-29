use super::{layout, view::EnvironmentPage};
use crate::plugins::settings::copy;
use arc_controls::{Button, ButtonVariant};
use gpui_kit::{
    assets::IconName,
    base::StyledExt as _,
    component::{
        button::{Button as KitButton, ButtonVariants},
        ActiveTheme, Icon, WindowExt,
    },
    prelude::*,
    *,
};
impl EnvironmentPage {
    pub(super) fn description(&self, cx: &mut Context<Self>) -> Div {
        div()
            .mt(px(4.))
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(4.))
            .text_size(px(13.))
            .text_color(cx.theme().muted_foreground)
            .child(copy::text("settings.env.desc1"))
            .child(
                KitButton::new("env-learn-more")
                    .link()
                    .label(copy::text("settings.env.learnMore"))
                    .on_click(|_, w, cx| {
                        w.open_dialog(cx, |dialog, _, cx| {
                            crate::theme::dialog(dialog, cx)
                                .centered()
                                .shadow_none()
                                .title("环境变量")
                                .w(px(460.))
                                .child(div().text_size(px(13.)).child(
                                    "为项目保存本地环境名称、启动与清理脚本，以及自定义操作。",
                                ))
                                .child(
                                    div().mt(px(12.)).text_size(px(13.)).child(
                                        "默认脚本和各平台脚本分别保存。保存配置不会执行脚本。",
                                    ),
                                )
                        });
                    }),
            )
    }
    pub(super) fn list(&self, cx: &mut Context<Self>) -> Div {
        let mut rows = div().flex().flex_col().gap(px(12.));
        for (i, project) in self.projects.iter().enumerate() {
            let selected = project.clone();
            rows = rows.child(
                div()
                    .w_full()
                    .h(px(52.))
                    .rounded(px(12.))
                    .overflow_hidden()
                    .bg(cx.theme().muted)
                    .child(
                        Button::new(("env-project", i))
                            .variant(ButtonVariant::Ghost)
                            .full_surface()
                            .accessibility_label(format!("查看 {} 的环境", project.name))
                            .disabled(self.busy)
                            .child(
                                div()
                                    .id(("env-project-content", i))
                                    .test_support()
                                    .w_full()
                                    .min_w_0()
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
                                            .flex_1()
                                            .min_w_0()
                                            .text_ellipsis()
                                            .text_size(px(13.))
                                            .font_medium()
                                            .child(project.name.clone()),
                                    )
                                    .child(
                                        div()
                                            .id(("env-project-add", i))
                                            .test_support()
                                            .flex_shrink_0()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .size(px(28.))
                                            .child(Icon::new(IconName::Plus).size(px(14.))),
                                    ),
                            )
                            .on_click(
                                cx.listener(move |p, _, w, cx| p.select(selected.clone(), w, cx)),
                            ),
                    ),
            );
        }
        div()
            .child(
                div()
                    .mb(px(16.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(layout::heading("settings.env.selectProject"))
                    .child(
                        Button::new("env-add-project")
                            .variant(ButtonVariant::Secondary)
                            .label(copy::text("settings.env.addProject"))
                            .disabled(self.busy)
                            .on_click(cx.listener(|p, _, w, cx| p.add_project(w, cx))),
                    ),
            )
            .when(self.busy, |d| {
                d.child(
                    div()
                        .text_size(px(13.))
                        .text_color(cx.theme().muted_foreground)
                        .child("加载中…"),
                )
            })
            .when(self.loaded && self.projects.is_empty() && !self.busy, |d| {
                d.child(
                    layout::card(cx)
                        .p(px(16.))
                        .text_size(px(13.))
                        .text_color(cx.theme().muted_foreground)
                        .child("暂无项目"),
                )
            })
            .when(self.error.is_some() && !self.busy, |d| {
                d.child(
                    Button::new("env-retry")
                        .variant(ButtonVariant::Ghost)
                        .label("重试")
                        .on_click(cx.listener(|p, _, w, cx| p.load(w, cx))),
                )
            })
            .child(rows)
    }
}
