use super::{detail, layout, view::EnvironmentPage};
use crate::plugins::settings::copy;
use arc_controls::{Button, ButtonVariant};
use gpui_kit::{component::input::Input, prelude::*, *};
impl EnvironmentPage {
    pub(super) fn editor(&self, cx: &mut Context<Self>) -> Div {
        let Some(project) = &self.selected else {
            return div();
        };
        div()
            .flex()
            .flex_col()
            .gap(px(32.))
            .child(
                div()
                    .child(layout::heading("settings.env.localEnv"))
                    .child(div().mt(px(8.)).child(detail::project(project, cx))),
            )
            .child(
                div().child(layout::heading("settings.env.name")).child(
                    div().mt(px(8.)).w_full().max_w(px(300.)).child(
                        Input::new(&self.name)
                            .id("env-name")
                            .aria_label(copy::text("settings.env.name"))
                            .focus_bordered(false)
                            .disabled(self.busy),
                    ),
                ),
            )
            .child(self.script_editor(0, cx))
            .child(self.script_editor(1, cx))
            .child(self.action_fields(cx))
            .child(
                div().pt(px(16.)).flex().justify_end().child(
                    Button::new("env-save")
                        .variant(ButtonVariant::Primary)
                        .foreground(rgb(0xffffff).into())
                        .label(copy::text("settings.env.save"))
                        .disabled(
                            self.busy
                                || self.name.read(cx).value().trim().is_empty()
                                || !self.changed(cx),
                        )
                        .on_click(cx.listener(|p, _, w, cx| p.save(w, cx))),
                ),
            )
    }
}
