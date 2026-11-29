use super::{layout, view::EnvironmentPage};
use crate::plugins::settings::copy;
use arc_gpui::ui::{TabItem, Tabs, Textarea};
use gpui_kit::{
    component::{
        button::{Button, ButtonVariants},
        ActiveTheme,
    },
    prelude::*,
    *,
};

pub(super) const PLATFORMS: [&str; 4] = ["default", "macOS", "Linux", "Windows"];
impl EnvironmentPage {
    pub(super) fn script_editor(&self, kind: usize, cx: &mut Context<Self>) -> Div {
        let (title, desc) = if kind == 0 {
            ("settings.env.setupScript", "settings.env.setupScriptDesc")
        } else {
            (
                "settings.env.cleanupScript",
                "settings.env.cleanupScriptDesc",
            )
        };
        let tabs = Tabs::new(("env-tabs", kind))
            .value(PLATFORMS[self.platform[kind]])
            .max_width(px(372.))
            .on_value_change(cx.listener(move |p, value: &SharedString, _, cx| {
                if let Some(index) = PLATFORMS.iter().position(|v| *v == value.as_ref()) {
                    p.platform[kind] = index;
                    cx.notify();
                }
            }))
            .tabs(PLATFORMS.iter().enumerate().map(|(index, value)| {
                let label = if index == 0 {
                    copy::text("settings.env.default")
                } else {
                    (*value).into()
                };
                TabItem::new(*value, label).disabled(self.busy)
            }));
        div()
            .child(layout::heading(title))
            .child(
                div()
                    .mt(px(4.))
                    .mb(px(8.))
                    .text_size(px(12.))
                    .text_color(cx.theme().muted_foreground)
                    .child(copy::text(desc)),
            )
            .child(
                layout::card(cx)
                    .p(px(8.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(div().flex_1().min_w_0().child(tabs))
                            .child(
                                Button::new(("env-vars", kind))
                                    .ghost()
                                    .label(copy::text("settings.env.variables"))
                                    .tooltip("$CODEX_WORKTREE_PATH"),
                            ),
                    )
                    .child(
                        div()
                            .id(("env-script", kind))
                            .test_support()
                            .w_full()
                            .font_family("monospace")
                            .child(
                                Textarea::new(
                                    ("env-script-field", kind),
                                    "",
                                    &self.scripts[kind][self.platform[kind]],
                                )
                                .min_height(120.)
                                .disabled(self.busy),
                            ),
                    ),
            )
    }
}
