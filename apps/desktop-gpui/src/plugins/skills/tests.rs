use super::view::SkillsPage;
use crate::{backend, theme};
use deepagent_app_core::{MarketSearchData, MarketSkill, Pagination};
use gpui_kit::{
    component::WindowExt,
    px, size,
    test::{TestAppContextExt, TestWindowExt},
    AnyWindowHandle, AppContext, Bounds, Entity, TestAppContext, WindowBounds, WindowOptions,
};
use std::time::Duration;
pub(super) async fn open(
    cx: &mut TestAppContext,
    width: f32,
) -> (AnyWindowHandle, Entity<SkillsPage>) {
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
                cx.new(|cx| SkillsPage::new(w, cx))
            },
        )
        .unwrap()
    });
    let page = pair.1.clone();
    cx.wait_for(pair.0, Duration::from_secs(5), |_, cx| !page.read(cx).busy)
        .await;
    pair
}
fn seed(cx: &mut gpui_kit::App) {
    let s = backend::test_services(cx);
    let dir = tempfile::tempdir().unwrap();
    for name in ["alpha", "beta", "gamma"] {
        let path = dir.path().join(name);
        std::fs::create_dir(&path).unwrap();
        std::fs::write(path.join("SKILL.md"), format!("---\nname: {name}\ndescription: Use when asked to search needle-{name}.\n---\n# {name} body\nRead **real markdown**.")).unwrap();
        s.skills
            .registry
            .lock()
            .unwrap()
            .install_from_dir(&path)
            .unwrap();
    }
}
#[gpui_kit::test]
async fn installed_layout_search_and_drawer_load_real_shared_body(cx: &mut TestAppContext) {
    let (h, page) = open(cx, 1300.).await;
    cx.update_window(h, |_, w, cx| {
        seed(cx);
        page.update(cx, |p, cx| p.load(false, w, cx));
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(5), |_, cx| !page.read(cx).busy)
        .await;
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        let a = w.find("skill-open-alpha").bounds();
        let b = w.find("skill-open-beta").bounds();
        assert_eq!(a.top(), b.top());
        assert!(b.left() > a.right());
        assert!(w.find("skills-search").bounds().size.width <= px(256.));
        w.click("skill-open-alpha", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(5), |_, cx| {
        page.read(cx).detail_body.is_some()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        assert!(page
            .read(cx)
            .detail_body
            .as_ref()
            .unwrap()
            .contains("alpha body"));
        assert_eq!(w.find("skill-detail").bounds().size.width, px(560.));
        let list_before = w.find("skill-open-alpha").bounds();
        w.press("escape", cx);
        assert!(!page.read(cx).drawer_open);
        assert_eq!(
            w.find("skill-open-alpha").bounds(),
            list_before,
            "drawer must not reflow list"
        );
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(5), |w, _| {
        w.try_find("skill-detail").is_none()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.click("skills-search", cx);
        w.input("needle-beta", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(5), |w, _| {
        w.try_find("skill-open-alpha").is_none()
    })
    .await;
    cx.update_window(h, |_, w, _| assert!(w.find("skill-open-beta").visible()))
        .unwrap();
}
#[gpui_kit::test]
async fn narrow_list_stacks_and_uninstall_updates_shared_list(cx: &mut TestAppContext) {
    let (h, page) = open(cx, 640.).await;
    cx.update_window(h, |_, w, cx| {
        seed(cx);
        page.update(cx, |p, cx| p.load(false, w, cx));
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(5), |_, cx| !page.read(cx).busy)
        .await;
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        assert!(
            w.find("skill-open-beta").bounds().top() > w.find("skill-open-alpha").bounds().bottom()
        );
        w.hover("skill-tile-alpha", cx);
        w.click("skill-remove-alpha", cx);
        assert!(!w.has_active_dialog(cx));
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(5), |_, cx| !page.read(cx).busy)
        .await;
    cx.update(|cx| assert!(!page.read(cx).items.iter().any(|s| s.id == "alpha")));
}
fn market(id: &str) -> MarketSkill {
    MarketSkill {
        id: id.into(),
        name: id.into(),
        author: "fixture".into(),
        description: "fixture".into(),
        github_url: "https://github.com/fixture/fixture/tree/main/skill".into(),
        skill_url: "https://skillsmp.com".into(),
        stars: 12,
        updated_at: 0,
    }
}
#[gpui_kit::test]
async fn market_discards_stale_responses_and_deduplicates_pagination(cx: &mut TestAppContext) {
    let (h, page) = open(cx, 1300.).await;
    cx.update_window(h, |_, w, cx| {
        page.update(cx, |p, cx| {
            p.market = true;
            p.market_epoch = 7;
            let data = |ids: &[&str]| MarketSearchData {
                skills: ids.iter().map(|id| market(id)).collect(),
                pagination: Pagination {
                    page: 1,
                    limit: 24,
                    total: 1, // The live provider can under-report its total.
                    has_next: true,
                    has_prev: false,
                },
            };
            p.apply_market(6, Ok(data(&["stale"])));
            assert!(p.market_items.is_empty());
            p.apply_market(7, Ok(data(&["a", "b"])));
            p.apply_market(7, Ok(data(&["b", "c"])));
            assert_eq!(p.market_items.len(), 3);
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.find("market-card-a").visible());
        assert_eq!(
            w.find("skills-market-more").label(),
            Some("加载更多（已加载 3 项）")
        );
        assert_eq!(
            w.find("market-card-a").bounds().top(),
            w.find("market-card-c").bounds().top()
        );
        w.click("skills-installed", cx);
        page.update(cx, |p, _| {
            p.apply_market(7, Err("stale error".into()));
            assert!(p.market_error.is_none());
        });
    })
    .unwrap();
}
