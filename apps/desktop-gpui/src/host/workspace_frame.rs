use gpui_kit::{
    assets::IconName,
    component::{
        button::{Button, ButtonVariants},
        resizable::{h_resizable, resizable_panel, ResizableState},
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
    h_resizable("chat-directory-split")
        .with_state(split)
        .child(
            resizable_panel()
                .visible(open)
                .size(px(280.))
                .fixed()
                .size_range(px(200.)..px(420.))
                .child(
                    crate::ui::workspace_directory::surface(new_chat, cx).child(
                        Button::new("directory-collapse")
                            .ghost()
                            .icon(IconName::PanelLeft)
                            .absolute()
                            .right_3()
                            .top_3()
                            .tooltip("收起左侧工作区")
                            .on_click(toggle),
                    ),
                ),
        )
        .child(
            resizable_panel()
                .size_range(px(280.)..Pixels::MAX)
                .child(content),
        )
}
