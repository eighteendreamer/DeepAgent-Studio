use super::view::GitPage;
use arc_controls::{Button, ButtonVariant};
use arc_gpui::ui::Switch;
use gpui_kit::{
    base::StyledExt as _,
    component::{
        button::{Button as SaveButton, ButtonVariants},
        input::{Input, Textarea},
        ActiveTheme, Disableable,
    },
    prelude::*,
    *,
};

fn row(
    id: &'static str,
    label: &'static str,
    description: &'static str,
    control: impl IntoElement,
    cx: &App,
) -> impl IntoElement {
    div()
        .id(id)
        .test_support()
        .p(px(16.))
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .border_b_1()
        .border_color(cx.theme().border)
        .child(
            div()
                .flex_1()
                .min_w(px(120.))
                .child(div().text_size(px(14.)).font_medium().child(label))
                .child(
                    div()
                        .mt(px(4.))
                        .text_size(px(12.))
                        .text_color(cx.theme().muted_foreground)
                        .child(description),
                ),
        )
        .child(control)
}
impl GitPage {
    fn options(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("git-options")
            .test_support()
            .w_full()
            .rounded(px(12.))
            .border_1()
            .border_color(cx.theme().border)
            .bg(crate::theme::card(cx))
            .overflow_hidden()
            .child(row(
                "git-prefix-row",
                "分支前缀",
                "创建新分支时默认使用的前缀。",
                div().w(px(220.)).max_w_full().flex_shrink_0().child(
                    Input::new(&self.prefix)
                        .id("git-prefix")
                        .accessibility_id("git-prefix")
                        .aria_label("分支前缀")
                        .focus_bordered(false)
                        .disabled(!self.loaded),
                ),
                cx,
            ))
            .child(row(
                "git-confirm-row",
                "上传前确认",
                "单分支上传和多项目同分支上传前弹出确认。",
                Switch::new("git-confirm-push")
                    .checked(self.value.confirm_before_push)
                    .disabled(!self.loaded)
                    .accessibility_label("上传前确认")
                    .on_checked_change(cx.listener(|p, v: &bool, _, cx| {
                        p.value.confirm_before_push = *v;
                        p.saved = false;
                        cx.notify();
                    })),
                cx,
            ))
            .child(row(
                "git-stage-row",
                "批量提交自动暂存",
                "批量提交时默认暂存每个项目的全部 Git 变更。",
                Switch::new("git-stage-all")
                    .checked(self.value.batch_stage_all)
                    .disabled(!self.loaded)
                    .accessibility_label("批量提交自动暂存")
                    .on_checked_change(cx.listener(|p, v: &bool, _, cx| {
                        p.value.batch_stage_all = *v;
                        p.saved = false;
                        cx.notify();
                    })),
                cx,
            ))
            .child(
                div()
                    .p(px(16.))
                    .child(div().text_size(px(14.)).font_medium().child("提交说明"))
                    .child(
                        div()
                            .mt(px(4.))
                            .mb(px(8.))
                            .text_size(px(12.))
                            .text_color(cx.theme().muted_foreground)
                            .child("保存本机提交信息偏好，供后续生成提交说明时使用。"),
                    )
                    .child(
                        div().id("git-instructions-field").test_support().child(
                            Textarea::new(&self.instructions)
                                .h(px(120.))
                                .accessibility_id("git-instructions")
                                .aria_label("提交说明")
                                .disabled(!self.loaded),
                        ),
                    ),
            )
    }
    fn footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("git-footer")
            .test_support()
            .w_full()
            .flex_shrink_0()
            .py(px(16.))
            .flex()
            .items_center()
            .justify_end()
            .gap(px(12.))
            .bg(crate::theme::workspace(cx))
            .when(self.saved, |d| {
                d.child(
                    div()
                        .id("git-saved")
                        .test_support()
                        .text_size(px(12.))
                        .text_color(rgb(0x16a34a))
                        .child("已保存"),
                )
            })
            .child(
                SaveButton::new("git-save")
                    .primary()
                    .h(px(32.))
                    .min_w(px(66.))
                    .label(if self.busy && self.loaded {
                        "保存中…"
                    } else {
                        "保存"
                    })
                    .disabled(self.busy || !self.loaded)
                    .on_click(cx.listener(|p, _, w, cx| p.save(w, cx))),
            )
    }
}
impl Render for GitPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("git-page")
            .test_support()
            .size_full()
            .flex()
            .flex_col()
            .p(px(32.))
            .bg(crate::theme::workspace(cx))
            .text_color(cx.theme().foreground)
            .child(
                div()
                    .id("git-content")
                    .test_support()
                    .w_full()
                    .max_w(px(700.))
                    .mx_auto()
                    .max_h_full()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id("git-scroll")
                            .test_support()
                            .w_full()
                            .min_h_0()
                            .flex_shrink_1()
                            .overflow_y_scroll()
                            .child(
                                div()
                                    .mb(px(40.))
                                    .child(div().text_size(px(24.)).font_semibold().child("Git"))
                                    .child(
                                        div()
                                            .mt(px(4.))
                                            .text_size(px(13.))
                                            .text_color(cx.theme().muted_foreground)
                                            .child("控制当前项目的分支显示、提交和上传行为。"),
                                    ),
                            )
                            .when_some(self.error.clone(), |d, error| {
                                d.child(
                                    div()
                                        .id("git-error")
                                        .test_support()
                                        .mb(px(16.))
                                        .text_size(px(13.))
                                        .text_color(cx.theme().danger)
                                        .child(error)
                                        .when(!self.loaded, |d| {
                                            d.child(
                                                Button::new("git-load-retry")
                                                    .variant(ButtonVariant::Ghost)
                                                    .label("重试")
                                                    .disabled(self.busy)
                                                    .on_click(
                                                        cx.listener(|p, _, w, cx| p.load(w, cx)),
                                                    ),
                                            )
                                        }),
                                )
                            })
                            .child(div().mb(px(40.)).child(self.options(cx))),
                    )
                    .child(self.footer(cx)),
            )
    }
}
