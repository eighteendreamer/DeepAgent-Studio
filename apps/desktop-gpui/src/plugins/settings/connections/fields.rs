//! Presentation helpers for typed SSH forms; no persistence or network behavior.
use arc_controls::{Button, ButtonVariant, Select, SelectOption};
use gpui_kit::{
    component::{input::InputState, ActiveTheme},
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
pub(super) fn field(
    label: &'static str,
    input: &Entity<InputState>,
    disabled: bool,
) -> impl IntoElement {
    let focus = input.clone();
    div()
        .id(format!("ssh-field-{label}"))
        .test_support()
        .w_full()
        .on_mouse_down(MouseButton::Left, move |_, w, cx| {
            if !disabled {
                focus.read(cx).focus_handle(cx).focus(w, cx);
            }
        })
        .child(
            arc_gpui::ui::Input::new(
                format!("ssh-input-{label}"),
                if label == "主机显示名称" {
                    "主机名称"
                } else {
                    label
                },
                input,
            )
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
    let focus = input.clone();
    field_row(
        label,
        div()
            .id(format!("ssh-path-{label}"))
            .test_support()
            .flex_1()
            .on_mouse_down(MouseButton::Left, move |_, w, cx| {
                if !disabled {
                    focus.read(cx).focus_handle(cx).focus(w, cx);
                }
            })
            .child(
                arc_gpui::ui::Input::new(format!("ssh-path-input-{label}"), label, input)
                    .disabled(disabled),
            ),
        Button::new(format!("browse-{label}"))
            .variant(ButtonVariant::Secondary)
            .label("选择文件")
            .disabled(disabled)
            .on_click(cx.listener(move |_, _, w, cx| pick(field.clone(), w, cx))),
    )
}
fn field_row(_label: &'static str, input: impl IntoElement, button: impl IntoElement) -> Div {
    div().w_full().child(
        div()
            .flex()
            .items_end()
            .gap_2()
            .child(div().flex_1().min_w_0().child(input))
            .child(div().flex_shrink_0().self_end().child(button)),
    )
}
pub(super) fn card(cx: &App) -> Div {
    div()
        .w_full()
        .flex()
        .flex_col()
        .rounded(px(12.))
        .border_1()
        .border_color(cx.theme().border)
        .bg(crate::theme::card(cx))
}
pub(super) fn dropdown<V: 'static>(
    id: &'static str,
    value: String,
    options: Vec<(String, String)>,
    disabled: bool,
    cx: &mut Context<V>,
    change: impl Fn(&mut V, String, &mut Window, &mut Context<V>) + 'static,
) -> impl IntoElement {
    Select::new(id, "")
        .options(options.into_iter().map(|(k, v)| SelectOption::new(k, v)))
        .hide_label(true)
        .height(arc_gpui::tokens::ControlHeights::MD)
        .value(value)
        .disabled(disabled)
        .on_value_change(
            cx.listener(move |p, v: &SharedString, w, cx| change(p, v.to_string(), w, cx)),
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
