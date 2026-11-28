//! Preserve the original session-only controls; no fictitious diff consumer.
use super::view::AppearancePage;
use crate::plugins::settings::{controls as ui, copy};
use gpui_kit::{
    component::{
        button::{Button, ButtonVariants},
        switch::Switch,
        Selectable,
    },
    prelude::*,
    *,
};
impl AppearancePage {
    pub(super) fn extras(&self, cx: &mut Context<Self>) -> Div {
        let mut motion = div().flex().gap_1();
        for (id, label) in [("system", "系统"), ("on", "开启"), ("off", "关闭")] {
            motion = motion.child(
                Button::new(format!("appearance-motion-{id}"))
                    .ghost()
                    .label(label)
                    .selected(self.motion == id)
                    .on_click(cx.listener(move |p, _, _, cx| {
                        p.motion = id.into();
                        cx.set_reduce_motion(match id {
                            "on" => true,
                            "off" => false,
                            _ => p.system_motion,
                        });
                        cx.notify();
                    })),
            );
        }
        let mut diff = div().flex().gap_1();
        for (id, label) in [("color", "颜色"), ("symbols", "+/-")] {
            diff = diff.child(
                Button::new(format!("appearance-diff-{id}"))
                    .ghost()
                    .label(label)
                    .selected(self.diff == id)
                    .on_click(cx.listener(move |p, _, _, cx| {
                        p.diff = id.into();
                        cx.notify();
                    })),
            );
        }
        ui::card(cx)
            .child(ui::row(
                copy::text("settings.appearance.usePointerCursor"),
                copy::text("settings.appearance.usePointerCursorDesc"),
                Switch::new("appearance-pointer")
                    .checked(self.pointer)
                    .on_click(cx.listener(|p, on, _, cx| {
                        p.pointer = *on;
                        cx.notify();
                    })),
                cx,
            ))
            .child(ui::row(
                copy::text("settings.appearance.reduceMotion"),
                copy::text("settings.appearance.reduceMotionDesc"),
                motion,
                cx,
            ))
            .child(ui::row(
                copy::text("settings.appearance.uiFontSize"),
                copy::text("settings.appearance.uiFontSizeDesc"),
                div().child("14 px"),
                cx,
            ))
            .child(ui::row(
                copy::text("settings.appearance.codeFontSize"),
                copy::text("settings.appearance.codeFontSizeDesc"),
                div().child("12 px"),
                cx,
            ))
            .child(ui::row(
                copy::text("settings.appearance.diffMarkers"),
                copy::text("settings.appearance.diffMarkersDesc"),
                diff,
                cx,
            ))
    }
}
