use super::view::{EnvironmentPage, Route};
use crate::plugins::settings::copy;
use arc_gpui::ui::{Breadcrumb, BreadcrumbItem};
use gpui_kit::{base::StyledExt as _, component::ActiveTheme, prelude::*, *};

pub(super) fn card(cx: &App) -> Div {
    div()
        .w_full()
        .rounded(px(12.))
        .border_1()
        .border_color(cx.theme().border)
        .bg(crate::theme::card(cx))
}
pub(super) fn heading(key: &str) -> Div {
    div()
        .text_size(px(14.))
        .font_medium()
        .child(copy::text(key))
}
impl EnvironmentPage {
    fn breadcrumb(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut labels = vec![
            copy::text("settings.env.back"),
            copy::text("settings.env.title"),
            self.selected
                .as_ref()
                .map(|p| p.name.clone())
                .unwrap_or_default()
                .into(),
        ];
        if self.route == Route::Edit {
            labels.push(copy::text("settings.env.edit"));
        }
        let page = cx.entity().downgrade();
        Breadcrumb::new("env-breadcrumb")
            .items(labels.into_iter().map(BreadcrumbItem::new))
            .on_navigate(move |index, _, cx| {
                let _ = page.update(cx, |page, cx| match index {
                    0 => page.navigate(Route::List, cx),
                    2 if page.route == Route::Edit => page.navigate(Route::Detail, cx),
                    _ => {}
                });
            })
    }
}
impl Render for EnvironmentPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let route = self.route;
        div()
            .id("env-page")
            .test_support()
            .size_full()
            .overflow_y_scroll()
            .bg(crate::theme::workspace(cx))
            .text_color(cx.theme().foreground)
            .p(px(32.))
            .child(
                div()
                    .id("env-content")
                    .test_support()
                    .w_full()
                    .max_w(px(700.))
                    .mx_auto()
                    .pb(px(80.))
                    .when(route != Route::List, |d| {
                        d.child(div().mb(px(24.)).child(self.breadcrumb(cx)))
                    })
                    .child(
                        div()
                            .mb(px(40.))
                            .child(
                                div()
                                    .text_size(px(24.))
                                    .font_semibold()
                                    .child(copy::text("settings.env.title")),
                            )
                            .when(route == Route::List, |d| d.child(self.description(cx))),
                    )
                    .when_some(self.error.clone(), |d, error| {
                        d.child(
                            div()
                                .id("env-error")
                                .test_support()
                                .mb(px(16.))
                                .text_size(px(13.))
                                .text_color(cx.theme().danger)
                                .child(error),
                        )
                    })
                    .child(match route {
                        Route::List => self.list(cx),
                        Route::Detail => self.detail(cx),
                        Route::Edit => self.editor(cx),
                    }),
            )
    }
}
