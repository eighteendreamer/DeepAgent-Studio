use crate::backend::{
    self,
    files::{self, FileEndpoint},
};
use gpui_kit::{
    component::WindowExt,
    px, size,
    test::{TestAppContextExt, TestEventExt, TestQueryExt, TestWindowExt},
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
async fn context_action(
    cx: &mut TestAppContext,
    h: AnyWindowHandle,
    panel: &Entity<super::panel::FilePanel>,
    index: usize,
    action: &str,
) {
    let root = cx
        .update_window(h, |_, w, cx| {
            let p = panel.read(cx);
            let position = w
                .find(format!("{}-file-entry-{index}", p.side))
                .bounds()
                .center();
            let root = p.menu_id(index);
            w.pointer_down(position, gpui_kit::MouseButton::Right, cx);
            w.pointer_up(position, gpui_kit::MouseButton::Right, cx);
            root
        })
        .unwrap();
    let item = ElementId::NamedChild(
        ElementId::from(root.clone()).into(),
        format!("item-{action}").into(),
    );
    cx.wait_for(h, Duration::from_secs(3), |w, _| {
        w.try_find(item.clone()).is_some_and(|e| e.visible())
    })
    .await;
    cx.update_window(h, |_, w, cx| w.click(item.clone(), cx))
        .unwrap();
    cx.wait_for(h, Duration::from_secs(3), |w, _| {
        w.try_find(item.clone()).is_none()
    })
    .await;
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
    let (right, index) = cx
        .update_window(h, |_, w, cx| {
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
            (right, index)
        })
        .unwrap();
    context_action(cx, h, &right, index, "properties").await;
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
    })
    .unwrap();
    let right = cx.update(|cx| p.read(cx).right.clone());
    let index = cx.update(|cx| {
        right
            .read(cx)
            .listing
            .as_ref()
            .unwrap()
            .files
            .entries
            .iter()
            .position(|e| e.name == "中文.txt")
            .unwrap()
    });
    context_action(cx, h, &right, index, "copy-name").await;
    cx.update_window(h, |_, w, cx| {
        assert!(crate::feedback::copy_notification(w, cx).is_some());
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().as_deref(),
            Some("中文.txt")
        );
    })
    .unwrap();
    context_action(cx, h, &right, index, "copy-path").await;
    cx.update_window(h, |_, w, cx| {
        assert!(crate::feedback::copy_notification(w, cx).is_some());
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
fn recovery_copy_keeps_size_and_restarts_only_its_own_timer(cx: &mut TestAppContext) {
    use gpui_kit::{div, Context, IntoElement, ParentElement, Render, Styled};
    struct Recovery;
    impl Render for Recovery {
        fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .flex()
                .child(super::editor_view::copy_button("a", "a.txt", w, cx))
                .child(super::editor_view::copy_button("b", "b.txt", w, cx))
        }
    }
    let h = cx.update(|cx| {
        gpui_kit::init(cx);
        crate::theme::init(cx);
        cx.set_reduce_motion(true);
        gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| cx.new(|_| Recovery))
            .unwrap()
            .0
    });
    let bounds = cx
        .update_window(h, |_, w, cx| {
            w.render_frame(cx);
            let before = w.find("editor-copy-a").bounds();
            w.click("editor-copy-a", cx);
            before
        })
        .unwrap();
    for (elapsed, expected, repeat) in [
        (1000, "路径已复制", true),
        (1000, "路径已复制", false),
        (850, "复制恢复路径", false),
    ] {
        cx.run_until_parked();
        cx.executor().advance_clock(Duration::from_millis(elapsed));
        cx.run_until_parked();
        cx.update_window(h, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(
                cx.read_from_clipboard().unwrap().text().as_deref(),
                Some("a.txt")
            );
            assert_eq!(w.find("editor-copy-a").bounds(), bounds);
            assert_eq!(w.find("editor-copy-a").label(), Some(expected));
            assert_eq!(w.find("editor-copy-b").label(), Some("复制恢复路径"));
            if repeat {
                w.click("editor-copy-a", cx);
            }
        })
        .unwrap();
    }
}

#[gpui_kit::test]
async fn file_context_menu_right_click_targets_both_panels_without_changing_primary_clicks(
    cx: &mut TestAppContext,
) {
    let (h, p, _server, _dir) = open(cx).await;
    for side in ["left", "right"] {
        let panel = cx.update(|cx| {
            if side == "left" {
                p.read(cx).left.clone()
            } else {
                p.read(cx).right.clone()
            }
        });
        let (file, directory) = cx.update(|cx| {
            let entries = &panel.read(cx).listing.as_ref().unwrap().files.entries;
            (
                entries
                    .iter()
                    .position(|e| !e.is_dir && !e.is_symlink && e.name.ends_with(".txt"))
                    .unwrap(),
                entries
                    .iter()
                    .position(|e| e.is_dir && !e.is_symlink)
                    .unwrap(),
            )
        });
        cx.update_window(h, |_, w, cx| {
            for old in ["copy-name", "copy-path", "properties", "extract", "editor"] {
                assert!(w.try_find(format!("{side}-{old}")).is_none());
            }
            w.click(format!("{side}-file-entry-{file}"), cx);
            let menu = ElementId::NamedChild(
                ElementId::from(panel.read(cx).menu_id(file)).into(),
                "menu".into(),
            );
            assert!(
                w.try_find(menu).is_none(),
                "a primary click selects without opening the menu"
            );
        })
        .unwrap();
        // Right-clicking an unselected directory changes only this panel's target.
        context_action(cx, h, &panel, directory, "copy-path").await;
        cx.update_window(h, |_, w, cx| {
            let path = panel.read(cx).listing.as_ref().unwrap().files.entries[directory]
                .path
                .clone();
            assert_eq!(
                cx.read_from_clipboard().unwrap().text().as_deref(),
                Some(path.as_str())
            );
            assert_eq!(
                panel.read(cx).selected,
                std::collections::BTreeSet::from([path])
            );
            let point = w
                .find(format!("{side}-file-entry-{directory}"))
                .bounds()
                .center();
            w.pointer_down(point, gpui_kit::MouseButton::Right, cx);
            w.pointer_up(point, gpui_kit::MouseButton::Right, cx);
        })
        .unwrap();
        let root = cx.update(|cx| panel.read(cx).menu_id(directory));
        let item = |key: &str| {
            ElementId::NamedChild(
                ElementId::from(root.clone()).into(),
                format!("item-{key}").into(),
            )
        };
        cx.wait_for(h, Duration::from_secs(3), |w, _| {
            w.try_find(item("extract")).is_some_and(|e| e.visible())
        })
        .await;
        cx.update_window(h, |_, w, cx| {
            // Arc renders MenuItem rather than Button; verify disabled behavior
            // through real clicks instead of assuming a Button disabled attribute.
            w.click(item("extract"), cx);
            w.click(item("editor"), cx);
            if side == "left" {
                w.click(item("properties"), cx);
            }
            assert!(p.read(cx).dialog.is_none());
            let bounds = w.find(format!("{side}-file-entry-{directory}")).bounds();
            let outside = gpui_kit::point(bounds.left() + px(8.), bounds.center().y);
            w.pointer_down(outside, gpui_kit::MouseButton::Left, cx);
            w.pointer_up(outside, gpui_kit::MouseButton::Left, cx);
        })
        .unwrap();
        cx.wait_for(h, Duration::from_secs(3), |w, _| {
            w.try_find(item("extract")).is_none()
        })
        .await;
        context_action(cx, h, &panel, file, "copy-name").await;
        // A directory reload retires the keyed menu rather than reusing it for another row.
        cx.update_window(h, |_, w, cx| {
            let point = w
                .find(format!("{side}-file-entry-{file}"))
                .bounds()
                .center();
            w.pointer_down(point, gpui_kit::MouseButton::Right, cx);
            w.pointer_up(point, gpui_kit::MouseButton::Right, cx);
        })
        .unwrap();
        let root = cx.update(|cx| panel.read(cx).menu_id(file));
        let stale = ElementId::NamedChild(ElementId::from(root).into(), "item-copy-name".into());
        cx.wait_for(h, Duration::from_secs(3), |w, _| {
            w.try_find(stale.clone()).is_some_and(|e| e.visible())
        })
        .await;
        cx.update_window(h, |_, w, cx| panel.update(cx, |p, cx| p.refresh(w, cx)))
            .unwrap();
        cx.wait_for(h, Duration::from_secs(10), |w, cx| {
            !panel.read(cx).busy && w.try_find(stale.clone()).is_none()
        })
        .await;
    }
    // Opening another row/panel replaces the previous menu, including without a left click.
    for (left, index) in [(true, 0), (true, 1), (false, 0)] {
        cx.update_window(h, |_, w, cx| {
            let side = if left { "left" } else { "right" };
            let bounds = w.find(format!("{side}-file-entry-{index}")).bounds();
            let point = if left && index == 1 {
                gpui_kit::point(bounds.left() + px(8.), bounds.center().y)
            } else {
                bounds.center()
            };
            w.pointer_down(point, gpui_kit::MouseButton::Right, cx);
            w.pointer_up(point, gpui_kit::MouseButton::Right, cx);
        })
        .unwrap();
        cx.wait_for(h, Duration::from_secs(3), |w, cx| {
            let panel = if left {
                &p.read(cx).left
            } else {
                &p.read(cx).right
            };
            let menu = ElementId::NamedChild(
                ElementId::from(panel.read(cx).menu_id(index)).into(),
                "menu".into(),
            );
            w.try_find(menu).is_some_and(|e| e.visible())
                && w.find_all_by_role(gpui_kit::Role::Menu).len() == 1
        })
        .await;
    }
    cx.update_window(h, |_, w, cx| w.click("left-file-entry-0", cx))
        .unwrap();
    cx.wait_for(h, Duration::from_secs(3), |w, _| {
        w.find_all_by_role(gpui_kit::Role::Menu).is_empty()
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
        assert!(p.read(cx).right.read(cx).selection().is_none());
        assert!(w.try_find("right-copy-path").is_none());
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
async fn file_workspace_open_directory_adds_tab_and_preserves_existing_shell(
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
            |w, cx| cx.new(|cx| super::super::workbench::Workbench::new((id, generation), w, cx)),
        )
        .unwrap()
    });
    cx.wait_for(h, Duration::from_secs(10), |w, _| {
        server
            .counts
            .shells
            .load(std::sync::atomic::Ordering::SeqCst)
            == 1
            && w.try_find("terminal-state").is_none()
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
    cx.wait_for(h, Duration::from_secs(15), |w, _| {
        w.try_find("remote-terminal-workspace").is_some()
            && !server.counts.directory_shells.lock().unwrap().is_empty()
            && server
                .counts
                .shells
                .load(std::sync::atomic::Ordering::SeqCst)
                == 2
    })
    .await;
    assert_eq!(
        server.counts.directory_shells.lock().unwrap()[0],
        "cd -- '/home/fixture' && exec \"${SHELL:-/bin/sh}\" -l"
    );
    assert_eq!(
        server
            .counts
            .shell_closed
            .load(std::sync::atomic::Ordering::SeqCst),
        0,
        "adding a directory terminal must retain the existing Shell"
    );
    cx.update_window(h, |_, w, cx| p.update(cx, |p, cx| p.retire(w, cx)))
        .unwrap();
    cx.update(|cx| {
        let s = backend::test_services(cx);
        s.ext.shutdown_terminals(&s.async_runtime).unwrap();
    });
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
