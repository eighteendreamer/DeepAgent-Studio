use super::{layout, view::EnvironmentPage};
use crate::plugins::settings::copy;
use arc_controls::{Button, ButtonVariant};
use arc_gpui::ui::Textarea;
use gpui_kit::{
    component::{input::Input, ActiveTheme},
    prelude::*,
    *,
};

impl EnvironmentPage {
    pub(super) fn action_fields(&self, cx: &mut Context<Self>) -> Div {
        let mut body = div().child(
            div()
                .mb(px(8.))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .child(
                    div().child(layout::heading("settings.env.actions")).child(
                        div()
                            .mt(px(4.))
                            .text_size(px(12.))
                            .text_color(cx.theme().muted_foreground)
                            .child(copy::text("settings.env.actionsDesc")),
                    ),
                )
                .child(
                    Button::new("env-add-action")
                        .variant(ButtonVariant::Secondary)
                        .label(copy::text("settings.env.addAction"))
                        .disabled(self.busy)
                        .on_click(cx.listener(|p, _, w, cx| p.add_action(w, cx))),
                ),
        );
        if self.actions.is_empty() {
            return body.child(
                layout::card(cx)
                    .p(px(16.))
                    .text_size(px(13.))
                    .text_color(cx.theme().muted_foreground)
                    .child(copy::text("settings.env.addActionDesc")),
            );
        }
        for (index, action) in self.actions.iter().enumerate() {
            let id = action.id.clone();
            body = body.child(
                layout::card(cx)
                    .mt(px(12.))
                    .p(px(12.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .child(
                                div().flex_1().min_w_0().child(
                                    Input::new(&action.name)
                                        .id(format!("env-action-name-{index}"))
                                        .aria_label(format!("操作 {} 名称", index + 1))
                                        .focus_bordered(false)
                                        .disabled(self.busy),
                                ),
                            )
                            .child(
                                Button::new(("env-action-remove", index))
                                    .variant(ButtonVariant::Ghost)
                                    .label("移除")
                                    .disabled(self.busy)
                                    .on_click(cx.listener(move |p, _, _, cx| {
                                        if !p.busy {
                                            p.actions.retain(|a| a.id != id);
                                            cx.notify();
                                        }
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .id(("env-action-script", index))
                            .test_support()
                            .font_family("monospace")
                            .child(
                                Textarea::new(("env-action-command", index), "", &action.script)
                                    .min_height(96.)
                                    .disabled(self.busy),
                            ),
                    ),
            );
        }
        body
    }
}
