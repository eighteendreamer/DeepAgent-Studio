//! Opt-in CPU layout/paint trace. No user data, GPU timing or persistent telemetry.
use gpui_kit::*;
use std::{sync::LazyLock, time::Instant};

pub(crate) fn frame(route: &'static str, child: impl IntoElement) -> AnyElement {
    static ENABLED: LazyLock<bool> =
        LazyLock::new(|| std::env::var("DEEPAGENT_GPUI_PROFILE").is_ok_and(|v| v == "1"));
    let inner = child.into_any_element();
    if *ENABLED {
        CpuFrame { route, inner }.into_any_element()
    } else {
        inner
    }
}

struct CpuFrame {
    route: &'static str,
    inner: AnyElement,
}
struct FrameTiming {
    start: Instant,
    build: f64,
    layout: f64,
    prepaint: f64,
}
impl Element for CpuFrame {
    type RequestLayoutState = FrameTiming;
    type PrepaintState = ();
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        w: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, FrameTiming) {
        let start = Instant::now();
        let layout = self.inner.request_layout(w, cx);
        (
            layout,
            FrameTiming {
                start,
                build: start.elapsed().as_secs_f64() * 1000.,
                layout: 0.,
                prepaint: 0.,
            },
        )
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        timing: &mut FrameTiming,
        w: &mut Window,
        cx: &mut App,
    ) {
        let start = Instant::now();
        timing.layout = timing.start.elapsed().as_secs_f64() * 1000. - timing.build;
        self.inner.prepaint(w, cx);
        timing.prepaint = start.elapsed().as_secs_f64() * 1000.;
    }
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        timing: &mut FrameTiming,
        _: &mut (),
        w: &mut Window,
        cx: &mut App,
    ) {
        let start = Instant::now();
        self.inner.paint(w, cx);
        let paint = start.elapsed().as_secs_f64() * 1000.;
        eprintln!(
            "GPUI_FRAME route={} cpu_ms={:.3} build_ms={:.3} layout_ms={:.3} prepaint_ms={:.3} paint_ms={:.3}",
            self.route,
            timing.start.elapsed().as_secs_f64() * 1000.,timing.build,timing.layout,timing.prepaint,paint
        );
    }
}
