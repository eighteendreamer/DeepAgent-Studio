use super::{
    model::{self, text, TEMPLATES},
    view::AutomationPage,
};
use arc_controls::{Button, ButtonVariant};
use gpui_kit::{
    assets::IconName,
    base::{FocusableExt as _, StyledExt as _},
    component::{
        button::{Button as KitButton, ButtonVariants},
        menu::{DropdownMenu, PopupMenuItem},
        ActiveTheme, Icon,
    },
    prelude::*,
    *,
};
impl AutomationPage {
    fn actions(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let owner = cx.entity().downgrade();
        div()
            .id("automation-actions")
            .test_support()
            .flex_none()
            .flex()
            .flex_wrap()
            .justify_end()
            .items_center()
            .gap_3()
            .px_8()
            .pt_6()
            .child(
                Button::new("automation-templates")
                    .variant(ButtonVariant::Secondary)
                    .icon(IconName::LayoutTemplate)
                    .label(text("viewTemplates"))
                    .on_click(cx.listener(|_, _, w, cx| {
                        super::templates::open(cx.entity().downgrade(), w, cx)
                    })),
            )
            .child(
                KitButton::new("automation-new")
                    .focus_ring(false)
                    .primary()
                    .icon(IconName::MessageSquarePlus)
                    .label(text("createViaChat"))
                    .child(Icon::new(IconName::ChevronDown).size(px(14.)))
                    .h(px(32.))
                    .rounded_lg()
                    .px_4()
                    .text_size(px(13.))
                    .bg(cx.theme().foreground)
                    .text_color(rgb(0xffffff))
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _, _| {
                        let page = owner.clone();
                        let compose = owner.clone();
                        menu.item(PopupMenuItem::new(text("createViaChat")).on_click(
                            move |_, w, cx| {
                                if let Some(page) = compose.upgrade() {
                                    let focus = page.read(cx).focus.clone();
                                    focus.focus(w, cx);
                                }
                                w.dispatch_action(
                                    Box::new(crate::host::actions::ComposeAutomation),
                                    cx,
                                );
                            },
                        ))
                        .item(
                            PopupMenuItem::new(text("custom"))
                                .on_click(move |_, w, cx| super::custom::open(page.clone(), w, cx)),
                        )
                    }),
            )
    }
    fn empty(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("automation-empty")
            .test_support()
            .flex()
            .flex_col()
            .items_center()
            .child(
                div()
                    .mb_8()
                    .size(px(80.))
                    .border_3()
                    .border_color(cx.theme().foreground)
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(Icon::new(IconName::Clock).size(px(40.))),
            )
            .child(
                div()
                    .mb_6()
                    .text_size(px(16.))
                    .font_medium()
                    .child(text("createFirst")),
            )
            .child(div().flex().flex_wrap().justify_center().gap_3().children(
                TEMPLATES.iter().map(|&template| {
                    Button::new(SharedString::from(format!("automation-{}", template.id)))
                        .variant(ButtonVariant::Secondary)
                        .icon(template.icon)
                        .label(text(template.id))
                        .foreground(cx.theme().muted_foreground)
                        .disabled(self.busy.is_some())
                        .on_click(
                            cx.listener(move |p, _, w, cx| p.create_template(template, w, cx)),
                        )
                }),
            ))
    }
    fn task_list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("automation-tasks")
            .test_support()
            .w_full()
            .max_w(px(672.))
            .flex()
            .flex_col()
            .gap_3()
            .children(self.tasks.iter().map(|task| {
                let id = task.id.clone();
                let confirming = self.pending_delete.as_deref() == Some(&id);
                div()
                    .id(SharedString::from(format!("automation-task-{id}")))
                    .test_support()
                    .w_full()
                    .rounded_2xl()
                    .px_4()
                    .py_3()
                    .bg(crate::theme::card(cx))
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap_4()
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .line_clamp(2)
                                    .child(task.prompt.clone()),
                            )
                            .child(
                                div()
                                    .mt_1()
                                    .text_size(px(12.))
                                    .text_color(cx.theme().muted_foreground)
                                    .child(format!(
                                        "{} · {} · {}",
                                        task.cron,
                                        text(if task.recurring { "recurring" } else { "once" }),
                                        model::next_run(task.next_run_at)
                                    )),
                            ),
                    )
                    .child(
                        Button::new(SharedString::from(format!("automation-delete-{id}")))
                            .variant(ButtonVariant::Ghost)
                            .icon(IconName::Trash)
                            .label(text(if confirming {
                                "confirmDelete"
                            } else {
                                "delete"
                            }))
                            .foreground(cx.theme().muted_foreground)
                            .disabled(self.busy.is_some())
                            .on_click(cx.listener(move |p, _, w, cx| p.remove(id.clone(), w, cx))),
                    )
            }))
    }
}

impl Render for AutomationPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let owner = cx.entity().downgrade();
        let probe = canvas(
            move |bounds, _, cx| {
                let _ = owner.update(cx, |p, cx| {
                    let height = f32::from(bounds.size.height);
                    if (p.height - height).abs() > 1. {
                        p.height = height;
                        cx.notify();
                    }
                });
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0();
        let mut content = div()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .px_12()
            .pb_16()
            .pt(px((self.height * 0.10 - 56.).max(32.)))
            .child(
                div()
                    .mb_16()
                    .text_center()
                    .child(
                        div()
                            .mb_2()
                            .text_size(px(30.))
                            .font_semibold()
                            .child(text("title")),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .justify_center()
                            .text_size(px(13.))
                            .text_color(cx.theme().muted_foreground)
                            .child(text("subtitle"))
                            .child(
                                KitButton::new("automation-help")
                                    .focus_ring(false)
                                    .link()
                                    .label(text("learnMore"))
                                    .text_size(px(13.))
                                    .p_0()
                                    .h_auto()
                                    .text_color(rgb(0x3b82f6))
                                    .on_click(|_, w, cx| super::templates::help(w, cx)),
                            ),
                    ),
            );
        if let Some(error) = &self.error {
            content = content.child(
                div()
                    .id("automation-error")
                    .test_support()
                    .w_full()
                    .max_w(px(672.))
                    .mb_8()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_3()
                    .p_4()
                    .rounded_xl()
                    .text_size(px(13.))
                    .child(div().min_w_0().flex_1().child(error.clone()))
                    .child(
                        Button::new("automation-retry")
                            .variant(ButtonVariant::Ghost)
                            .label(text("retry"))
                            .disabled(self.loading)
                            .on_click(cx.listener(|p, _, w, cx| p.load(w, cx))),
                    ),
            );
        }
        if !self.tasks.is_empty() {
            content = content.child(self.task_list(cx));
        } else if self.loaded && self.error.is_none() {
            content = content.child(self.empty(cx));
        }
        div()
            .id("automation-page")
            .track_focus(&self.focus)
            .test_support()
            .size_full()
            .relative()
            .overflow_hidden()
            .flex()
            .flex_col()
            .bg(crate::theme::workspace(cx))
            .text_color(cx.theme().foreground)
            .child(probe)
            .child(self.actions(cx))
            .child(
                div()
                    .id("automation-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .child(content),
            )
    }
}
