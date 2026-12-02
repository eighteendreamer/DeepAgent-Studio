use super::view::{bytes, ResourcesPage};
use crate::backend::resources::Resource;
use gpui_kit::{
    assets::IconName,
    component::{ActiveTheme, Icon},
    prelude::*,
    *,
};

impl ResourcesPage {
    pub(super) fn resource(&self, r: &Resource, cx: &mut Context<Self>) -> impl IntoElement {
        let failed = !r.installed && self.failed.contains(&r.id);
        div()
            .id(format!("resource-row-{}", r.id))
            .test_support()
            .w_full()
            .min_h(px(60.))
            .px_4()
            .py_3()
            .rounded_xl()
            .border_1()
            .border_color(cx.theme().border)
            .bg(crate::theme::card(cx))
            .flex()
            .items_center()
            .flex_wrap()
            .gap_x_3()
            .gap_y_2()
            .child(
                div()
                    .size(px(36.))
                    .flex_none()
                    .rounded_lg()
                    .bg(cx.theme().muted)
                    .p(px(6.))
                    .when_some(logo(&r.id, &r.capability), |d, path| {
                        d.child(img(path).size_full().object_fit(ObjectFit::Contain))
                    })
                    .when(logo(&r.id, &r.capability).is_none(), |d| {
                        d.child(Icon::new(IconName::Boxes).size_5())
                    }),
            )
            .child(
                div()
                    .flex_1()
                    .min_w(px(128.))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .gap_x_2()
                            .gap_y_1()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(r.name.clone()),
                            )
                            .when(r.installed, |d| d.child(status(&r.id, "已安装", false, cx)))
                            .when(failed, |d| d.child(status(&r.id, "安装失败", true, cx))),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(format!("{} · {}", r.version, bytes(r.size_bytes))),
                    ),
            )
            .child(self.actions(r, cx))
    }
}

fn status(id: &str, label: &str, failed: bool, cx: &App) -> impl IntoElement {
    let color = if failed {
        cx.theme().danger
    } else {
        cx.theme().success
    };
    div()
        .id(format!("resource-status-{id}"))
        .test_support()
        .aria_label(label.to_string())
        .text_color(color)
        .bg(color.opacity(0.1))
        .rounded_full()
        .px_2()
        .py(px(2.))
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .child(label.to_string())
}

fn logo(id: &str, capability: &str) -> Option<&'static str> {
    if capability == "language-server" {
        return match id {
            "lsp-rust" => Some("runtime-logos/rust-analyzer.png"),
            "lsp-typescript" => Some("runtime-logos/typescript.svg"),
            "lsp-python" => Some("runtime-logos/pyright.png"),
            "lsp-java" => Some("runtime-logos/eclipse.png"),
            _ => None,
        };
    }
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
