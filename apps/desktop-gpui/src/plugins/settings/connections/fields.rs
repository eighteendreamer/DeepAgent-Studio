//! Presentation helpers for typed SSH forms; no persistence or network behavior.
use gpui_kit::{
    base::Disableable,
    component::{
        button::Button,
        input::{Input, InputState},
    },
    prelude::*,
    *,
};
pub(super) fn input<V: 'static>(
    value: impl Into<SharedString>,
    secret: bool,
    w: &mut Window,
    cx: &mut Context<V>,
) -> Entity<InputState> {
    let input = cx.new(|cx| InputState::new(w, cx).default_value(value).masked(secret));
    cx.observe(&input, |_, _, cx| cx.notify()).detach();
    input
}
pub(super) fn field(label: &'static str, input: &Entity<InputState>, disabled: bool) -> Div {
    div().flex().flex_col().gap_1().child(label).child(
        Input::new(input)
            .id(format!("ssh-field-{label}"))
            .disabled(disabled),
    )
}
pub(super) fn value(input: &Entity<InputState>, cx: &App) -> String {
    input.read(cx).value().to_string()
}
pub(super) fn optional(input: &Entity<InputState>, cx: &App) -> Option<String> {
    let v = value(input, cx);
    (!v.is_empty()).then_some(v)
}
pub(super) fn number<T: std::str::FromStr>(
    input: &Entity<InputState>,
    label: &str,
    cx: &App,
) -> crate::backend::Result<T> {
    value(input, cx)
        .trim()
        .parse()
        .map_err(|_| format!("{label} 必须是有效整数"))
}
pub(super) fn path<V: 'static>(
    label: &'static str,
    input: &Entity<InputState>,
    disabled: bool,
    cx: &mut Context<V>,
) -> Div {
    let field = input.clone();
    field_row(
        label,
        Input::new(input)
            .id(format!("ssh-path-{label}"))
            .disabled(disabled),
        Button::new(format!("browse-{label}"))
            .outline()
            .label("浏览")
            .disabled(disabled)
            .on_click(cx.listener(move |_, _, w, cx| pick(field.clone(), w, cx))),
    )
}
fn field_row(label: &'static str, input: impl IntoElement, button: impl IntoElement) -> Div {
    div().flex().flex_col().gap_1().child(label).child(
        div()
            .flex()
            .gap_2()
            .child(div().flex_1().min_w_0().child(input))
            .child(button),
    )
}
pub(super) fn pick<V: 'static>(field: Entity<InputState>, w: &mut Window, cx: &mut Context<V>) {
    let picker = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some("选择 SSH 文件".into()),
    });
    cx.spawn_in(w, async move |page, cx| {
        let result = picker.await;
        let _ = page.update_in(cx, |_, w, cx| match result {
            Ok(Ok(Some(paths))) => {
                if let Some(path) = paths.first() {
                    field.update(cx, |s, cx| {
                        s.set_value(path.to_string_lossy().into_owned(), w, cx);
                        cx.emit(gpui_kit::component::input::InputEvent::Change);
                    });
                }
            }
            Ok(Ok(None)) => {}
            _ => crate::feedback::error("无法打开文件选择器", w, cx),
        });
    })
    .detach();
}
