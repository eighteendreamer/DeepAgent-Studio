//! Bind Arc source components to the existing appearance controller.
use super::view::AppearancePage;
use arc_gpui::ui::{Slider, SliderValue};
use gpui_kit::prelude::*;

/// The existing theme palette stores opaque #RRGGBB. Composite Arc's alpha against its base.
pub(super) fn opaque_color(value: &str, background: &str) -> crate::theme::model::Result<String> {
    let color = arc_gpui::ui::parse_color(value, 0.).ok_or("颜色格式无效")?;
    let rgb = arc_gpui::ui::hsv_to_rgb(color);
    let base = crate::theme::model::hex(background).ok_or("背景颜色格式无效")?;
    Ok(crate::theme::model::format(std::array::from_fn(|i| {
        let channel = [rgb.r, rgb.g, rgb.b][i] as f64 * 255.;
        channel * rgb.a as f64 + base[i] * (1. - rgb.a as f64)
    })))
}

impl AppearancePage {
    pub(super) fn arc_slider(
        &self,
        id: &'static str,
        label: &'static str,
        contrast: bool,
        cx: &mut Context<Self>,
    ) -> Slider {
        let value = self.value(cx);
        let n = if contrast {
            value
                .palette(value.variant(crate::theme::system_dark(cx)))
                .contrast
        } else {
            value.preferences.background_strength
        };
        Slider::new(id, label)
            .min(0.)
            .max(100.)
            .step(1.)
            .value(SliderValue::Single(n))
            .format(move |n| {
                if contrast {
                    format!("{n:.0}")
                } else {
                    format!("{n:.0}%")
                }
            })
            .disabled(
                self.disabled(cx) || (!contrast && value.preferences.background_image.is_none()),
            )
            .on_value_change(cx.listener(move |p, value, w, cx| {
                if let SliderValue::Single(n) = value {
                    p.theme.update(cx, |state, cx| {
                        state.preview(contrast.then_some(*n), (!contrast).then_some(*n), w, cx)
                    });
                    cx.notify();
                }
            }))
            .on_value_commit(cx.listener(|p, _, w, cx| {
                p.theme.update(cx, |state, cx| state.commit_preview(w, cx))
            }))
    }
}
