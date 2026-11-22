mod support;

use deepagent_ssh::{DirectoryWalkLimits, RemoteFileKind, SshService};
use russh_sftp::protocol::{File, FileAttributes};
use std::sync::{atomic::Ordering, Arc};
use tokio_util::sync::CancellationToken;

async fn fixture() -> (
    support::SshServer,
    tempfile::TempDir,
    Arc<SshService>,
    String,
) {
    let server = support::SshServer::start("127.0.0.1").await;
    let data = tempfile::tempdir().unwrap();
    let trust = data.path().join("known_hosts");
    server.write_trust(&trust);
    let service = Arc::new(SshService::new(data.path().to_path_buf()));
    let id = server.create(&service, Some(&trust)).await.id;
    (server, data, service, id)
}

#[tokio::test]
async fn preview_counts_root_empty_directories_links_and_exact_known_bytes_without_opening_files() {
    let (server, _data, service, id) = fixture().await;
    server
        .counts
        .directories
        .write()
        .unwrap()
        .extend(["/tree", "/tree/空目录"].map(String::from));
    server.counts.files.write().unwrap().extend([
        ("/tree/中文 文件\\name".into(), b"data".to_vec()),
        ("/tree/link".into(), b"/outside".to_vec()),
        ("/outside/keep".into(), b"keep".to_vec()),
    ]);
    server.counts.file_attributes.write().unwrap().extend([
        (
            "/tree/huge".into(),
            FileAttributes {
                permissions: Some(0o100640),
                size: Some(u64::MAX),
                ..FileAttributes::empty()
            },
        ),
        (
            "/tree/unknown-size".into(),
            FileAttributes {
                permissions: Some(0o100640),
                ..FileAttributes::empty()
            },
        ),
        (
            "/tree/link".into(),
            FileAttributes {
                permissions: Some(0o120777),
                ..FileAttributes::empty()
            },
        ),
        ("/tree/unknown-kind".into(), FileAttributes::empty()),
    ]);
    server.counts.directory_entries.write().unwrap().insert(
        "/tree".into(),
        [
            "unknown-size",
            "空目录",
            "中文 文件\\name",
            "link",
            "huge",
            "unknown-kind",
        ]
        .into_iter()
        .map(File::dummy)
        .collect(),
    );
    let before_files = server.counts.files.read().unwrap().clone();
    let before_dirs = server.counts.directories.read().unwrap().clone();
    let preview = service
        .preview_removal(
            &id,
            "/tree/",
            DirectoryWalkLimits::default(),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(preview.version, 1);
    assert_eq!(preview.connection_id, id);
    assert!(preview.connection_generation.parse::<u64>().unwrap() > 0);
    assert_eq!(preview.path, "/tree");
    assert_eq!(preview.root.kind, RemoteFileKind::Directory);
    assert_eq!(
        (
            preview.total_entries,
            preview.total_files,
            preview.total_directories,
            preview.total_symlinks,
            preview.total_other
        ),
        (7, 3, 2, 1, 1)
    );
    assert_eq!(preview.known_bytes, "18446744073709551619");
    assert_eq!(preview.files_with_unknown_size, 1);
    assert_eq!(preview.fingerprint.len(), 64);
    assert!(preview
        .entries
        .windows(2)
        .all(|pair| pair[0].relative_path < pair[1].relative_path));
    assert_eq!(*server.counts.files.read().unwrap(), before_files);
    assert_eq!(*server.counts.directories.read().unwrap(), before_dirs);
    assert_eq!(server.counts.file_opens.load(Ordering::SeqCst), 0);
    assert_eq!(server.counts.commands.load(Ordering::SeqCst), 0);
    assert_eq!(server.auth_count(), 1);
    let wire = serde_json::to_value(&preview).unwrap();
    assert_eq!(wire["knownBytes"], "18446744073709551619");
    assert!(wire["connectionGeneration"].is_string());
}

#[tokio::test]
async fn preview_handles_single_files_and_final_links_without_resolving_link_targets() {
    let (server, _data, service, id) = fixture().await;
    server.counts.files.write().unwrap().extend([
        ("/file".into(), b"abc".to_vec()),
        ("/root-link".into(), b"/".to_vec()),
        ("/keep".into(), b"keep".to_vec()),
    ]);
    server.counts.file_attributes.write().unwrap().insert(
        "/root-link".into(),
        FileAttributes {
            permissions: Some(0o120777),
            ..FileAttributes::empty()
        },
    );
    server
        .counts
        .canonical_paths
        .write()
        .unwrap()
        .insert("/root-link".into(), "/".into());
    let file = service
        .preview_removal(
            &id,
            "/file",
            DirectoryWalkLimits::default(),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(
        (
            file.total_entries,
            file.total_files,
            file.known_bytes.as_str()
        ),
        (1, 1, "3")
    );
    let link = service
        .preview_removal(
            &id,
            "/root-link/",
            DirectoryWalkLimits::default(),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!((link.total_entries, link.total_symlinks), (1, 1));
    assert_eq!(link.path, "/root-link");
    assert!(link.entries.is_empty());
    assert_eq!(server.counts.directory_reads.load(Ordering::SeqCst), 0);
    assert_eq!(server.counts.file_opens.load(Ordering::SeqCst), 0);
    assert_eq!(server.counts.files.read().unwrap()["/keep"], b"keep");
}

#[tokio::test]
async fn preview_rejects_cancelled_invalid_and_root_requests_before_authentication() {
    let (server, _data, service, id) = fixture().await;
    let cancel = CancellationToken::new();
    cancel.cancel();
    assert_eq!(
        service
            .preview_removal(&id, "/file", DirectoryWalkLimits::default(), cancel)
            .await
            .unwrap_err()
            .code,
        "cancelled"
    );
    for path in [
        "",
        "/",
        "///",
        "relative",
        "/a/../b",
        "/a/.",
        "/a//b",
        "/bad\0path",
    ] {
        assert_eq!(
            service
                .preview_removal(
                    &id,
                    path,
                    DirectoryWalkLimits::default(),
                    CancellationToken::new()
                )
                .await
                .unwrap_err()
                .code,
            "invalid",
            "{path:?}"
        );
    }
    assert_eq!(
        service
            .preview_removal(
                &id,
                "/file",
                DirectoryWalkLimits {
                    max_entries: 0,
                    max_depth: 1
                },
                CancellationToken::new()
            )
            .await
            .unwrap_err()
            .code,
        "invalid"
    );
    assert_eq!(server.auth_count(), 0);
}

#[tokio::test]
async fn preview_fingerprint_is_stable_and_changes_with_metadata_or_transport_generation() {
    let (server, _data, service, id) = fixture().await;
    server
        .counts
        .files
        .write()
        .unwrap()
        .insert("/file".into(), b"abc".to_vec());
    let first = service
        .preview_removal(
            &id,
            "/file",
            DirectoryWalkLimits::default(),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    let same = service
        .preview_removal(
            &id,
            "/file",
            DirectoryWalkLimits::default(),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(first.fingerprint, same.fingerprint);
    server
        .counts
        .files
        .write()
        .unwrap()
        .insert("/file".into(), b"abcd".to_vec());
    let changed = service
        .preview_removal(
            &id,
            "/file",
            DirectoryWalkLimits::default(),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_ne!(first.fingerprint, changed.fingerprint);
    service.disconnect(&id).await.unwrap();
    let reconnected = service
        .preview_removal(
            &id,
            "/file",
            DirectoryWalkLimits::default(),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_ne!(
        changed.connection_generation,
        reconnected.connection_generation
    );
    assert_ne!(changed.fingerprint, reconnected.fingerprint);
    assert_eq!(server.auth_count(), 2);
}

#[tokio::test]
async fn preview_refuses_aliases_permissions_and_partial_or_over_limit_listings() {
    let (server, _data, service, id) = fixture().await;
    server
        .counts
        .directories
        .write()
        .unwrap()
        .extend(["/tree", "/alias"].map(String::from));
    server
        .counts
        .files
        .write()
        .unwrap()
        .insert("/tree/keep".into(), b"keep".to_vec());
    server
        .counts
        .canonical_paths
        .write()
        .unwrap()
        .insert("/alias".into(), "/".into());
    assert_eq!(
        service
            .preview_removal(
                &id,
                "/alias",
                DirectoryWalkLimits::default(),
                CancellationToken::new()
            )
            .await
            .unwrap_err()
            .code,
        "invalid"
    );
    assert_eq!(
        service
            .preview_removal(
                &id,
                "/tree",
                DirectoryWalkLimits {
                    max_entries: 1,
                    max_depth: 1
                },
                CancellationToken::new()
            )
            .await
            .unwrap_err()
            .code,
        "limit"
    );
    assert_eq!(
        service
            .preview_removal(
                &id,
                "/denied",
                DirectoryWalkLimits::default(),
                CancellationToken::new()
            )
            .await
            .unwrap_err()
            .code,
        "io"
    );
    server.counts.directory_entries.write().unwrap().insert(
        "/tree".into(),
        vec![File::dummy("keep"), File::dummy("../outside")],
    );
    assert_eq!(
        service
            .preview_removal(
                &id,
                "/tree",
                DirectoryWalkLimits::default(),
                CancellationToken::new()
            )
            .await
            .unwrap_err()
            .code,
        "invalid"
    );
    assert_eq!(server.counts.files.read().unwrap()["/tree/keep"], b"keep");
    assert_eq!(server.counts.file_opens.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn cancelled_preview_closes_directory_handles_and_keeps_the_connection_usable() {
    let (server, _data, service, id) = fixture().await;
    server
        .counts
        .directories
        .write()
        .unwrap()
        .insert("/tree".into());
    let gate = Arc::new(tokio::sync::Notify::new());
    *server.counts.directory_read_gate.write().unwrap() = Some(gate.clone());
    let cancel = CancellationToken::new();
    let worker = service.clone();
    let worker_id = id.clone();
    let worker_cancel = cancel.clone();
    let task = tokio::spawn(async move {
        worker
            .preview_removal(
                &worker_id,
                "/tree",
                DirectoryWalkLimits::default(),
                worker_cancel,
            )
            .await
    });
    tokio::time::timeout(
        std::time::Duration::from_secs(2),
        server.counts.directory_read_started.notified(),
    )
    .await
    .unwrap();
    cancel.cancel();
    *server.counts.directory_read_gate.write().unwrap() = None;
    gate.notify_one();
    let error = tokio::time::timeout(std::time::Duration::from_secs(1), task)
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    assert_eq!(error.code, "cancelled");
    assert_eq!(server.counts.directory_closes.load(Ordering::SeqCst), 1);
    let next = service
        .preview_removal(
            &id,
            "/tree",
            DirectoryWalkLimits::default(),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!((next.total_entries, next.total_directories), (1, 1));
    assert_eq!(server.auth_count(), 1);
}

#[tokio::test]
async fn preview_refuses_a_target_directory_alias_changed_while_listing() {
    let (server, _data, service, id) = fixture().await;
    server
        .counts
        .directories
        .write()
        .unwrap()
        .insert("/tree".into());
    server
        .counts
        .files
        .write()
        .unwrap()
        .insert("/tree/keep".into(), b"keep".to_vec());
    let gate = Arc::new(tokio::sync::Notify::new());
    *server.counts.directory_read_gate.write().unwrap() = Some(gate.clone());
    let worker = service.clone();
    let worker_id = id.clone();
    let task = tokio::spawn(async move {
        worker
            .preview_removal(
                &worker_id,
                "/tree",
                DirectoryWalkLimits::default(),
                CancellationToken::new(),
            )
            .await
    });
    tokio::time::timeout(
        std::time::Duration::from_secs(2),
        server.counts.directory_read_started.notified(),
    )
    .await
    .unwrap();
    server
        .counts
        .canonical_paths
        .write()
        .unwrap()
        .insert("/tree".into(), "/".into());
    *server.counts.directory_read_gate.write().unwrap() = None;
    gate.notify_one();
    let result = tokio::time::timeout(std::time::Duration::from_secs(2), task)
        .await
        .unwrap()
        .unwrap();
    assert!(
        matches!(&result, Err(error) if error.code == "invalid"),
        "changed target identity: {result:?}"
    );
    assert_eq!(server.counts.files.read().unwrap()["/tree/keep"], b"keep");
    assert_eq!(server.counts.file_opens.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn preview_compares_modification_time_without_treating_access_time_as_a_change() {
    for changed_mtime in [false, true] {
        let (server, _data, service, id) = fixture().await;
        server
            .counts
            .directories
            .write()
            .unwrap()
            .insert("/tree".into());
        server.counts.file_attributes.write().unwrap().insert(
            "/tree".into(),
            FileAttributes {
                permissions: Some(0o040750),
                atime: Some(1),
                mtime: Some(1),
                ..FileAttributes::empty()
            },
        );
        let gate = Arc::new(tokio::sync::Notify::new());
        *server.counts.directory_read_gate.write().unwrap() = Some(gate.clone());
        let worker = service.clone();
        let worker_id = id.clone();
        let task = tokio::spawn(async move {
            worker
                .preview_removal(
                    &worker_id,
                    "/tree",
                    DirectoryWalkLimits::default(),
                    CancellationToken::new(),
                )
                .await
        });
        tokio::time::timeout(
            std::time::Duration::from_secs(2),
            server.counts.directory_read_started.notified(),
        )
        .await
        .unwrap();
        {
            let mut attrs = server.counts.file_attributes.write().unwrap();
            let root = attrs.get_mut("/tree").unwrap();
            root.atime = Some(2);
            if changed_mtime {
                root.mtime = Some(2);
            }
        }
        *server.counts.directory_read_gate.write().unwrap() = None;
        gate.notify_one();
        let result = tokio::time::timeout(std::time::Duration::from_secs(2), task)
            .await
            .unwrap()
            .unwrap();
        if changed_mtime {
            assert_eq!(result.unwrap_err().code, "conflict");
        } else {
            let first = result.unwrap();
            let next = service
                .preview_removal(
                    &id,
                    "/tree",
                    DirectoryWalkLimits::default(),
                    CancellationToken::new(),
                )
                .await
                .unwrap();
            assert_eq!(first.fingerprint, next.fingerprint);
            assert_eq!(first.root.accessed_ms, Some(1000));
            assert_eq!(next.root.accessed_ms, Some(2000));
        }
    }
}
