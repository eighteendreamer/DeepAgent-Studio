use super::view::AppearancePage;
use crate::{backend, feedback, plugins::settings::controls as ui, theme};
use arc_controls::{Button, ButtonSize, ButtonVariant};
use gpui_kit::{
    assets::IconName,
    component::{ActiveTheme, WindowExt},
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
                    .test_support()
                    .relative()
                    .w_full()
                    .h(px(208.))
                    .flex()
                    .items_center()
                    .justify_center()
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
                        d.child(
                            gpui_kit::base::Button::new("appearance-wallpaper-preview")
                                .accessibility_label("预览背景图片")
                                .size_full()
                                .child(img(image).size_full().object_fit(ObjectFit::Cover))
                                .on_click(cx.listener(|p, _, w, cx| p.preview_wallpaper(w, cx))),
                        )
                    })
                    .when(image.is_none(), |d| {
                        d.child(
                            Button::new("appearance-wallpaper-upload")
                                .variant(ButtonVariant::Ghost)
                                .size(ButtonSize::Sm)
                                .full_surface()
                                .icon(IconName::ImagePlus)
                                .label(if self.uploading {
                                    "正在处理图片…"
                                } else {
                                    "上传图片"
                                })
                                .disabled(disabled)
                                .on_click(cx.listener(|p, _, w, cx| {
                                    cx.stop_propagation();
                                    p.pick_wallpaper(w, cx)
                                })),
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
                                        .variant(ButtonVariant::Ghost)
                                        .size(ButtonSize::Sm)
                                        .foreground(rgb(0xffffff).into())
                                        .icon(IconName::Upload)
                                        .accessibility_label(if self.uploading {
                                            "正在处理图片…"
                                        } else {
                                            "替换图片"
                                        })
                                        .loading(self.uploading)
                                        .disabled(disabled)
                                        .on_click(cx.listener(|p, _, w, cx| {
                                            cx.stop_propagation();
                                            p.pick_wallpaper(w, cx)
                                        })),
                                )
                                .child(
                                    Button::new("appearance-wallpaper-remove")
                                        .variant(ButtonVariant::Ghost)
                                        .size(ButtonSize::Sm)
                                        .foreground(rgb(0xffffff).into())
                                        .icon(IconName::Trash)
                                        .accessibility_label("删除图片")
                                        .disabled(disabled)
                                        .on_click(cx.listener(|p, _, w, cx| {
                                            cx.stop_propagation();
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
                    .child(self.arc_slider(
                        "appearance-wallpaper-strength",
                        "背景图强度",
                        false,
                        cx,
                    )),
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
            prompt: Some("选择 PNG、JPEG、WebP 背景图".into()),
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
            move |_| {
                let image = theme::wallpaper::prepare(&path)?;
                let cache = theme::wallpaper::cache(Some(&image))?;
                Ok((image, cache))
            },
            |p, result, w, cx| {
                p.uploading = false;
                match result {
                    Ok((image, cache)) => {
                        let result = p
                            .theme
                            .update(cx, |s, cx| s.replace_wallpaper(image, cache, w, cx));
                        if let Err(e) = result {
                            feedback::error(e, w, cx);
                        }
                    }
                    Err(e) => feedback::error(e, w, cx),
                }
            },
        );
    }
    fn preview_wallpaper(&self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(image) = self.theme.read(cx).wallpaper_preview.clone() else {
            return;
        };
        let height = (w.viewport_size().height - px(130.)).max(px(100.));
        w.open_dialog(cx, move |d, _, cx| {
            theme::dialog(
                d.title("背景图片").w(px(900.)).child(
                    div()
                        .id("appearance-wallpaper-large-preview")
                        .test_support()
                        .w_full()
                        .h(height)
                        .child(
                            img(image.clone())
                                .size_full()
                                .object_fit(ObjectFit::Contain),
                        ),
                ),
                cx,
            )
        });
    }
}
