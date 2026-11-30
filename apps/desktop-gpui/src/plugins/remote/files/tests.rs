use crate::backend::{
    self,
    files::{self, FileEndpoint},
};
use gpui_kit::{
    component::WindowExt,
    px, size,
    test::{TestAppContextExt, TestWindowExt},
    AnyWindowHandle, App, AppContext, Bounds, ElementId, Entity, ScrollStrategy, TestAppContext,
    Window, WindowBounds, WindowOptions,
};
use std::time::Duration;
#[gpui_kit::test]
fn file_workspace_local_projection_is_read_only_and_preserves_exact_facts(cx: &mut TestAppContext) {
    let s = cx.update(backend::test_services);
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("中文.txt"), "abc").unwrap();
    std::fs::create_dir(dir.path().join("目录")).unwrap();
    let result = files::list(&s, FileEndpoint::Local, dir.path().to_string_lossy().into()).unwrap();
    assert!(result.generation.is_none());
    assert_eq!(result.files.entries.len(), 2);
    let file = result
        .files
        .entries
        .iter()
        .find(|e| e.name == "中文.txt")
        .unwrap();
    assert_eq!(file.size_bytes.as_deref(), Some("3"));
    assert!(files::list(&s, FileEndpoint::Local, "relative".into()).is_err());
    assert!(files::list(
        &s,
        FileEndpoint::Ssh {
            connection_id: "missing".into()
        },
        ".".into()
    )
    .is_err());
    assert_eq!(std::fs::read(dir.path().join("中文.txt")).unwrap(), b"abc");
    let path = dir.path().to_string_lossy().into_owned();
    s.ext.projects.add_project(&path).unwrap();
    assert_eq!(
        files::initial_local_path(&s).unwrap(),
        path,
        "initial local browsing must follow the same active project as terminal_cwd"
    );
}

async fn open(
    cx: &mut TestAppContext,
) -> (
    AnyWindowHandle,
    Entity<super::FileWorkspace>,
    crate::test_support::ssh_terminal::Server,
    tempfile::TempDir,
) {
    cx.dispatcher.allow_parking();
    let (id, server, dir) = cx.update(|cx| {
        gpui_kit::init(cx);
        crate::theme::init(cx);
        cx.set_reduce_motion(true);
        let s = backend::test_services(cx);
        let server = s
            .async_runtime
            .block_on(crate::test_support::ssh_terminal::Server::start());
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("本地.txt"), b"abc").unwrap();
        std::fs::create_dir(dir.path().join("子目录")).unwrap();
        let dto = server.seed(&s, dir.path());
        s.async_runtime
            .block_on(s.ext.ssh().connect(&dto.id))
            .unwrap();
        let mut saved = super::model::Saved::default();
        saved.visit(dir.path().to_string_lossy().into(), None);
        s.save_ui_preferences(
            "remote.files.left",
            &std::collections::BTreeMap::from([("local", saved)]),
        )
        .unwrap();
        (dto.id, server, dir)
    });
    let (h, p) = cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1250.), px(800.)),
                    cx,
                ))),
                ..Default::default()
            },
            cx,
            |w, cx| cx.new(|cx| super::FileWorkspace::new(id, w, cx)),
        )
        .unwrap()
    });
    cx.wait_for(h, Duration::from_secs(15), |_, cx| {
        !p.read(cx).left.read(cx).busy && !p.read(cx).right.read(cx).busy
    })
    .await;
    cx.update(|cx| {
        assert!(
            p.read(cx).right.read(cx).error.is_none(),
            "{:?}",
            p.read(cx).right.read(cx).error
        );
    });
    (h, p, server, dir)
}
fn enter(w: &mut Window, id: &'static str, value: &str, cx: &mut App) {
    w.click(id, cx);
    w.press("ctrl-a", cx);
    if value.is_empty() {
        w.press("backspace", cx);
    } else {
        w.input(value, cx);
    }
    w.press("enter", cx);
}
fn option(id: &str, value: &str) -> ElementId {
    ElementId::NamedChild(
        ElementId::from(id.to_owned()).into(),
        format!("option-{value}").into(),
    )
}

#[gpui_kit::test]
async fn native_file_ops_ui_copy_preview_progress_and_property_dialog(cx: &mut TestAppContext) {
    let (h, p, server, _dir) = open(cx).await;
    cx.wait_for(h, Duration::from_secs(10), |_, cx| p.read(cx).observed)
        .await;
    cx.update_window(h, |_, w, cx| {
        let left = p.read(cx).left.clone();
        let index = left
            .read(cx)
            .listing
            .as_ref()
            .unwrap()
            .files
            .entries
            .iter()
            .position(|e| e.name == "本地.txt")
            .unwrap();
        w.click(format!("left-file-entry-{index}"), cx);
        w.click("files-copy-right", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(3), |w, _| {
        w.try_find("file-operation-dialog")
            .is_some_and(|e| e.visible())
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        let page = w.find("remote-file-workspace").bounds();
        let modal = w.find("file-operation-dialog").bounds();
        assert!((page.center().x - modal.center().x).abs() < px(2.));
        assert!((page.center().y - modal.center().y).abs() < px(2.));
        assert_eq!(w.find("file-operation-confirm").disabled(), Some(true));
        w.click("file-operation-preview", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        p.read(cx)
            .dialog
            .as_ref()
            .is_some_and(|d| d.read(cx).plan.is_some())
    })
    .await;
    cx.update_window(h, |_, w, cx| w.click("file-operation-confirm", cx))
        .unwrap();
    cx.wait_for(h, Duration::from_secs(15), |_, cx| {
        p.read(cx).dialog.is_none()
            && p.read(cx).tasks.iter().any(|t| {
                t.state == deepagent_app_core::file_transfer_service::TransferState::Completed
            })
    })
    .await;
    assert_eq!(
        server.counts.memory_files.lock().unwrap()["/home/fixture/本地.txt"],
        b"abc"
    );
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        p.read(cx)
            .right
            .read(cx)
            .listing
            .as_ref()
            .is_some_and(|l| l.files.entries.iter().any(|e| e.name == "本地.txt"))
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        assert!(w.try_find("files-transfer-list").is_none());
        w.click("files-transfer-toggle", cx);
        assert!(p.read(cx).expanded);
        let right = p.read(cx).right.clone();
        let index = right
            .read(cx)
            .listing
            .as_ref()
            .unwrap()
            .files
            .entries
            .iter()
            .position(|e| e.name == "中文.txt")
            .unwrap();
        w.click(format!("right-file-entry-{index}"), cx);
        w.click("right-properties", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        p.read(cx)
            .dialog
            .as_ref()
            .is_some_and(|d| d.read(cx).metadata.is_some())
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.click("file-realpath", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        p.read(cx)
            .dialog
            .as_ref()
            .is_some_and(|d| d.read(cx).canonical.is_some())
    })
    .await;
    cx.update_window(h, |_, w, cx| w.press("escape", cx))
        .unwrap();
    cx.wait_for(h, Duration::from_secs(3), |_, cx| {
        p.read(cx).dialog.is_none()
    })
    .await;
    assert!(
        super::transfer_view::percent("9007199254740993", Some("18014398509481986"))
            .is_some_and(|n| n == 50.)
    );
}

#[gpui_kit::test]
async fn native_file_ops_ui_partial_submission_never_resubmits_accepted_prefix(
    cx: &mut TestAppContext,
) {
    use crate::backend::file_ops::{Admission, Plan};
    use deepagent_app_core::file_transfer_service::{TransferKind, TransferRequest};
    use deepagent_ssh::{
        DirectoryConflictPolicy, FileConflictPolicy, FileTransferDirection, FileTransferRequest,
    };
    let (h, p, _server, dir) = open(cx).await;
    let dialog = cx
        .update_window(h, |_, w, cx| {
            let selection = p.read(cx).right.read(cx).selection().unwrap();
            let target = selection.target().unwrap();
            p.update(cx, |p, cx| {
                p.open_operation(
                    super::operations::Action::Transfer {
                        target,
                        direction: FileTransferDirection::Upload,
                    },
                    w,
                    cx,
                )
            });
            let dialog = p.read(cx).dialog.as_ref().unwrap().clone();
            let id = match selection.endpoint {
                FileEndpoint::Ssh { connection_id } => connection_id,
                _ => unreachable!(),
            };
            let request = TransferRequest {
                connection_id: id,
                kind: TransferKind::File,
                directory_conflict: DirectoryConflictPolicy::Ask,
                transfer: FileTransferRequest {
                    direction: FileTransferDirection::Upload,
                    local_path: dir.path().join("本地.txt").to_string_lossy().into(),
                    remote_path: "/home/fixture/partial.txt".into(),
                    conflict: FileConflictPolicy::Ask,
                },
            };
            let mut invalid = request.clone();
            invalid.connection_id.clear();
            dialog.update(cx, |d, cx| {
                d.plan = Some(Plan {
                    items: vec![Admission::Transfer(request), Admission::Transfer(invalid)],
                    details: vec!["测试部分入队".into()],
                    blocked: false,
                    guards: vec![],
                });
                d.confirm(w, cx);
            });
            dialog
        })
        .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        dialog.read(cx).submitted == 1 && !dialog.read(cx).busy && dialog.read(cx).error.is_some()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        assert!(dialog.read(cx).locked());
        dialog.update(cx, |d, cx| d.confirm(w, cx));
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| !dialog.read(cx).busy)
        .await;
    cx.update(|cx| {
        assert_eq!(dialog.read(cx).submitted, 1);
        let s = backend::test_services(cx);
        assert_eq!(
            s.async_runtime
                .block_on(s.ext.files().unwrap().queue.snapshot())
                .unwrap()
                .len(),
            1
        );
    });
}

#[gpui_kit::test]
async fn file_workspace_browses_both_endpoints_selects_copies_and_persists(
    cx: &mut TestAppContext,
) {
    let (h, p, server, _dir) = open(cx).await;
    cx.update_window(h, |_, w, cx| {
        assert!(
            w.find("left-file-panel").bounds().right()
                <= w.find("right-file-panel").bounds().left()
        );
        assert_eq!(w.find("right-count").label(), None);
        assert_eq!(
            p.read(cx)
                .right
                .read(cx)
                .listing
                .as_ref()
                .unwrap()
                .files
                .path,
            "/home/fixture"
        );
        assert_eq!(
            p.read(cx)
                .left
                .read(cx)
                .listing
                .as_ref()
                .unwrap()
                .files
                .entries
                .len(),
            3
        ); // known_hosts from SSH seed
        let right = p.read(cx).right.clone();
        let index = right
            .read(cx)
            .listing
            .as_ref()
            .unwrap()
            .files
            .entries
            .iter()
            .position(|e| e.name == "中文.txt")
            .unwrap();
        w.click(format!("right-file-entry-{index}"), cx);
        w.click("right-copy-name", cx);
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some("中文.txt")
        );
        w.click("right-copy-path", cx);
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some("/home/fixture/中文.txt")
        );
        assert!(p.read(cx).left.read(cx).selected.is_empty());
        w.click(format!("right-file-entry-{index}"), cx);
        w.press("ctrl-a", cx);
        assert_eq!(right.read(cx).selected.len(), 4);
        w.press("space", cx);
        assert_eq!(right.read(cx).selected.len(), 3);
        w.click(format!("right-file-entry-{index}"), cx);
        w.click("right-favorite", cx);
        assert_eq!(right.read(cx).state().favorites, vec!["/home/fixture"]);
        w.click("right-sort", cx);
        w.click(option("right-sort", "size"), cx);
        assert_eq!(right.read(cx).state().sort.key(), "size");
        assert!(
            right.read(cx).selected.contains("/home/fixture/中文.txt"),
            "sorting menu must occlude the file rows beneath it"
        );
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(2), |w, _| {
        w.try_find(ElementId::NamedChild(
            ElementId::from("right-sort").into(),
            "content".into(),
        ))
        .is_none()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        enter(w, "right-filter", "中文", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(2), |_, cx| {
        p.read(cx).right.read(cx).visible.len() == 1
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        enter(w, "right-filter", "", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(2), |_, cx| {
        p.read(cx).right.read(cx).visible.len() == 4
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        let right = p.read(cx).right.clone();
        let folder = right
            .read(cx)
            .listing
            .as_ref()
            .unwrap()
            .files
            .entries
            .iter()
            .position(|e| e.is_dir)
            .unwrap();
        w.double_click(format!("right-file-entry-{folder}"), cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        p.read(cx)
            .right
            .read(cx)
            .listing
            .as_ref()
            .unwrap()
            .files
            .path
            .ends_with("/目录")
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        assert!(
            (w.find("right-empty-directory").bounds().top()
                - w.find("right-file-list-region").bounds().top())
            .abs()
                < px(3.)
        );
        w.click("right-back", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        !p.read(cx).right.read(cx).busy
    })
    .await;
    cx.update_window(h, |_, w, cx| w.click("right-forward", cx))
        .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        !p.read(cx).right.read(cx).busy
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.click("right-parent", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        !p.read(cx).right.read(cx).busy
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        let key = super::model::endpoint_key(&p.read(cx).right.read(cx).endpoint);
        w.click("left-endpoint", cx);
        w.click(option("left-endpoint", &key), cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        !p.read(cx).left.read(cx).busy
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        assert_eq!(
            p.read(cx)
                .left
                .read(cx)
                .listing
                .as_ref()
                .unwrap()
                .files
                .path,
            "/home/fixture"
        );
        w.click("left-endpoint", cx);
        w.click(option("left-endpoint", "local"), cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        !p.read(cx).left.read(cx).busy
    })
    .await;
    assert!(
        server
            .counts
            .file_reads
            .load(std::sync::atomic::Ordering::SeqCst)
            > 2
    );
    cx.wait_for(h, Duration::from_secs(5), |_, cx| {
        let s = backend::test_services(cx);
        let saved = s
            .ui_preferences::<std::collections::BTreeMap<String, super::model::Saved>>(
                "remote.files.right",
            )
            .unwrap();
        saved.values().any(|v| v.favorites == vec!["/home/fixture"])
    })
    .await;
}

#[gpui_kit::test]
async fn file_workspace_rejects_late_results_errors_recover_and_virtualizes_10000_rows(
    cx: &mut TestAppContext,
) {
    let (h, p, server, _dir) = open(cx).await;
    cx.update_window(h, |_, w, cx| enter(w, "right-path", "/slow", cx))
        .unwrap();
    cx.wait_for(h, Duration::from_secs(5), |_, _| {
        server
            .counts
            .slow_read_started
            .load(std::sync::atomic::Ordering::Acquire)
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        enter(w, "right-path", "/home/fixture/目录", cx)
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        !p.read(cx).right.read(cx).busy
    })
    .await;
    cx.executor().timer(Duration::from_millis(400)).await;
    cx.update_window(h, |_, w, cx| {
        assert_eq!(
            p.read(cx)
                .right
                .read(cx)
                .listing
                .as_ref()
                .unwrap()
                .files
                .path,
            "/home/fixture/目录"
        );
        enter(w, "right-path", "/denied", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        p.read(cx).right.read(cx).error.is_some()
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        assert!(w.find("right-copy-path").disabled().unwrap());
        w.clear_notifications(cx);
        enter(w, "right-path", "/many", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(15), |_, cx| {
        !p.read(cx).right.read(cx).busy
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        let right = p.read(cx).right.clone();
        assert!(right.read(cx).error.is_none(), "{:?}", right.read(cx).error);
        assert_eq!(right.read(cx).visible.len(), 10000);
        assert!(
            w.try_find("right-file-entry-9999").is_none(),
            "last row must not be mounted at top"
        );
        right
            .read(cx)
            .scroll
            .scroll_to_item(9999, ScrollStrategy::Top);
        w.render_frame(cx);
        assert!(w.find("right-file-entry-9999").visible());
        assert!(w.try_find("right-file-entry-0").is_none());
        assert!(w.find("left-file-panel").visible());
    })
    .unwrap();
}

#[gpui_kit::test]
async fn file_workspace_open_terminal_confirms_directory_and_preserves_session_on_cancel(
    cx: &mut TestAppContext,
) {
    cx.dispatcher.allow_parking();
    let (server, dir, id, generation) = cx.update(|cx| {
        gpui_kit::init(cx);
        crate::theme::init(cx);
        cx.set_reduce_motion(true);
        let s = backend::test_services(cx);
        let server = s
            .async_runtime
            .block_on(crate::test_support::ssh_terminal::Server::start());
        let dir = tempfile::tempdir().unwrap();
        let c = server.seed(&s, dir.path());
        let connected = s
            .async_runtime
            .block_on(s.ext.ssh().connect(&c.id))
            .unwrap();
        let mut saved = super::model::Saved::default();
        saved.visit(dir.path().to_string_lossy().into(), None);
        s.save_ui_preferences(
            "remote.files.left",
            &std::collections::BTreeMap::from([("local", saved)]),
        )
        .unwrap();
        (server, dir, c.id, connected.connection_generation.unwrap())
    });
    let (h, _p) = cx.update(|cx| {
        gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1250.), px(800.)),
                    cx,
                ))),
                ..Default::default()
            },
            cx,
            |w, cx| cx.new(|cx| super::super::workbench::Workbench::new((id, generation), w, cx)),
        )
        .unwrap()
    });
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find("terminal-state").is_none()
    })
    .await;
    cx.update_window(h, |_, w, cx| w.click("remote-files-tab", cx))
        .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        w.try_find("right-open-terminal")
            .is_some_and(|b| b.disabled() != Some(true))
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        assert_eq!(w.find("left-open-terminal").disabled(), Some(true));
        w.click("right-open-terminal", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(2), |w, _| {
        w.try_find("file-open-terminal-dialog")
            .is_some_and(|b| b.visible())
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        let modal = w.find("file-open-terminal-dialog").bounds();
        let page = w.find("remote-workbench").bounds();
        assert!((modal.center().x - page.center().x).abs() < px(2.));
        w.click("file-open-terminal-cancel", cx);
        assert_eq!(
            server
                .counts
                .shells
                .load(std::sync::atomic::Ordering::SeqCst),
            1
        );
        w.click("right-open-terminal", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(2), |w, _| {
        w.try_find("file-open-terminal-dialog")
            .is_some_and(|b| b.visible())
    })
    .await;
    cx.update_window(h, |_, w, cx| w.click("file-open-terminal-confirm", cx))
        .unwrap();
    cx.wait_for(h, Duration::from_secs(15), |w, _| {
        w.try_find("terminal-surface").is_some()
            && w.try_find("terminal-state").is_none()
            && !server.counts.directory_shells.lock().unwrap().is_empty()
    })
    .await;
    assert_eq!(
        server.counts.directory_shells.lock().unwrap()[0],
        "cd -- '/home/fixture' && exec \"${SHELL:-/bin/sh}\" -l"
    );
    cx.update_window(h, |_, w, cx| {
        w.click("terminal-close", cx);
        let s = backend::test_services(cx);
        s.ext.shutdown_terminals(&s.async_runtime).unwrap();
    })
    .unwrap();
    drop(dir);
}

#[gpui_kit::test]
async fn native_file_ops_ui_directory_merge_then_file_replace_requires_confirmation(
    cx: &mut TestAppContext,
) {
    use crate::backend::file_ops;
    use deepagent_ssh::{FileConflictPolicy, ServerCopyMethod};
    let (h, p, server, dir) = open(cx).await;
    std::fs::create_dir(dir.path().join("tree")).unwrap();
    std::fs::write(dir.path().join("tree/a.txt"), b"new content").unwrap();
    server
        .counts
        .memory_dirs
        .lock()
        .unwrap()
        .insert("/home/fixture/tree".into());
    server
        .counts
        .memory_files
        .lock()
        .unwrap()
        .insert("/home/fixture/tree/a.txt".into(), b"old content".to_vec());
    let task = cx.update(|cx| {
        let destination = p.read(cx).right.read(cx).selection().unwrap();
        let mut source = p.read(cx).left.read(cx).selection().unwrap();
        source.entries = vec![file_ops::Entry {
            name: "tree".into(),
            path: dir.path().join("tree").to_string_lossy().into(),
            directory: true,
            symlink: false,
        }];
        let s = backend::test_services(cx);
        let plan = file_ops::copy(
            &s,
            source,
            destination,
            FileConflictPolicy::Ask,
            ServerCopyMethod::Relay,
        )
        .unwrap();
        file_ops::submit(&s, &plan, 0).unwrap()
    });
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        p.read(cx)
            .tasks
            .iter()
            .any(|t| t.id == task.id && t.pending_directory_conflict.is_some())
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.click("files-transfer-toggle", cx);
        w.click(format!("directory-conflict-{}-Merge", task.id), cx);
        assert!(
            p.read(cx).decision.is_none(),
            "merge follows original one-click interaction"
        );
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        !p.read(cx).queue_busy
            && p.read(cx)
                .tasks
                .iter()
                .any(|t| t.id == task.id && t.pending_file_conflict.is_some())
    })
    .await;
    cx.update_window(h, |_, w, cx| {
        w.click(format!("file-conflict-{}-Replace", task.id), cx);
        assert!(p.read(cx).decision_open);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(3), |w, _| {
        w.try_find("files-decision-dialog")
            .is_some_and(|d| d.visible())
    })
    .await;
    assert_eq!(
        server.counts.memory_files.lock().unwrap()["/home/fixture/tree/a.txt"],
        b"old content"
    );
    cx.update_window(h, |_, w, cx| {
        let modal = w.find("files-decision-dialog").bounds();
        let page = w.find("remote-file-workspace").bounds();
        assert!((modal.center().x - page.center().x).abs() < px(2.));
        w.click("files-decision-cancel", cx);
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(3), |_, cx| {
        p.read(cx).decision.is_none()
    })
    .await;
    assert_eq!(
        server.counts.memory_files.lock().unwrap()["/home/fixture/tree/a.txt"],
        b"old content"
    );
    cx.update_window(h, |_, w, cx| {
        w.click(format!("file-conflict-{}-Replace", task.id), cx)
    })
    .unwrap();
    cx.wait_for(h, Duration::from_secs(3), |w, _| {
        w.try_find("files-decision-dialog")
            .is_some_and(|d| d.visible())
    })
    .await;
    cx.update_window(h, |_, w, cx| w.click("files-decision-confirm", cx))
        .unwrap();
    cx.wait_for(h, Duration::from_secs(10), |_, cx| {
        p.read(cx).tasks.iter().any(|t| {
            t.id == task.id
                && t.state == deepagent_app_core::file_transfer_service::TransferState::Completed
        })
    })
    .await;
    assert_eq!(
        server.counts.memory_files.lock().unwrap()["/home/fixture/tree/a.txt"],
        b"new content"
    );
}
