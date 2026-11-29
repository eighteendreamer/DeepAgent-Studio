use super::{presentation, view::ExtensionsPage};
use crate::{backend, theme};
use deepagent_app_core::CreatePluginDraftDto;
use gpui_kit::{
    component::WindowExt,
    px, size,
    test::{TestAppContextExt, TestWindowExt},
    AnyWindowHandle, AppContext, Bounds, Entity, TestAppContext, WindowBounds, WindowOptions,
};
use std::{fs, time::Duration};

async fn open(cx: &mut TestAppContext, width: f32) -> (AnyWindowHandle, Entity<ExtensionsPage>) {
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
                cx.new(|cx| ExtensionsPage::new(w, cx))
            },
        )
        .unwrap()
    });
    let page = pair.1.clone();
    cx.wait_for(pair.0, Duration::from_secs(10), |_, cx| {
        !page.read(cx).loading
    })
    .await;
    pair
}
fn seed(cx: &mut gpui_kit::App) {
    let s = backend::test_services(cx);
    for name in ["alpha", "beta", "gamma"] {
        backend::plugins::create(
            &s,
            CreatePluginDraftDto {
                name: name.into(),
                description: Some(format!("needle-{name}")),
                directory: None,
                category: Some("Developer Tools".into()),
            },
        )
        .unwrap();
    }
}
async fn loaded(cx: &mut TestAppContext, h: AnyWindowHandle, page: &Entity<ExtensionsPage>) {
    let p = page.clone();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        !p.read(cx).loading && p.read(cx).busy.is_empty()
    })
    .await;
}
#[gpui_kit::test]
async fn list_matches_old_grid_filters_and_switch_does_not_open_detail(cx: &mut TestAppContext) {
    let (h, page) = open(cx, 1300.).await;
    cx.update_window(h, |_, w, cx| {
        seed(cx);
        page.update(cx, |p, cx| p.load(w, cx));
    })
    .unwrap();
    loaded(cx, h, &page).await;
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        let a = w.find("plugin-card-installed-alpha@personal").bounds();
        let b = w.find("plugin-card-installed-beta@personal").bounds();
        assert_eq!(a.top(), b.top());
        assert!(b.left() > a.right());
        w.click("plugin-toggle-installed-alpha@personal", cx);
    })
    .unwrap();
    loaded(cx, h, &page).await;
    cx.update_window(h, |_, w, cx| {
        assert!(page.read(cx).selected.is_none());
        assert!(
            !backend::plugins::detail(&backend::test_services(cx), "alpha@personal")
                .unwrap()
                .0
                .enabled
        );
        w.click("plugins-origin-workspace", cx);
        w.render_frame(cx);
        assert!(w
            .try_find("plugin-open-Developer Tools-alpha@personal")
            .is_none());
        assert!(
            w.find("plugin-open-installed-alpha@personal").visible(),
            "installed section is independent of origin/search, as in Tauri"
        );
        w.click("plugins-origin-all", cx);
        w.click("plugins-search", cx);
        w.input("needle-beta", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(5), |w, _| {
        w.try_find("plugin-open-Developer Tools-alpha@personal")
            .is_none()
    })
    .await;
    cx.update_window(h, |_, w, _| {
        assert!(w
            .find("plugin-open-Developer Tools-beta@personal")
            .visible())
    })
    .unwrap();
}
#[gpui_kit::test]
async fn full_page_detail_back_preserves_search_and_create_is_real_centered_dialog(
    cx: &mut TestAppContext,
) {
    let (h, page) = open(cx, 1300.).await;
    cx.update_window(h, |_, w, cx| {
        seed(cx);
        page.update(cx, |p, cx| p.load(w, cx));
    })
    .unwrap();
    loaded(cx, h, &page).await;
    cx.update_window(h, |_, w, cx| {
        w.click("plugins-search", cx);
        w.input("beta", cx);
    })
    .unwrap();
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        w.click("plugin-open-installed-beta@personal", cx);
    })
    .unwrap();
    let p = page.clone();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        p.read(cx)
            .selected
            .as_ref()
            .is_some_and(|d| d.read(cx).plugin.is_some())
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.find("plugin-detail").bounds().size.width > px(900.));
        let back = w.find("plugin-detail-back").bounds();
        let detail = w.find("plugin-detail").bounds();
        assert!(
            back.left() < detail.left() + px(280.),
            "back action must align with detail content"
        );
        assert!(w.try_find("plugins-search").is_none());
        w.click("plugin-detail-back", cx);
        w.render_frame(cx);
        assert_eq!(page.read(cx).search.read(cx).value().as_ref(), "beta");
        w.click("plugins-create", cx);
        w.render_frame(cx);
        assert!(w.has_active_dialog(cx));
        assert!(w.find("plugin-create-dialog").visible());
        w.click("plugin-create-name", cx);
        w.input("native-created", cx);
    })
    .unwrap();
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        w.click("plugin-create-submit", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, cx| !w.has_active_dialog(cx))
        .await;
    cx.update_window(h, |_, _, cx| {
        assert_eq!(page.read(cx).origin, "personal");
        assert!(
            backend::plugins::detail(&backend::test_services(cx), "native-created@personal")
                .is_ok()
        );
    })
    .unwrap();
}
#[gpui_kit::test]
async fn dependency_disable_and_uninstall_require_confirm_and_cancel_preserves_state(
    cx: &mut TestAppContext,
) {
    let (h, page) = open(cx, 900.).await;
    cx.update_window(h, |_, w, cx| {
        seed(cx);
        let s = backend::test_services(cx);
        let p = s
            .ext
            .plugins()
            .unwrap()
            .read("beta@personal")
            .unwrap()
            .unwrap();
        let path = p.manifest_path.unwrap();
        let mut manifest: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        manifest["dependencies"] = serde_json::json!(["alpha"]);
        fs::write(path, serde_json::to_vec(&manifest).unwrap()).unwrap();
        page.update(cx, |p, cx| p.load(w, cx));
    })
    .unwrap();
    loaded(cx, h, &page).await;
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        w.click("plugin-toggle-installed-alpha@personal", cx);
        w.render_frame(cx);
        assert!(w.find("plugin-confirm-dialog").visible());
        w.click("plugin-confirm-cancel", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(5), |w, cx| !w.has_active_dialog(cx))
        .await;
    cx.update_window(h, |_, w, cx| {
        assert!(
            backend::plugins::detail(&backend::test_services(cx), "alpha@personal")
                .unwrap()
                .0
                .enabled
        );
        w.click("plugin-open-installed-gamma@personal", cx);
    })
    .unwrap();
    let p = page.clone();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        p.read(cx)
            .selected
            .as_ref()
            .is_some_and(|d| d.read(cx).plugin.is_some())
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        w.click("plugin-detail-remove", cx);
        w.render_frame(cx);
        w.click("plugin-confirm-submit", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, cx| !w.has_active_dialog(cx))
        .await;
    cx.update_window(h, |_, _, cx| {
        assert!(page.read(cx).selected.is_none());
        assert!(backend::plugins::detail(&backend::test_services(cx), "gamma@personal").is_err());
    })
    .unwrap();
}
#[gpui_kit::test]
async fn narrow_grid_stacks_and_blocked_install_cannot_mutate_registry(cx: &mut TestAppContext) {
    let (h, page) = open(cx, 640.).await;
    cx.update_window(h, |_, w, cx| {
        seed(cx);
        page.update(cx, |p, cx| p.load(w, cx));
    })
    .unwrap();
    loaded(cx, h, &page).await;
    let invalid = tempfile::tempdir().unwrap();
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        let a = w.find("plugin-card-installed-alpha@personal").bounds();
        let b = w.find("plugin-card-installed-beta@personal").bounds();
        assert!(b.top() > a.bottom());
        assert_eq!(a.left(), b.left());
        super::install::open(invalid.path().to_owned(), false, page.downgrade(), w, cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(5), |w, _| {
        w.try_find("plugin-scan-report").is_some()
            && w.try_find("plugin-install-submit")
                .is_some_and(|b| b.disabled() == Some(true))
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.click("plugin-install-submit", cx);
        assert_eq!(
            backend::plugins::list(&backend::test_services(cx))
                .unwrap()
                .len(),
            3
        );
        w.click("plugin-install-cancel", cx);
    })
    .unwrap();
}
#[gpui_kit::test]
async fn output_styles_are_lazy_real_data_and_back_drops_stale_detail(cx: &mut TestAppContext) {
    let (h, page) = open(cx, 1300.).await;
    cx.update_window(h, |_, w, cx| {
        seed(cx);
        let s = backend::test_services(cx);
        let p = backend::plugins::detail(&s, "alpha@personal").unwrap().0;
        let path = p.manifest_path.unwrap();
        let mut manifest: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        manifest["outputStyles"] = serde_json::json!("./output-styles");
        fs::write(path, serde_json::to_vec(&manifest).unwrap()).unwrap();
        fs::write(std::path::Path::new(p.path.as_ref().unwrap()).join("output-styles/concise.md"), "---\nname: concise\ndescription: fixture style\nforce-for-plugin: true\n---\nUse <literal> & keep **source**.").unwrap();
        page.update(cx, |p, cx| p.load(w, cx));
    }).unwrap();
    loaded(cx, h, &page).await;
    cx.update_window(h, |_, w, cx| {
        let mut summary = page.read(cx).items[0].clone();
        summary.category = Some("unlisted".into());
        summary.keywords = vec!["find-by-keyword".into()];
        assert_eq!(presentation::group(&summary), "Other");
        summary.category = None;
        assert_eq!(presentation::group(&summary), "Developer Tools");
        assert!(presentation::matches(
            &summary,
            "personal",
            "find-by-keyword"
        ));
        assert!(!presentation::matches(
            &summary,
            "workspace",
            "find-by-keyword"
        ));
        w.render_frame(cx);
        w.click("plugin-open-installed-alpha@personal", cx);
    })
    .unwrap();
    let p = page.clone();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        p.read(cx)
            .selected
            .as_ref()
            .is_some_and(|d| !d.read(cx).loading)
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        let detail = page.read(cx).selected.clone().unwrap();
        assert_eq!(detail.read(cx).styles.len(), 1);
        assert_eq!(
            detail.read(cx).plugin.as_ref().unwrap().output_style_count,
            1
        );
        detail.update(cx, |d, cx| {
            d.expanded.insert(0);
            cx.notify();
        });
        // Back while a read is pending; its result must stay with the dropped entity.
        detail.update(cx, |d, cx| d.load(w, cx));
        page.update(cx, |p, cx| p.back(cx));
        w.render_frame(cx);
        assert!(w.find("plugins-search").visible());
        assert!(page.read(cx).selected.is_none());
    })
    .unwrap();
}
