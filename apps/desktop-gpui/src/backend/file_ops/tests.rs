use super::*;
use crate::{
    backend::{files::FileEndpoint, Services},
    test_support::ssh_terminal::Server,
};
use deepagent_app_core::file_transfer_service::{ConflictResponse, TransferState as S};
use deepagent_ssh::{DirectoryConflictPolicy as D, FileConflictPolicy as F, ServerCopyMethod as M};
use std::sync::atomic::Ordering;

fn fixture(s: &Services) -> (Server, tempfile::TempDir, Target) {
    let server = s.async_runtime.block_on(Server::start());
    let dir = tempfile::tempdir().unwrap();
    let dto = server.seed(s, dir.path());
    let generation = s.async_runtime.block_on(async {
        s.ext.ssh().connect(&dto.id).await.unwrap();
        s.ext
            .ssh()
            .connection_details(&dto.id)
            .await
            .unwrap()
            .transport_generation
    });
    (
        server,
        dir,
        Target {
            id: dto.id,
            generation,
            path: "/home/fixture/中文.txt".into(),
        },
    )
}
fn local(dir: &std::path::Path, names: &[(&str, bool)]) -> Selection {
    Selection {
        endpoint: FileEndpoint::Local,
        generation: None,
        cwd: dir.to_string_lossy().into(),
        entries: names
            .iter()
            .map(|(name, directory)| Entry {
                name: (*name).into(),
                path: dir.join(name).to_string_lossy().into(),
                directory: *directory,
                symlink: false,
            })
            .collect(),
    }
}
fn remote(t: &Target, cwd: &str, names: &[(&str, bool)]) -> Selection {
    Selection {
        endpoint: FileEndpoint::Ssh {
            connection_id: t.id.clone(),
        },
        generation: Some(t.generation),
        cwd: cwd.into(),
        entries: names
            .iter()
            .map(|(name, directory)| Entry {
                name: (*name).into(),
                path: format!("{cwd}/{name}"),
                directory: *directory,
                symlink: false,
            })
            .collect(),
    }
}
async fn until(
    queue: &TransferCoordinator,
    id: &str,
    predicate: impl Fn(&TransferTask) -> bool,
) -> TransferTask {
    tokio::time::timeout(Duration::from_secs(15), async {
        let mut revision = None;
        loop {
            let snapshot = queue
                .watch(revision.as_deref(), Duration::from_secs(1))
                .await
                .unwrap();
            if let Some(t) = snapshot.tasks.into_iter().find(|t| t.id == id) {
                if predicate(&t) {
                    return t;
                }
            }
            revision = Some(snapshot.revision);
        }
    })
    .await
    .unwrap()
}
#[test]
fn native_file_ops_roundtrip_conflict_retry_lstat_chmod_and_stale_generation() {
    let s = Services::open().unwrap();
    let (server, dir, target) = fixture(&s);
    let data = "真实文件 roundtrip 中文😀".as_bytes();
    std::fs::write(dir.path().join("upload.txt"), data).unwrap();
    let plan = copy(
        &s,
        local(dir.path(), &[("upload.txt", false)]),
        remote(&target, "/home/fixture", &[]),
        F::Ask,
        M::Relay,
    )
    .unwrap();
    let task = submit(&s, &plan, 0).unwrap();
    let files = s.ext.files().unwrap();
    assert!(Arc::ptr_eq(&files, &s.ext.files().unwrap()));
    let done = s
        .async_runtime
        .block_on(until(&files.queue, &task.id, |t| t.state.terminal()));
    assert_eq!(done.state, S::Completed, "{:?}", done.error);
    assert_eq!(
        server.counts.memory_files.lock().unwrap()["/home/fixture/upload.txt"],
        data
    );
    assert_eq!(done.receipt.as_ref().unwrap().bytes, data.len().to_string());
    assert_eq!(done.receipt.as_ref().unwrap().sha256.len(), 64);
    let conflict = submit(&s, &plan, 0).unwrap();
    let failed = s
        .async_runtime
        .block_on(until(&files.queue, &conflict.id, |t| t.state.terminal()));
    assert_eq!(failed.error.unwrap().code, "conflict");
    let keep = s
        .async_runtime
        .block_on(
            files
                .queue
                .retry_with_policies(&conflict.id, F::KeepBoth, None),
        )
        .unwrap();
    let kept = s
        .async_runtime
        .block_on(until(&files.queue, &keep.id, |t| t.state.terminal()));
    assert_eq!(kept.state, S::Completed, "{:?}", kept.error);
    let kept_path = kept.receipt.unwrap().destination_path.unwrap();
    assert_ne!(kept_path, "/home/fixture/upload.txt");
    let out = tempfile::tempdir().unwrap();
    let down = copy(
        &s,
        remote(&target, "/home/fixture", &[("upload.txt", false)]),
        local(out.path(), &[]),
        F::Ask,
        M::Relay,
    )
    .unwrap();
    let down = submit(&s, &down, 0).unwrap();
    let down = s
        .async_runtime
        .block_on(until(&files.queue, &down.id, |t| t.state.terminal()));
    assert_eq!(down.state, S::Completed, "{:?}", down.error);
    assert_eq!(std::fs::read(out.path().join("upload.txt")).unwrap(), data);
    let m = metadata(&s, target.clone()).unwrap();
    assert_eq!(m.size_bytes.as_deref(), Some("3"));
    assert!(!m.followed_symlinks);
    assert_eq!(realpath(&s, target.clone()).unwrap(), target.path);
    let mut link = target.clone();
    link.path = "/home/fixture/link".into();
    assert_eq!(
        metadata(&s, link.clone()).unwrap().kind,
        deepagent_ssh::RemoteFileKind::Symlink
    );
    assert!(realpath(&s, link).is_err());
    let chmod_plan = chmod(&s, target.clone(), 0o600, false).unwrap();
    let change = submit(&s, &chmod_plan, 0).unwrap();
    let change = s
        .async_runtime
        .block_on(until(&files.queue, &change.id, |t| t.state.terminal()));
    assert_eq!(change.state, S::Completed, "{:?}", change.error);
    assert_eq!(
        metadata(&s, target.clone()).unwrap().permissions.unwrap() & 0o7777,
        0o600
    );
    let mut stale = plan.clone();
    stale.guards[0].generation += 1;
    let before = s
        .async_runtime
        .block_on(files.queue.snapshot())
        .unwrap()
        .len();
    assert!(submit(&s, &stale, 0).is_err());
    assert_eq!(
        s.async_runtime
            .block_on(files.queue.snapshot())
            .unwrap()
            .len(),
        before
    );
    let count = server.counts.memory_files.lock().unwrap().len();
    s.async_runtime
        .block_on(files.queue.clear_finished())
        .unwrap();
    assert!(s
        .async_runtime
        .block_on(files.queue.snapshot())
        .unwrap()
        .is_empty());
    assert_eq!(
        server.counts.memory_files.lock().unwrap().len(),
        count,
        "clearing queue must never delete transferred files"
    );
}
#[test]
fn native_file_ops_directory_conflicts_nonce_cancel_and_observer_drop() {
    let s = Services::open().unwrap();
    let (server, dir, target) = fixture(&s);
    std::fs::create_dir(dir.path().join("tree")).unwrap();
    std::fs::write(dir.path().join("tree/a.txt"), b"a").unwrap();
    let plan = copy(
        &s,
        local(dir.path(), &[("tree", true)]),
        remote(&target, "/home/fixture", &[]),
        F::Ask,
        M::Relay,
    )
    .unwrap();
    let files = s.ext.files().unwrap();
    let first = submit(&s, &plan, 0).unwrap();
    let done = s
        .async_runtime
        .block_on(until(&files.queue, &first.id, |t| t.state.terminal()));
    assert_eq!(done.state, S::Completed, "{:?}", done.error);
    let task = submit(&s, &plan, 0).unwrap();
    let pending = s.async_runtime.block_on(until(&files.queue, &task.id, |t| {
        t.pending_directory_conflict.is_some()
    }));
    let root = pending.pending_directory_conflict.unwrap();
    s.async_runtime
        .block_on(files.queue.resolve_directory_conflict(
            &task.id,
            ConflictResponse {
                version: root.version,
                id: root.id.clone(),
                attempt: root.attempt,
                decision: D::Merge,
            },
        ))
        .unwrap();
    let pending = s.async_runtime.block_on(until(&files.queue, &task.id, |t| {
        t.pending_file_conflict.is_some()
    }));
    let conflict = pending.pending_file_conflict.unwrap();
    let response = ConflictResponse {
        version: conflict.version,
        id: conflict.id.clone(),
        attempt: conflict.attempt,
        decision: deepagent_ssh::FileConflictDecision {
            policy: F::Skip,
            apply_to_remaining_files: true,
        },
    };
    let mut stale = response.clone();
    stale.id = "stale-nonce".into();
    assert!(s
        .async_runtime
        .block_on(files.queue.resolve_file_conflict(&task.id, stale))
        .is_err());
    s.async_runtime
        .block_on(
            files
                .queue
                .resolve_file_conflict(&task.id, response.clone()),
        )
        .unwrap();
    let done = s
        .async_runtime
        .block_on(until(&files.queue, &task.id, |t| t.state.terminal()));
    assert_eq!(done.state, S::Completed, "{:?}", done.error);
    assert_eq!(done.skipped_files, 1);
    assert!(s
        .async_runtime
        .block_on(files.queue.resolve_file_conflict(&task.id, response))
        .is_err());
    server.counts.pause_writes.store(true, Ordering::Release);
    server.counts.writes_started.store(false, Ordering::Release);
    std::fs::write(dir.path().join("cancel.bin"), vec![7; 128 * 1024]).unwrap();
    let plan = copy(
        &s,
        local(dir.path(), &[("cancel.bin", false)]),
        remote(&target, "/home/fixture", &[]),
        F::Ask,
        M::Relay,
    )
    .unwrap();
    let (observation, rx) = observe(&s).unwrap();
    s.async_runtime.block_on(rx.recv()).unwrap().unwrap();
    let task = submit(&s, &plan, 0).unwrap();
    drop(observation);
    drop(rx);
    s.async_runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(5), async {
            while !server.counts.writes_started.load(Ordering::Acquire) {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
    });
    assert!(
        !s.async_runtime
            .block_on(files.queue.snapshot())
            .unwrap()
            .iter()
            .find(|t| t.id == task.id)
            .unwrap()
            .state
            .terminal(),
        "dropping page observation must not cancel its transfer"
    );
    s.async_runtime
        .block_on(files.queue.cancel(&task.id))
        .unwrap();
    server.counts.pause_writes.store(false, Ordering::Release);
    let cancelled = s
        .async_runtime
        .block_on(until(&files.queue, &task.id, |t| t.state.terminal()));
    assert_eq!(cancelled.state, S::Cancelled, "{:?}", cancelled.error);
    assert!(
        !server
            .counts
            .memory_files
            .lock()
            .unwrap()
            .keys()
            .any(|k| k.ends_with(".part") || k.ends_with("cancel.bin")),
        "cancelled staging must be cleaned and never published"
    );
    s.async_runtime.block_on(files.shutdown()).unwrap();
}
#[test]
fn native_file_ops_ssh_relay_uses_fingerprint_and_rejects_changed_preview() {
    let s = Services::open().unwrap();
    let (source, _dir, a) = fixture(&s);
    let (destination, _dir2, b) = fixture(&s);
    source
        .counts
        .memory_files
        .lock()
        .unwrap()
        .insert("/home/fixture/relay.txt".into(), b"relay payload".to_vec());
    let from = remote(&a, "/home/fixture", &[("relay.txt", false)]);
    let to = remote(&b, "/home/fixture", &[]);
    let plan = copy(&s, from.clone(), to.clone(), F::Ask, M::Relay).unwrap();
    assert!(!plan.blocked);
    let files = s.ext.files().unwrap();
    let task = submit(&s, &plan, 0).unwrap();
    let done = s
        .async_runtime
        .block_on(until(&files.queue, &task.id, |t| t.state.terminal()));
    assert_eq!(done.state, S::Completed, "{:?}", done.error);
    assert_eq!(
        destination.counts.memory_files.lock().unwrap()["/home/fixture/relay.txt"],
        b"relay payload"
    );
    let blocked = copy(&s, from.clone(), to.clone(), F::Ask, M::Relay).unwrap();
    assert!(blocked.blocked);
    let plan = copy(&s, from, to, F::Replace, M::Relay).unwrap();
    destination.counts.memory_files.lock().unwrap().insert(
        "/home/fixture/relay.txt".into(),
        b"different size after preview".to_vec(),
    );
    let task = submit(&s, &plan, 0).unwrap();
    let failed = s
        .async_runtime
        .block_on(until(&files.queue, &task.id, |t| t.state.terminal()));
    assert_eq!(failed.state, S::Failed);
    assert_eq!(failed.error.unwrap().code, "conflict");
    assert_eq!(
        destination.counts.memory_files.lock().unwrap()["/home/fixture/relay.txt"],
        b"different size after preview"
    );
}
#[test]
fn native_file_ops_rejects_unsupported_selection_and_formats_safe_archive_preview() {
    let s = Services::open().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let from = local(dir.path(), &[("x", false)]);
    assert!(copy(&s, from.clone(), from.clone(), F::Ask, M::Relay).is_err());
    let mut from = from;
    from.entries[0].symlink = true;
    assert!(copy(&s, from.clone(), from, F::Ask, M::Relay).is_err());
    for name in ["..", "a/b", "a\\b", "a:b", "\0"] {
        assert!(join(&FileEndpoint::Local, "C:\\temp", name).is_err());
    }
    assert_eq!(
        join(&FileEndpoint::Local, "C:\\", "中文.txt").unwrap(),
        "C:\\中文.txt"
    );
    assert_eq!(
        join(
            &FileEndpoint::Ssh {
                connection_id: "a".into()
            },
            "/",
            "a"
        )
        .unwrap(),
        "/a"
    );
    let details=archive_details(&serde_json::json!({"format":"zip","entries":[{"path":"中文.txt","directory":false,"sizeBytes":"3"}],"totalBytes":"3","conflicts":0,"maxEntries":10000,"maxBytes":"536870912"})).unwrap();
    assert!(details.iter().any(|d| d.contains("中文.txt")));
    assert!(archive_details(&serde_json::json!({})).is_err());
    let files = s.ext.files().unwrap();
    let error = s
        .async_runtime
        .block_on(
            files
                .editor
                .open(deepagent_app_core::external_editor::EditorOpenRequest {
                    connection_id: "none".into(),
                    remote_path: "/x".into(),
                    executable: "relative-editor.exe".into(),
                    arguments: vec![],
                    auto_upload: false,
                }),
        )
        .unwrap_err();
    assert!(error.contains("absolute editor executable"));
    assert!(s.async_runtime.block_on(files.editor.list()).is_empty());
}
#[test]
fn native_file_ops_external_editor_upload_conflict_recovery_and_close_retains_local() {
    let s = Services::open().unwrap();
    let (server, _dir, target) = fixture(&s);
    let files = s.ext.files().unwrap();
    // Reuse this already-built test harness in list-only mode. It exits without
    // editing, invoking a shell or launching a real editor; the service and SFTP
    // watcher/conditional-upload path remain the production implementation.
    let session = s
        .async_runtime
        .block_on(
            files
                .editor
                .open(deepagent_app_core::external_editor::EditorOpenRequest {
                    connection_id: target.id.clone(),
                    remote_path: target.path.clone(),
                    executable: std::env::current_exe().unwrap().to_string_lossy().into(),
                    arguments: vec!["--list".into()],
                    auto_upload: false,
                }),
        )
        .unwrap();
    assert_eq!(std::fs::read(&session.local_path).unwrap(), b"abc");
    std::fs::write(&session.local_path, b"edited local").unwrap();
    s.async_runtime
        .block_on(files.editor.resolve(&session.id, "resume", None))
        .unwrap();
    s.async_runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(12), async {
            loop {
                let e = files
                    .editor
                    .list()
                    .await
                    .into_iter()
                    .find(|e| e.id == session.id)
                    .unwrap();
                if e.task_id.is_none()
                    && server.counts.memory_files.lock().unwrap()[&target.path] == b"edited local"
                {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(30)).await;
            }
        })
        .await
        .unwrap();
    });
    server
        .counts
        .memory_files
        .lock()
        .unwrap()
        .insert(target.path.clone(), b"remote modified".to_vec());
    std::fs::write(&session.local_path, b"second local edit").unwrap();
    s.async_runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(12), async {
            loop {
                let e = files
                    .editor
                    .list()
                    .await
                    .into_iter()
                    .find(|e| e.id == session.id)
                    .unwrap();
                if e.state == "conflict" && e.task_id.is_none() {
                    assert!(!e.auto_upload);
                    break;
                }
                tokio::time::sleep(Duration::from_millis(30)).await;
            }
        })
        .await
        .unwrap();
    });
    assert_eq!(
        std::fs::read(&session.local_path).unwrap(),
        b"second local edit"
    );
    assert_eq!(
        server.counts.memory_files.lock().unwrap()[&target.path],
        b"remote modified"
    );
    let saved = s
        .async_runtime
        .block_on(files.editor.resolve(
            &session.id,
            "save_as",
            Some("/home/fixture/recovered.txt".into()),
        ))
        .unwrap();
    assert!(saved.auto_upload);
    assert_eq!(saved.remote_path, "/home/fixture/recovered.txt");
    // resolve(save_as) arms the existing two-second observer. It deliberately
    // does not promise immediate admission or a task id in its return value.
    s.async_runtime.block_on(async {
        tokio::time::timeout(Duration::from_secs(12), async {
            loop {
                let e = files
                    .editor
                    .list()
                    .await
                    .into_iter()
                    .find(|e| e.id == session.id)
                    .unwrap();
                let published = server
                    .counts
                    .memory_files
                    .lock()
                    .unwrap()
                    .get("/home/fixture/recovered.txt")
                    .is_some_and(|v| v == b"second local edit");
                if published && e.task_id.is_none() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(30)).await;
            }
        })
        .await
        .unwrap();
    });
    assert_eq!(
        server.counts.memory_files.lock().unwrap()["/home/fixture/recovered.txt"],
        b"second local edit"
    );
    s.async_runtime
        .block_on(files.editor.resolve(&session.id, "pause", None))
        .unwrap();
    std::fs::write(&session.local_path, b"unsent local recovery").unwrap();
    server.counts.memory_files.lock().unwrap().insert(
        "/home/fixture/recovered.txt".into(),
        b"fresh remote version".to_vec(),
    );
    let reloaded = s
        .async_runtime
        .block_on(files.editor.resolve(&session.id, "reload", None))
        .unwrap();
    assert!(!reloaded.auto_upload);
    assert_eq!(
        std::fs::read(&session.local_path).unwrap(),
        b"fresh remote version"
    );
    assert!(
        std::fs::read_dir(std::path::Path::new(&session.local_path).parent().unwrap())
            .unwrap()
            .filter_map(|e| e.ok())
            .any(
                |e| e.file_name().to_string_lossy().contains("local-backup-")
                    && std::fs::read(e.path()).unwrap() == b"unsent local recovery"
            )
    );
    let closed = s
        .async_runtime
        .block_on(files.editor.resolve(&session.id, "close", None))
        .unwrap();
    assert_eq!(closed.state, "closed_local_retained");
    assert_eq!(
        std::fs::read(&closed.local_path).unwrap(),
        b"fresh remote version"
    );
    assert!(s.async_runtime.block_on(files.editor.list()).is_empty());
}
