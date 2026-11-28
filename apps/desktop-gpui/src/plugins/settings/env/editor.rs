use super::{detail, view::EnvironmentPage};
use crate::plugins::settings::{controls as ui, copy};
use gpui_kit::{
    base::Disableable,
    component::{
        button::{Button, ButtonVariants},
        input::{Input, Textarea},
        Selectable,
    },
    prelude::*,
    *,
};
impl EnvironmentPage {
    pub(super) fn editor(&self, cx: &mut Context<Self>) -> Div {
        let mut body = div()
            .flex()
            .flex_col()
            .gap_5()
            .child(copy::text("settings.env.localEnv"))
            .child(detail::project(cx))
            .child(copy::text("settings.env.name"))
            .child(div().max_w(px(300.)).child(Input::new(&self.name)));
        for (kind, title, desc) in [
            (
                0,
                "settings.env.setupScript",
                "settings.env.setupScriptDesc",
            ),
            (
                1,
                "settings.env.cleanupScript",
                "settings.env.cleanupScriptDesc",
            ),
        ] {
            let mut tabs = div().flex().items_center().gap_1();
            for (index, label) in ["默认", "macOS", "Linux", "Windows"]
                .into_iter()
                .enumerate()
            {
                tabs = tabs.child(
                    Button::new(format!("env-platform-{kind}-{index}"))
                        .ghost()
                        .label(label)
                        .selected(self.platform[kind] == index)
                        .on_click(cx.listener(move |p, _, _, cx| {
                            p.platform[kind] = index;
                            cx.notify();
                        })),
                );
            }
            tabs = tabs.child(
                Button::new(("env-vars", kind))
                    .ghost()
                    .label("变量")
                    .tooltip("$CODEX_WORKTREE_PATH"),
            );
            body = body.child(copy::text(title)).child(copy::text(desc)).child(
                ui::card(cx).child(tabs).child(
                    div()
                        .id(("env-script", kind))
                        .test_support()
                        .child(Textarea::new(&self.scripts[kind][self.platform[kind]]).h(px(140.))),
                ),
            );
        }
        body.child(ui::row(
            copy::text("settings.env.actions"),
            copy::text("settings.env.actionsDesc"),
            Button::new("env-add-action")
                .ghost()
                .label(copy::text("settings.env.addAction"))
                .disabled(true)
                .tooltip("原版未绑定操作"),
            cx,
        ))
        .child(ui::card(cx).child(div().p_4().child(copy::text("settings.env.addActionDesc"))))
        .child(
            div().flex().justify_end().child(
                Button::new("env-save")
                    .primary()
                    .label(copy::text("settings.env.save"))
                    .disabled(true)
                    .tooltip("原版环境页尚无保存或执行接口"),
            ),
        )
    }
}
