//! Opt-in CPU frame benchmark. Uses only an in-memory synthetic ledger;
//! timings include Kit test observation, not GPU presentation or screen capture.
use gpui_kit::{
    test::{TestAppContextExt, TestWindowExt},
    AppContext, TestAppContext,
};
use std::time::{Duration, Instant};

fn report(label: &str, mut samples: Vec<f64>) {
    samples.sort_by(f64::total_cmp);
    eprintln!(
        "PERF {label}: n={} p50={:.2}ms p95={:.2}ms",
        samples.len(),
        samples[samples.len() / 2],
        samples[(samples.len() * 95 / 100).min(samples.len() - 1)]
    );
}

#[gpui_kit::test]
async fn cached_settings_reuse_idle_frames_and_invalidate_on_page_changes(cx: &mut TestAppContext) {
    let (handle, host) = super::tests::open_with_host(cx, 1600.);
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("nav-settings", cx);
        w.within("popup-menu").click(2usize, cx);
    })
    .unwrap();
    let page = cx.update(|cx| {
        host.read(cx).pages["settings.usage"]
            .clone()
            .downcast::<crate::plugins::settings::usage::UsagePage>()
            .unwrap()
    });
    // Drain the first data/geometry updates before checking an incremental frame.
    cx.wait_for(handle, Duration::from_secs(5), |_, cx| {
        page.read(cx).projection_builds >= 2
    })
    .await;
    let before = cx
        .update_window(handle, |_, w, cx| {
            w.render_frame(cx);
            page.read(cx).renders
        })
        .unwrap();
    cx.update_window(handle, |_, w, cx| {
        w.draw(cx).clear(cx);
        assert_eq!(
            page.read(cx).renders,
            before,
            "unchanged settings must reuse the retained subtree"
        );
    })
    .unwrap();
    let builds = cx.update(|cx| page.read(cx).projection_builds);
    page.update(cx, |_, cx| cx.notify());
    cx.update_window(handle, |_, w, cx| {
        w.draw(cx).clear(cx);
        assert!(
            page.read(cx).renders > before,
            "page notifications must invalidate the cache"
        );
        assert_eq!(
            page.read(cx).projection_builds,
            builds,
            "render-only changes must not aggregate the ledger"
        );
        w.click(("usage-period", 7usize), cx);
        assert_eq!(page.read(cx).projection_builds, builds + 1);
    })
    .unwrap();
}

#[gpui_kit::test]
#[ignore = "opt-in benchmark: --ignored --nocapture --test-threads=1"]
async fn settings_cpu_profile(cx: &mut TestAppContext) {
    let handle = super::tests::open_with_height(cx, 1600.);
    cx.update_window(handle,|_,_,cx|{
        let services=crate::backend::test_services(cx);
        let now=jiff::Timestamp::now().as_millisecond();
        services.db.with_conn(|c|{
            c.execute("INSERT INTO sessions(id,title,mode,created_at,updated_at) VALUES ('perf','synthetic','normal',0,0)",[]).unwrap();
            c.execute("WITH RECURSIVE days(n) AS (VALUES(0) UNION ALL SELECT n+1 FROM days WHERE n<364), models(n) AS (VALUES(0) UNION ALL SELECT n+1 FROM models WHERE n<11) INSERT INTO costs(session_id,timestamp,model,input_tokens,output_tokens,cache_hit_tokens,cache_miss_tokens,total_tokens) SELECT 'perf', ?1-days.n*86400000, printf('fixture-%02d',models.n), 1000,200,800,200,1200 FROM days CROSS JOIN models",[now]).unwrap();
            Ok(())
        }).unwrap();
    }).unwrap();
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("nav-settings", cx);
        w.within("popup-menu").click(2usize, cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(10), |w, _| {
        w.find("usage-range-total").label() == Some("432000")
    })
    .await;
    for route in [
        "settings.general",
        "settings.about",
        "settings.appearance",
        "settings.config",
    ] {
        cx.update_window(handle, |_, w, cx| {
            w.click(route, cx); // first mount and font/layout warm-up excluded
        })
        .unwrap();
        let mut navigation = vec![];
        let mut frames = vec![];
        for _ in 0..5 {
            cx.update_window(handle, |_, w, cx| {
                w.click("settings.usage", cx);
                let start = Instant::now();
                w.click(route, cx);
                navigation.push(start.elapsed().as_secs_f64() * 1000.);
                let start = Instant::now();
                w.render_frame(cx);
                frames.push(start.elapsed().as_secs_f64() * 1000.);
            })
            .unwrap();
        }
        report(&format!("navigate/{route}"), navigation);
        report(&format!("frame/{route}"), frames);
    }
    cx.update_window(handle, |_, w, cx| w.click("settings.usage", cx))
        .unwrap();
    let mut frames = vec![];
    let mut idle = vec![];
    let mut hover = vec![];
    let mut click = vec![];
    for i in 0..10 {
        cx.update_window(handle, |_, w, cx| {
            let start = Instant::now();
            w.render_frame(cx);
            frames.push(start.elapsed().as_secs_f64() * 1000.);
            let start = Instant::now();
            w.draw(cx).clear(cx);
            idle.push(start.elapsed().as_secs_f64() * 1000.);
            let start = Instant::now();
            w.hover(("usage-level", (i % 5) as usize), cx);
            hover.push(start.elapsed().as_secs_f64() * 1000.);
            let start = Instant::now();
            w.click(
                ("usage-period", if i % 2 == 0 { 7usize } else { 30usize }),
                cx,
            );
            click.push(start.elapsed().as_secs_f64() * 1000.);
        })
        .unwrap();
    }
    report("frame/usage", frames);
    report("idle/usage", idle);
    report("hover/usage-legend", hover);
    report("click/usage-period", click);
}
