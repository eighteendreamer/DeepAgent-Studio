use super::{presentation as ui, view::ExtensionsPage};
use crate::backend::{
    self,
    plugins::{self, Prepared},
};
use arc_controls::{Button, ButtonVariant};
use gpui_kit::{
    component::{ActiveTheme, WindowExt},
    prelude::*,
    *,
};
use std::{path::PathBuf, sync::Arc};

pub(super) fn pick(zip: bool, w: &mut Window, cx: &mut Context<ExtensionsPage>) {
    let picker = cx.prompt_for_paths(PathPromptOptions {
        files: zip,
        directories: !zip,
        multiple: false,
        prompt: Some(
            if zip {
                "选择 ZIP 插件包"
            } else {
                "选择插件目录"
            }
            .into(),
        ),
    });
    cx.spawn_in(w, async move |page, cx| {
        let result = picker.await;
        let _ = page.update_in(cx, |_, w, cx| match result {
            Ok(Ok(Some(paths))) => {
                if let Some(path) = paths.into_iter().next() {
                    open(path, zip, cx.entity().downgrade(), w, cx);
                }
            }
            Ok(Ok(None)) => {}
            _ => crate::feedback::error("无法打开插件文件选择器", w, cx),
        });
    })
    .detach();
}
pub(super) fn open(
    path: PathBuf,
    zip: bool,
    page: WeakEntity<ExtensionsPage>,
    w: &mut Window,
    cx: &mut App,
) {
    let editor = cx.new(|cx| Install::new(path, zip, page, w, cx));
    w.open_dialog(cx, move |d, _, cx| {
        let cleanup = editor.clone();
        crate::theme::dialog(d, cx)
            .centered()
            .title(if zip {
                "安装 Zip 插件"
            } else {
                "安装目录插件"
            })
            .width(px(760.))
            .overlay_closable(false)
            .keyboard(!editor.read(cx).installing)
            .close_button(!editor.read(cx).installing)
            .on_close(move |_, _, cx| {
                cleanup.update(cx, |d, _| {
                    d.closed = true;
                    d.package = None;
                })
            })
            .child(editor.clone())
    });
}
struct Install {
    page: WeakEntity<ExtensionsPage>,
    package: Option<Arc<Prepared>>,
    scanning: bool,
    installing: bool,
    closed: bool,
    error: Option<String>,
}
impl Install {
    fn new(
        path: PathBuf,
        zip: bool,
        page: WeakEntity<ExtensionsPage>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        backend::run(
            w,
            cx,
            move |s| plugins::scan(s, path, zip),
            |d, r, _, _| {
                if d.closed {
                    return;
                }
                d.scanning = false;
                match r {
                    Ok(package) => d.package = Some(Arc::new(package)),
                    Err(e) => d.error = Some(e),
                }
            },
        );
        Self {
            page,
            package: None,
            scanning: true,
            installing: false,
            closed: false,
            error: None,
        }
    }
    fn submit(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.scanning || self.installing || self.closed {
            return;
        }
        let Some(package) = self
            .package
            .clone()
            .filter(|p| p.report.manifest_ok && p.report.errors.is_empty())
        else {
            return;
        };
        self.installing = true;
        self.error = None;
        backend::run(
            w,
            cx,
            move |s| plugins::install(s, &package, true),
            |d, r, w, cx| {
                d.installing = false;
                match r {
                    Ok(plugin) => {
                        d.package = None;
                        d.closed = true;
                        let _ = d.page.update(cx, |p, cx| {
                            p.load(w, cx);
                            p.select(plugin.id, w, cx);
                        });
                        w.close_dialog(cx);
                        crate::feedback::success("插件已安装", w, cx);
                    }
                    Err(e) => d.error = Some(e),
                }
            },
        );
        cx.notify();
    }
}
impl Render for Install {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut body = div()
            .id("plugin-scan-content")
            .test_support()
            .max_h(px(480.))
            .overflow_y_scroll()
            .text_size(px(13.))
            .child(
                div()
                    .mb_5()
                    .text_color(cx.theme().muted_foreground)
                    .child("安装前扫描会检查 manifest、权限声明、MCP、hooks 和文件风险。"),
            );
        if self.scanning {
            body = body.child("正在扫描插件…");
        }
        let mut blocked = true;
        let mut high = false;
        if let Some(package) = &self.package {
            let r = &package.report;
            blocked = !r.manifest_ok || !r.errors.is_empty();
            high = plugins::high_risk(r);
            body = body
                .child(
                    div()
                        .id("plugin-scan-report")
                        .test_support()
                        .mb_5()
                        .child(ui::badge(
                            if blocked {
                                "存在阻断错误，无法安装"
                            } else if high {
                                "发现高风险项，请确认后安装"
                            } else {
                                "扫描完成"
                            },
                            if blocked {
                                ui::Tone::Danger
                            } else if high {
                                ui::Tone::Warn
                            } else {
                                ui::Tone::Ok
                            },
                            cx,
                        )),
                )
                .child(
                    div().mb_5().flex().flex_wrap().gap_2().children(
                        [
                            (
                                "Manifest",
                                if r.manifest_ok {
                                    "有效".into()
                                } else {
                                    "无效".into()
                                },
                            ),
                            (
                                "插件名称",
                                r.plugin_name.clone().unwrap_or_else(|| "-".into()),
                            ),
                            ("文件数量", r.file_count.to_string()),
                            ("总大小", format!("{} B", r.total_bytes)),
                        ]
                        .into_iter()
                        .map(|(label, v)| {
                            div()
                                .min_w(px(110.))
                                .p_3()
                                .rounded_lg()
                                .border_1()
                                .border_color(cx.theme().border)
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(cx.theme().muted_foreground)
                                        .child(label),
                                )
                                .child(div().mt_1().child(v))
                        }),
                    ),
                )
                .child(
                    div()
                        .mb_5()
                        .text_size(px(12.))
                        .child(format!("来源：{}", r.source_dir)),
                );
            if !r.component_summaries.is_empty() {
                body = body.child(ui::heading("组件概览"));
                for c in &r.component_summaries {
                    body = body.child(
                        div()
                            .mb_3()
                            .p_3()
                            .rounded_lg()
                            .border_1()
                            .border_color(cx.theme().border)
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .child(ui::badge(c.kind.clone(), ui::Tone::Neutral, cx))
                                    .child(c.name.clone()),
                            )
                            .child(div().mt_2().child(c.description.clone()))
                            .children(c.details.iter().map(|text| {
                                div()
                                    .mt_1()
                                    .text_size(px(12.))
                                    .text_color(cx.theme().muted_foreground)
                                    .child(text.clone())
                            }))
                            .when_some(c.path.clone(), |d, path| {
                                d.child(div().mt_1().text_size(px(11.)).child(path))
                            }),
                    );
                }
            }
            if !r.risks.is_empty() {
                body = body.child(ui::heading("风险项"));
                let mut risks = r.risks.iter().collect::<Vec<_>>();
                risks.sort_by_key(|r| match r.severity.as_str() {
                    "critical" => 0,
                    "high" => 1,
                    "medium" => 2,
                    _ => 3,
                });
                for risk in risks {
                    body = body.child(
                        div()
                            .mb_3()
                            .p_3()
                            .bg(cx.theme().muted)
                            .rounded_lg()
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_2()
                                    .child(ui::badge(
                                        risk.severity.clone(),
                                        if matches!(risk.severity.as_str(), "critical" | "high") {
                                            ui::Tone::Danger
                                        } else {
                                            ui::Tone::Warn
                                        },
                                        cx,
                                    ))
                                    .child(risk.category.clone())
                                    .child(risk.title.clone()),
                            )
                            .child(div().mt_2().child(risk.detail.clone()))
                            .when_some(risk.path.clone(), |d, path| {
                                d.child(div().mt_1().text_size(px(11.)).child(path))
                            }),
                    );
                }
            }
            for e in &r.errors {
                body = body.child(div().mt_2().text_color(cx.theme().danger).child(e.clone()));
            }
        }
        if let Some(e) = &self.error {
            body = body.child(div().mt_3().text_color(cx.theme().danger).child(e.clone()));
        }
        div()
            .id("plugin-install-dialog")
            .test_support()
            .child(body)
            .child(
                div()
                    .mt_5()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(
                        Button::new("plugin-install-cancel")
                            .variant(ButtonVariant::Secondary)
                            .label("取消")
                            .disabled(self.installing)
                            .on_click(cx.listener(|d, _, w, cx| {
                                d.closed = true;
                                d.package = None;
                                w.close_dialog(cx);
                            })),
                    )
                    .child(
                        Button::new("plugin-install-submit")
                            .label(if high { "继续安装" } else { "安装插件" })
                            .disabled(blocked || self.scanning)
                            .loading(self.installing)
                            .on_click(cx.listener(|d, _, w, cx| d.submit(w, cx))),
                    ),
            )
    }
}
