use crate::backend::{
    self,
    resources::{self, Resource, Roots},
};
use gpui_kit::{
    component::{input::InputState, ActiveTheme},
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
    pub(super) query: Entity<InputState>,
    pub(super) filter: usize,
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
    pub(super) fn load(&mut self, migrate: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy || migrate && !self.transfers.is_empty() {
            return;
        }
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
            move |p, r, w, cx| {
                p.busy = false;
                match r {
                    Ok((items, roots)) => {
                        p.items = items;
                        p.roots = Some(roots);
                        p.error = None;
                        if migrate {
                            crate::feedback::success("资源已迁移到当前资源目录", w, cx);
                        }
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
            move |p, r, w, cx| {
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
        let mut body = div()
            .w_full()
            .max_w(px(900.))
            .mx_auto()
            .flex()
            .flex_col()
            .gap_5()
            .pb_12()
            .child(self.header(cx))
            .child(self.summary(cx))
            .child(self.toolbar(cx));
        if let Some(e) = &self.error {
            body = body.child(div().text_color(cx.theme().danger).child(e.clone()));
        }
        let query = self.query.read(cx).value().to_lowercase();
        let visible = self
            .items
            .iter()
            .filter(|r| self.matches_filter(r))
            .filter(|r| {
                format!("{} {} {} {}", r.name, r.id, r.version, group(&r.capability))
                    .to_lowercase()
                    .contains(query.trim())
            })
            .cloned()
            .collect::<Vec<_>>();
        for category in [
            "运行环境",
            "语言服务",
            "语音输入",
            "多媒体与文档",
            "其他资源",
        ] {
            let mut list = div().flex().flex_col().gap_2();
            let mut count = 0;
            for r in visible.iter().filter(|r| group(&r.capability) == category) {
                list = list.child(self.resource(r, cx));
                count += 1;
            }
            if count > 0 {
                body = body.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(category),
                        )
                        .child(list),
                );
            }
        }
        if visible.is_empty() {
            body = body.child(if self.busy {
                "正在加载资源…"
            } else {
                "没有匹配的资源"
            });
        }
        div()
            .id("settings-resources")
            .test_support()
            .size_full()
            .overflow_y_scroll()
            .bg(crate::theme::workspace(cx))
            .p_8()
            .child(body)
    }
}
pub(super) fn group(capability: &str) -> &'static str {
    match capability {
        "node" | "python" | "java" => "运行环境",
        "language-server" => "语言服务",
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
