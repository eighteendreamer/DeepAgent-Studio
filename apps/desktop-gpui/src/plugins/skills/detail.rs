use super::{
    installed::{origin, visual},
    view::SkillsPage,
};
use crate::backend::{self, skills};
use deepagent_app_core::SkillDto;
use gpui_kit::base::StyledExt as _;
use gpui_kit::{
    assets::IconName,
    component::{
        button::{Button, ButtonVariants},
        text::TextView,
        ActiveTheme,
    },
    prelude::*,
    *,
};
impl SkillsPage {
    pub(super) fn detail(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut header = div()
            .p_5()
            .flex()
            .items_start()
            .gap_3()
            .border_b_1()
            .border_color(cx.theme().border);
        let mut body = div()
            .id("skill-detail-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_5()
            .text_size(px(14.));
        if let Some(s) = &self.selected {
            header = header.child(visual(s)).child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_medium()
                            .truncate()
                            .child(s.name.clone()),
                    )
                    .child(
                        div()
                            .mt_1()
                            .text_size(px(12.))
                            .text_color(cx.theme().muted_foreground)
                            .child(format!(
                                "{}{} · {}",
                                origin(&s.origin),
                                s.version
                                    .as_ref()
                                    .map(|v| format!(" · v{v}"))
                                    .unwrap_or_default(),
                                s.id
                            )),
                    ),
            );
            if s.origin != "built_in" {
                let skill = s.clone();
                header = header.child(
                    Button::new("skill-detail-remove")
                        .ghost()
                        .icon(IconName::Trash)
                        .accessibility_label("卸载技能")
                        .on_click(
                            cx.listener(move |p, _, w, cx| p.uninstall(skill.clone(), w, cx)),
                        ),
                );
            }
            if !s.triggers.is_empty() {
                body = body.child(
                    div()
                        .text_size(px(12.))
                        .font_semibold()
                        .text_color(cx.theme().muted_foreground)
                        .mb_2()
                        .child(format!("触发短语 ({})", s.triggers.len())),
                );
                let mut triggers = div().flex().flex_wrap().gap_2();
                for trigger in &s.triggers {
                    triggers = triggers.child(
                        div()
                            .border_1()
                            .border_color(cx.theme().border)
                            .rounded_md()
                            .px_2()
                            .py_1()
                            .max_w_full()
                            .text_size(px(12.))
                            .child(trigger.clone()),
                    );
                }
                body = body.child(triggers);
            }
            body = body.child(
                div()
                    .mt_5()
                    .mb_4()
                    .text_size(px(12.))
                    .font_semibold()
                    .text_color(cx.theme().muted_foreground)
                    .child("技能说明"),
            );
            if let Some(error) = &self.detail_error {
                let retry = s.clone();
                body = body
                    .child(div().text_color(cx.theme().danger).child(error.clone()))
                    .child(
                        Button::new("skill-detail-retry")
                            .ghost()
                            .label("重试")
                            .on_click(
                                cx.listener(move |p, _, w, cx| p.select(retry.clone(), w, cx)),
                            ),
                    );
            } else if let Some(text) = &self.detail_body {
                if text.trim().is_empty() {
                    body = body.child("暂无技能说明");
                } else {
                    body = body.child(
                        TextView::markdown("skill-detail-markdown", text.clone())
                            .selectable(true)
                            .scrollable(false),
                    );
                }
            } else {
                body = body.child("正在加载技能正文…");
            }
        }
        header = header.child(
            Button::new("skill-detail-close")
                .ghost()
                .icon(IconName::X)
                .accessibility_label("关闭技能详情")
                .on_click(cx.listener(|p, _, _, cx| p.close_detail(cx))),
        );
        let page = cx.entity().downgrade();
        arc_controls::Drawer::new(
            "skill-detail",
            "技能详情",
            header,
            body,
            move |_, cx| {
                let _ = page.update(cx, |p, cx| p.close_detail(cx));
            },
        )
        .open(self.drawer_open)
        .width(if self.width < 720. { self.width } else { 560. })
        .colors(crate::theme::viewport(cx), cx.theme().border)
    }
    pub(super) fn uninstall(&mut self, skill: SkillDto, w: &mut Window, cx: &mut Context<Self>) {
        if skill.origin == "built_in" || self.busy {
            return;
        }
        if self.selected.as_ref().is_some_and(|s| s.id == skill.id) {
            self.close_detail(cx);
        }
        self.busy = true;
        backend::run(
            w,
            cx,
            move |s| {
                skills::uninstall(s, &skill.id)?;
                skills::list(s, false)
            },
            |p, r, w, cx| {
                p.busy = false;
                match r {
                    Ok(items) => {
                        p.items = items;
                        p.error = None;
                        crate::feedback::success("技能已卸载", w, cx);
                    }
                    Err(e) => p.error = Some(e),
                }
            },
        );
        cx.notify();
    }
}
