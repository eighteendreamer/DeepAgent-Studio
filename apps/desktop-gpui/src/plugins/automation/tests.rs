use super::{model, view::AutomationPage};
use crate::{backend, theme};
use gpui_kit::{
    component::WindowExt,
    px, size,
    test::{TestAppContextExt, TestWindowExt},
    AnyWindowHandle, AppContext, Bounds, Entity, TestAppContext, WindowBounds, WindowOptions,
};
use std::{fs, time::Duration};
async fn open(cx: &mut TestAppContext, width: f32) -> (AnyWindowHandle, Entity<AutomationPage>) {
    let pair = cx.update(|cx| {
        gpui_kit::init(cx);
        theme::init(cx);
        cx.set_reduce_motion(true);
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(width), px(850.)),
                    cx,
                ))),
                ..Default::default()
            },
            cx,
            |w, cx| {
                theme::attach(w, cx);
                cx.new(|cx| AutomationPage::new(w, cx))
            },
        )
        .unwrap()
    });
    loaded(cx, pair.0, &pair.1).await;
    pair
}
async fn loaded(cx: &mut TestAppContext, h: AnyWindowHandle, page: &Entity<AutomationPage>) {
    let p = page.clone();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        !p.read(cx).loading && p.read(cx).busy.is_none()
    })
    .await;
}
#[gpui_kit::test]
async fn original_empty_layout_help_and_quick_template_create_real_task(cx: &mut TestAppContext) {
    let (h, page) = open(cx, 1300.).await;
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        let empty = w.find("automation-empty").bounds();
        assert!((f32::from(empty.center().x) - 650.).abs() < 2.);
        assert!(w.find("automation-new").bounds().left() > px(900.));
        assert!(
            w.find("automation-weeklyReview").bounds().left()
                > w.find("automation-dailyBriefing").bounds().left()
        );
        assert!(w.try_find("automation-tasks").is_none());
        w.click("automation-help", cx);
        w.render_frame(cx);
        assert!(w.find("automation-help-dialog").visible());
        w.press("escape", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(5), |w, cx| !w.has_active_dialog(cx))
        .await;
    cx.update_window(h, |_, w, cx| {
        w.click("automation-dailyBriefing", cx);
    })
    .unwrap();
    loaded(cx, h, &page).await;
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.find("automation-tasks").visible());
        assert!(w.try_find("automation-empty").is_none());
        let s = backend::test_services(cx);
        let tasks = backend::automation::list(&s).unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].cron, "0 9 * * *");
        assert!(tasks[0].recurring);
        assert_eq!(
            tasks[0].prompt,
            model::text("prompts.dailyBriefing").as_ref()
        );
        assert!(tasks[0].next_run_at.is_some());
    })
    .unwrap();
}
#[gpui_kit::test]
async fn templates_modal_and_two_click_delete_match_original(cx: &mut TestAppContext) {
    let (h, page) = open(cx, 680.).await;
    cx.update_window(h, |_, w, cx| {
        w.click("automation-templates", cx);
        w.render_frame(cx);
        assert!(w.find("automation-template-dialog").visible());
        w.click("automation-template-create-projectMonitoring", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, cx| !w.has_active_dialog(cx))
        .await;
    loaded(cx, h, &page).await;
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        let task = page.read(cx).tasks[0].clone();
        assert_eq!(task.cron, "0 18 * * 1-5");
        assert!(w.find("automation-tasks").bounds().size.width <= px(672.));
        w.click(format!("automation-delete-{}", task.id), cx);
        w.render_frame(cx);
        assert_eq!(
            page.read(cx).pending_delete.as_deref(),
            Some(task.id.as_str())
        );
        assert_eq!(
            backend::automation::list(&backend::test_services(cx))
                .unwrap()
                .len(),
            1
        );
        assert!(
            !w.has_active_dialog(cx),
            "old page uses a second click, not another modal"
        );
        w.click(format!("automation-delete-{}", task.id), cx);
    })
    .unwrap();
    loaded(cx, h, &page).await;
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.find("automation-empty").visible());
        assert!(backend::automation::list(&backend::test_services(cx))
            .unwrap()
            .is_empty());
    })
    .unwrap();
}
#[gpui_kit::test]
async fn real_dropdown_custom_validation_retains_input_and_recurring_toggle(
    cx: &mut TestAppContext,
) {
    let (h, page) = open(cx, 1060.).await;
    cx.update_window(h, |_, w, cx| {
        w.click("automation-new", cx);
        w.within("popup-menu").click(1usize, cx);
        w.render_frame(cx);
        assert!(w.find("automation-custom-dialog").visible());
        assert_eq!(w.find("automation-custom-submit").disabled(), Some(true));
        w.click("automation-prompt", cx);
        w.input("  只执行一次的事项  ", cx);
        w.click("automation-cron", cx);
        w.press("ctrl-a", cx);
        w.input("bad", cx);
    })
    .unwrap();
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        w.click("automation-custom-submit", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(5), |w, _| {
        w.try_find("automation-custom-error").is_some()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        assert!(w.has_active_dialog(cx));
        assert!(backend::automation::list(&backend::test_services(cx))
            .unwrap()
            .is_empty());
        w.click("automation-cron", cx);
        w.press("ctrl-a", cx);
        w.input("0 9 * * 1-5", cx);
        w.click("automation-recurring", cx);
    })
    .unwrap();
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        w.click("automation-custom-submit", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, cx| !w.has_active_dialog(cx))
        .await;
    loaded(cx, h, &page).await;
    cx.update_window(h, |_, _, cx| {
        let tasks = backend::automation::list(&backend::test_services(cx)).unwrap();
        assert_eq!(tasks.len(), 1);
        assert_eq!(tasks[0].prompt, "只执行一次的事项");
        assert!(!tasks[0].recurring);
    })
    .unwrap();
}
#[gpui_kit::test]
async fn corrupt_document_is_an_error_then_retry_recovers_without_creating_tasks(
    cx: &mut TestAppContext,
) {
    let (h, page) = open(cx, 1060.).await;
    cx.update_window(h, |_, w, cx| {
        let s = backend::test_services(cx);
        let dir = s.db.data_root().join(".deepagent");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("scheduled-tasks.json"), "{bad").unwrap();
        page.update(cx, |p, cx| p.load(w, cx));
    })
    .unwrap();
    loaded(cx, h, &page).await;
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.find("automation-error").visible());
        assert!(w.try_find("automation-empty").is_none());
        let s = backend::test_services(cx);
        fs::write(
            s.db.data_root().join(".deepagent/scheduled-tasks.json"),
            r#"{"tasks":[]}"#,
        )
        .unwrap();
        w.click("automation-retry", cx);
    })
    .unwrap();
    loaded(cx, h, &page).await;
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.find("automation-empty").visible());
        assert!(page.read(cx).error.is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn custom_cancel_resets_original_defaults_and_limits_utf16_without_splitting_emoji(
    cx: &mut TestAppContext,
) {
    let (h, page) = open(cx, 1060.).await;
    cx.update_window(h, |_, w, cx| {
        super::custom::open(page.downgrade(), w, cx);
        w.render_frame(cx);
        w.click("automation-prompt", cx);
        w.input(&"😀".repeat(2001), cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(5), |w, cx| {
        w.focused_input(cx)
            .is_some_and(|i| i.value(cx).encode_utf16().count() == 4000)
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.click("automation-custom-cancel", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(5), |w, cx| !w.has_active_dialog(cx))
        .await;
    cx.update_window(h, |_, w, cx| {
        super::custom::open(page.downgrade(), w, cx);
        w.render_frame(cx);
        assert!(w.focused_input(cx).unwrap().value(cx).is_empty());
        assert_eq!(w.find("automation-custom-submit").disabled(), Some(true));
        assert_eq!(w.find("automation-recurring").checked(), Some(true));
        assert!(backend::automation::list(&backend::test_services(cx))
            .unwrap()
            .is_empty());
        w.click("automation-cron", cx);
        assert_eq!(
            w.focused_input(cx).unwrap().value(cx).as_ref(),
            "0 9 * * 1-5"
        );
    })
    .unwrap();
}
