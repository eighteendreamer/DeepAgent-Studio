use gpui_kit::base::{Disableable as _, StyledExt as _};
// One retained dialog owns scan → optional shared AI review → explicit install.
use super::view::SkillsPage;
use crate::backend::{
    self,
    skills::{self, Prepared},
};
use deepagent_app_core::{AiReviewResult, MarketSkill, ReviewDepth};
use gpui_kit::{
    component::{
        button::{Button, ButtonVariants},
        text::TextView,
        ActiveTheme, WindowExt,
    },
    prelude::*,
    *,
};
use std::sync::Arc;
#[cfg(test)]
#[path = "install_tests.rs"]
mod tests;
pub(super) fn pick_zip(w: &mut Window, cx: &mut Context<SkillsPage>) {
    let picker = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some("选择 ZIP 技能包".into()),
    });
    cx.spawn_in(w, async move |page, cx| {
        let result = picker.await;
        let _ = page.update_in(cx, |p, w, cx| match result {
            Ok(Ok(Some(paths))) => {
                if let Some(path) = paths.into_iter().next() {
                    p.busy = true;
                    backend::run(
                        w,
                        cx,
                        move |s| {
                            let package = skills::scan_zip(&path)?;
                            skills::install(s, &package)?;
                            skills::list(s, false)
                        },
                        |p, r, w, cx| {
                            p.busy = false;
                            match r {
                                Ok(items) => {
                                    p.items = items;
                                    p.error = None;
                                    crate::feedback::success("技能已导入", w, cx);
                                }
                                Err(e) => p.error = Some(e),
                            }
                        },
                    );
                    cx.notify();
                }
            }
            Ok(Ok(None)) => {}
            _ => crate::feedback::error("无法打开文件选择器", w, cx),
        });
    })
    .detach();
}
pub(super) fn open_market(
    skill: MarketSkill,
    page: WeakEntity<SkillsPage>,
    w: &mut Window,
    cx: &mut App,
) {
    open(
        format!("安装 {}", skill.name),
        skill.github_url,
        page,
        w,
        cx,
    );
}
fn open(title: String, source: String, page: WeakEntity<SkillsPage>, w: &mut Window, cx: &mut App) {
    let editor = cx.new(|cx| Install::new(source, page, w, cx));
    w.open_dialog(cx, move |d, _, cx| {
        let cleanup = editor.clone();
        crate::theme::dialog(d, cx)
            .centered()
            .title(title.clone())
            .width(px(640.))
            .overlay_closable(false)
            .keyboard(!editor.read(cx).installing)
            .close_button(!editor.read(cx).installing)
            .on_close(move |_, _, cx| {
                cleanup.update(cx, |p, _| {
                    p.closed = true;
                    p.epoch += 1;
                    p.package = None;
                })
            })
            .child(editor.clone())
    });
}
struct Install {
    page: WeakEntity<SkillsPage>,
    package: Option<Arc<Prepared>>,
    error: Option<String>,
    scanning: bool,
    reviewing: bool,
    installing: bool,
    closed: bool,
    epoch: u64,
    analysis: String,
    verdict: Option<AiReviewResult>,
    show_analysis: bool,
}
impl Install {
    fn new(
        source: String,
        page: WeakEntity<SkillsPage>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        backend::run(
            w,
            cx,
            move |s| {
                let review = s
                    .settings
                    .skill_install_ai_review_enabled()
                    .map_err(|e| e.to_string())?;
                let package = s.skills.scan_market(s, &source)?;
                Ok((package, review))
            },
            |p, r, w, cx| {
                if p.closed {
                    return;
                }
                p.scanning = false;
                match r {
                    Ok((package, review)) => {
                        p.package = Some(Arc::new(package));
                        if review {
                            p.review(false, w, cx);
                        }
                    }
                    Err(e) => p.error = Some(e),
                }
            },
        );
        Self {
            page,
            package: None,
            error: None,
            scanning: true,
            reviewing: false,
            installing: false,
            closed: false,
            epoch: 0,
            analysis: String::new(),
            verdict: None,
            show_analysis: false,
        }
    }
    fn review(&mut self, deeper: bool, w: &mut Window, cx: &mut Context<Self>) {
        // Reviews need only the scan snapshot. Do not retain the temporary
        // directory while a model is responding after the dialog was cancelled.
        let Some(report) = self.package.as_ref().map(|p| p.report.clone()) else {
            return;
        };
        self.reviewing = true;
        self.error = None;
        self.verdict = None;
        self.analysis.clear();
        self.epoch += 1;
        let epoch = self.epoch;
        backend::stream(
            w,
            cx,
            move |s, tokens| {
                s.async_runtime
                    .block_on(deepagent_app_core::ai_security_review(
                        &s.chat,
                        &report,
                        if deeper {
                            ReviewDepth::ReReview
                        } else {
                            ReviewDepth::Initial
                        },
                        move |token| {
                            let _ = tokens.try_send(token.to_owned());
                        },
                    ))
                    .map_err(|e| e.to_string())
            },
            move |p, token: String, _, _| {
                if !p.closed && p.epoch == epoch {
                    p.analysis.push_str(&token);
                }
            },
            move |p, r, _, _| {
                if p.closed || p.epoch != epoch {
                    return;
                }
                p.reviewing = false;
                match r {
                    Ok(verdict) => p.verdict = Some(verdict),
                    Err(e) => p.error = Some(format!("AI 审查失败：{e}")),
                }
            },
        );
        cx.notify();
    }
    fn confirm(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.scanning || self.reviewing || self.installing || self.closed {
            return;
        }
        let Some(package) = self.package.clone() else {
            return;
        };
        self.installing = true;
        self.error = None;
        backend::run(
            w,
            cx,
            move |s| skills::install(s, &package),
            |p, r, w, cx| {
                p.installing = false;
                match r {
                    Ok(_) => {
                        p.package = None;
                        p.closed = true;
                        let _ = p.page.update(cx, |page, cx| page.load(false, w, cx));
                        w.close_dialog(cx);
                        crate::feedback::success("技能已安装", w, cx);
                    }
                    Err(e) => p.error = Some(e),
                }
            },
        );
        cx.notify();
    }
}
impl Render for Install {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut content = div()
            .id("skill-install-content")
            .max_h(px(500.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_4()
            .text_size(px(14.));
        if self.scanning {
            content = content.child("正在下载并扫描技能包…");
        }
        if let Some(e) = &self.error {
            content = content.child(div().text_color(cx.theme().danger).child(e.clone()));
        }
        let mut install_label = "安装";
        let mut danger = false;
        let mut warning = self.error.is_some() || self.verdict.as_ref().is_some_and(|v| !v.passed);
        if let Some(p) = &self.package {
            let r = &p.report;
            content = content.child(
                div()
                    .text_size(px(12.))
                    .font_semibold()
                    .child("静态安全扫描"),
            );
            if r.risks.is_empty() {
                content = content.child("未发现已知风险模式");
            } else {
                install_label = "确认风险并安装";
                for risk in &r.risks {
                    let severity =
                        serde_json::to_value(risk.severity).expect("skill severity serializes");
                    danger |= severity == "danger";
                    warning |= severity == "warning";
                    content = content.child(div().text_size(px(12.)).child(format!(
                        "{:?} · {:?} · {}{}：{}",
                        risk.severity,
                        risk.category,
                        risk.file,
                        risk.line.map(|n| format!(":{n}")).unwrap_or_default(),
                        risk.detail
                    )));
                }
            }
            if let Some(reason) = self
                .verdict
                .as_ref()
                .and_then(|v| v.failure_reason.as_ref())
            {
                content = content.child(
                    div()
                        .text_size(px(12.))
                        .text_color(cx.theme().danger)
                        .child(reason.clone()),
                );
            }
            if self.reviewing || self.verdict.is_some() || !self.analysis.is_empty() {
                content = content.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(if self.reviewing {
                            "AI 正在审查…"
                        } else if self.verdict.as_ref().is_some_and(|v| v.passed) {
                            "AI 审查通过"
                        } else {
                            "AI 审查未通过"
                        })
                        .child(
                            Button::new("skill-review-details")
                                .ghost()
                                .label(if self.show_analysis {
                                    "收起分析"
                                } else {
                                    "查看分析"
                                })
                                .on_click(cx.listener(|p, _, _, cx| {
                                    p.show_analysis = !p.show_analysis;
                                    cx.notify();
                                })),
                        ),
                );
                if self.reviewing || self.show_analysis {
                    content = content.child(
                        div()
                            .id("skill-review-scroll")
                            .max_h(px(160.))
                            .overflow_y_scroll()
                            .text_size(px(12.))
                            .child(self.analysis.clone()),
                    );
                }
            }
            if self.error.is_some() || self.verdict.as_ref().is_some_and(|v| !v.passed) {
                content = content.child(
                    Button::new("skill-review-again")
                        .outline()
                        .label("更深入复审")
                        .disabled(self.reviewing || self.installing)
                        .on_click(cx.listener(|p, _, w, cx| p.review(true, w, cx))),
                );
            }
            content = content.child(div().font_semibold().text_size(px(12.)).child(format!(
                "文件清单（{} 个，共 {} B）",
                r.files.len(),
                r.files.iter().map(|f| f.size).sum::<u64>()
            )));
            let mut files = div()
                .id("skill-files-scroll")
                .max_h(px(130.))
                .overflow_y_scroll()
                .text_size(px(12.));
            for file in &r.files {
                files = files.child(
                    div()
                        .flex()
                        .justify_between()
                        .gap_2()
                        .child(file.name.clone())
                        .child(format!("{} B", file.size)),
                );
            }
            content = content
                .child(files)
                .child(
                    div()
                        .font_semibold()
                        .text_size(px(12.))
                        .child("SKILL.md 预览"),
                )
                .child(
                    TextView::markdown(
                        "skill-install-preview",
                        r.skill_md_content.chars().take(2000).collect::<String>(),
                    )
                    .scrollable(false),
                );
        }
        if warning || danger {
            install_label = "确认风险并安装";
        }
        div().flex().flex_col().gap_4().child(content).child(
            div()
                .flex()
                .justify_end()
                .gap_2()
                .child(
                    Button::new("skill-install-cancel")
                        .ghost()
                        .label("取消")
                        .disabled(self.installing)
                        .on_click(cx.listener(|p, _, w, cx| {
                            p.closed = true;
                            p.epoch += 1;
                            p.package = None;
                            w.close_dialog(cx);
                        })),
                )
                .child(
                    Button::new("skill-install-confirm")
                        .primary()
                        .when(warning, |b| b.warning())
                        .when(danger, |b| b.danger())
                        .label(if self.installing {
                            "正在安装…"
                        } else if self.reviewing {
                            "AI 正在审查…"
                        } else {
                            install_label
                        })
                        .disabled(
                            self.package.is_none()
                                || self.scanning
                                || self.reviewing
                                || self.installing,
                        )
                        .on_click(cx.listener(|p, _, w, cx| p.confirm(w, cx))),
                ),
        )
    }
}
