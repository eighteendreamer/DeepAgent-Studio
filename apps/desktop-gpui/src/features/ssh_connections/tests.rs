use super::{form::ConnectionForm, view::ConnectionManager};
use crate::{backend, theme};
use deepagent_ssh::*;
use gpui_kit::{
    component::WindowExt,
    point, px, size,
    test::{TestAppContextExt, TestQueryExt, TestWindowExt},
    AnyWindowHandle, App, AppContext, Bounds, ElementId, Entity, Role, ScrollDelta, TestAppContext,
    Window, WindowBounds, WindowOptions,
};
use std::time::Duration;

const KEY: &str =
    "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIEmxPhYLmkzAQwl7nJQrBrq4g+4wAKd1trKd3MJV79qF";
fn request(known: Option<String>) -> CreateSshConnectionRequest {
    CreateSshConnectionRequest {
        name: "离线连接".into(),
        host: "fixture.invalid".into(),
        port: 22,
        username: "fixture".into(),
        auth_type: SshAuthType::Password,
        agent_fingerprint: None,
        authentication_factors: None,
        proxy: None,
        jump: None,
        timing: Default::default(),
        advanced: Default::default(),
        key_path: None,
        key_content: None,
        certificate_path: None,
        known_hosts_path: known,
        host_key_policy: SshHostKeyPolicy::Strict,
        password: Some("fixture-secret".into()),
    }
}
async fn open(
    cx: &mut TestAppContext,
    width: f32,
    height: f32,
    seed: Option<CreateSshConnectionRequest>,
) -> (AnyWindowHandle, Entity<ConnectionManager>) {
    let pair = cx.update(|cx| {
        gpui_kit::init(cx);
        theme::init(cx);
        cx.set_reduce_motion(true);
        if let Some(seed) = seed {
            backend::connections::save(&backend::test_services(cx), None, seed).unwrap();
        }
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
                cx.new(|cx| ConnectionManager::new(w, cx))
            },
        )
        .unwrap()
    });
    let p = pair.1.clone();
    cx.wait_for(pair.0, Duration::from_secs(10), |_, cx| !p.read(cx).busy)
        .await;
    cx.update_window(pair.0, |_, w, cx| w.render_frame(cx))
        .unwrap();
    pair
}
fn enter(w: &mut Window, id: &'static str, value: &str, cx: &mut App) {
    w.click(id, cx);
    w.press("ctrl-a", cx);
    w.input(value, cx);
}
fn scroll_id(w: &Window, title: &str) -> ElementId {
    let modal = w
        .find_all_by_role(Role::Dialog)
        .into_iter()
        .find(|d| d.label() == Some(title))
        .expect("dialog");
    ElementId::NamedChild(modal.path().last().unwrap().clone().into(), "scroll".into())
}
async fn form_closed(cx: &mut TestAppContext, h: AnyWindowHandle) {
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find("ssh-editor-fields").is_none()
    })
    .await;
}
#[gpui_kit::test]
async fn original_layout_arc_form_and_real_save_roundtrip(cx: &mut TestAppContext) {
    let (h, p) = open(cx, 1100., 900., None).await;
    cx.update_window(h, |_, w, cx| {
        assert_eq!(w.find("connections-content").bounds().size.width, px(700.));
        assert!(w.try_find("ssh-refresh").is_none());
        let header = w.find("ssh-section-header").bounds();
        let add = w.find("ssh-create").bounds();
        assert!(add.top() >= header.top() && add.bottom() <= header.bottom());
        assert!((add.right() - header.right()).abs() < px(1.));
        let import = w.find("ssh-import").bounds();
        assert!(import.top() >= header.top() && import.bottom() <= header.bottom());
        assert!(import.right() < add.left());
        assert!(w.find("ssh-empty").visible());
        w.click("ssh-create", cx);
        let modal = w.find_all_by_role(Role::Dialog).pop().unwrap().bounds();
        assert_eq!(modal.size.width, px(460.));
        assert!((modal.center().x - px(550.)).abs() < px(2.));
        let host = w.find("ssh-field-主机地址").bounds();
        let port = w.find("ssh-field-端口").bounds();
        assert!((host.top() - port.top()).abs() < px(1.));
        assert!(port.left() > host.right());
        assert!(w.try_find("ssh-host-policy").is_none());
        for (id, text) in [
            ("ssh-field-主机显示名称", "测试主机"),
            ("ssh-field-主机地址", "fixture.invalid"),
            ("ssh-field-用户名", "fixture"),
            ("ssh-field-密码", "fixture-secret"),
        ] {
            enter(w, id, text, cx);
        }
        let editor = p.read(cx).dialogs.read(cx).top::<ConnectionForm>();
        let payload = editor.read(cx).payload(cx).unwrap();
        assert_eq!(payload.host, "fixture.invalid");
        assert_eq!(payload.port, 22);
        assert_eq!(payload.auth_type, SshAuthType::Password);
        w.press("enter", cx);
    })
    .unwrap();
    form_closed(cx, h).await;
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find(("ssh-more", 0usize)).is_some()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        assert!(w.try_find("ssh-empty").is_none());
        let header = w.find("ssh-section-header").bounds();
        let add = w.find("ssh-create").bounds();
        assert!(add.top() >= header.top() && add.bottom() <= header.bottom());
        assert!((add.right() - header.right()).abs() < px(1.));
        assert!(w.try_find(("ssh-edit", 0usize)).is_none());
        assert!(w.find(("ssh-connection", 0usize)).bounds().size.height < px(110.));
        let saved = backend::connections::list(&backend::test_services(cx)).unwrap();
        assert_eq!(saved[0].name, "测试主机");
        assert_eq!(saved[0].status, SshStatus::Disconnected);
        assert!(!serde_json::to_string(&saved)
            .unwrap()
            .contains("fixture-secret"));
        assert_eq!(w.notifications(cx).len(), 1);
        w.click(("ssh-more", 0usize), cx);
        w.click(("ssh-edit", 0usize), cx);
        enter(w, "ssh-field-主机显示名称", "未保存", cx);
        w.click("ssh-editor-cancel", cx);
    })
    .unwrap();
    form_closed(cx, h).await;
    cx.update(|cx| {
        assert_eq!(
            backend::connections::list(&backend::test_services(cx)).unwrap()[0].name,
            "测试主机"
        )
    });
}

#[gpui_kit::test]
async fn narrow_modal_scroll_footer_focus_and_authentication_menu(cx: &mut TestAppContext) {
    let (h, p) = open(cx, 440., 500., Some(request(None))).await;
    cx.update_window(h, |_, w, cx| {
        w.click(("ssh-more", 0usize), cx);
        w.click(("ssh-edit", 0usize), cx);
        let bounds = w.find_all_by_role(Role::Dialog).pop().unwrap().bounds();
        assert!(bounds.left() >= px(16.) && bounds.right() <= px(424.));
        assert!(w.find("ssh-editor-cancel").visible());
        assert!(w.find("ssh-editor-save").bounds().bottom() <= px(475.));
        let scroll = scroll_id(w, "编辑 SSH 连接");
        w.scroll(
            scroll.clone(),
            ScrollDelta::Pixels(point(px(0.), px(-220.))),
            cx,
        );
        w.click("ssh-auth-type", cx);
        w.press("escape", cx);
        assert!(p.read(cx).dialogs.read(cx).is_open());
        assert!(w.find("ssh-editor-fields").visible());
        w.click("ssh-auth-type", cx);
        let item = ElementId::NamedChild(
            ElementId::from("ssh-auth-type").into(),
            "option-key_file".into(),
        );
        w.click(item, cx);
        assert!(w.find("ssh-path-身份文件路径").visible());
        assert_eq!(w.find("ssh-editor-save").disabled(), Some(true));
        w.press("escape", cx);
    })
    .unwrap();
    form_closed(cx, h).await;
    cx.update_window(h, |_, w, _| {
        assert_eq!(w.find(("ssh-more", 0usize)).focused(), Some(true))
    })
    .unwrap();
}

#[gpui_kit::test]
async fn openssh_preview_alias_apply_and_cancel_do_not_persist(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config");
    std::fs::write(&path,"Host fixture\n HostName fixture.invalid\n User fixture\n Port 2202\n IdentityFile ~/.ssh/fixture-only\n").unwrap();
    let (h, p) = open(cx, 1100., 900., None).await;
    cx.update_window(h, |_, w, cx| {
        w.click("ssh-import", cx);
        enter(w, "ssh-path-导入 OpenSSH 配置", path.to_str().unwrap(), cx);
        enter(w, "ssh-field-Host 别名", "fixture", cx);
        w.click("ssh-import-preview", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find("ssh-import-apply").is_some()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        assert!(backend::connections::list(&backend::test_services(cx))
            .unwrap()
            .is_empty());
        w.click("ssh-import-apply", cx);
        let editor = p.read(cx).dialogs.read(cx).top::<ConnectionForm>();
        let payload = editor.read(cx).payload(cx).unwrap();
        assert_eq!(payload.port, 2202);
        assert_eq!(payload.auth_type, SshAuthType::KeyFile);
        assert!(payload.key_path.unwrap().ends_with("fixture-only"));
        w.click("ssh-editor-cancel", cx);
    })
    .unwrap();
    form_closed(cx, h).await;
    cx.update_window(h, |_, w, cx| {
        assert!(backend::connections::list(&backend::test_services(cx))
            .unwrap()
            .is_empty());
        assert!(w.find("ssh-empty").visible());
        assert!(
            w.find("ssh-create").bounds().bottom()
                <= w.find("ssh-section-header").bounds().bottom()
        );
        assert!(w.try_find(("ssh-more", 0usize)).is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn host_trust_preview_requires_ack_import_audit_and_revoke_use_original_store(
    cx: &mut TestAppContext,
) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("known_hosts");
    std::fs::write(&path, format!("fixture.invalid {KEY}\n")).unwrap();
    let (h, _) = open(
        cx,
        1100.,
        1100.,
        Some(request(Some(path.to_string_lossy().into()))),
    )
    .await;
    cx.update_window(h, |_, w, cx| {
        w.click(("ssh-more", 0usize), cx);
        w.click(("ssh-trust", 0usize), cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find("ssh-trust-reload")
            .is_some_and(|b| b.disabled() != Some(true))
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        assert!(w.try_find("ssh-trust-management-ack").is_none());
        w.click("ssh-trust-rotation", cx);
        assert!(w.find("ssh-trust-probe-rotation").visible());
        assert!(w.try_find("ssh-trust-confirm-rotation").is_none());
        w.click("ssh-trust-back", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find("ssh-trust-inspect")
            .is_some_and(|b| b.disabled() != Some(true))
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.click("ssh-trust-inspect", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find("ssh-trust-import").is_some()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        assert_eq!(w.find("ssh-trust-import").disabled(), Some(true));
        w.click("ssh-trust-management-ack", cx);
        assert_ne!(w.find("ssh-trust-import").disabled(), Some(true));
        w.click("ssh-trust-import", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find(("ssh-revoke", 0usize))
            .is_some_and(|b| b.disabled() != Some(true))
    })
    .await;
    cx.update_window(h, |_, w, cx| w.click("ssh-trust-audit", cx))
        .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find(("ssh-audit-record", 0usize)).is_some()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.click("ssh-trust-back", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find(("ssh-revoke", 0usize))
            .is_some_and(|b| b.disabled() != Some(true))
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.click(("ssh-revoke", 0usize), cx);
        w.click("ssh-revoke-confirm", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find(("ssh-revoke", 0usize))
            .is_some_and(|b| b.disabled() == Some(true))
            && w.try_find("ssh-trust-reload")
                .is_some_and(|b| b.disabled() != Some(true))
    })
    .await;
    cx.update(|cx| {
        let s = backend::test_services(cx);
        let saved = backend::connections::list(&s).unwrap();
        let audit = s
            .async_runtime
            .block_on(s.ext.ssh().host_trust_audit(&saved[0].id))
            .unwrap();
        assert_eq!(audit.records.len(), 2);
        assert_eq!(
            audit.records.last().unwrap().action,
            SshHostTrustAction::Revoke
        );
    });
}

#[gpui_kit::test]
async fn bulk_known_hosts_report_paginates_and_requires_explicit_ack(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("known_hosts");
    let source = (0..105)
        .map(|i| format!("host-{i}.invalid {KEY}\n"))
        .collect::<String>();
    std::fs::write(&path, &source).unwrap();
    let (h, _) = open(
        cx,
        1100.,
        1100.,
        Some(request(Some(path.to_string_lossy().into()))),
    )
    .await;
    cx.update_window(h, |_, w, cx| {
        w.click(("ssh-more", 0usize), cx);
        w.click(("ssh-trust", 0usize), cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find("ssh-trust-file-preview")
            .is_some_and(|b| b.disabled() != Some(true))
    })
    .await;
    cx.update_window(h, |_, w, cx| w.click("ssh-trust-file-preview", cx))
        .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find("ssh-file-next").is_some()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        assert!(w.try_find(("ssh-file-record", 99usize)).is_some());
        assert!(w.try_find(("ssh-file-record", 100usize)).is_none());
        assert_eq!(w.find("ssh-trust-import-file").disabled(), Some(true));
        let scroll = scroll_id(w, "主机信任");
        w.scroll(
            scroll.clone(),
            ScrollDelta::Pixels(point(px(0.), px(-100000.))),
            cx,
        );
        w.click("ssh-file-next", cx);
        assert!(w.try_find(("ssh-file-record", 4usize)).is_some());
        assert!(w.try_find(("ssh-file-record", 5usize)).is_none());
        w.click("ssh-trust-management-ack", cx);
        assert_ne!(w.find("ssh-trust-import-file").disabled(), Some(true));
        w.click("ssh-trust-file-cancel", cx);
        assert!(w.try_find("ssh-trust-import-file").is_none());
    })
    .unwrap();
    assert_eq!(std::fs::read_to_string(path).unwrap(), source);
}

#[gpui_kit::test]
async fn test_button_keeps_plain_failure_in_list_without_extra_dialog(cx: &mut TestAppContext) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let mut seed = request(None);
    seed.host = "127.0.0.1".into();
    seed.port = port;
    let (h, p) = open(cx, 1100., 900., Some(seed)).await;
    cx.update_window(h, |_, w, cx| w.click(("ssh-test", 0usize), cx))
        .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        p.read(cx).testing.is_none() && !p.read(cx).busy
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        assert!(!p.read(cx).dialogs.read(cx).is_open());
        assert_eq!(p.read(cx).items[0].status, SshStatus::Error);
        assert!(!w.notifications(cx).is_empty());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn rejected_save_keeps_draft_retry_and_delete_persist_without_connecting(
    cx: &mut TestAppContext,
) {
    let (h, p) = open(cx, 1100., 900., Some(request(None))).await;
    cx.update_window(h, |_, w, cx| {
        w.click(("ssh-more", 0usize), cx);
        w.click(("ssh-edit", 0usize), cx);
        enter(w, "ssh-field-主机显示名称", "保留草稿", cx);
        enter(w, "ssh-field-端口", "0", cx);
        let editor = p.read(cx).dialogs.read(cx).top::<ConnectionForm>();
        assert_eq!(editor.read(cx).payload(cx).unwrap().port, 0);
        assert_ne!(w.find("ssh-editor-save").disabled(), Some(true));
        w.click("ssh-editor-save", cx);
        assert!(editor.read(cx).busy.get());
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        !p.read(cx)
            .dialogs
            .read(cx)
            .top::<ConnectionForm>()
            .read(cx)
            .busy
            .get()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        assert!(!w.notifications(cx).is_empty());
        let editor = p.read(cx).dialogs.read(cx).top::<ConnectionForm>();
        assert_eq!(editor.read(cx).payload(cx).unwrap().name, "保留草稿");
        assert_eq!(
            backend::connections::list(&backend::test_services(cx)).unwrap()[0].port,
            22
        );
        enter(w, "ssh-field-端口", "2222", cx);
        enter(w, "ssh-field-密码", "fixture-secret", cx);
        w.click("ssh-editor-save", cx);
    })
    .unwrap();
    form_closed(cx, h).await;
    cx.wait_for(h, Duration::from_secs(10), |_, cx| !p.read(cx).busy)
        .await;
    cx.update_window(h, |_, w, cx| {
        assert_eq!(
            backend::connections::list(&backend::test_services(cx)).unwrap()[0].port,
            2222
        );
        w.click(("ssh-more", 0usize), cx);
        w.click(("ssh-delete", 0usize), cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| !p.read(cx).busy)
        .await;
    cx.update_window(h, |_, w, cx| {
        assert!(backend::connections::list(&backend::test_services(cx))
            .unwrap()
            .is_empty());
        assert!(w.find("ssh-empty").visible());
        assert!(
            w.find("ssh-create").bounds().bottom()
                <= w.find("ssh-section-header").bounds().bottom()
        );
        assert!(w.try_find(("ssh-more", 0usize)).is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn importer_file_picker_cancel_and_selection_use_the_actual_parser(cx: &mut TestAppContext) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config");
    std::fs::write(
        &path,
        "Host picker\n HostName picker.invalid\n User fixture\n",
    )
    .unwrap();
    let (h, _) = open(cx, 1100., 900., None).await;
    cx.update_window(h, |_, w, cx| {
        w.click("ssh-import", cx);
        w.click("browse-导入 OpenSSH 配置", cx);
    })
    .unwrap();
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|_| None);
    cx.update_window(h, |_, w, cx| w.click("browse-导入 OpenSSH 配置", cx))
        .unwrap();
    cx.simulate_path_prompt_response(|_| Some(vec![path]));
    cx.update_window(h, |_, w, cx| {
        enter(w, "ssh-field-Host 别名", "picker", cx);
        w.click("ssh-import-preview", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find("ssh-import-apply").is_some()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        assert!(w.find("ssh-import-alias-select").visible());
        w.press("escape", cx);
    })
    .unwrap();
}

#[gpui_kit::test]
async fn more_actions_dismiss_keyboard_and_narrow_header_remain_usable(cx: &mut TestAppContext) {
    let (h, p) = open(cx, 440., 700., Some(request(None))).await;
    cx.update_window(h, |_, w, cx| {
        let header = w.find("ssh-section-header").bounds();
        let add = w.find("ssh-create").bounds();
        assert!(add.right() <= header.right());
        assert!(add.bottom() <= header.bottom());
        w.click(("ssh-more", 0usize), cx);
        let panel = w.find(("ssh-actions-panel", 0usize)).bounds();
        assert!(panel.left() >= px(0.) && panel.right() <= px(440.));
        w.press("escape", cx);
        assert!(w.try_find(("ssh-edit", 0usize)).is_none());
        assert_eq!(w.find(("ssh-more", 0usize)).focused(), Some(true));
        w.press("enter", cx);
        assert!(w.find(("ssh-edit", 0usize)).visible());
        w.press("tab", cx);
        assert_eq!(w.find(("ssh-edit", 0usize)).focused(), Some(true));
        w.press("enter", cx);
        assert!(w.find("ssh-editor-fields").visible());
        assert!(w.try_find(("ssh-actions-panel", 0usize)).is_none());
        w.press("escape", cx);
    })
    .unwrap();
    form_closed(cx, h).await;
    cx.update_window(h, |_, w, cx| {
        assert!(!p.read(cx).dialogs.read(cx).is_open());
        w.click("ssh-create", cx);
        let editor = p.read(cx).dialogs.read(cx).top::<ConnectionForm>();
        let draft = editor.read(cx).payload(cx).unwrap();
        assert!(draft.name.is_empty() && draft.host.is_empty() && draft.username.is_empty());
        w.click("ssh-editor-cancel", cx);
    })
    .unwrap();
}

#[gpui_kit::test]
async fn dialogs_center_and_occlude_only_the_active_settings_page(cx: &mut TestAppContext) {
    let h = crate::host::tests::open_with_height(cx, 1100.);
    cx.update_window(h, |_, w, cx| {
        w.render_frame(cx);
        w.click("nav-settings", cx);
        w.within("popup-menu").click(2usize, cx);
        w.click("settings.connections", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find("ssh-create")
            .is_some_and(|b| b.disabled() != Some(true))
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        for (trigger, title) in [
            ("ssh-create", "新建 SSH 连接"),
            ("ssh-import", "导入 OpenSSH 配置"),
        ] {
            w.click(trigger, cx);
            let page = w.find("settings-connections").bounds();
            let modal = w
                .find_all_by_role(Role::Dialog)
                .into_iter()
                .find(|d| d.label() == Some(title))
                .unwrap()
                .bounds();
            assert!(
                (modal.center().x - page.center().x).abs() < px(1.),
                "{modal:?} vs {page:?}"
            );
            assert!(
                (modal.center().y - page.center().y).abs() < px(1.),
                "{modal:?} vs {page:?}"
            );
            let backdrop = w.find_by_label("连接页面弹窗遮罩").bounds();
            assert_eq!(backdrop, page);
            assert!(
                modal.left() >= page.left() + px(16.) && modal.right() <= page.right() - px(16.)
            );
            w.press("escape", cx);
        }
        w.click("ssh-create", cx);
        w.click("settings.git", cx);
        assert_eq!(w.find("settings-frame").label(), Some("Git"));
        w.click("settings.connections", cx);
        w.click("toggle-directory", cx);
        let page = w.find("settings-connections").bounds();
        let modal = w
            .find_all_by_role(Role::Dialog)
            .into_iter()
            .find(|d| d.label() == Some("新建 SSH 连接"))
            .unwrap()
            .bounds();
        assert!((modal.center().x - page.center().x).abs() < px(1.));
        assert!((modal.center().y - page.center().y).abs() < px(1.));
        w.press("escape", cx);
    })
    .unwrap();
}
