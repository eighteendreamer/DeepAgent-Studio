//! Resource page presentation follows the original RuntimeResourceSettings layout.
use super::view::{bytes, ResourcesPage};
use crate::backend::resources::Resource;
use gpui_kit::{
    assets::IconName,
    base::Disableable,
    component::{
        button::{Button, ButtonVariants},
        input::Input,
        ActiveTheme, Icon,
    },
    prelude::*,
    *,
};

impl ResourcesPage {
    pub(super) fn matches_filter(&self, r: &Resource) -> bool {
        match self.filter {
            1 => r.installed,
            2 => !r.installed && !self.transfers.contains_key(&r.id),
            3 => self.transfers.contains_key(&r.id),
            _ => true,
        }
    }
    pub(super) fn header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .id("resource-header")
            .test_support()
            .flex()
            .items_center()
            .justify_between()
            .flex_wrap()
            .gap_3()
            .child(
                div()
                    .text_xl()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("按需下载资源"),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .when(
                        self.roots
                            .as_ref()
                            .is_some_and(|r| !r.fallback_roots.is_empty()),
                        |d| {
                            d.child(
                                Button::new("resource-migrate")
                                    .outline()
                                    .border_color(cx.theme().border)
                                    .h(px(32.))
                                    .icon(IconName::Download)
                                    .label("迁移资源")
                                    .disabled(self.busy || !self.transfers.is_empty())
                                    .on_click(cx.listener(|p, _, w, cx| p.load(true, w, cx))),
                            )
                        },
                    )
                    .child(
                        Button::new("resource-refresh")
                            .outline()
                            .border_color(cx.theme().border)
                            .h(px(32.))
                            .icon(IconName::RefreshCw)
                            .label("刷新")
                            .disabled(self.busy)
                            .on_click(cx.listener(|p, _, w, cx| p.load(false, w, cx))),
                    ),
            )
    }
    pub(super) fn summary(&self, cx: &App) -> impl IntoElement {
        let installed = self.items.iter().filter(|r| r.installed).count();
        let size = self
            .items
            .iter()
            .filter(|r| r.installed)
            .map(|r| r.size_bytes)
            .sum();
        div()
            .id("resource-summary")
            .test_support()
            .w_full()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x_7()
            .gap_y_3()
            .px_4()
            .py(px(14.))
            .rounded_xl()
            .border_1()
            .border_color(cx.theme().border)
            .bg(crate::theme::card(cx))
            .child(metric(
                "已安装",
                installed.to_string(),
                format!(" / {}", self.items.len()),
                cx,
            ))
            .child(metric("已装资源大小", bytes(size), "", cx))
            .child(metric(
                "正在下载",
                self.transfers.len().to_string(),
                " 项",
                cx,
            ))
            .child(
                div()
                    .flex_1()
                    .min_w(px(180.))
                    .flex()
                    .flex_col()
                    .items_end()
                    .gap_1()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("存储位置")
                    .child(
                        div()
                            .max_w(px(288.))
                            .min_w_0()
                            .truncate()
                            .rounded_md()
                            .px_2()
                            .py_1()
                            .bg(cx.theme().muted)
                            .font_family(cx.theme().mono_font_family.clone())
                            .child(
                                self.roots
                                    .as_ref()
                                    .map(|r| r.active_root.clone())
                                    .unwrap_or_else(|| "正在读取…".into()),
                            ),
                    ),
            )
    }
    pub(super) fn toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut filters = div()
            .flex()
            .flex_wrap()
            .gap(px(2.))
            .p_1()
            .rounded_xl()
            .bg(cx.theme().muted);
        for (index, label) in ["全部", "已安装", "未安装", "下载中"]
            .into_iter()
            .enumerate()
        {
            let count = self
                .items
                .iter()
                .filter(|r| match index {
                    1 => r.installed,
                    2 => !r.installed && !self.transfers.contains_key(&r.id),
                    3 => self.transfers.contains_key(&r.id),
                    _ => true,
                })
                .count();
            filters = filters.child(
                Button::new(("resource-filter", index))
                    .ghost()
                    .h(px(28.))
                    .px(px(10.))
                    .label(format!("{label} {count}"))
                    .when(self.filter == index, |b| {
                        b.bg(cx.theme().foreground)
                            .text_color(crate::theme::viewport(cx))
                    })
                    .on_click(cx.listener(move |p, _, _, cx| {
                        p.filter = index;
                        cx.notify();
                    })),
            );
        }
        div()
            .id("resource-toolbar")
            .test_support()
            .flex()
            .items_center()
            .justify_between()
            .flex_wrap()
            .gap_3()
            .child(filters)
            .child(
                div().w(px(224.)).min_w(px(160.)).max_w_full().child(
                    Input::new(&self.query)
                        .id("resource-search")
                        .h(px(32.))
                        .focus_bordered(false)
                        .border_color(cx.theme().border)
                        .prefix(Icon::new(IconName::Search).size_4())
                        .aria_label("搜索资源"),
                ),
            )
    }
}

fn metric(label: &str, value: String, suffix: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(label.to_string())
        .child(
            div()
                .flex()
                .items_baseline()
                .child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(cx.theme().foreground)
                        .child(value),
                )
                .child(suffix.into()),
        )
}
