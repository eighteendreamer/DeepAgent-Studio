use super::view::{ResourcesPage, Transfer};
use crate::{
    backend::resources::{Resource, Roots},
    theme,
};
use gpui_kit::{
    component::WindowExt,
    px, size,
    test::{TestAppContextExt, TestWindowExt},
    AnyWindowHandle, App, AppContext, Bounds, Entity, TestAppContext, WindowBounds, WindowOptions,
};
use std::time::Duration;

async fn open(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<ResourcesPage>) {
    let pair = cx.update(|cx| {
        gpui_kit::init(cx);
        theme::init(cx);
        cx.set_reduce_motion(true);
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1100.), px(1000.)),
                    cx,
                ))),
                ..Default::default()
            },
            cx,
            |w, cx| {
                theme::attach(w, cx);
                cx.new(|cx| ResourcesPage::new(w, cx))
            },
        )
        .unwrap()
    });
    let page = pair.1.clone();
    cx.wait_for(pair.0, Duration::from_secs(5), |_, cx| !page.read(cx).busy)
        .await;
    pair
}
fn resource(id: &str, installed: bool) -> Resource {
    Resource {
        id: id.into(),
        name: id.into(),
        version: "1.0".into(),
        capability: "node".into(),
        family: "node".into(),
        size_bytes: 55 * 1024 * 1024,
        installed,
        is_default: installed,
        managed_installed: installed,
        system_available: false,
        system_version: None,
        maintenance: None,
        installed_version: installed.then(|| "1.0".into()),
        actual_size_bytes: installed.then_some(55 * 1024 * 1024),
        available_for_platform: true,
        checksum_pinned: false,
        install_path: installed.then(|| "D:/synthetic/runtime/node.exe".into()),
        install_source: installed.then(|| "active".into()),
    }
}
fn seed(page: &Entity<ResourcesPage>, cx: &mut App) {
    page.update(cx, |p, cx| {
        p.items = vec![resource("installed", true), resource("download", false)];
        p.roots = Some(Roots {
            active_root: "D:/synthetic/runtimes".into(),
            fallback_roots: vec!["D:/synthetic/legacy".into()],
        });
        cx.notify();
    });
}

#[gpui_kit::test]
async fn resource_layout_and_installed_menu_follow_original(cx: &mut TestAppContext) {
    let (h, page) = open(cx).await;
    cx.update_window(h, |_, w, cx| {
        seed(&page, cx);
        w.render_frame(cx);
        let header = w.find("resource-header").bounds();
        let refresh = w.find("resource-refresh").bounds();
        let toolbar = w.find("resource-toolbar").bounds();
        let search = w.find("resource-search").bounds();
        assert!(refresh.top() >= header.top() && refresh.bottom() <= header.bottom());
        assert!(search.left() > toolbar.center().x);
        assert!(w.find("resource-row-installed").bounds().size.height <= px(72.));
        assert_eq!(
            w.find("resource-reveal-installed").label(),
            Some("定位文件")
        );
        assert!(w.try_find("resource-uninstall-installed").is_none());
        w.click("resource-more-installed", cx);
        assert!(w.find("popup-menu").visible());
        w.within("popup-menu").click(0usize, cx);
        assert!(w.has_active_dialog(cx));
        w.click("confirmation-cancel", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(5), |w, cx| !w.has_active_dialog(cx))
        .await;
    cx.update_window(h, |_, w, cx| {
        assert!(page.read(cx).items[0].installed);
        w.click(("resource-filter", 1usize), cx);
        assert!(w.try_find("resource-install-download").is_none());
        w.click(("resource-filter", 0usize), cx);
        w.click("resource-search", cx);
        w.input("download", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(5), |w, _| {
        w.try_find("resource-row-installed").is_none()
    })
    .await;
}

#[gpui_kit::test]
async fn progress_uses_one_button_until_install_ack_then_two_actions(cx: &mut TestAppContext) {
    let (h, page) = open(cx).await;
    cx.update_window(h, |_, w, cx| {
        seed(&page, cx);
        w.render_frame(cx);
        let before = w.find("resource-row-download").bounds().size.height;
        page.update(cx, |p, cx| {
            p.transfers.insert("download".into(), Transfer::default());
            p.progress("download", 37, Some(100), w, cx);
            cx.notify();
        });
        w.render_frame(cx);
        assert_eq!(
            w.find("resource-cancel-download").label(),
            Some("取消下载 download，37%")
        );
        assert_eq!(w.find("resource-row-download").bounds().size.height, before);
        assert!(w.try_find("resource-progress-download").is_none());
        page.update(cx, |p, cx| {
            p.progress("download", 100, Some(100), w, cx);
            cx.notify();
        });
        w.render_frame(cx);
        assert_eq!(
            w.find("resource-cancel-download").label(),
            Some("取消下载 download，100%")
        );
        assert!(
            w.try_find("resource-reveal-download").is_none(),
            "download complete is not installed"
        );
        w.click(("resource-filter", 2usize), cx);
        assert!(
            w.try_find("resource-row-download").is_none(),
            "active downloads are excluded from not installed"
        );
        w.click(("resource-filter", 3usize), cx);
        assert!(w.find("resource-cancel-download").visible());
        w.click(("resource-filter", 0usize), cx);
        page.update(cx, |p, cx| {
            p.finished("download", Ok(resource("download", true)), w, cx);
            cx.notify();
        });
        w.render_frame(cx);
        assert!(w.try_find("resource-cancel-download").is_none());
        assert!(w.find("resource-reveal-download").visible());
        assert!(w.find("resource-more-download").visible());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn download_click_starts_directly_and_backend_failure_offers_retry(cx: &mut TestAppContext) {
    let (h, page) = open(cx).await;
    cx.update_window(h, |_, w, cx| {
        seed(&page, cx);
        w.render_frame(cx);
        // This synthetic id is rejected by the real RuntimeService before any network access.
        w.click("resource-install-download", cx);
        assert!(!w.has_active_dialog(cx));
        assert!(page.read(cx).transfers.contains_key("download"));
        assert_eq!(
            w.find("resource-cancel-download").label(),
            Some("取消下载 download，…")
        );
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(5), |_, cx| {
        page.read(cx).failed.contains("download")
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        assert_eq!(w.find("resource-install-download").label(), Some("重试"));
        assert_eq!(w.find("resource-status-download").label(), Some("安装失败"));
    })
    .unwrap();
}

#[gpui_kit::test]
async fn more_menu_uninstalls_only_the_test_managed_model(cx: &mut TestAppContext) {
    let (h, page) = open(cx).await;
    let file = cx
        .update_window(h, |_, w, cx| {
            let services = crate::backend::test_services(cx);
            let dir = services.ext.runtime.install_root().join("speech/models");
            std::fs::create_dir_all(&dir).unwrap();
            let file = dir.join("ggml-base.bin");
            std::fs::write(&file, b"synthetic model; never loaded for inference").unwrap();
            page.update(cx, |p, cx| p.load(false, w, cx));
            file
        })
        .unwrap();
    cx.wait_for(h, Duration::from_secs(5), |_, cx| !page.read(cx).busy)
        .await;
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        assert!(file.exists());
        w.click("resource-search", cx);
        w.input("whisper base", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(5), |w, _| {
        w.try_find("resource-more-whisper-base")
            .is_some_and(|b| b.visible())
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.click("resource-more-whisper-base", cx);
        w.within("popup-menu").click(0usize, cx);
        w.click("confirmation-confirm", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(5), |_, cx| {
        !page.read(cx).busy && !file.exists()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        assert!(w.find("resource-install-whisper-base").visible());
        assert!(w.try_find("resource-more-whisper-base").is_none());
    })
    .unwrap();
}
