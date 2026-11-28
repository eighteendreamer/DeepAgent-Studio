use super::view::AppearancePage;
use crate::{
    backend, feedback,
    plugins::settings::{controls as ui, copy},
    theme,
};
use gpui_kit::{
    base::Disableable,
    component::{
        button::{Button, ButtonVariants},
        slider::Slider,
        ActiveTheme,
    },
    prelude::*,
    *,
};
impl AppearancePage {
    pub(super) fn background(&self, cx: &mut Context<Self>) -> Div {
        let value = self.value(cx);
        let disabled = self.disabled(cx);
        let image = value.preferences.background_image.as_ref();
        let preview = self.theme.read(cx).wallpaper.clone();
        ui::card(cx)
            .child(
                div()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(copy::text("settings.appearance.wallpaper.title"))
                    .child(
                        div()
                            .text_sm()
                            .text_color(cx.theme().muted_foreground)
                            .child(copy::text("settings.appearance.wallpaper.description")),
                    ),
            )
            .child(
                div()
                    .id("appearance-wallpaper-drop")
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .drag_over::<ExternalPaths>(|style, _, _, cx| style.bg(cx.theme().secondary))
                    .on_drop(cx.listener(|p, paths: &ExternalPaths, w, cx| {
                        if paths.paths().len() == 1 {
                            p.upload(paths.paths()[0].clone(), w, cx);
                        } else {
                            feedback::error("请一次选择一张背景图", w, cx);
                        }
                    }))
                    .child(
                        div()
                            .h(px(120.))
                            .border_1()
                            .border_color(cx.theme().border)
                            .rounded_lg()
                            .overflow_hidden()
                            .flex()
                            .items_center()
                            .justify_center()
                            .when_some(preview, |d, image| {
                                d.child(
                                    img(image)
                                        .size_full()
                                        .opacity(value.preferences.background_strength / 100.)
                                        .object_fit(ObjectFit::Cover),
                                )
                            })
                            .when(image.is_none(), |d| {
                                d.child(copy::text("settings.appearance.wallpaper.empty"))
                            }),
                    )
                    .when_some(image.map(|p| p.name.clone()), |d, name| {
                        d.child(div().text_sm().child(name))
                    })
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(copy::text("settings.appearance.wallpaper.formats")),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(
                                Button::new("appearance-wallpaper-upload")
                                    .outline()
                                    .label(if self.uploading {
                                        "正在处理图片…"
                                    } else if image.is_some() {
                                        "更换图片"
                                    } else {
                                        "上传图片"
                                    })
                                    .disabled(disabled)
                                    .on_click(cx.listener(|p, _, w, cx| p.pick_wallpaper(w, cx))),
                            )
                            .when(image.is_some(), |d| {
                                d.child(
                                    Button::new("appearance-wallpaper-remove")
                                        .ghost()
                                        .label("移除图片")
                                        .disabled(disabled)
                                        .on_click(cx.listener(|p, _, w, cx| {
                                            p.change(w, cx, |s, _| {
                                                s.preferences.background_image = None;
                                                Ok(())
                                            })
                                        })),
                                )
                            }),
                    ),
            )
            .child(ui::row(
                "背景图强度",
                copy::text("settings.appearance.wallpaper.strengthHint"),
                div()
                    .w(px(180.))
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .id("appearance-wallpaper-strength")
                            .test_support()
                            .flex_1()
                            .child(
                                Slider::new(&self.strength)
                                    .horizontal()
                                    .disabled(disabled || image.is_none())
                                    .accessibility_label("背景图强度"),
                            ),
                    )
                    .child(format!("{:.0}%", value.preferences.background_strength)),
                cx,
            ))
    }
    fn pick_wallpaper(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.disabled(cx) {
            return;
        }
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("选择 PNG、JPEG、WebP 背景图（最大 10 MB）".into()),
        });
        cx.spawn_in(w, async move |page, cx| {
            let result = picker.await;
            let _ = page.update_in(cx, |p, w, cx| match result {
                Ok(Ok(Some(paths))) => {
                    if let Some(path) = paths.into_iter().next() {
                        p.upload(path, w, cx);
                    }
                }
                Ok(Ok(None)) => {}
                _ => feedback::error("无法打开文件选择器，请重试", w, cx),
            });
        })
        .detach();
    }
    fn upload(&mut self, path: std::path::PathBuf, w: &mut Window, cx: &mut Context<Self>) {
        if self.disabled(cx) {
            return;
        }
        self.uploading = true;
        cx.notify();
        backend::run(
            w,
            cx,
            move |_| theme::wallpaper::prepare(&path),
            |p, result, w, cx| {
                p.uploading = false;
                match result {
                    Ok(image) => p.change(w, cx, |s, _| {
                        s.preferences.background_image = Some(image);
                        Ok(())
                    }),
                    Err(e) => feedback::error(e, w, cx),
                }
            },
        );
    }
}
