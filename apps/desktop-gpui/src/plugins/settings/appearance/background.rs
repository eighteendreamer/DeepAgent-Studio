use super::view::AppearancePage;
use crate::{backend, feedback, plugins::settings::controls as ui, theme};
use gpui_kit::{
    assets::IconName,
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
        let preview = self.theme.read(cx).wallpaper_preview.clone();
        ui::card(cx)
            .p_4()
            .gap_4()
            .child(div().font_weight(FontWeight::MEDIUM).child("背景图片"))
            .child(
                div()
                    .id("appearance-wallpaper-drop")
                    .relative()
                    .w_full()
                    .h(px(208.))
                    .rounded_lg()
                    .overflow_hidden()
                    .border_1()
                    .border_color(cx.theme().border)
                    .drag_over::<ExternalPaths>(|style, _, _, cx| style.bg(cx.theme().secondary))
                    .on_drop(cx.listener(|p, paths: &ExternalPaths, w, cx| {
                        if paths.paths().len() == 1 {
                            p.upload(paths.paths()[0].clone(), w, cx);
                        } else {
                            feedback::error("请一次选择一张背景图", w, cx);
                        }
                    }))
                    .when_some(preview, |d, image| {
                        d.child(img(image).size_full().object_fit(ObjectFit::Cover))
                    })
                    .when(image.is_none(), |d| {
                        d.child(
                            Button::new("appearance-wallpaper-upload")
                                .ghost()
                                .size_full()
                                .icon(IconName::ImagePlus)
                                .label(if self.uploading {
                                    "正在处理图片…"
                                } else {
                                    "上传图片"
                                })
                                .cursor(theme::options::pointer_cursor(cx))
                                .disabled(disabled)
                                .on_click(cx.listener(|p, _, w, cx| p.pick_wallpaper(w, cx))),
                        )
                    })
                    .when_some(image, |d, image| {
                        d.child(
                            div()
                                .absolute()
                                .bottom_0()
                                .left_0()
                                .right_0()
                                .p_3()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap_3()
                                .bg(rgba(0x00000080))
                                .text_color(rgb(0xffffff))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_sm()
                                        .truncate()
                                        .child(image.name.clone()),
                                )
                                .child(
                                    Button::new("appearance-wallpaper-upload")
                                        .ghost()
                                        .icon(IconName::Upload)
                                        .h(px(28.))
                                        .w(px(28.))
                                        .text_color(rgb(0xffffff))
                                        .tooltip("替换图片")
                                        .accessibility_label(if self.uploading {
                                            "正在处理图片…"
                                        } else {
                                            "替换图片"
                                        })
                                        .cursor(theme::options::pointer_cursor(cx))
                                        .loading(self.uploading)
                                        .disabled(disabled)
                                        .on_click(
                                            cx.listener(|p, _, w, cx| p.pick_wallpaper(w, cx)),
                                        ),
                                )
                                .child(
                                    Button::new("appearance-wallpaper-remove")
                                        .ghost()
                                        .icon(IconName::Trash)
                                        .h(px(28.))
                                        .w(px(28.))
                                        .text_color(rgb(0xffffff))
                                        .tooltip("删除图片")
                                        .accessibility_label("删除图片")
                                        .cursor(theme::options::pointer_cursor(cx))
                                        .disabled(disabled)
                                        .on_click(cx.listener(|p, _, w, cx| {
                                            p.change(w, cx, |s, _| {
                                                s.preferences.background_image = None;
                                                Ok(())
                                            })
                                        })),
                                ),
                        )
                    }),
            )
            .child(
                div()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .pt_4()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .mb_3()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child("背景图强度"),
                            )
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(format!(
                                        "{:.0}%",
                                        value.preferences.background_strength
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .id("appearance-wallpaper-strength")
                            .test_support()
                            .w_full()
                            .child(
                                Slider::new(&self.strength)
                                    .horizontal()
                                    .disabled(disabled || image.is_none())
                                    .accessibility_label("背景图强度"),
                            ),
                    ),
            )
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
