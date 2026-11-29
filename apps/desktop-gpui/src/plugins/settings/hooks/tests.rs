use super::view::HooksPage;
use crate::backend;
use gpui_kit::{
    px, size,
    test::{TestAppContextExt, TestQueryExt, TestWindowExt},
    AppContext, Bounds, TestAppContext, WindowBounds, WindowOptions,
};
use std::time::Duration;

#[gpui_kit::test]
async fn saved_header_spans_editor_width_with_count_on_the_right(cx: &mut TestAppContext) {
    let (h, page) = cx.update(|cx| {
        gpui_kit::init(cx);
        crate::theme::init(cx);
        cx.set_reduce_motion(true);
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1000.), px(1000.)),
                    cx,
                ))),
                ..Default::default()
            },
            cx,
            |w, cx| {
                crate::theme::attach(w, cx);
                cx.new(|cx| HooksPage::new(w, cx))
            },
        )
        .unwrap()
    });
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        page.read(cx).saved.is_some()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        let editor = w.find("hook-draft").bounds();
        let title = w.find_by_label("已保存的钩子").bounds();
        let count = w.find_by_label("0 groups").bounds();
        assert!((title.center().y - count.center().y).abs() < px(2.), "{title:?} vs {count:?}");
        assert!((title.left() - editor.left()).abs() < px(1.));
        assert!((count.right() - editor.right()).abs() < px(1.));
        let empty = w.find_by_label("暂无保存的钩子").bounds();
        assert!(empty.top() > title.bottom());
        assert_eq!(empty.left(), editor.left());
        w.click("hook-draft", cx);
        w.input(r#"{"hooks":{"PreToolUse":[{"hooks":[{"type":"command","command":"fixture-never-executed"}]}]}}"#, cx);
        w.click("hook-save", cx);
    }).unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find(("hook-delete", 0usize)).is_some()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        assert_eq!(
            backend::hooks::load(&backend::test_services(cx))
                .unwrap()
                .groups
                .len(),
            1
        );
        let title = w.find_by_label("已保存的钩子").bounds();
        let count = w.find_by_label("1 groups").bounds();
        assert!((title.center().y - count.center().y).abs() < px(2.));
        assert!(w.try_find_by_label("暂无保存的钩子").is_none());
    })
    .unwrap();
}
