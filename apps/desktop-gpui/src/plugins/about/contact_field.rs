use std::time::Duration;

use gpui_kit::{
    component::{
        button::{Button, ButtonVariants},
        ActiveTheme,
    },
    prelude::*,
    *,
};

/// Each opening owns its fields and reset tasks; closing releases them. Recopy
/// replaces the old task so an earlier timer cannot clear a newer copy state.
pub struct ContactField {
    pub id: SharedString,
    pub label: SharedString,
    pub value: SharedString,
    pub help: SharedString,
    pub copied_text: SharedString,
    copied: bool,
    reset: Option<Task<()>>,
}

impl ContactField {
    pub fn new(
        id: SharedString,
        label: SharedString,
        value: SharedString,
        help: SharedString,
        copied_text: SharedString,
    ) -> Self {
        Self {
            id,
            label,
            value,
            help,
            copied_text,
            copied: false,
            reset: None,
        }
    }
}

impl Render for ContactField {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().text_sm().child(self.label.clone()))
            .child(
                Button::new(self.id.clone())
                    .child(
                        div()
                            .w_full()
                            .text_left()
                            .whitespace_normal()
                            .child(self.value.clone()),
                    )
                    .w_full()
                    .justify_start()
                    .text_left()
                    .cursor_copy()
                    .h_auto()
                    .px(px(14.))
                    .py(px(10.))
                    .text_size(px(13.))
                    .ghost()
                    .bg(if self.copied {
                        rgba(0x22c55e24).into()
                    } else {
                        cx.theme().muted
                    })
                    .text_color(if self.copied {
                        rgb(if cx.theme().mode.is_dark() {
                            0x86efac
                        } else {
                            0x15803d
                        })
                        .into()
                    } else {
                        cx.theme().foreground
                    })
                    .accessibility_label(if self.copied {
                        self.copied_text.clone()
                    } else {
                        self.value.clone()
                    })
                    .tooltip(if self.copied {
                        self.copied_text.clone()
                    } else {
                        self.help.clone()
                    })
                    .on_click(cx.listener(|this, _, window, cx| {
                        if !crate::host::actions::copy_text(
                            this.value.clone(),
                            this.copied_text.clone(),
                            window,
                            cx,
                        ) {
                            return;
                        }
                        this.copied = true;
                        this.reset = Some(cx.spawn(async move |this, cx| {
                            cx.background_executor()
                                .timer(Duration::from_millis(1200))
                                .await;
                            // The dialog may have unmounted; no field then remains to reset.
                            let _ = this.update(cx, |this, cx| {
                                this.copied = false;
                                cx.notify();
                            });
                        }));
                        cx.notify();
                    })),
            )
    }
}
