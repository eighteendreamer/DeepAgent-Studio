use crate::{
    feedback,
    plugins::settings::controls as ui,
    theme::{
        self,
        model::{Result, ThemeState, Variant},
    },
};
use gpui_kit::{
    base::Disableable,
    component::{
        button::{Button, ButtonVariants},
        color_picker::{ColorPickerEvent, ColorPickerState},
        slider::{SliderEvent, SliderState, SliderValue},
        ActiveTheme,
    },
    prelude::*,
    *,
};

pub struct AppearancePage {
    pub(super) theme: Entity<theme::Controller>,
    pub(super) colors: [Entity<ColorPickerState>; 3],
    pub(super) contrast: Entity<SliderState>,
    pub(super) strength: Entity<SliderState>,
    pub(super) uploading: bool,
    pub(super) copied: bool,
    copy_reset: Option<Task<()>>,
    // These were session-local controls in React, retained until their consumers migrate.
    pub(super) pointer: bool,
    pub(super) motion: String,
    pub(super) diff: String,
    pub(super) system_motion: bool,
}
impl AppearancePage {
    pub fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        theme::attach(w, cx);
        let owner = theme::controller(cx);
        let value = &owner.read(cx).value;
        let palette = value.palette(value.variant(theme::system_dark(cx)));
        let colors =
            [&palette.accent, &palette.background, &palette.foreground].map(|c| theme::color(c));
        let contrast = value
            .palette(value.variant(theme::system_dark(cx)))
            .contrast;
        let strength = value.preferences.background_strength;
        let page = Self {
            theme: owner.clone(),
            colors: colors.map(|c| cx.new(|cx| ColorPickerState::new(w, cx).default_value(c))),
            contrast: cx.new(|_| {
                SliderState::new()
                    .min(0.)
                    .max(100.)
                    .step(1.)
                    .default_value(contrast)
            }),
            strength: cx.new(|_| {
                SliderState::new()
                    .min(0.)
                    .max(100.)
                    .step(1.)
                    .default_value(strength)
            }),
            uploading: false,
            copied: false,
            copy_reset: None,
            pointer: false,
            motion: "system".into(),
            diff: "color".into(),
            system_motion: cx.reduce_motion(),
        };
        cx.observe_in(&owner, w, |p, _, w, cx| {
            p.sync(w, cx);
            cx.notify();
        })
        .detach();
        for (index, color) in page.colors.iter().enumerate() {
            cx.subscribe_in(color, w, move |p, _, e, w, cx| {
                let ColorPickerEvent::Change(Some(color)) = e else {
                    return;
                };
                let rgba: Rgba = (*color).into();
                let hex = theme::model::format([
                    rgba.r as f64 * 255.,
                    rgba.g as f64 * 255.,
                    rgba.b as f64 * 255.,
                ]);
                p.change(w, cx, move |value, v| {
                    value.edit(v, |p| match index {
                        0 => {
                            p.accent = hex.clone();
                            p.accent_hover = hex;
                        }
                        1 => p.background = hex,
                        _ => p.foreground = hex,
                    });
                    Ok(())
                });
            })
            .detach();
        }
        for (slider, is_contrast) in [(&page.contrast, true), (&page.strength, false)] {
            cx.subscribe_in(slider, w, move |p, _, e, w, cx| {
                p.theme.update(cx, |state, cx| match e {
                    SliderEvent::Change(SliderValue::Single(n)) => state.preview(
                        is_contrast.then_some(*n),
                        (!is_contrast).then_some(*n),
                        w,
                        cx,
                    ),
                    SliderEvent::Release(_) => state.commit_preview(w, cx),
                    _ => {}
                });
                cx.notify();
            })
            .detach();
        }
        page
    }
    pub(super) fn value(&self, cx: &App) -> ThemeState {
        self.theme.read(cx).value.clone()
    }
    pub(super) fn copy_theme(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let value = self.value(cx);
        let share = value.share(value.variant(theme::system_dark(cx)));
        cx.write_to_clipboard(ClipboardItem::new_string(share.clone()));
        if cx.read_from_clipboard().and_then(|v| v.text()).as_deref() != Some(&share) {
            feedback::error("复制失败，请重试", w, cx);
            return;
        }
        feedback::success("已复制主题", w, cx);
        self.copied = true;
        self.copy_reset = Some(cx.spawn(async move |page, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(1500))
                .await;
            let _ = page.update(cx, |p, cx| {
                p.copied = false;
                cx.notify();
            });
        }));
        cx.notify();
    }
    pub(super) fn disabled(&self, cx: &App) -> bool {
        !self.theme.read(cx).loaded || self.uploading || self.theme.read(cx).busy
    }
    pub(super) fn change(
        &self,
        w: &mut Window,
        cx: &mut Context<Self>,
        edit: impl FnOnce(&mut ThemeState, Variant) -> Result<()>,
    ) {
        let dark = theme::system_dark(cx);
        let result = self.theme.update(cx, |p, cx| {
            p.change(
                |value| {
                    let v = value.variant(dark);
                    edit(value, v)
                },
                w,
                cx,
            )
        });
        if let Err(e) = result {
            feedback::error(e, w, cx);
        }
    }
    fn sync(&self, w: &mut Window, cx: &mut Context<Self>) {
        let value = self.value(cx);
        let p = value.palette(value.variant(theme::system_dark(cx)));
        for (field, color) in self
            .colors
            .iter()
            .zip([&p.accent, &p.background, &p.foreground])
        {
            field.update(cx, |s, cx| s.set_value(theme::color(color), w, cx));
        }
        self.contrast
            .update(cx, |s, cx| s.set_value(p.contrast, w, cx));
        self.strength.update(cx, |s, cx| {
            s.set_value(value.preferences.background_strength, w, cx)
        });
    }
}
impl Render for AppearancePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let error = self.theme.read(cx).error.clone();
        ui::page("appearance-page", "外观", cx).child(
            ui::body()
                .when_some(error, |d, e| {
                    d.child(div().text_color(cx.theme().danger).child(e))
                })
                .child(self.background(cx))
                .child(self.theme_section(cx))
                .child(self.extras(cx))
                .child(
                    Button::new("appearance-reload")
                        .ghost()
                        .label(if self.theme.read(cx).busy {
                            "正在保存 / 加载…"
                        } else {
                            "重新加载"
                        })
                        .disabled(self.theme.read(cx).busy || self.uploading)
                        .on_click(
                            cx.listener(|p, _, w, cx| p.theme.update(cx, |p, cx| p.load(w, cx))),
                        ),
                ),
        )
    }
}
