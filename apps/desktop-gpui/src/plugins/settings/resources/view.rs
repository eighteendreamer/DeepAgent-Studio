use super::super::controls as ui;
use crate::backend::{
    self,
    resources::{self, Resource, Roots},
};
use gpui_kit::{
    base::Disableable,
    component::{
        button::{Button, ButtonVariants},
        input::{Input, InputState},
        ActiveTheme, Selectable,
    },
    prelude::*,
    *,
};
use std::collections::{BTreeMap, BTreeSet};
#[derive(Default)]
pub(super) struct Transfer {
    pub ready: bool,
    pub requested: bool,
    pub cancelling: bool,
    pub committing: bool,
    pub downloaded: u64,
    pub total: Option<u64>,
}
pub struct ResourcesPage {
    pub(super) items: Vec<Resource>,
    pub(super) roots: Option<Roots>,
    query: Entity<InputState>,
    filter: usize,
    pub(super) transfers: BTreeMap<String, Transfer>,
    pub(super) failed: BTreeSet<String>,
    pub(super) busy: bool,
    pub(super) error: Option<String>,
}
impl ResourcesPage {
    pub fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut p = Self {
            items: Vec::new(),
            roots: None,
            query: cx.new(|cx| InputState::new(w, cx).placeholder("搜索资源")),
            filter: 0,
            transfers: BTreeMap::new(),
            failed: BTreeSet::new(),
            busy: false,
            error: None,
        };
        cx.observe(&p.query, |_, _, cx| cx.notify()).detach();
        p.load(false, w, cx);
        p
    }
    fn load(&mut self, migrate: bool, w: &mut Window, cx: &mut Context<Self>) {
        self.busy = true;
        backend::run(
            w,
            cx,
            move |s| {
                if migrate {
                    resources::migrate(s)
                } else {
                    resources::list(s)
                }
            },
            |p, r, w, cx| {
                p.busy = false;
                match r {
                    Ok((items, roots)) => {
                        p.items = items;
                        p.roots = Some(roots);
                        p.error = None;
                    }
                    Err(e) => {
                        p.error = Some(e);
                        crate::feedback::error("资源列表操作失败", w, cx);
                    }
                }
            },
        );
        cx.notify();
    }
    pub(super) fn uninstall(&mut self, id: String, w: &mut Window, cx: &mut Context<Self>) {
        self.busy = true;
        backend::run(
            w,
            cx,
            move |s| {
                let removed = s.ext.runtime.uninstall(&id).map_err(|e| e.to_string())?;
                Ok((removed, resources::list(s)?))
            },
            |p, r, w, cx| {
                p.busy = false;
                match r {
                    Ok((removed, (items, roots))) => {
                        p.items = items;
                        p.roots = Some(roots);
                        p.error = None;
                        crate::feedback::success(
                            if removed {
                                "资源已卸载"
                            } else {
                                "没有可卸载的安装"
                            },
                            w,
                            cx,
                        );
                    }
                    Err(e) => p.error = Some(e),
                }
            },
        );
        cx.notify();
    }
}
impl Render for ResourcesPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let installed = self.items.iter().filter(|r| r.installed).count();
        let size = self
            .items
            .iter()
            .filter(|r| r.installed)
            .map(|r| r.size_bytes)
            .sum();
        let mut tools = div().flex().flex_wrap().items_center().gap_2();
        for (index, (label, count)) in [
            ("全部", self.items.len()),
            ("已安装", installed),
            ("未安装", self.items.len() - installed),
            ("下载中", self.transfers.len()),
        ]
        .into_iter()
        .enumerate()
        {
            tools = tools.child(
                Button::new(("resource-filter", index))
                    .ghost()
                    .label(format!("{label} {count}"))
                    .selected(self.filter == index)
                    .on_click(cx.listener(move |p, _, _, cx| {
                        p.filter = index;
                        cx.notify();
                    })),
            );
        }
        tools = tools.child(
            div()
                .w(px(210.))
                .min_w(px(160.))
                .max_w(px(210.))
                .child(Input::new(&self.query).id("resource-search")),
        );
        let mut body = ui::body()
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new("resource-refresh")
                            .outline()
                            .label("刷新")
                            .disabled(self.busy)
                            .on_click(cx.listener(|p, _, w, cx| p.load(false, w, cx))),
                    )
                    .when(
                        self.roots
                            .as_ref()
                            .is_some_and(|r| !r.fallback_roots.is_empty()),
                        |d| {
                            d.child(
                                Button::new("resource-migrate")
                                    .outline()
                                    .label("迁移资源")
                                    .disabled(self.busy || !self.transfers.is_empty())
                                    .on_click(cx.listener(|p, _, w, cx| p.load(true, w, cx))),
                            )
                        },
                    ),
            )
            .child(
                ui::card(cx)
                    .p_4()
                    .gap_2()
                    .child(format!(
                        "已安装 {installed} / {} · 已装资源大小 {} · 正在下载 {} 项",
                        self.items.len(),
                        bytes(size),
                        self.transfers.len()
                    ))
                    .child(format!(
                        "存储位置：{}",
                        self.roots
                            .as_ref()
                            .map(|r| r.active_root.as_str())
                            .unwrap_or("正在读取…")
                    )),
            )
            .child(tools);
        if let Some(e) = &self.error {
            body = body.child(div().text_color(cx.theme().danger).child(e.clone()));
        }
        let query = self.query.read(cx).value().to_lowercase();
        let visible = self
            .items
            .iter()
            .filter(|r| match self.filter {
                1 => r.installed,
                2 => !r.installed,
                3 => self.transfers.contains_key(&r.id),
                _ => true,
            })
            .filter(|r| {
                format!("{} {} {} {}", r.name, r.id, r.version, group(&r.capability))
                    .to_lowercase()
                    .contains(query.trim())
            })
            .cloned()
            .collect::<Vec<_>>();
        for category in ["运行环境", "语音输入", "多媒体与文档", "其他资源"] {
            let mut list = div().flex().flex_col().gap_2();
            let mut count = 0;
            for r in visible.iter().filter(|r| group(&r.capability) == category) {
                list = list.child(self.resource(r, cx));
                count += 1;
            }
            if count > 0 {
                body = body.child(category).child(list);
            }
        }
        if visible.is_empty() {
            body = body.child(if self.busy {
                "正在加载资源…"
            } else {
                "没有匹配的资源"
            });
        }
        ui::page("settings-resources", "按需下载资源", cx).child(body)
    }
}
pub(super) fn group(capability: &str) -> &'static str {
    match capability {
        "node" | "python" | "java" => "运行环境",
        "speech-model" | "speech-engine" => "语音输入",
        "video-media-tools" | "doc-convert" | "pdf-render" | "office-suite" => "多媒体与文档",
        _ => "其他资源",
    }
}
pub(super) fn bytes(value: u64) -> String {
    let mut value = value as f64;
    let mut i = 0;
    while value >= 1024. && i < 3 {
        value /= 1024.;
        i += 1;
    }
    if i == 0 {
        format!("{value:.0} B")
    } else {
        format!("{value:.1} {}", ["B", "KB", "MB", "GB"][i])
    }
}
