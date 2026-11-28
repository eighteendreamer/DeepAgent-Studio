use super::{super::controls as ui, editor::Editor};
use gpui_kit::{
    base::Disableable,
    component::{
        button::{Button, ButtonVariants},
        input::Input,
    },
    prelude::*,
    *,
};
impl Editor {
    pub(super) fn arguments(&self, cx: &mut Context<Self>) -> Div {
        let mut box_ = ui::card(cx).p_4().gap_2().child("参数");
        for (i, a) in self.args.iter().enumerate() {
            box_ = box_.child(
                div()
                    .flex()
                    .gap_2()
                    .child(div().flex_1().child(Input::new(a).disabled(self.busy)))
                    .child(
                        Button::new(("mcp-arg-remove", i))
                            .ghost()
                            .label("移除")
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
                .outline()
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
        let mut box_ = ui::card(cx).p_4().gap_2().child("环境变量");
        for (i, (k, v)) in self.env.iter().enumerate() {
            box_ = box_.child(
                div()
                    .flex()
                    .gap_2()
                    .child(div().flex_1().child(Input::new(k).disabled(self.busy)))
                    .child(div().flex_1().child(Input::new(v).disabled(self.busy)))
                    .child(
                        Button::new(("mcp-env-remove", i))
                            .ghost()
                            .label("移除")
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
                .outline()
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
