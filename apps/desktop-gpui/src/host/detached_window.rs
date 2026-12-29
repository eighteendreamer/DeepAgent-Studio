use gpui_kit::{
    component::{ActiveTheme, TitleBar},
    prelude::*,
    *,
};

/// Window chrome for a registered page, containing no page-specific business.
pub fn open(route: &'static str, cx: &mut App) -> gpui_kit::Result<AnyWindowHandle> {
    let page = crate::plugins::registry::find(route).expect("detached route registered");
    gpui_kit::open_window(
        WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some(format!("DeepAgent Studio · {}", page.label).into()),
                ..TitleBar::title_bar_options()
            }),
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(1280.), px(820.)),
                cx,
            ))),
            window_min_size: Some(size(px(840.), px(560.))),
            ..TitleBar::window_options()
        },
        cx,
        move |window, cx| {
            let content = (page.mount)(window, cx);
            cx.new(|_| DetachedPage {
                content,
                title: page.label,
            })
        },
    )
    .map(|(window, _)| window)
}

struct DetachedPage {
    content: AnyView,
    title: &'static str,
}
impl Render for DetachedPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(crate::theme::viewport(cx))
            .text_color(cx.theme().foreground)
            .child(TitleBar::new().bg(cx.theme().sidebar).child(self.title))
            .child(div().flex_1().min_h_0().child(self.content.clone()))
            .children(crate::feedback::copy_notification(window, cx))
    }
}
