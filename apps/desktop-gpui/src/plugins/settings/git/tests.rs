use super::{model::GitPreferences, view::GitPage};
use crate::{backend, theme};
use gpui_kit::{
    component::WindowExt,
    px, size,
    test::{TestAppContextExt, TestWindowExt},
    AnyWindowHandle, AppContext, Bounds, Entity, TestAppContext, WindowBounds, WindowOptions,
};
use std::time::Duration;

async fn open(
    cx: &mut TestAppContext,
    width: f32,
    height: f32,
) -> (AnyWindowHandle, Entity<GitPage>) {
    let pair = cx.update(|cx| {
        gpui_kit::init(cx);
        theme::init(cx);
        cx.set_reduce_motion(true);
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(width), px(height)),
                    cx,
                ))),
                ..Default::default()
            },
            cx,
            |w, cx| {
                theme::attach(w, cx);
                cx.new(|cx| GitPage::new(w, cx))
            },
        )
        .unwrap()
    });
    ready(cx, pair.0, &pair.1).await;
    pair
}
async fn ready(cx: &mut TestAppContext, h: AnyWindowHandle, page: &Entity<GitPage>) {
    let p = page.clone();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| !p.read(cx).busy)
        .await;
    cx.update_window(h, |_, w, cx| w.render_frame(cx)).unwrap();
}

#[gpui_kit::test]
async fn original_card_components_save_all_fields_with_unified_notification(
    cx: &mut TestAppContext,
) {
    let (h, page) = open(cx, 1100., 900.).await;
    cx.update_window(h, |_, w, cx| {
        assert_eq!(w.find("git-content").bounds().size.width, px(700.));
        assert_eq!(w.find("git-prefix").bounds().size.width, px(220.));
        assert!((w.find("git-content").bounds().center().x - px(550.)).abs() < px(1.));
        assert!(
            w.find("git-prefix-row").bounds().bottom() <= w.find("git-confirm-row").bounds().top()
        );
        assert!(
            w.find("git-confirm-row").bounds().bottom() <= w.find("git-stage-row").bounds().top()
        );
        assert!(w.try_find("git-reload").is_none());
        assert!(w.try_find("git-saved").is_none());
        w.click("git-prefix", cx);
        w.press("ctrl-a", cx);
        w.input(" feature ", cx);
        w.click("git-confirm-push", cx);
        w.click("git-stage-all", cx);
        w.click("git-instructions-field", cx);
        w.input("提交信息使用中文\n首行不超过 50 个字。", cx);
        assert_eq!(
            backend::test_services(cx)
                .ui_preferences::<GitPreferences>("git")
                .unwrap(),
            GitPreferences::default()
        );
        w.click("git-save", cx);
    })
    .unwrap();
    ready(cx, h, &page).await;
    cx.update_window(h, |_, w, cx| {
        let saved = backend::test_services(cx)
            .ui_preferences::<GitPreferences>("git")
            .unwrap();
        assert_eq!(saved.branch_prefix, "feature/");
        assert!(!saved.confirm_before_push && saved.batch_stage_all);
        assert_eq!(
            saved.commit_instructions,
            "提交信息使用中文\n首行不超过 50 个字。"
        );
        assert!(w.try_find("git-saved").is_none());
        assert_eq!(w.notifications(cx).len(), 1);
        assert_eq!(page.read(cx).prefix.read(cx).value(), "feature/");
        w.click("git-prefix", cx);
        w.input("next", cx);
        assert_eq!(
            backend::test_services(cx)
                .ui_preferences::<GitPreferences>("git")
                .unwrap(),
            saved
        );
    })
    .unwrap();
    let (_, fresh) = open(cx, 1100., 900.).await;
    cx.update(|cx| {
        assert_eq!(fresh.read(cx).prefix.read(cx).value(), "feature/");
        assert_eq!(
            fresh.read(cx).instructions.read(cx).value(),
            "提交信息使用中文\n首行不超过 50 个字。"
        );
        assert!(!fresh.read(cx).value.confirm_before_push && fresh.read(cx).value.batch_stage_all);
    });
}

#[gpui_kit::test]
async fn edits_during_background_save_stay_editable_and_are_not_overwritten(
    cx: &mut TestAppContext,
) {
    let (h, page) = open(cx, 1100., 900.).await;
    cx.update_window(h, |_, w, cx| {
        w.click("git-prefix", cx);
        w.press("ctrl-a", cx);
        w.input("first", cx);
        w.click("git-save", cx);
        assert!(page.read(cx).busy);
        w.render_frame(cx);
        assert_ne!(w.find("git-prefix").disabled(), Some(true));
        w.click("git-prefix", cx);
        w.press("ctrl-a", cx);
        w.input("second", cx);
        w.click("git-stage-all", cx);
    })
    .unwrap();
    ready(cx, h, &page).await;
    cx.update_window(h, |_, w, cx| {
        assert_eq!(page.read(cx).prefix.read(cx).value(), "second");
        assert!(page.read(cx).value.batch_stage_all);
        assert!(w.try_find("git-saved").is_none());
        let saved = backend::test_services(cx)
            .ui_preferences::<GitPreferences>("git")
            .unwrap();
        assert_eq!(saved.branch_prefix, "first/");
        assert!(!saved.batch_stage_all);
        assert_eq!(w.notifications(cx).len(), 1);
        w.click("git-save", cx);
    })
    .unwrap();
    ready(cx, h, &page).await;
    cx.update_window(h, |_, w, cx| {
        let saved = backend::test_services(cx)
            .ui_preferences::<GitPreferences>("git")
            .unwrap();
        assert_eq!(saved.branch_prefix, "second/");
        assert!(saved.batch_stage_all);
        assert!(w.try_find("git-saved").is_none());
        assert_eq!(w.notifications(cx).len(), 2);
    })
    .unwrap();
}

#[gpui_kit::test]
async fn short_narrow_window_keeps_save_visible_and_fields_inside_card(cx: &mut TestAppContext) {
    let (h, _) = open(cx, 440., 400.).await;
    cx.update_window(h, |_, w, _| {
        let content = w.find("git-content").bounds();
        assert!(content.right() <= px(408.) && content.left() >= px(32.));
        assert!(w.find("git-save").visible());
        assert!(w.find("git-save").bounds().bottom() <= px(368.));
        let prefix = w.find("git-prefix").bounds();
        let card = w.find("git-options").bounds();
        assert!(prefix.left() >= card.left() && prefix.right() <= card.right());
        assert!(w.find("git-scroll").bounds().size.height < card.size.height);
    })
    .unwrap();
}

#[gpui_kit::test]
async fn corrupt_load_can_retry_and_failed_write_preserves_draft(cx: &mut TestAppContext) {
    cx.update(|cx| {
        backend::test_services(cx)
            .save_ui_preferences("git", &"invalid fixture")
            .unwrap()
    });
    let (h, page) = open(cx, 1100., 900.).await;
    cx.update_window(h, |_, w, cx| {
        assert!(w.find("git-error").visible());
        assert_eq!(w.find("git-save").disabled(), Some(true));
        backend::test_services(cx)
            .save_ui_preferences("git", &GitPreferences::default())
            .unwrap();
        w.click("git-load-retry", cx);
    })
    .unwrap();
    ready(cx, h, &page).await;
    cx.update_window(h, |_, w, cx| {
        backend::test_services(cx).db.with_conn(|c| {
            c.execute_batch("CREATE TRIGGER reject_git BEFORE INSERT ON documents WHEN NEW.collection='native_ui_preferences_v1' AND NEW.id='git' BEGIN SELECT RAISE(FAIL,'fixture rejected git write'); END;").unwrap();
            Ok(())
        }).unwrap();
        w.click("git-prefix", cx); w.press("ctrl-a", cx); w.input("keep-me", cx);
        w.click("git-instructions-field", cx); w.input("保留草稿", cx);
        w.click("git-save", cx);
    }).unwrap();
    ready(cx, h, &page).await;
    cx.update_window(h, |_, w, cx| {
        assert_eq!(page.read(cx).prefix.read(cx).value(), "keep-me");
        assert_eq!(page.read(cx).instructions.read(cx).value(), "保留草稿");
        assert!(page
            .read(cx)
            .error
            .as_ref()
            .unwrap()
            .contains("fixture rejected git write"));
        assert!(w.try_find("git-saved").is_none());
        assert_eq!(w.notifications(cx).len(), 1);
        assert_eq!(
            backend::test_services(cx)
                .ui_preferences::<GitPreferences>("git")
                .unwrap(),
            GitPreferences::default()
        );
        backend::test_services(cx)
            .db
            .with_conn(|c| {
                c.execute_batch("DROP TRIGGER reject_git;").unwrap();
                Ok(())
            })
            .unwrap();
        w.click("git-save", cx);
    })
    .unwrap();
    ready(cx, h, &page).await;
    cx.update_window(h, |_, w, cx| {
        assert!(w.try_find("git-saved").is_none());
        assert_eq!(w.notifications(cx).len(), 2);
    })
    .unwrap();
}
