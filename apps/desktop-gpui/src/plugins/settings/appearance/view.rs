use crate::{
    feedback,
    plugins::settings::controls as ui,
    theme::{
        self,
        model::{Result, ThemeState, Variant},
    },
};
use arc_controls::{Button, ButtonSize, ButtonVariant};
use gpui_kit::{
    component::{
        input::{InputEvent, InputState},
        ActiveTheme,
    },
    prelude::*,
    *,
};

pub struct AppearancePage {
    pub(super) theme: Entity<theme::Controller>,
    pub(super) uploading: bool,
    pub(super) copied: bool,
    copy_reset: Option<Task<()>>,
    pub(super) font_sizes: [Entity<InputState>; 2],
}
impl AppearancePage {
    pub fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        theme::attach(w, cx);
        let owner = theme::controller(cx);
        let value = &owner.read(cx).value;
        let sizes = [
            value.preferences.ui_font_size,
            value.preferences.code_font_size,
        ];
        let page = Self {
            theme: owner.clone(),
            uploading: false,
            copied: false,
            copy_reset: None,
            font_sizes: sizes.map(|size| {
                cx.new(|cx| {
                    InputState::new(w, cx)
                        .default_value(size.to_string())
                        .min(10.)
                        .max(24.)
                        .step(1.)
                })
            }),
        };
        cx.observe_in(&owner, w, |p, _, w, cx| {
            p.sync(w, cx);
            cx.notify();
        })
        .detach();
        for (index, input) in page.font_sizes.iter().enumerate() {
            cx.subscribe_in(input, w, move |p, _, e, w, cx| {
                if matches!(e, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                    p.save_font_size(index, w, cx);
                }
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
        // Saving is serialized by the controller, not a reason to flash every field disabled.
        !self.theme.read(cx).loaded || self.uploading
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
        for (input, size) in self.font_sizes.iter().zip([
            value.preferences.ui_font_size,
            value.preferences.code_font_size,
        ]) {
            input.update(cx, |s, cx| {
                if !s.focus_handle(cx).is_focused(w) {
                    s.set_value(size.to_string(), w, cx);
                }
            });
        }
    }
}
impl Render for AppearancePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let error = self.theme.read(cx).error.clone();
        div()
            .id("appearance-page")
            .test_support()
            .size_full()
            .min_w_0()
            .overflow_y_scroll()
            .bg(theme::workspace(cx))
            .p_8()
            .child(
                ui::body()
                    .max_w(px(700.))
                    .gap_6()
                    .child(
                        div()
                            .text_2xl()
                            .font_weight(FontWeight::SEMIBOLD)
                            .mb_4()
                            .child("外观"),
                    )
                    .when_some(error, |d, e| {
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .child(div().text_color(cx.theme().danger).child(e))
                                .child(
                                    Button::new("appearance-retry")
                                        .variant(ButtonVariant::Ghost)
                                        .size(ButtonSize::Sm)
                                        .label("重试")
                                        .disabled(self.theme.read(cx).busy || self.uploading)
                                        .on_click(cx.listener(|p, _, w, cx| {
                                            p.theme.update(cx, |p, cx| p.load(w, cx))
                                        })),
                                ),
                        )
                    })
                    .child(self.background(cx))
                    .child(self.theme_section(cx))
                    .child(self.extras(cx)),
            )
    }
}
