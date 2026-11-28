use super::view::{bytes, ResourcesPage};
use crate::backend::resources::Resource;
use gpui_kit::{
    base::Disableable,
    component::{
        button::{Button, ButtonVariants},
        progress::Progress,
        WindowExt,
    },
    prelude::*,
    *,
};
impl ResourcesPage {
    pub(super) fn resource(&self, r: &Resource, cx: &mut Context<Self>) -> Div {
        let mut actions = div().flex().items_center().gap_2();
        let id = r.id.clone();
        if let Some(t) = self.transfers.get(&r.id) {
            let progress = t
                .total
                .filter(|t| *t > 0)
                .map(|total| {
                    format!(
                        "{:.0}%",
                        (t.downloaded as f64 / total as f64 * 100.).min(100.)
                    )
                })
                .unwrap_or_else(|| bytes(t.downloaded));
            actions = actions.child(
                Button::new(format!("resource-cancel-{}", r.id))
                    .outline()
                    .label(if t.cancelling || t.requested && !t.committing {
                        "取消中…".into()
                    } else if t.committing {
                        "安装中…".into()
                    } else {
                        format!("取消 · {progress}")
                    })
                    .disabled(t.cancelling || t.committing || t.requested)
                    .on_click(cx.listener(move |p, _, w, cx| p.cancel(id.clone(), w, cx))),
            );
        } else if !r.installed {
            let name = r.name.clone();
            let size = r.size_bytes;
            actions = actions.child(
                Button::new(format!("resource-install-{}", r.id))
                    .outline()
                    .label(if !r.available_for_platform {
                        "当前系统不可用"
                    } else if self.failed.contains(&r.id) {
                        "重试下载"
                    } else {
                        "下载"
                    })
                    .disabled(self.busy || !r.available_for_platform)
                    .on_click(cx.listener(move |_, _, w, cx| {
                        let page = cx.entity().downgrade();
                        let id = id.clone();
                        let name = name.clone();
                        w.open_dialog(cx, move |dialog, _, cx| {
                            let page = page.clone();
                            let id = id.clone();
                            crate::theme::dialog(dialog, cx)
                                .title(format!("下载 {name}"))
                                .child(format!(
                                    "下载约 {}，并安装到应用管理的资源目录。",
                                    bytes(size)
                                ))
                                .footer(crate::plugins::settings::controls::confirmation_footer())
                                .on_ok(move |_, w, cx| {
                                    let _ = page.update(cx, |p, cx| p.install(id.clone(), w, cx));
                                    true
                                })
                        });
                    })),
            );
        }
        if let Some(path) = &r.install_path {
            let path = std::path::PathBuf::from(path);
            actions = actions.child(
                Button::new(format!("resource-reveal-{}", r.id))
                    .ghost()
                    .label("定位")
                    .on_click(move |_, _, cx| cx.reveal_path(&path)),
            );
        }
        if r.installed
            && r.install_source.as_deref() != Some("fallback")
            && r.install_source.as_deref() != Some("system")
        {
            let id = r.id.clone();
            let name = r.name.clone();
            actions = actions.child(
                Button::new(format!("resource-uninstall-{}", r.id))
                    .ghost()
                    .label("卸载")
                    .disabled(self.busy || !self.transfers.is_empty())
                    .on_click(cx.listener(move |_, _, w, cx| {
                        let page = cx.entity().downgrade();
                        let id = id.clone();
                        let name = name.clone();
                        w.open_dialog(cx, move |dialog, _, cx| {
                            let page = page.clone();
                            let id = id.clone();
                            crate::theme::dialog(dialog, cx)
                                .title("卸载资源")
                                .child(format!("确认卸载 {name}？需要时可重新下载。"))
                                .footer(crate::plugins::settings::controls::confirmation_footer())
                                .on_ok(move |_, w, cx| {
                                    let _ = page.update(cx, |p, cx| p.uninstall(id.clone(), w, cx));
                                    true
                                })
                        });
                    })),
            );
        }
        super::super::controls::card(cx)
            .p_4()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .when_some(logo(&r.capability), |d, path| {
                        d.child(img(path).size(px(36.)).object_fit(ObjectFit::Contain))
                    })
                    .child(
                        div()
                            .flex_1()
                            .child(format!(
                                "{}{}{}",
                                r.name,
                                if r.installed { " · 已安装" } else { "" },
                                if self.failed.contains(&r.id) {
                                    " · 安装失败"
                                } else {
                                    ""
                                }
                            ))
                            .child(div().text_xs().child(format!(
                                "{} · {}",
                                r.version,
                                bytes(r.size_bytes)
                            ))),
                    )
                    .child(actions),
            )
            .when_some(self.transfers.get(&r.id), |d, t| {
                d.child(
                    Progress::new(format!("resource-progress-{}", r.id))
                        .loading(t.total.unwrap_or(0) == 0)
                        .value(
                            t.total
                                .filter(|v| *v > 0)
                                .map(|total| t.downloaded as f32 / total as f32 * 100.)
                                .unwrap_or(0.),
                        ),
                )
            })
    }
}

fn logo(capability: &str) -> Option<&'static str> {
    Some(match capability {
        "node" => "runtime-logos/node.svg",
        "python" => "runtime-logos/python.svg",
        "java" => "runtime-logos/temurin.png",
        "speech-model" => "runtime-logos/whisper.png",
        "speech-engine" => "runtime-logos/whisper-cpp.jpg",
        "video-media-tools" => "runtime-logos/ffmpeg.ico",
        "doc-convert" => "runtime-logos/pandoc.svg",
        "pdf-render" => "runtime-logos/chromium.svg",
        "office-suite" => "runtime-logos/libreoffice.png",
        _ => return None,
    })
}
