use super::view::BrowserPage;
use crate::{backend, theme};
use gpui_kit::{
    px, size,
    test::{TestAppContextExt, TestWindowExt},
    AnyWindowHandle, AppContext, Bounds, ElementId, Entity, TestAppContext, WindowBounds,
    WindowOptions,
};
use std::time::Duration;

async fn open(cx: &mut TestAppContext, width: f32) -> (AnyWindowHandle, Entity<BrowserPage>) {
    let pair = cx.update(|cx| {
        gpui_kit::init(cx);
        theme::init(cx);
        cx.set_reduce_motion(true);
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(width), px(900.)),
                    cx,
                ))),
                ..Default::default()
            },
            cx,
            |w, cx| {
                theme::attach(w, cx);
                cx.new(|cx| BrowserPage::new(w, cx))
            },
        )
        .unwrap()
    });
    settled(cx, pair.0, &pair.1).await;
    pair
}
async fn settled(cx: &mut TestAppContext, h: AnyWindowHandle, page: &Entity<BrowserPage>) {
    let p = page.clone();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| !p.read(cx).busy)
        .await;
    cx.update_window(h, |_, w, cx| w.render_frame(cx)).unwrap();
}
fn option(value: &'static str) -> ElementId {
    ElementId::NamedChild(
        ElementId::from("browser-approval").into(),
        format!("option-{value}").into(),
    )
}
#[gpui_kit::test]
async fn original_three_cards_and_select_save_same_backend_contract(cx: &mut TestAppContext) {
    let (h, page) = open(cx, 1100.).await;
    cx.update_window(h, |_, w, cx| {
        let content = w.find("browser-content").bounds();
        assert_eq!(content.size.width, px(700.));
        assert!((f32::from(content.center().x) - 550.).abs() < 1.);
        let options = w.find("browser-options").bounds();
        let blocked = w.find("browser-blocked").bounds();
        let allowed = w.find("browser-allowed").bounds();
        assert_eq!(options.left(), blocked.left());
        assert_eq!(blocked.size.width, allowed.size.width);
        assert_eq!(blocked.top() - options.bottom(), px(20.));
        assert_eq!(allowed.top() - blocked.bottom(), px(20.));
        assert!(w.try_find("browser-reload").is_none());
        assert!(w.try_find("browser-ask").is_none());
        assert_eq!(w.find("browser-blocked-add").disabled(), Some(true));
        w.click("browser-enabled", cx);
    })
    .unwrap();
    settled(cx, h, &page).await;
    cx.update_window(h, |_, w, cx| {
        let saved = backend::test_services(cx)
            .settings
            .browser_settings()
            .unwrap();
        assert!(!saved.enabled);
        assert!(saved.screenshots_enabled);
        w.click("browser-screenshots", cx);
    })
    .unwrap();
    settled(cx, h, &page).await;
    cx.update_window(h, |_, w, cx| {
        w.click("browser-approval", cx);
        w.render_frame(cx);
        w.click(option("ask"), cx);
    })
    .unwrap();
    settled(cx, h, &page).await;
    cx.update_window(h, |_, w, cx| {
        let saved = backend::test_services(cx)
            .settings
            .browser_settings()
            .unwrap();
        assert!(saved.require_approval);
        assert!(!saved.screenshots_enabled);
        assert!(!saved.enabled);
        w.click("browser-approval", cx);
        w.render_frame(cx);
        w.click(option("inherit"), cx);
    })
    .unwrap();
    settled(cx, h, &page).await;
    cx.update_window(h, |_, _, cx| {
        assert!(
            !backend::test_services(cx)
                .settings
                .browser_settings()
                .unwrap()
                .require_approval
        )
    })
    .unwrap();
}
#[gpui_kit::test]
async fn enter_validates_retains_failed_draft_deduplicates_and_removes(cx: &mut TestAppContext) {
    let (h, page) = open(cx, 1000.).await;
    cx.update_window(h, |_, w, cx| {
        w.click("browser-blocked-input", cx);
        w.input("https://bad.example/path", cx);
        w.press("enter", cx);
    })
    .unwrap();
    settled(cx, h, &page).await;
    cx.update_window(h, |_, w, cx| {
        assert!(w.find("browser-error").visible());
        assert_eq!(
            page.read(cx).blocked.read(cx).value(),
            "https://bad.example/path"
        );
        assert!(backend::test_services(cx)
            .settings
            .browser_settings()
            .unwrap()
            .blocked_domains
            .is_empty());
        w.click("browser-blocked-input", cx);
        w.press("ctrl-a", cx);
        w.input(" EXAMPLE.com. ", cx);
        w.press("enter", cx);
    })
    .unwrap();
    settled(cx, h, &page).await;
    cx.update_window(h, |_, w, cx| {
        assert!(page.read(cx).error.is_none());
        assert!(page.read(cx).blocked.read(cx).value().is_empty());
        assert_eq!(
            backend::test_services(cx)
                .settings
                .browser_settings()
                .unwrap()
                .blocked_domains,
            ["example.com"]
        );
        w.click("browser-blocked-input", cx);
        w.input("example.com", cx);
        w.click("browser-blocked-add", cx);
    })
    .unwrap();
    settled(cx, h, &page).await;
    cx.update_window(h, |_, w, cx| {
        assert_eq!(
            backend::test_services(cx)
                .settings
                .browser_settings()
                .unwrap()
                .blocked_domains
                .len(),
            1
        );
        w.click("browser-allowed-input", cx);
        w.input("rust-lang.org", cx);
        w.press("enter", cx);
    })
    .unwrap();
    settled(cx, h, &page).await;
    cx.update_window(h, |_, w, cx| {
        let saved = backend::test_services(cx)
            .settings
            .browser_settings()
            .unwrap();
        assert_eq!(saved.allowed_domains, ["rust-lang.org"]);
        assert_eq!(saved.blocked_domains, ["example.com"]);
        w.click(("browser-blocked-remove", 0usize), cx);
    })
    .unwrap();
    settled(cx, h, &page).await;
    cx.update_window(h, |_, w, cx| {
        assert!(backend::test_services(cx)
            .settings
            .browser_settings()
            .unwrap()
            .blocked_domains
            .is_empty());
        page.update(cx, |p, cx| p.load(w, cx));
    })
    .unwrap();
    settled(cx, h, &page).await;
    cx.update_window(h, |_, _, cx| {
        assert_eq!(
            page.read(cx).value.as_ref().unwrap().allowed_domains,
            ["rust-lang.org"]
        )
    })
    .unwrap();
}
#[gpui_kit::test]
async fn narrow_form_keeps_add_button_and_select_inside_cards(cx: &mut TestAppContext) {
    let (h, _) = open(cx, 440.).await;
    cx.update_window(h, |_, w, cx| {
        for id in [
            "browser-content",
            "browser-options",
            "browser-blocked",
            "browser-allowed",
            "browser-approval",
            "browser-blocked-add",
            "browser-allowed-add",
        ] {
            let b = w.find(id).bounds();
            assert!(b.right() <= px(440.), "{id} overflowed");
            assert!(b.left() >= px(0.));
        }
        assert!(w.find("browser-blocked-input").bounds().size.width > px(150.));
        w.click("browser-blocked-input", cx);
        w.input("   ", cx);
        w.render_frame(cx);
        assert_eq!(w.find("browser-blocked-add").disabled(), Some(true));
    })
    .unwrap();
}
