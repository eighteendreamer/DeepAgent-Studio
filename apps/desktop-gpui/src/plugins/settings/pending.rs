use gpui_kit::{base::StyledExt as _, component::ActiveTheme, prelude::*, *};

/// Shared empty-state component only, containing no category-specific behavior.
struct PendingSettings {
    route: &'static str,
    title: &'static str,
}

pub fn mount(route: &'static str, title: &'static str, cx: &mut App) -> AnyView {
    cx.new(|_| PendingSettings { route, title }).into()
}

impl Render for PendingSettings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("settings-pending")
            .test_support()
            .aria_label(self.title)
            .size_full()
            .p_10()
            .child(
                div()
                    .id(SharedString::from(format!("settings-page-{}", self.route)))
                    .test_support()
                    .child(div().text_2xl().font_semibold().child(self.title))
                    .child(
                        div()
                            .mt_4()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child("此分类正在逐步迁移，当前功能请使用原桌面端。"),
                    ),
            )
    }
}
