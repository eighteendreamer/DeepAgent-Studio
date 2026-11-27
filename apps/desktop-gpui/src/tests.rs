use gpui_kit::{
    px, size, test::TestWindowExt, AppContext, Bounds, TestAppContext, WindowBounds, WindowOptions,
};

pub(crate) fn enter_about(window: &mut gpui_kit::Window, cx: &mut gpui_kit::App) {
    window.click("nav-settings", cx);
    window.within("popup-menu").click(2usize, cx);
    window.scroll(
        "settings-categories",
        gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(-1800.))),
        cx,
    );
    window.click("settings.about", cx);
}

fn open_about(cx: &mut TestAppContext, width: f32) -> gpui_kit::AnyWindowHandle {
    let handle = cx.update(|cx| {
        gpui_kit::init(cx);
        crate::theme::init(cx);
        cx.set_reduce_motion(true);
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(width), px(1600.)),
                    cx,
                ))),
                ..Default::default()
            },
            cx,
            |window, cx| cx.new(|cx| crate::host::DesktopHost::new(window, cx)),
        )
        .expect("open about host")
        .0
    });
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        enter_about(window, cx);
    })
    .unwrap();
    handle
}

/// Exercise the real plugin mount, Root overlay host and button callbacks.
/// This uses GPUI's test clipboard/browser; it launches no external app.
#[gpui_kit::test]
fn about_plugin_buttons_reach_clipboard_and_browser(cx: &mut TestAppContext) {
    let window = cx.update(|cx| {
        gpui_kit::init(cx);
        crate::theme::init(cx);
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1060.), px(780.)),
                    cx,
                ))),
                ..Default::default()
            },
            cx,
            |window, cx| cx.new(|cx| crate::host::DesktopHost::new(window, cx)),
        )
        .expect("mount production host and about plugin")
        .0
    });

    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        enter_about(window, cx);
        let version = window.find("about-version");
        assert_eq!(
            version.label(),
            Some(concat!("v", env!("DEEPAGENT_PRODUCT_VERSION")))
        );
        window.scroll(
            "about-page",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(-1800.))),
            cx,
        );
        let copy = window.find("about-copy-repository");
        assert!(copy.visible());
        assert!(copy.bounds().size.width > px(0.));
        window.click("about-copy-repository", cx);
        assert_eq!(
            cx.read_from_clipboard().and_then(|item| item.text()),
            Some("https://github.com/eighteendreamer/DeepAgent-Studio".into())
        );
        window.click("about-open-repository", cx);
    })
    .expect("interact with about plugin");

    assert_eq!(
        cx.opened_url().as_deref(),
        Some("https://github.com/eighteendreamer/DeepAgent-Studio")
    );
}

#[test]
fn about_locales_preserve_existing_fallback_and_asset_bytes() {
    use crate::plugins::settings::about::model::{AboutCopy, Developer};
    use gpui_kit::AssetSource;

    for language in AboutCopy::languages() {
        let copy = AboutCopy::new(&language);
        for key in [
            "project.title",
            "project.description",
            "actions.contact",
            "actions.support",
            "actions.close",
            "contactDialog.title",
            "supportDialog.title",
        ] {
            assert!(
                !copy.text(key).is_empty(),
                "missing key for {language}: {key}"
            );
        }
        for developer in Developer::ALL {
            assert!(!copy.developer(developer, "name").is_empty());
            for field in ["email", "phone", "qq", "wechat"] {
                assert!(!copy
                    .developer(developer, &format!("contact.{field}"))
                    .is_empty());
            }
        }
    }
    let zh = AboutCopy::default();
    for icon in ["code-xml", "monitor", "cpu", "bot", "database", "close"] {
        assert!(
            crate::assets::StudioAssets
                .load(&format!("icons/{icon}.svg"))
                .unwrap()
                .is_some(),
            "used icon must be embedded: {icon}"
        );
    }
    assert_eq!(
        AboutCopy::new("ja").text("project.title"),
        zh.text("project.title")
    );
    assert_eq!(AboutCopy::new("en").text("actions.close").as_ref(), "Close");
    for developer in Developer::ALL {
        assert_eq!(
            zh.developer(developer, "repository").as_ref(),
            developer.repository().url()
        );
        let avatar = crate::assets::StudioAssets
            .load(&developer.avatar())
            .unwrap()
            .unwrap();
        assert!(avatar.starts_with(b"\x89PNG\r\n\x1a\n"));
        for payment in ["wechat", "alipay"] {
            let image = crate::assets::StudioAssets
                .load(&developer.qr(payment))
                .unwrap()
                .unwrap();
            assert!(image.starts_with(b"\xff\xd8"));
        }
    }
}

#[gpui_kit::test]
async fn contact_fields_and_support_dialogs_keep_modal_focus(cx: &mut TestAppContext) {
    use crate::plugins::settings::about::model::{AboutCopy, Developer};
    use gpui_kit::{component::WindowExt, test::TestAppContextExt};
    use std::time::Duration;

    let handle = open_about(cx, 1060.);
    for developer in Developer::ALL {
        let trigger = format!("developer-contact-{}", developer.id());
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.click(
                gpui_kit::SharedString::from(format!("developer-repo-{}", developer.id())),
                cx,
            );
            window.click(gpui_kit::SharedString::from(trigger.clone()), cx);
        })
        .unwrap();
        assert_eq!(
            cx.opened_url().as_deref(),
            Some(developer.repository().url())
        );
        cx.wait_for(handle, Duration::from_secs(1), |window, _| {
            window.try_find("dialog").is_some()
        })
        .await;
        cx.update_window(handle, |_, window, cx| {
            for field in ["email", "phone", "qq", "wechat"] {
                window.within("dialog").click(
                    gpui_kit::SharedString::from(format!("contact-copy-{field}")),
                    cx,
                );
                let expected =
                    AboutCopy::default().developer(developer, &format!("contact.{field}"));
                assert!(
                    cx.read_from_clipboard()
                        .and_then(|item| item.text())
                        .as_deref()
                        == Some(expected.as_ref()),
                    "contact copy must use the chosen developer and field"
                );
            }
            assert!(window.has_active_dialog(cx));
            window.press("escape", cx);
        })
        .unwrap();
        cx.wait_for(handle, Duration::from_secs(1), |window, _| {
            window.try_find("dialog").is_none()
        })
        .await;
        cx.update_window(handle, |_, window, cx| {
            assert_eq!(
                window
                    .find(gpui_kit::SharedString::from(trigger.clone()))
                    .focused(),
                Some(true)
            );
            window.clear_notifications(cx);
            window.click(
                gpui_kit::SharedString::from(format!("developer-support-{}", developer.id())),
                cx,
            );
        })
        .unwrap();
        cx.wait_for(handle, Duration::from_secs(1), |window, _| {
            window.try_find("dialog").is_some()
        })
        .await;
        cx.update_window(handle, |_, window, cx| {
            assert!(window.within("dialog").find("support-wechat").visible());
            assert!(window.within("dialog").find("support-alipay").visible());
            window.within("dialog").click("close", cx);
        })
        .unwrap();
        cx.wait_for(handle, Duration::from_secs(1), |window, _| {
            window.try_find("dialog").is_none()
        })
        .await;
        cx.update_window(handle, |_, window, _| {
            assert_eq!(
                window
                    .find(gpui_kit::SharedString::from(format!(
                        "developer-support-{}",
                        developer.id()
                    )))
                    .focused(),
                Some(true)
            );
        })
        .unwrap();
    }
}

#[gpui_kit::test]
async fn narrow_layout_language_and_dark_mode_are_interactive(cx: &mut TestAppContext) {
    use gpui_kit::{component::Theme, test::TestAppContextExt};
    use std::time::Duration;
    let handle = open_about(cx, 640.);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        let first = window.find("developer-eighteen").bounds();
        let second = window.find("developer-designer").bounds();
        assert!(second.top() >= first.bottom(), "narrow cards must stack");
        assert!(first.right() <= window.viewport_size().width);
        // Preview controls live after the page, outside its reproduced content.
        window.scroll(
            "about-page",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(-1800.))),
            cx,
        );
        window.click("about-theme", cx);
        assert!(Theme::global(cx).mode.is_dark());
        window.click("about-language", cx);
        assert_eq!(window.within("popup-menu").find(0usize).label(), Some("en"));
        window.within("popup-menu").click(0usize, cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(1), |window, _| {
        window.try_find("popup-menu").is_none()
    })
    .await;
    cx.update_window(handle, |_, window, cx| {
        assert_eq!(window.find("about-language").label(), Some("en"));
        assert_eq!(
            window.find("developer-contact-eighteen").label(),
            Some("Quick Contact")
        );
        // English text changes card heights. Scroll again after that reflow,
        // rather than assuming footer coordinates remain at their old position.
        window.scroll(
            "about-page",
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(px(0.), px(-1800.))),
            cx,
        );
        window.click("about-theme", cx);
        assert!(!Theme::global(cx).mode.is_dark());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn repeated_copy_restarts_feedback_and_reopen_gets_fresh_state(cx: &mut TestAppContext) {
    use crate::plugins::settings::about::model::{AboutCopy, Developer};
    use gpui_kit::test::TestAppContextExt;
    use std::time::Duration;
    let handle = open_about(cx, 1060.);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click("developer-contact-eighteen", cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(1), |window, _| {
        window.try_find("dialog").is_some()
    })
    .await;
    cx.update_window(handle, |_, window, cx| {
        window.within("dialog").click("contact-copy-email", cx)
    })
    .unwrap();
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(700));
    cx.update_window(handle, |_, window, cx| {
        window.within("dialog").click("contact-copy-email", cx)
    })
    .unwrap();
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(600));
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.within("dialog").find("contact-copy-email").label()
                == Some(AboutCopy::default().text("contactDialog.copied").as_ref())
        );
    })
    .unwrap();
    cx.executor().advance_clock(Duration::from_millis(610));
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.within("dialog").find("contact-copy-email").label()
                == Some(
                    AboutCopy::default()
                        .developer(Developer::Eighteen, "contact.email")
                        .as_ref()
                )
        );
        window.press("escape", cx);
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(1), |window, _| {
        window.try_find("dialog").is_none()
    })
    .await;
    cx.update_window(handle, |_, window, cx| {
        window.click("developer-contact-eighteen", cx)
    })
    .unwrap();
    cx.wait_for(handle, Duration::from_secs(1), |window, _| {
        window.try_find("dialog").is_some()
    })
    .await;
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        assert!(
            window.within("dialog").find("contact-copy-email").label()
                == Some(
                    AboutCopy::default()
                        .developer(Developer::Eighteen, "contact.email")
                        .as_ref()
                )
        );
    })
    .unwrap();
}
