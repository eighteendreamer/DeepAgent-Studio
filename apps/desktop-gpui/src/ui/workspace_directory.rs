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

/// The directory slot has no production sessions or project filesystem access yet.
pub fn surface(
    new_chat: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> impl IntoElement + ParentElement {
    div()
        .id("chat-directory")
        .test_support()
        .relative()
        .size_full()
        .bg(cx.theme().sidebar)
        .flex()
        .flex_col()
        .px_3()
        .py_4()
        .gap_5()
        .child(div().pl_2().text_xl().font_semibold().child("DeepAgent"))
        .child(
            Button::new("directory-new-chat")
                .ghost()
                .icon(IconName::SquarePen)
                .label("新对话")
                .on_click(new_chat),
        )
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
        .child(div().flex_1())
}
