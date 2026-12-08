//! Shared presentation only; setting values and business actions belong to each page.
use gpui_kit::{base::FocusableExt, component::ActiveTheme, prelude::*, *};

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
pub use crate::ui::form_layout::{card, row};

pub use crate::ui::confirmation_footer;
pub fn last_row(
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    control: impl IntoElement,
    cx: &App,
) -> Div {
    row(title, description, control, cx).border_b_0()
}

pub fn top_row(
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    control: impl IntoElement,
    cx: &App,
) -> Div {
    row(
        title,
        description,
        div().pt_1().flex_shrink_0().child(control),
        cx,
    )
    .items_start()
}

pub fn last_top_row(
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    control: impl IntoElement,
    cx: &App,
) -> Div {
    top_row(title, description, control, cx).border_b_0()
}

pub fn section_header(
    title: impl Into<SharedString>,
    description: Option<SharedString>,
    cx: &App,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .mb_3()
        .child(
            div()
                .text_size(px(15.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(cx.theme().foreground)
                .child(title.into()),
        )
        .when_some(description, |d, desc| {
            d.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(desc),
            )
        })
}

pub fn segmented<V: 'static>(
    group_id: &'static str,
    value: &str,
    options: &[(&'static str, SharedString)],
    disabled: bool,
    cx: &mut Context<V>,
    change: impl Fn(&mut V, &'static str, &mut Window, &mut Context<V>) + 'static,
) -> impl IntoElement {
    use gpui_kit::{
        base::Disableable,
        component::{
            button::{Button, ButtonVariants},
            Selectable,
        },
    };
    let change = std::rc::Rc::new(change);
    let mut bar = div()
        .id(group_id)
        .test_support()
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(px(2.))
        .p(px(2.))
        .rounded_lg()
        .bg(cx.theme().muted);
    for (index, (opt_key, opt_label)) in options.iter().enumerate() {
        let selected = *opt_key == value;
        let opt_key = *opt_key;
        let change = change.clone();
        bar = bar.child(
            Button::new((group_id, index))
                .focus_ring(false)
                .ghost()
                .h(px(26.))
                .px(px(14.))
                .text_size(px(12.))
                .rounded_md()
                .label(opt_label.clone())
                .selected(selected)
                .toggled(selected)
                .disabled(disabled)
                .when(selected, |b| b.bg(crate::theme::card(cx)).shadow_sm())
                .on_click(cx.listener(move |page, _, window, cx| {
                    change(page, opt_key, window, cx);
                })),
        );
    }
    bar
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
