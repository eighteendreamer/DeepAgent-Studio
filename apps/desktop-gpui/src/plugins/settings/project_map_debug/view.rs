use super::super::controls as ui;
use crate::{backend, features::project_map::DebugPreferences};
use gpui_kit::{
    base::Disableable,
    component::{
        button::{Button, ButtonVariants},
        switch::Switch,
        ActiveTheme,
    },
    prelude::*,
    *,
};
pub struct DebugPage {
    value: Option<DebugPreferences>,
    busy: bool,
    error: Option<String>,
}
impl DebugPage {
    pub fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut p = Self {
            value: None,
            busy: false,
            error: None,
        };
        p.load(w, cx);
        p
    }
    fn load(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.busy = true;
        backend::run(
            w,
            cx,
            |s| s.ui_preferences("project_map"),
            |p, r, w, cx| p.accept(r, w, cx),
        );
    }
    fn accept(
        &mut self,
        r: backend::Result<DebugPreferences>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.busy = false;
        match r {
            Ok(v) => {
                self.value = Some(v);
                self.error = None;
            }
            Err(e) => {
                crate::feedback::error(e.clone(), w, cx);
                self.error = Some(e);
            }
        }
    }
    fn save(&mut self, on: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let Some(mut v) = self.value.clone() else {
            return;
        };
        v.set_button_visible(on);
        self.busy = true;
        backend::run(
            w,
            cx,
            move |s| {
                s.save_ui_preferences("project_map", &v)?;
                s.ui_preferences("project_map")
            },
            |p, r, w, cx| p.accept(r, w, cx),
        );
        cx.notify();
    }
}
impl Render for DebugPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let on = self.value.as_ref().is_some_and(|v| v.button_visible);
        ui::page("project-map-debug-page", "项目地图调试", cx).child(
            ui::body()
                .child("管理项目地图面板中的 Debug 按钮显示。")
                .when_some(self.error.clone(), |d, e| {
                    d.child(div().text_color(cx.theme().danger).child(e))
                })
                .child(
                    ui::card(cx).child(ui::row(
                        "显示面板 Debug 按钮",
                        if on {
                            "项目地图面板顶部会显示 Debug 入口。"
                        } else {
                            "项目地图面板顶部不会显示 Debug 入口。"
                        },
                        Switch::new("project-map-debug-visible")
                            .accessibility_label("显示面板 Debug 按钮")
                            .checked(on)
                            .disabled(self.busy || self.value.is_none())
                            .on_click(cx.listener(|p, on, w, cx| p.save(*on, w, cx))),
                        cx,
                    )),
                )
                .child(
                    Button::new("project-map-debug-reload")
                        .ghost()
                        .label("重新加载")
                        .disabled(self.busy)
                        .on_click(cx.listener(|p, _, w, cx| p.load(w, cx))),
                ),
        )
    }
}
