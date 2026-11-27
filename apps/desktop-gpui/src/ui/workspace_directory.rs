use gpui_kit::{
    assets::IconName,
    base::StyledExt as _,
    component::{
        button::{Button, ButtonVariants},
        ActiveTheme, Icon,
    },
    prelude::*,
    *,
};

#[cfg(test)]
mod tests;

/// The directory slot has no production sessions or project filesystem access yet.
pub fn surface(
    new_chat: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> impl IntoElement + ParentElement {
    layout(new_chat, projects(cx), cx)
}

fn layout(
    new_chat: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    projects: impl IntoElement,
    cx: &App,
) -> impl IntoElement + ParentElement {
    div()
        .id("chat-directory")
        .test_support()
        .relative()
        .size_full()
        .min_h_0()
        .overflow_hidden()
        .bg(cx.theme().sidebar)
        .flex()
        .flex_col()
        .px_3()
        .py_4()
        .gap_5()
        .child(
            div()
                .id("directory-header")
                .test_support()
                .flex_none()
                .flex()
                .flex_col()
                .gap_5()
                .child(div().pl_2().text_xl().font_semibold().child("DeepAgent"))
                .child(
                    Button::new("directory-new-chat")
                        .ghost()
                        .w_full()
                        .h(px(36.))
                        .px(px(10.))
                        .accessibility_label("新对话")
                        // Kit's label row centers its contents; a full-width child
                        // gives the directory action the original left alignment.
                        .child(
                            div()
                                .w_full()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(Icon::new(IconName::SquarePen).size_4())
                                .child(
                                    div()
                                        .id("directory-new-chat-text")
                                        .test_support()
                                        .child("新对话"),
                                ),
                        )
                        .on_click(new_chat),
                ),
        )
        .child(
            div()
                .id("directory-project-scroll")
                .test_support()
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(projects),
        )
}

fn projects(cx: &App) -> impl IntoElement {
    div()
        .w_full()
        .flex()
        .flex_col()
        .gap_5()
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("项目")
                .child(Icon::new(IconName::ChevronDown).size_4()),
        )
        .child(
            div()
                .rounded_lg()
                .px_3()
                .py_2()
                .bg(cx.theme().border.opacity(0.45))
                .flex()
                .items_center()
                .gap_3()
                .child(Icon::new(IconName::Folder).size_4())
                .child("当前项目"),
        )
        .child(
            div()
                .pl_10()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("尚未接入会话列表"),
        )
}
