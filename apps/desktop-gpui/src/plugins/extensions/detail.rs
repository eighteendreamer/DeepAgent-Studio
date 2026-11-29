use super::{presentation as ui, view::ExtensionsPage};
use crate::backend::{self, plugins};
use arc_controls::{Button, ButtonVariant};
use deepagent_app_core::{plugin_runtime::PluginOutputStyleEntry, PluginDto};
use gpui_kit::{assets::IconName, component::ActiveTheme, prelude::*, *};
use std::collections::HashSet;

pub(super) struct Detail {
    pub(super) id: String,
    pub(super) page: WeakEntity<ExtensionsPage>,
    pub(super) plugin: Option<PluginDto>,
    pub(super) styles: Vec<PluginOutputStyleEntry>,
    pub(super) expanded: HashSet<usize>,
    pub(super) error: Option<String>,
    pub(super) loading: bool,
    scroll: ScrollHandle,
}
impl Detail {
    pub(super) fn new(
        id: String,
        page: WeakEntity<ExtensionsPage>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        if let Some(owner) = page.upgrade() {
            cx.observe(&owner, |_, _, cx| cx.notify()).detach();
        }
        let mut d = Self {
            id,
            page,
            plugin: None,
            styles: Vec::new(),
            expanded: HashSet::new(),
            error: None,
            loading: false,
            scroll: ScrollHandle::new(),
        };
        d.load(w, cx);
        d
    }
    pub(super) fn load(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.loading = true;
        let id = self.id.clone();
        backend::run(
            w,
            cx,
            move |s| plugins::detail(s, &id),
            |d, r, _, _| {
                d.loading = false;
                match r {
                    Ok((plugin, styles)) => {
                        d.plugin = Some(plugin);
                        d.styles = styles;
                        d.error = None;
                    }
                    Err(e) => {
                        d.plugin = None;
                        d.styles.clear();
                        d.error = Some(e);
                    }
                }
            },
        );
    }
    fn header(&self, p: &PluginDto, cx: &mut Context<Self>) -> Div {
        let mut badges = div().mt_2().flex().flex_wrap().gap_1();
        for (label, tone) in [
            ui::state(p.state),
            ui::health(p.health_status),
            ui::execution(p.execution_kind),
            ui::license(p.license_status),
        ] {
            badges = badges.child(ui::badge(label, tone, cx));
        }
        if p.runtime_required {
            badges = badges.child(ui::badge(
                if p.runtime_available {
                    "运行时可用"
                } else {
                    "运行时缺失"
                },
                if p.runtime_available {
                    ui::Tone::Ok
                } else {
                    ui::Tone::Warn
                },
                cx,
            ));
        }
        if p.has_runtime_payload {
            badges = badges.child(ui::badge("内置载荷", ui::Tone::Info, cx));
        }
        let busy = self
            .page
            .upgrade()
            .is_some_and(|page| page.read(cx).busy.contains(&p.id));
        let toggle = p.clone();
        let remove = p.clone();
        let owner = self.page.clone();
        let remove_owner = self.page.clone();
        div()
            .mb_8()
            .flex()
            .flex_wrap()
            .justify_between()
            .items_start()
            .gap_5()
            .child(
                div()
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap_4()
                    .child(ui::icon(
                        &p.name,
                        p.icon_path.as_deref().or(p.logo_path.as_deref()),
                        p.brand_color.as_deref(),
                        48.,
                    ))
                    .child(
                        div()
                            .min_w_0()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .mb_2()
                                    .child(
                                        div()
                                            .text_size(px(30.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(p.display_name.clone()),
                                    )
                                    .child(ui::status(p.enabled, p.available, cx)),
                            )
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .text_color(cx.theme().muted_foreground)
                                    .child(p.description.clone()),
                            )
                            .child(badges),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new("plugin-detail-toggle")
                            .variant(ButtonVariant::Secondary)
                            .icon(if p.enabled {
                                IconName::Pause
                            } else {
                                IconName::Play
                            })
                            .label(if p.enabled { "禁用" } else { "启用" })
                            .disabled(busy || !p.available)
                            .on_click(move |_, w, cx| {
                                let _ = owner.update(cx, |page, cx| {
                                    page.toggle(toggle.clone(), !toggle.enabled, w, cx)
                                });
                            }),
                    )
                    .child(
                        Button::new("plugin-detail-remove")
                            .variant(ButtonVariant::Secondary)
                            .foreground(cx.theme().danger)
                            .icon(
                                if matches!(p.origin.as_str(), "builtin" | "workspace" | "session")
                                {
                                    IconName::Pause
                                } else {
                                    IconName::Trash
                                },
                            )
                            .label(
                                if matches!(p.origin.as_str(), "builtin" | "workspace" | "session")
                                {
                                    "禁用"
                                } else {
                                    "卸载"
                                },
                            )
                            .disabled(busy)
                            .on_click(move |_, w, cx| {
                                let _ = remove_owner
                                    .update(cx, |page, cx| page.remove(remove.clone(), w, cx));
                            }),
                    ),
            )
    }
}
impl Render for Detail {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let owner = self.page.clone();
        let mut body = div().max_w(px(940.)).w_full().mx_auto().p_8().child(
            div().mb_8().flex().items_start().child(
                Button::new("plugin-detail-back")
                    .variant(ButtonVariant::Ghost)
                    .icon(IconName::ArrowLeft)
                    .label("插件列表")
                    .on_click(move |_, _, cx| {
                        let _ = owner.update(cx, |p, cx| p.back(cx));
                    }),
            ),
        );
        if let Some(error) = &self.error {
            body = body
                .child(
                    div()
                        .mb_5()
                        .text_size(px(13.))
                        .text_color(cx.theme().danger)
                        .child(error.clone()),
                )
                .child(
                    Button::new("plugin-detail-retry")
                        .variant(ButtonVariant::Secondary)
                        .label("重试")
                        .disabled(self.loading)
                        .on_click(cx.listener(|d, _, w, cx| d.load(w, cx))),
                );
        }
        if let Some(p) = self.plugin.clone() {
            body = body
                .child(self.header(&p, cx))
                .child(
                    div()
                        .mb_8()
                        .max_w(px(760.))
                        .text_size(px(14.))
                        .line_height(px(28.))
                        .text_color(cx.theme().muted_foreground)
                        .child(
                            p.long_description
                                .clone()
                                .unwrap_or_else(|| p.description.clone()),
                        ),
                )
                .child(super::detail_sections::metrics(&p, cx))
                .child(super::detail_sections::info(&p, cx))
                .child(self.output_styles(cx))
                .child(super::detail_sections::dependents(&p, cx))
                .child(super::detail_sections::diagnostics(&p, cx));
        } else if self.loading {
            body = body.child(ui::empty("正在加载插件详情…", cx));
        }
        div()
            .id("plugin-detail")
            .test_support()
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .bg(crate::theme::workspace(cx))
            .text_color(cx.theme().foreground)
            .child(body)
    }
}
