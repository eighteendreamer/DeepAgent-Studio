pub mod actions;

use gpui_kit::{
    component::{button::Button, ActiveTheme, Selectable},
    prelude::*,
    *,
};

use crate::plugins::PAGES;

/// Owns the plugin slot and window chrome only; page business stays in plugins.
pub struct DesktopHost {
    page: AnyView,
    active_id: &'static str,
}

impl DesktopHost {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            page: (PAGES[0].mount)(window, cx),
            active_id: PAGES[0].id,
        }
    }

    fn select(&mut self, id: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        // Re-selecting a retained page must not reset its state or subscriptions.
        if self.active_id == id {
            return;
        }
        if let Some(page) = PAGES.iter().find(|page| page.id == id) {
            self.page = (page.mount)(window, cx);
            self.active_id = id;
            cx.notify();
        }
    }
}

impl Render for DesktopHost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(
                div()
                    .w(px(220.))
                    .h_full()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .border_r_1()
                    .border_color(cx.theme().border)
                    .bg(cx.theme().sidebar)
                    .child(div().text_sm().child("设置 · GPUI 预览"))
                    .children(PAGES.iter().map(|page| {
                        let id = page.id;
                        Button::new(id)
                            .label(page.label)
                            .selected(self.active_id == id)
                            .w_full()
                            .on_click(cx.listener(move |host, _, window, cx| {
                                host.select(id, window, cx);
                            }))
                    }))
                    .child(div().text_xs().child("预览入口，原桌面端继续保留")),
            )
            .child(div().flex_1().min_w_0().h_full().child(self.page.clone()))
    }
}
