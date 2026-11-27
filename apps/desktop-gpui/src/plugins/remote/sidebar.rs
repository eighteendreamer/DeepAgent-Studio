use gpui_kit::{
    assets::IconName,
    component::{
        button::{Button, ButtonVariants},
        ActiveTheme, Icon,
    },
    prelude::*,
    *,
};

pub fn render(select_focus: &FocusHandle, cx: &App) -> impl IntoElement {
    let focus = select_focus.clone();
    div()
        .id("remote-directory")
        .test_support()
        .size_full()
        .bg(cx.theme().sidebar)
        .flex()
        .flex_col()
        .px_3()
        .py_4()
        .gap_4()
        .child(
            Button::new("remote-back")
                .ghost()
                .icon(IconName::ArrowLeft)
                .label("返回主窗口")
                .self_start()
                .on_click(|_, window, cx| {
                    window.dispatch_action(Box::new(crate::host::actions::ReturnFromRemote), cx)
                }),
        )
        .child(
            Button::new("remote-select-connection")
                .ghost()
                .w_full()
                .h(px(36.))
                .track_focus(select_focus)
                .accessibility_label("选择连接")
                .child(
                    div()
                        .w_full()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(Icon::new(IconName::Server).size_4())
                        .child(div().flex_1().text_left().child("选择连接"))
                        .child(Icon::new(IconName::ChevronDown).size_4()),
                )
                .on_click(move |_, window, cx| {
                    focus.focus(window, cx);
                    super::connection_dialog::open(window, cx);
                }),
        )
}
