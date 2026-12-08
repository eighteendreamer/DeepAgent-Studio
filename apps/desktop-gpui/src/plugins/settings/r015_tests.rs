use crate::{backend, features::shortcuts::Bindings, host};
use gpui_kit::{
    component::WindowExt,
    test::{TestAppContextExt, TestWindowExt},
    AnyWindowHandle, AppContext, TestAppContext,
};
use std::time::Duration;
fn navigate(handle: AnyWindowHandle, id: &'static str, cx: &mut TestAppContext) {
    cx.update_window(handle, |_, w, cx| {
        w.render_frame(cx);
        w.click("nav-settings", cx);
        w.within("popup-menu").click(2usize, cx);
        w.click(id, cx);
    })
    .unwrap();
}

#[gpui_kit::test]
async fn shortcut_recorder_persists_conflicts_and_input_keeps_its_keys(cx: &mut TestAppContext) {
    let h = host::tests::open_with_height(cx, 1600.);
    cx.wait_for(h, Duration::from_secs(5), |_, cx| {
        cx.global::<Bindings>().loaded
    })
    .await;
    navigate(h, "settings.shortcuts", cx);
    cx.update_window(h, |_, w, cx| {
        w.click("shortcuts-search", cx);
        w.input("新对话", cx);
        w.click(
            gpui_kit::ElementId::NamedChild(
                gpui_kit::ElementId::Name("shortcut-newChat-0".into()).into(),
                "recorder".into(),
            ),
            cx,
        );
        assert!(!w.has_active_dialog(cx));
        w.press("ctrl-alt-u", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(5), |_, cx| {
        cx.global::<Bindings>().slots("newChat")[0].as_deref() == Some("mod+alt+u")
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        assert_eq!(
            cx.global::<Bindings>().slots("newChat")[0].as_deref(),
            Some("mod+alt+u")
        );
        let s = backend::test_services(cx);
        let saved = s.ui_preferences::<Bindings>("shortcuts").unwrap();
        assert_eq!(saved.slots("newChat")[0].as_deref(), Some("mod+alt+u"));
        let recorder = gpui_kit::ElementId::NamedChild(
            gpui_kit::ElementId::Name("shortcut-newChat-0".into()).into(),
            "recorder".into(),
        );
        w.click(recorder.clone(), cx);
        w.press("escape", cx);
        assert!(!w.has_active_dialog(cx));
        assert_eq!(
            cx.global::<Bindings>().slots("newChat")[0].as_deref(),
            Some("mod+alt+u")
        );
        w.click(recorder, cx);
        w.press("backspace", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(5), |_, cx| {
        cx.global::<Bindings>().slots("newChat")[0].is_none()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        assert_eq!(
            backend::test_services(cx)
                .ui_preferences::<Bindings>("shortcuts")
                .unwrap()
                .slots("newChat")[0],
            None
        );
        w.click(
            gpui_kit::ElementId::NamedChild(
                gpui_kit::ElementId::Name("shortcut-newChat-0".into()).into(),
                "recorder".into(),
            ),
            cx,
        );
        w.press("ctrl-b", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(5), |_, cx| {
        cx.global::<Bindings>().slots("newChat")[0].as_deref() == Some("mod+b")
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        assert!(cx
            .global::<Bindings>()
            .slots("toggleSidebar")
            .iter()
            .all(|key| key.as_deref() != Some("mod+b")));
        w.click("shortcuts-search", cx);
        w.press("ctrl-a", cx);
        w.input("", cx);
        w.press("ctrl-b", cx);
        assert!(w.find("shortcuts-page").visible());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn mcp_real_form_adds_disabled_fixture_and_confirmation_can_be_cancelled(
    cx: &mut TestAppContext,
) {
    let h = host::tests::open_with_height(cx, 1600.);
    navigate(h, "settings.mcp", cx);
    cx.wait_for(h, Duration::from_secs(5), |w, _| {
        w.try_find("mcp-add")
            .is_some_and(|b| b.disabled() != Some(true))
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.click("mcp-add", cx);
        assert!(w.find("settings-mcp-editor").visible());
        w.click("mcp-back", cx);
        assert!(w.find("settings-mcp").visible());
    })
    .unwrap();
    // Disabled fixture is inserted through the production service without a server test.
    cx.update_window(h, |_, w, cx| {
        let s = backend::test_services(cx);
        let mut server = backend::mcp::empty();
        server.name = "离线 MCP 样例".into();
        server.command = Some("fixture-never-launched".into());
        server.enabled = false;
        backend::mcp::save(&s, server).unwrap();
        w.click("mcp-reload", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(5), |w, _| {
        w.try_find(("mcp-remove", 0usize)).is_some()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.click(("mcp-remove", 0usize), cx);
        assert!(w.find("confirmation-confirm").visible());
        w.click("confirmation-cancel", cx);
        assert_eq!(
            backend::mcp::list(&backend::test_services(cx))
                .unwrap()
                .len(),
            1
        );
    })
    .unwrap();
}

#[gpui_kit::test]
async fn hooks_format_append_and_delete_use_real_controls_without_running_commands(
    cx: &mut TestAppContext,
) {
    let h = host::tests::open_with_height(cx, 1600.);
    navigate(h, "settings.hooks", cx);
    cx.wait_for(h, Duration::from_secs(5), |w, _| {
        w.try_find("hooks-saved-count")
            .is_some_and(|b| b.disabled() != Some(true))
    })
    .await;
    cx.update_window(h,|_,w,cx|{w.click("hook-draft",cx);w.input(r#"{"hooks":{"PreToolUse":[{"hooks":[{"type":"command","command":"fixture-not-executed"}]}]}}"#,cx);w.click("hook-format",cx);w.click("hook-save",cx);}).unwrap();
    cx.wait_for(h, Duration::from_secs(5), |w, _| {
        w.try_find(("hook-delete", 0usize)).is_some()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        assert_eq!(
            backend::hooks::load(&backend::test_services(cx))
                .unwrap()
                .groups
                .len(),
            1
        );
        w.click(("hook-delete", 0usize), cx);
        w.click("confirmation-confirm", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(5), |w, _| {
        w.try_find(("hook-delete", 0usize)).is_none()
    })
    .await;
    cx.update_window(h, |_, _, cx| {
        assert!(backend::hooks::load(&backend::test_services(cx))
            .unwrap()
            .groups
            .is_empty())
    })
    .unwrap();
}

#[gpui_kit::test]
async fn ssh_editor_saves_then_reopens_all_sections_without_connecting(cx: &mut TestAppContext) {
    use gpui_kit::test::TestQueryExt;
    let h = host::tests::open_with_height(cx, 1600.);
    navigate(h, "settings.connections", cx);
    cx.wait_for(h, Duration::from_secs(5), |w, _| {
        w.try_find("ssh-create")
            .is_some_and(|b| b.disabled() != Some(true))
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.click("ssh-create", cx);
        for (id, text) in [
            ("ssh-field-主机显示名称", "离线 SSH 样例"),
            ("ssh-field-主机地址", "fixture.invalid"),
            ("ssh-field-用户名", "fixture"),
            ("ssh-field-密码", "fixture-secret"),
        ] {
            w.click(id, cx);
            w.input(text, cx);
        }
        w.click("ssh-editor-save", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(5), |w, cx| {
        !w.has_active_dialog(cx) && w.try_find(("ssh-more", 0usize)).is_some()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        let saved = backend::connections::list(&backend::test_services(cx)).unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].host, "fixture.invalid");
        w.click(("ssh-more", 0usize), cx);
        w.click(("ssh-edit", 0usize), cx);
        w.click("ssh-advanced-toggle", cx);
        let modal = w
            .find_by_label("编辑 SSH 连接")
            .path()
            .last()
            .unwrap()
            .clone();
        w.scroll(
            gpui_kit::ElementId::NamedChild(modal.into(), "scroll".into()),
            gpui_kit::ScrollDelta::Pixels(gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(-420.))),
            cx,
        );
        assert!(w.find("ssh-proxy-mode").visible());
        w.click("ssh-editor-cancel", cx);
        w.click(("ssh-more", 0usize), cx);
        w.click(("ssh-trust", 0usize), cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(5), |w, _| {
        w.try_find("ssh-trust-reload")
            .is_some_and(|b| b.disabled() != Some(true))
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        assert!(w.try_find("ssh-trust-management-ack").is_none());
        assert!(w.find("ssh-trust-content").visible());
        w.press("escape", cx);
    })
    .unwrap();
}

#[gpui_kit::test]
async fn resource_filters_search_and_env_navigation_use_registered_project(
    cx: &mut TestAppContext,
) {
    let h = host::tests::open_with_height(cx, 1600.);
    navigate(h, "settings.resources", cx);
    cx.wait_for(h, Duration::from_secs(5), |w, _| {
        w.try_find("resource-refresh")
            .is_some_and(|b| b.disabled() != Some(true))
    })
    .await;
    let ids = cx
        .update_window(h, |_, w, cx| {
            let items = backend::resources::list(&backend::test_services(cx))
                .unwrap()
                .0;
            let node = items
                .iter()
                .find(|r| r.capability == "node")
                .unwrap()
                .id
                .clone();
            let python = items
                .iter()
                .find(|r| r.capability == "python")
                .unwrap()
                .id
                .clone();
            assert!(w.find("resource-search").bounds().size.width > gpui_kit::px(150.));
            w.click("resource-search", cx);
            w.input("Python", cx);
            (node, python)
        })
        .unwrap();
    cx.update_window(h, |_, w, _| {
        assert!(w.try_find(format!("resource-install-{}", ids.0)).is_none());
        assert!(w.find(format!("resource-install-{}", ids.1)).visible());
    })
    .unwrap();
    cx.update_window(h, |_, w, cx| {
        w.click(("resource-filter", 3usize), cx);
        assert!(w.find("settings-resources").visible());
        backend::test_services(cx)
            .ext
            .projects
            .add_project("/work/Environment")
            .unwrap();
        w.click("settings.env", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find(("env-project", 0usize)).is_some()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.click(("env-project", 0usize), cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find("env-create")
            .is_some_and(|b| b.disabled() != Some(true))
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.click("env-create", cx);
        w.render_frame(cx);
        w.click(
            gpui_kit::ElementId::NamedChild(
                gpui_kit::ElementId::from(("env-tabs", 0usize)).into(),
                "tab-Windows".into(),
            ),
            cx,
        );
        w.render_frame(cx);
        assert_ne!(w.find("env-save").disabled(), Some(true));
        w.click(
            gpui_kit::ElementId::NamedChild(
                gpui_kit::ElementId::from("env-breadcrumb").into(),
                "crumb-btn-0".into(),
            ),
            cx,
        );
        w.render_frame(cx);
        assert!(w.find(("env-project", 0usize)).visible());
    })
    .unwrap();
}
