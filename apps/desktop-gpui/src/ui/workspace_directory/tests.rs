use gpui_kit::{
    div, point, px, size, test::TestWindowExt, AppContext, Bounds, Context, InteractiveElement,
    IntoElement, ParentElement, Render, ScrollDelta, Styled, TestAppContext, TestSupportExt,
    Window, WindowBounds, WindowOptions,
};
use std::{cell::Cell, rc::Rc};

struct DirectoryFixture {
    clicks: Rc<Cell<usize>>,
}
impl Render for DirectoryFixture {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let clicks = self.clicks.clone();
        // Test-only overflow, without inventing production projects or sessions.
        super::layout(
            move |_, _, _| clicks.set(clicks.get() + 1),
            div()
                .id("scroll-probe")
                .test_support()
                .h(px(1800.))
                .child("滚动测试"),
            cx,
        )
    }
}

#[gpui_kit::test]
fn new_chat_stays_fixed_and_left_aligned_while_project_content_scrolls(cx: &mut TestAppContext) {
    let clicks = Rc::new(Cell::new(0));
    let fixture_clicks = clicks.clone();
    let handle = cx.update(|cx| {
        gpui_kit::init(cx);
        crate::theme::init(cx);
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(280.), px(320.)),
                    cx,
                ))),
                ..Default::default()
            },
            cx,
            |_, cx| {
                cx.new(|_| DirectoryFixture {
                    clicks: fixture_clicks,
                })
            },
        )
        .unwrap()
        .0
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let button = window.find("directory-new-chat").bounds();
        let header = window.find("directory-header").bounds();
        let scroll = window.find("directory-project-scroll").bounds();
        let probe = window.find("scroll-probe").bounds();
        let text = window.find("directory-new-chat-text").bounds();
        assert!(
            text.left() < button.left() + px(40.),
            "button text must align to the left"
        );
        assert!((button.size.width - header.size.width).abs() <= px(1.));
        assert!(scroll.top() >= button.bottom());
        window.scroll(
            "directory-project-scroll",
            ScrollDelta::Pixels(point(px(0.), px(-350.))),
            cx,
        );
        assert!(window.find("scroll-probe").bounds().top() < probe.top() - px(100.));
        assert_eq!(window.find("directory-new-chat").bounds(), button);
        assert_eq!(window.find("directory-header").bounds(), header);
        window.click("directory-new-chat", cx);
        assert_eq!(clicks.get(), 1);
    })
    .unwrap();
}
