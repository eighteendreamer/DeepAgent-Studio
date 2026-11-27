use gpui_kit::{
    assets::IconName,
    component::{
        button::{Button, ButtonVariants},
        menu::{DropdownMenu, PopupMenuItem},
        Icon, Selectable,
    },
    prelude::*,
    *,
};

pub fn trigger(
    active: bool,
    open_settings: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let open_settings = std::rc::Rc::new(open_settings);
    Button::new("nav-settings")
        .ghost()
        .icon(IconName::Settings)
        .size(px(40.))
        .selected(active)
        .tooltip("设置")
        .dropdown_menu_with_anchor(Anchor::BottomLeft, move |menu, _, _| {
            let open_settings = open_settings.clone();
            menu.min_w(px(224.))
                .max_w(px(280.))
                .item(
                    PopupMenuItem::new("API 密钥登录状态未接入")
                        .icon(Icon::new(IconName::CircleUser))
                        .disabled(true),
                )
                .separator()
                .item(
                    PopupMenuItem::new("设置")
                        .icon(Icon::new(IconName::Settings))
                        .on_click(move |event, window, cx| open_settings(event, window, cx)),
                )
                .item(
                    PopupMenuItem::new("关闭桌宠")
                        .icon(Icon::new(IconName::PawPrint))
                        .disabled(true),
                )
                .item(
                    PopupMenuItem::new("退出登录")
                        .icon(Icon::new(IconName::LogOut))
                        .disabled(true),
                )
        })
}
