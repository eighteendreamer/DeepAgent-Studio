use std::rc::Rc;

use gpui_kit::{
    assets::IconName,
    component::{
        button::{Button, ButtonVariants},
        resizable::{h_resizable, resizable_panel, ResizableState},
        ActiveTheme, Selectable,
    },
    prelude::*,
    *,
};

use crate::plugins::{registry, PagePlugin};

pub type SelectCategory = Rc<dyn Fn(&'static str, &mut Window, &mut App)>;

/// A navigation/content slot, never an implementation of category business.
#[derive(IntoElement)]
pub struct SettingsFrame {
    pub active: &'static PagePlugin,
    pub content: AnyView,
    pub sidebar_open: bool,
    pub split: Entity<ResizableState>,
    pub on_select: SelectCategory,
}

impl RenderOnce for SettingsFrame {
    fn render(self, _: &mut Window, cx: &mut App) -> impl IntoElement {
        let on_back = self.on_select.clone();
        div()
            .id("settings-frame")
            .test_support()
            .aria_label(self.active.label)
            .size_full()
            .flex()
            .child(
                h_resizable("settings-directory-split")
                    .with_state(&self.split)
                    .child(
                        resizable_panel()
                            .visible(self.sidebar_open)
                            .size(px(220.))
                            .fixed()
                            .size_range(px(200.)..px(420.))
                            .child(
                                div()
                                    .id("settings-sidebar")
                                    .test_support()
                                    .size_full()
                                    .bg(cx.theme().sidebar)
                                    .flex()
                                    .flex_col()
                                    .px_3()
                                    .py_4()
                                    .gap_4()
                                    .child(
                                        Button::new("settings-back")
                                            .ghost()
                                            .icon(IconName::ArrowLeft)
                                            .label("返回")
                                            .self_start()
                                            .on_click(move |_, window, cx| {
                                                on_back("chat", window, cx)
                                            }),
                                    )
                                    .child(
                                        div()
                                            .id("settings-categories")
                                            .test_support()
                                            .flex_1()
                                            .min_h_0()
                                            .overflow_y_scroll()
                                            .flex()
                                            .flex_col()
                                            .gap_1()
                                            .children(registry::settings_pages().map(|category| {
                                                let on_select = self.on_select.clone();
                                                Button::new(category.id)
                                                    .ghost()
                                                    .w_full()
                                                    .h(px(32.))
                                                    .selected(category.id == self.active.id)
                                                    .child(
                                                        div()
                                                            .w_full()
                                                            .flex()
                                                            .items_center()
                                                            .gap_2()
                                                            .child(
                                                                gpui_kit::component::Icon::new(
                                                                    category.settings_icon.expect(
                                                                        "settings page icon",
                                                                    ),
                                                                )
                                                                .size_4(),
                                                            )
                                                            .child(category.label),
                                                    )
                                                    .accessibility_label(category.label)
                                                    .on_click(move |_, window, cx| {
                                                        on_select(category.id, window, cx)
                                                    })
                                            })),
                                    ),
                            ),
                    )
                    .child(
                        resizable_panel().size_range(px(200.)..Pixels::MAX).child(
                            div()
                                .id("settings-content")
                                .test_support()
                                .size_full()
                                .min_w_0()
                                .child(self.content),
                        ),
                    ),
            )
    }
}
