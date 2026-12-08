use super::editor::Editor;
use arc_controls::{Button, ButtonSize, ButtonVariant};
use gpui_kit::{
    component::{input::Input, Sizable},
    prelude::*,
    *,
};
impl Editor {
    pub(super) fn arguments(&self, cx: &mut Context<Self>) -> Div {
        let mut box_ = div()
            .w_full()
            .flex()
            .flex_col()
            .gap_2()
            .text_size(px(13.))
            .child("参数");
        for (i, a) in self.args.iter().enumerate() {
            box_ = box_.child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        div()
                            .id(("mcp-arg-input", i))
                            .test_support()
                            .flex_1()
                            .min_w_0()
                            .child(
                                Input::new(a)
                                    .small()
                                    .focus_bordered(false)
                                    .disabled(self.busy),
                            ),
                    )
                    .child(
                        Button::new(("mcp-arg-remove", i))
                            .size(ButtonSize::Sm)
                            .variant(ButtonVariant::Ghost)
                            .anchors_layer(true)
                            .label("−")
                            .disabled(self.busy)
                            .on_click(cx.listener(move |p, _, _, cx| {
                                p.args.remove(i);
                                p.result_clear();
                                cx.notify();
                            })),
                    ),
            );
        }
        box_.child(
            Button::new("mcp-arg-add")
                .full_surface()
                .size(ButtonSize::Sm)
                .variant(ButtonVariant::Secondary)
                .anchors_layer(true)
                .label("添加参数")
                .disabled(self.busy)
                .on_click(cx.listener(|p, _, w, cx| {
                    let field = Self::input("", w, cx);
                    p.args.push(field);
                    p.result_clear();
                    cx.notify();
                })),
        )
    }
    pub(super) fn environment(&self, cx: &mut Context<Self>) -> Div {
        let mut box_ = div()
            .w_full()
            .flex()
            .flex_col()
            .gap_2()
            .text_size(px(13.))
            .child("环境变量");
        for (i, (k, v)) in self.env.iter().enumerate() {
            box_ = box_.child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        div()
                            .id(("mcp-env-key", i))
                            .test_support()
                            .flex_1()
                            .min_w_0()
                            .child(
                                Input::new(k)
                                    .small()
                                    .focus_bordered(false)
                                    .disabled(self.busy),
                            ),
                    )
                    .child(
                        div()
                            .id(("mcp-env-value", i))
                            .test_support()
                            .flex_1()
                            .min_w_0()
                            .child(
                                Input::new(v)
                                    .small()
                                    .focus_bordered(false)
                                    .disabled(self.busy),
                            ),
                    )
                    .child(
                        Button::new(("mcp-env-remove", i))
                            .size(ButtonSize::Sm)
                            .variant(ButtonVariant::Ghost)
                            .anchors_layer(true)
                            .label("−")
                            .disabled(self.busy)
                            .on_click(cx.listener(move |p, _, _, cx| {
                                p.env.remove(i);
                                p.result_clear();
                                cx.notify();
                            })),
                    ),
            );
        }
        box_.child(
            Button::new("mcp-env-add")
                .full_surface()
                .size(ButtonSize::Sm)
                .variant(ButtonVariant::Secondary)
                .anchors_layer(true)
                .label("添加环境变量")
                .disabled(self.busy)
                .on_click(cx.listener(|p, _, w, cx| {
                    let key = Self::input("", w, cx);
                    let value = Self::input("", w, cx);
                    p.env.push((key, value));
                    p.result_clear();
                    cx.notify();
                })),
        )
    }
}
