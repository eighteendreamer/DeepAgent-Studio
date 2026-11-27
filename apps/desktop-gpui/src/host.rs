pub mod actions;

use std::collections::HashMap;

use gpui_kit::{
    assets::IconName,
    base::Disableable as _,
    component::{
        button::{Button, ButtonVariants},
        ActiveTheme, Selectable, TitleBar,
    },
    prelude::*,
    *,
};

use crate::plugins::PAGES;

/// Owns the plugin slot and window chrome only; page business stays in plugins.
pub struct DesktopHost {
    pages: HashMap<&'static str, AnyView>,
    active_id: &'static str,
}

impl DesktopHost {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            pages: HashMap::from([(PAGES[0].id, (PAGES[0].mount)(window, cx))]),
            active_id: PAGES[0].id,
        }
    }

    fn select(&mut self, id: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        // Re-selecting a retained page must not reset its state or subscriptions.
        if self.active_id == id {
            return;
        }
        if let Some(page) = PAGES.iter().find(|page| page.id == id) {
            self.pages
                .entry(id)
                .or_insert_with(|| (page.mount)(window, cx));
            self.active_id = id;
            cx.notify();
        }
    }

    fn navigation(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("navigation-rail")
            .test_support()
            .w(px(64.))
            .h_full()
            .flex_none()
            .bg(cx.theme().sidebar)
            .flex()
            .flex_col()
            .items_center()
            .py_3()
            .gap_3()
            .child(
                Button::new("nav-chat")
                    .ghost()
                    .icon(IconName::House)
                    .size(px(40.))
                    .selected(self.active_id == "chat")
                    .tooltip(PAGES[0].label)
                    .on_click(cx.listener(|host, _, window, cx| host.select("chat", window, cx))),
            )
            .children(
                [
                    ("nav-new", IconName::SquarePen, "新对话"),
                    ("nav-search", IconName::Search, "搜索"),
                    ("nav-layers", IconName::Layers, "技能与插件"),
                    ("nav-book", IconName::BookOpen, "知识库"),
                    ("nav-more", IconName::Ellipsis, "更多"),
                ]
                .into_iter()
                .map(|(id, icon, label)| {
                    Button::new(id)
                        .ghost()
                        .icon(icon)
                        .size(px(40.))
                        .disabled(true)
                        .tooltip(format!("{label}（待迁移）"))
                }),
            )
            .child(div().flex_1())
            .child(
                Button::new("nav-settings.about")
                    .ghost()
                    .icon(IconName::Settings)
                    .size(px(40.))
                    .selected(self.active_id == "settings.about")
                    .tooltip(PAGES[1].label)
                    .on_click(
                        cx.listener(|host, _, window, cx| {
                            host.select("settings.about", window, cx)
                        }),
                    ),
            )
    }
}

impl Render for DesktopHost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = self.pages[&self.active_id].clone();
        let toggle = PAGES
            .iter()
            .find(|plugin| plugin.id == self.active_id)
            .and_then(|plugin| plugin.toggle_directory);
        let control_page = page.clone();
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(
                TitleBar::new()
                    .bg(cx.theme().sidebar)
                    .border_b_0()
                    .h(px(40.))
                    .child(
                        div()
                            // Keep native caption hit testing off interactive controls.
                            .occlude()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                Button::new("toggle-directory")
                                    .ghost()
                                    .icon(IconName::PanelLeft)
                                    .tooltip("展开 / 收起左侧工作区")
                                    .disabled(toggle.is_none())
                                    .on_click(move |_, window, cx| {
                                        if let Some(toggle) = toggle {
                                            toggle(&control_page, window, cx);
                                        }
                                    }),
                            )
                            .child(
                                Button::new("navigate-back")
                                    .ghost()
                                    .icon(IconName::ArrowLeft)
                                    .disabled(true)
                                    .tooltip("后退（待迁移）"),
                            )
                            .child(
                                Button::new("navigate-forward")
                                    .ghost()
                                    .icon(IconName::ArrowRight)
                                    .disabled(true)
                                    .tooltip("前进（待迁移）"),
                            ),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(self.navigation(cx))
                    .child(div().flex_1().min_w_0().h_full().child(page)),
            )
    }
}
