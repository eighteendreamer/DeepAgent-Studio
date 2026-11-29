use super::{presentation as ui, view::ExtensionsPage};
use arc_controls::{Button as ArcButton, ButtonSize, ButtonVariant};
use deepagent_app_core::PluginSummaryDto;
use gpui_kit::{
    assets::IconName,
    base::{Disableable as _, FocusableExt as _},
    component::{
        button::{Button, ButtonVariants},
        input::Input,
        switch::Switch,
        ActiveTheme, Icon, Sizable,
    },
    prelude::*,
    *,
};

impl ExtensionsPage {
    pub(super) fn list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = div()
            .w_full()
            .max_w(px(1120.))
            .mx_auto()
            .p(px(if self.width < 540. { 16. } else { 32. }))
            .child(self.header(cx))
            .child(self.toolbar(cx));
        if let Some(e) = &self.error {
            body = body.child(
                div()
                    .mb_5()
                    .text_size(px(13.))
                    .text_color(cx.theme().danger)
                    .child(e.clone()),
            );
        }
        let installed = self
            .items
            .iter()
            .filter(|p| p.installed || p.enabled)
            .cloned()
            .collect::<Vec<_>>();
        body = body.child(self.section("installed", "已启用 / 已安装", &installed, true, cx));
        let query = self.search.read(cx).value().trim().to_lowercase();
        let filtered = self
            .items
            .iter()
            .filter(|p| ui::matches(p, self.origin, &query))
            .cloned()
            .collect::<Vec<_>>();
        if self.loading && self.items.is_empty() {
            body = body.child(ui::empty("正在加载插件…", cx));
        } else if filtered.is_empty() {
            body = body.child(ui::empty("没有匹配的插件", cx));
        } else {
            for (category, label) in ui::CATEGORIES {
                let items = filtered
                    .iter()
                    .filter(|p| ui::group(p) == *category)
                    .cloned()
                    .collect::<Vec<_>>();
                if !items.is_empty() {
                    body = body.child(self.section(category, label, &items, false, cx));
                }
            }
        }
        div()
            .id("plugins-list-scroll")
            .test_support()
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(body)
    }
    fn header(&self, cx: &mut Context<Self>) -> Div {
        div()
            .mb_6()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_3()
            .child(
                div()
                    .child(
                        div()
                            .text_size(px(24.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("插件"),
                    )
                    .child(
                        div()
                            .mt_1()
                            .text_size(px(13.))
                            .text_color(cx.theme().muted_foreground)
                            .child("管理本地、工作区、内置和市场来源的插件能力。"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        ArcButton::new("plugins-refresh")
                            .variant(ButtonVariant::Secondary)
                            .size(ButtonSize::Md)
                            .icon(IconName::RefreshCw)
                            .label("刷新")
                            .disabled(self.loading)
                            .on_click(cx.listener(|p, _, w, cx| p.load(w, cx))),
                    )
                    .child(
                        ArcButton::new("plugins-directory-install")
                            .variant(ButtonVariant::Secondary)
                            .icon(IconName::Folder)
                            .label("目录安装")
                            .on_click(
                                cx.listener(|_, _, w, cx| super::install::pick(false, w, cx)),
                            ),
                    )
                    .child(
                        ArcButton::new("plugins-zip-install")
                            .variant(ButtonVariant::Secondary)
                            .icon(IconName::FileArchive)
                            .label("Zip 安装")
                            .on_click(cx.listener(|_, _, w, cx| super::install::pick(true, w, cx))),
                    )
                    .child(
                        ArcButton::new("plugins-create")
                            .variant(ButtonVariant::Secondary)
                            .icon(IconName::Plus)
                            .label("创建")
                            .on_click(cx.listener(|_, _, w, cx| {
                                super::create::open(cx.entity().downgrade(), w, cx)
                            })),
                    ),
            )
    }
    fn toolbar(&self, cx: &mut Context<Self>) -> Div {
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .mb_6()
            .child(
                div()
                    .id("plugins-search")
                    .test_support()
                    .flex_1()
                    .min_w(px(if self.width < 400. { 180. } else { 260. }))
                    .child(
                        Input::new(&self.search)
                            .accessibility_id("plugins-search")
                            .aria_label("搜索插件")
                            .prefix(Icon::new(IconName::Search).small())
                            .h(px(32.))
                            .text_size(px(12.))
                            .focus_bordered(false)
                            .bg(cx.theme().muted)
                            .border_0()
                            .rounded_lg(),
                    ),
            )
            .child(
                div().flex().gap_2().children(
                    [
                        ("all", "全部"),
                        ("builtin", "DeepAgent 提供"),
                        ("workspace", "工作区"),
                        ("personal", "个人"),
                    ]
                    .into_iter()
                    .map(|(origin, label)| {
                        ArcButton::new(SharedString::from(format!("plugins-origin-{origin}")))
                            .variant(if self.origin == origin {
                                ButtonVariant::Secondary
                            } else {
                                ButtonVariant::Ghost
                            })
                            .size(ButtonSize::Sm)
                            .label(label)
                            .on_click(cx.listener(move |p, _, _, cx| {
                                p.origin = origin;
                                cx.notify();
                            }))
                    }),
                ),
            )
    }
    fn section(
        &self,
        id: &str,
        label: &str,
        items: &[PluginSummaryDto],
        count: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut heading = div()
            .flex()
            .items_center()
            .justify_between()
            .border_b_1()
            .border_color(cx.theme().border)
            .pb_2()
            .mb_3()
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(label.to_owned()),
            );
        if count {
            heading = heading.child(
                div()
                    .text_size(px(12.))
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("{} 个", items.len())),
            );
        }
        let mut section = div().mb_8().child(heading);
        if items.is_empty() {
            return section.child(ui::empty("暂无已启用或已安装插件", cx));
        }
        let columns = if self.width < 768. { 1 } else { 2 };
        for row in items.chunks(columns) {
            let mut cells = div().flex().gap_3().mb_3();
            for plugin in row {
                cells = cells.child(self.card(id, plugin, cx));
            }
            if columns == 2 && row.len() == 1 {
                cells = cells.child(div().flex_1().min_w_0());
            }
            section = section.child(cells);
        }
        section
    }
    fn card(
        &self,
        section: &str,
        p: &PluginSummaryDto,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let open = p.id.clone();
        let toggle = p.clone();
        let content = div()
            .w_full()
            .min_w_0()
            .flex()
            .items_center()
            .gap_3()
            .child(ui::icon(
                &p.name,
                p.icon_path.as_deref().or(p.logo_path.as_deref()),
                p.brand_color.as_deref(),
                32.,
            ))
            .child(
                div()
                    .min_w_0()
                    .flex_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(14.))
                                    .line_height(px(20.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(p.display_name.clone()),
                            )
                            .child(ui::status(p.enabled, p.available, cx)),
                    )
                    .child(
                        div()
                            .mt_1()
                            .truncate()
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .text_color(cx.theme().muted_foreground)
                            .child(p.description.clone()),
                    )
                    .child(
                        div()
                            .mt_2()
                            .flex()
                            .flex_wrap()
                            .gap_1()
                            .child(ui::badge(
                                ui::origin(&p.origin).to_owned(),
                                ui::Tone::Neutral,
                                cx,
                            ))
                            .children(
                                p.capabilities
                                    .iter()
                                    .take(3)
                                    .map(|c| ui::badge(c.clone(), ui::Tone::Neutral, cx)),
                            ),
                    ),
            );
        div()
            .id(SharedString::from(format!(
                "plugin-card-{section}-{}",
                p.id
            )))
            .test_support()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap_3()
            .p_3()
            .border_1()
            .border_color(cx.theme().border)
            .rounded_lg()
            .child(
                Button::new(SharedString::from(format!(
                    "plugin-open-{section}-{}",
                    p.id
                )))
                .ghost()
                .focus_ring(false)
                .accessibility_label(p.display_name.clone())
                .flex_1()
                .min_w_0()
                .h_auto()
                .p_0()
                .child(content)
                .on_click(cx.listener(move |page, _, w, cx| page.select(open.clone(), w, cx))),
            )
            .child(
                Switch::new(SharedString::from(format!(
                    "plugin-toggle-{section}-{}",
                    p.id
                )))
                .checked(p.enabled)
                .focus_ring(false)
                .with_size(gpui_kit::component::Size::Medium)
                .color(rgb(0x22c55e))
                .disabled(self.busy.contains(&p.id) || !p.available)
                .accessibility_label(format!(
                    "{} {}",
                    if p.enabled { "禁用" } else { "启用" },
                    p.display_name
                ))
                .on_change(cx.listener(move |page, enabled, w, cx| {
                    page.toggle(toggle.clone(), *enabled, w, cx)
                })),
            )
    }
}
