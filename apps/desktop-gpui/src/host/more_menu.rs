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
use std::rc::Rc;

pub const ENTRIES: &[(&str, IconName)] = &[
    ("plugins", IconName::Puzzle),
    ("automation", IconName::Clock),
    ("canvas", IconName::Shapes),
    ("remote", IconName::Server),
];

pub fn trigger(
    active: &'static str,
    select: impl Fn(&'static str, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let select = Rc::new(select);
    Button::new("nav-more")
        .ghost()
        .icon(IconName::Ellipsis)
        .size(px(40.))
        .selected(ENTRIES.iter().any(|(id, _)| *id == active))
        .tooltip("更多")
        .dropdown_menu_with_anchor(Anchor::LeftCenter, move |mut menu, _, _| {
            menu = menu.min_w(px(168.));
            for &(id, icon) in ENTRIES {
                let select = select.clone();
                let page = crate::plugins::registry::find(id).expect("overflow route registered");
                menu = menu.item(
                    PopupMenuItem::new(page.label)
                        .icon(Icon::new(icon))
                        .on_click(move |_, window, cx| select(page.id, window, cx)),
                );
            }
            menu
        })
}
