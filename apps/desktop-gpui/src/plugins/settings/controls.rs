//! Shared presentation only; setting values and business actions belong to each page.
use gpui_kit::{component::ActiveTheme, prelude::*, *};

pub fn page(
    id: &'static str,
    title: impl Into<SharedString>,
    cx: &App,
) -> impl IntoElement + ParentElement {
    div()
        .id(id)
        .test_support()
        .size_full()
        .overflow_y_scroll()
        .bg(crate::theme::workspace(cx))
        .p_8()
        .flex()
        .flex_col()
        .child(
            div()
                .w_full()
                .max_w(px(760.))
                .mx_auto()
                .pb_6()
                .bg(crate::theme::surface(cx))
                .text_2xl()
                .font_weight(FontWeight::SEMIBOLD)
                .child(title.into()),
        )
}

pub fn body() -> Div {
    div()
        .w_full()
        .max_w(px(760.))
        .mx_auto()
        .flex()
        .flex_col()
        .gap_5()
        .pb_12()
}
pub fn card(cx: &App) -> Div {
    div()
        .w_full()
        .bg(crate::theme::card(cx))
        .rounded_xl()
        .border_1()
        .border_color(cx.theme().border)
        .flex()
        .flex_col()
        .overflow_hidden()
}

/// Plain Dialog has no implicit buttons in Kit 0.11; use its typed actions.
pub fn confirmation_footer() -> Div {
    use gpui_kit::component::{
        button::{Button, ButtonVariants},
        dialog::{Cancel, Confirm},
    };
    div()
        .flex()
        .justify_end()
        .gap_2()
        .child(
            Button::new("confirmation-cancel")
                .outline()
                .label("取消")
                .on_click(|_, w, cx| w.dispatch_action(Box::new(Cancel), cx)),
        )
        .child(
            Button::new("confirmation-confirm")
                .primary()
                .label("确认")
                .on_click(|_, w, cx| w.dispatch_action(Box::new(Confirm { secondary: false }), cx)),
        )
}
pub fn row(
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    control: impl IntoElement,
    cx: &App,
) -> Div {
    div()
        .p_4()
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .border_b_1()
        .border_color(cx.theme().border)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::MEDIUM)
                        .child(title.into()),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(description.into()),
                ),
        )
        .child(control)
}

pub fn dropdown<V: 'static>(
    id: &'static str,
    value: String,
    options: Vec<(String, String)>,
    disabled: bool,
    cx: &mut Context<V>,
    change: impl Fn(&mut V, String, &mut Window, &mut Context<V>) + 'static,
) -> impl IntoElement {
    use gpui_kit::{
        base::Disableable,
        component::{
            button::Button,
            menu::{DropdownMenu, PopupMenuItem},
        },
    };
    let page = cx.entity().downgrade();
    let change = std::rc::Rc::new(change);
    let label = options
        .iter()
        .find(|(key, _)| key == &value)
        .map(|(_, label)| label.clone())
        .unwrap_or_else(|| value.clone());
    Button::new(id)
        .outline()
        .label(label)
        .disabled(disabled)
        .dropdown_menu(move |mut menu, _, _| {
            for (key, label) in &options {
                let page = page.clone();
                let change = change.clone();
                let key = key.clone();
                menu = menu.item(
                    PopupMenuItem::new(label.clone())
                        .checked(key == value)
                        .on_click(move |_, window, cx| {
                            let _ =
                                page.update(cx, |page, cx| change(page, key.clone(), window, cx));
                        }),
                );
            }
            menu
        })
}
