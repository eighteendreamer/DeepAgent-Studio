use super::super::{controls as ui, copy};
use gpui_kit::{
    component::{
        button::{Button, ButtonVariants},
        ActiveTheme,
    },
    prelude::*,
    *,
};
pub struct WorktreePage;
impl Render for WorktreePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        ui::page("worktree-page", copy::text("settings.worktrees.title"), cx).child(
            ui::body()
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .items_center()
                        .child(copy::text("settings.worktrees.noWorktrees"))
                        .child(
                            Button::new("worktree-refresh")
                                .ghost()
                                .icon(gpui_kit::assets::IconName::RefreshCw)
                                .tooltip("刷新"),
                        ),
                )
                .child(
                    ui::card(cx)
                        .p_4()
                        .text_color(cx.theme().muted_foreground)
                        .child(copy::text("settings.worktrees.noWorktreesDesc")),
                ),
        )
    }
}
