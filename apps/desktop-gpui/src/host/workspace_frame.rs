use gpui_kit::{
    assets::IconName,
    component::{
        button::{Button, ButtonVariants},
        resizable::ResizableState,
    },
    prelude::*,
    *,
};

pub fn render(
    content: AnyElement,
    open: bool,
    split: &Entity<ResizableState>,
    toggle: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    new_chat: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> impl IntoElement {
    crate::ui::sidebar_layout::SidebarLayout {
        id: "chat-directory-split",
        state: split.clone(),
        open,
        initial_width: px(280.),
        width_range: px(200.)..px(420.),
        min_content_width: px(280.),
        sidebar: crate::ui::workspace_directory::surface(new_chat, cx)
            .child(
                Button::new("directory-collapse")
                    .ghost()
                    .icon(IconName::PanelLeft)
                    .absolute()
                    .right_3()
                    .top_3()
                    .tooltip("收起左侧工作区")
                    .on_click(toggle),
            )
            .into_any_element(),
        content,
    }
}
