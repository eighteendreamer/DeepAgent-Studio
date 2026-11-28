use super::{model::Counts, presentation};
use gpui_kit::{
    div, point, prelude::*, px, size, test::TestWindowExt, AnyWindowHandle, AppContext, Bounds,
    Context, InputEvent, IntoElement, Modifiers, Render, ScrollDelta, ScrollEvent, TestAppContext,
    Window, WindowBounds, WindowOptions,
};

struct TableHarness;
impl Render for TableHarness {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let rows = (0..40)
            .map(|i| {
                (
                    format!("fixture-{i:02}"),
                    Counts {
                        input: 100,
                        output: 20,
                        ..Default::default()
                    },
                )
            })
            .collect();
        div()
            .id("usage-table-test-page")
            .size_full()
            .overflow_y_scroll()
            .child(
                div()
                    .w_full()
                    .h(px(1200.))
                    .child(presentation::model_table(rows, cx)),
            )
    }
}
fn open(cx: &mut TestAppContext, width: f32) -> AnyWindowHandle {
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::theme::init(cx);
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(width), px(600.)),
                    cx,
                ))),
                ..Default::default()
            },
            cx,
            |_, cx| cx.new(|_| TableHarness),
        )
        .unwrap()
        .0
    })
}

#[gpui_kit::test]
fn usage_model_table_fills_available_width(cx: &mut TestAppContext) {
    let handle = open(cx, 1600.);
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let viewport = w.find("usage-model-table").bounds();
        let rows = w.find("usage-model-rows").bounds();
        assert!(
            (rows.size.width - viewport.size.width).abs() < px(1.),
            "model table must fill the wide card"
        );
        let header = w.find("usage-model-header").bounds();
        // Even with no horizontal overflow, Shift+wheel must not turn into
        // vertical movement of the outer settings page.
        w.dispatch_event(
            ScrollEvent {
                position: rows.center(),
                delta: ScrollDelta::Pixels(point(px(-80.), px(0.))),
                modifiers: Modifiers {
                    shift: true,
                    ..Default::default()
                },
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
        w.render_frame(cx);
        assert_eq!(w.find("usage-model-header").bounds().origin, header.origin);
    })
    .unwrap();
}

#[gpui_kit::test]
fn usage_model_wheel_axes_keep_header_fixed(cx: &mut TestAppContext) {
    let handle = open(cx, 500.);
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        let before = w.find(("usage-model-value", 0usize)).bounds();
        let viewport = w.find("usage-model-rows").bounds();
        let header = w.find("usage-model-header").bounds();
        w.scroll(
            "usage-model-rows",
            ScrollDelta::Pixels(point(px(0.), px(-60.))),
            cx,
        );
        let after = w.find(("usage-model-value", 0usize)).bounds();
        assert!(
            after.top() < before.top() - px(30.),
            "ordinary wheel must move rows vertically"
        );
        assert!(
            (after.left() - before.left()).abs() < px(1.),
            "ordinary wheel must not scroll horizontally"
        );
        assert_eq!(
            w.find("usage-model-rows").bounds().origin,
            viewport.origin,
            "row viewport/header must stay fixed"
        );
        // Windows converts Shift+vertical wheel to an x delta before GPUI dispatch.
        let position = viewport.center();
        w.dispatch_event(
            ScrollEvent {
                position,
                delta: ScrollDelta::Pixels(point(px(-80.), px(0.))),
                modifiers: Modifiers {
                    shift: true,
                    ..Default::default()
                },
                ..Default::default()
            }
            .to_platform_input(),
            cx,
        );
        w.render_frame(cx);
        let shifted = w.find(("usage-model-value", 0usize)).bounds();
        let shifted_header = w.find("usage-model-header").bounds();
        assert!((shifted_header.top() - header.top()).abs() < px(1.));
        assert!(
            (shifted_header.left() - header.left() - (shifted.left() - after.left())).abs()
                < px(1.),
            "header and rows must share the same horizontal offset"
        );
        assert!(
            shifted.left() < after.left() - px(30.),
            "Shift+wheel must scroll horizontally"
        );
        assert!(
            (shifted.top() - after.top()).abs() < px(1.),
            "horizontal wheel must preserve the vertical position"
        );
    })
    .unwrap();
}
