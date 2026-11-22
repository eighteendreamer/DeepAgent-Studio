mod support;

use deepagent_ssh::{DirectoryWalkLimits, RemoteRemovalRequest, SshService};
use russh_sftp::protocol::FileAttributes;
use std::sync::{Arc, Mutex};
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
    server
        .counts
        .directories
        .write()
        .unwrap()
        .extend(["/tree", "/tree/empty", "/tree/nested"].map(String::from));
    server.counts.files.write().unwrap().extend([
        ("/tree/a".into(), b"a".to_vec()),
        ("/tree/nested/b".into(), b"b".to_vec()),
        ("/keep".into(), b"keep".to_vec()),
    ]);
    (server, data, service, id)
}

async fn request(service: &SshService, id: &str) -> RemoteRemovalRequest {
    let preview = service
        .preview_removal(
            id,
            "/tree",
            DirectoryWalkLimits::default(),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    RemoteRemovalRequest::from(&preview)
}

#[tokio::test]
async fn confirmed_removal_deletes_descendants_before_parents_and_reports_acknowledged_progress() {
    let (server, _data, service, id) = fixture().await;
    let request = request(&service, &id).await;
    let progress = Arc::new(Mutex::new(Vec::new()));
    let observed = progress.clone();
    let receipt = service
        .execute_removal(
            request,
            DirectoryWalkLimits::default(),
            CancellationToken::new(),
            Arc::new(move |value| observed.lock().unwrap().push(value)),
        )
        .await
        .unwrap();
    assert_eq!((receipt.total_entries, receipt.deleted_entries), (5, 5));
    assert_eq!(
        receipt.deleted_paths.last().map(String::as_str),
        Some("/tree")
    );
    assert!(!receipt.deleted_paths_truncated);
    assert!(receipt.uncertain_path.is_none());
    assert!(!server.counts.directories.read().unwrap().contains("/tree"));
    assert_eq!(
        *server.counts.files.read().unwrap(),
        [("/keep".into(), b"keep".to_vec())].into()
    );
    let updates = progress.lock().unwrap();
    assert_eq!(updates.first().unwrap().deleted_entries, 0);
    assert_eq!(updates.last().unwrap().deleted_entries, 5);
    assert!(updates
        .windows(2)
        .all(|pair| pair[0].deleted_entries <= pair[1].deleted_entries));
    assert!(updates.iter().all(|value| value.total_entries == 5));
    assert_eq!(server.auth_count(), 1);
}

#[tokio::test]
async fn cancellation_between_acknowledged_entries_preserves_partial_receipt_and_remaining_files() {
    let (server, _data, service, id) = fixture().await;
    let request = request(&service, &id).await;
    let cancel = CancellationToken::new();
    let stop = cancel.clone();
    let failure = service
        .execute_removal(
            request,
            DirectoryWalkLimits::default(),
            cancel,
            Arc::new(move |progress| {
                if progress.deleted_entries == 1 {
                    stop.cancel();
                }
            }),
        )
        .await
        .unwrap_err();
    assert_eq!(failure.error.code, "cancelled");
    assert_eq!(
        (
            failure.receipt.total_entries,
            failure.receipt.deleted_entries
        ),
        (5, 1)
    );
    assert_eq!(failure.receipt.deleted_paths.len(), 1);
    assert!(failure.receipt.uncertain_path.is_none());
    assert!(server.counts.directories.read().unwrap().contains("/tree"));
    assert_eq!(server.counts.files.read().unwrap()["/keep"], b"keep");
    let removed = &failure.receipt.deleted_paths[0];
    assert!(!server.counts.files.read().unwrap().contains_key(removed));
    assert!(!server.counts.directories.read().unwrap().contains(removed));
    let wire = serde_json::to_value(&failure).unwrap();
    assert_eq!(wire["receipt"]["deletedEntries"], 1);
    assert!(wire["receipt"]["connectionGeneration"].is_string());
}

#[tokio::test]
async fn changed_preview_and_retired_transport_are_rejected_without_deletion_or_reconnection() {
    for retired in [false, true] {
        let (server, _data, service, id) = fixture().await;
        let request = request(&service, &id).await;
        if retired {
            service.disconnect(&id).await.unwrap();
        } else {
            server
                .counts
                .files
                .write()
                .unwrap()
                .insert("/tree/a".into(), b"changed".to_vec());
        }
        let before_files = server.counts.files.read().unwrap().clone();
        let before_dirs = server.counts.directories.read().unwrap().clone();
        let failure = service
            .execute_removal(
                request,
                DirectoryWalkLimits::default(),
                CancellationToken::new(),
                Arc::new(|_| {}),
            )
            .await
            .unwrap_err();
        assert_eq!(failure.error.code, if retired { "io" } else { "conflict" });
        assert_eq!(failure.receipt.deleted_entries, 0);
        assert!(failure.receipt.uncertain_path.is_none());
        assert_eq!(*server.counts.files.read().unwrap(), before_files);
        assert_eq!(*server.counts.directories.read().unwrap(), before_dirs);
        assert_eq!(server.auth_count(), 1);
    }
}

#[tokio::test]
async fn cancelled_unacknowledged_file_and_directory_removals_report_unknown_outcomes_without_replay(
) {
    for path in ["/tree/a", "/tree/empty"] {
        let (server, _data, service, id) = fixture().await;
        let preview = service
            .preview_removal(
                &id,
                path,
                DirectoryWalkLimits::default(),
                CancellationToken::new(),
            )
            .await
            .unwrap();
        let request = RemoteRemovalRequest::from(&preview);
        let gate = Arc::new(tokio::sync::Notify::new());
        *server.counts.removal_reply_gate.write().unwrap() = Some((path.into(), gate.clone()));
        let cancel = CancellationToken::new();
        let worker_cancel = cancel.clone();
        let worker = service.clone();
        let task = tokio::spawn(async move {
            worker
                .execute_removal(
                    request,
                    DirectoryWalkLimits::default(),
                    worker_cancel,
                    Arc::new(|_| {}),
                )
                .await
        });
        tokio::time::timeout(
            std::time::Duration::from_secs(2),
            server.counts.removal_applied.notified(),
        )
        .await
        .unwrap();
        cancel.cancel();
        let failure = tokio::time::timeout(std::time::Duration::from_secs(1), task)
            .await
            .unwrap()
            .unwrap()
            .unwrap_err();
        gate.notify_one();
        assert_eq!(failure.error.code, "cancelled");
        assert_eq!(
            (
                failure.receipt.total_entries,
                failure.receipt.deleted_entries
            ),
            (1, 0)
        );
        assert!(failure.receipt.deleted_paths.is_empty());
        assert_eq!(failure.receipt.uncertain_path.as_deref(), Some(path));
        assert_eq!(
            *server.counts.removal_requests.read().unwrap(),
            vec![path.to_string()]
        );
        assert!(!server.counts.files.read().unwrap().contains_key(path));
        assert!(!server.counts.directories.read().unwrap().contains(path));
        service
            .preview_removal(
                &id,
                "/tree",
                DirectoryWalkLimits::default(),
                CancellationToken::new(),
            )
            .await
            .unwrap();
        assert_eq!(server.auth_count(), 1);
    }
}

#[tokio::test]
async fn denied_removal_preserves_acknowledged_prefix_and_reports_a_known_rejection() {
    let (server, _data, service, id) = fixture().await;
    let request = request(&service, &id).await;
    server
        .counts
        .reject_removal_paths
        .write()
        .unwrap()
        .insert("/tree/a".into());
    let failure = service
        .execute_removal(
            request,
            DirectoryWalkLimits::default(),
            CancellationToken::new(),
            Arc::new(|_| {}),
        )
        .await
        .unwrap_err();
    assert_eq!(failure.error.code, "io");
    assert_eq!(failure.receipt.deleted_entries, 1);
    assert_eq!(failure.receipt.deleted_paths, vec!["/tree/nested/b"]);
    assert!(failure.receipt.uncertain_path.is_none());
    assert_eq!(server.counts.files.read().unwrap()["/tree/a"], b"a");
    assert!(server.counts.directories.read().unwrap().contains("/tree"));
}

#[tokio::test]
async fn invalid_and_already_cancelled_confirmations_never_authenticate() {
    let (server, _data, service, id) = fixture().await;
    let base = RemoteRemovalRequest {
        version: 1,
        connection_id: id,
        connection_generation: "1".into(),
        path: "/tree".into(),
        fingerprint: "0".repeat(64),
    };
    let mut invalid = Vec::new();
    for path in ["/", "///", "relative", "/a/../b", "/a//b", "/bad\0path"] {
        let mut request = base.clone();
        request.path = path.into();
        invalid.push(request);
    }
    for generation in ["", "0", "01", "+1", "18446744073709551616"] {
        let mut request = base.clone();
        request.connection_generation = generation.into();
        invalid.push(request);
    }
    let mut version = base.clone();
    version.version = 2;
    invalid.push(version);
    let mut fingerprint = base.clone();
    fingerprint.fingerprint = "untrusted".into();
    invalid.push(fingerprint);
    for request in invalid {
        let failure = service
            .execute_removal(
                request,
                DirectoryWalkLimits::default(),
                CancellationToken::new(),
                Arc::new(|_| {}),
            )
            .await
            .unwrap_err();
        assert_eq!(failure.error.code, "invalid");
        assert_eq!(failure.receipt.deleted_entries, 0);
    }
    let cancel = CancellationToken::new();
    cancel.cancel();
    let failure = service
        .execute_removal(
            base,
            DirectoryWalkLimits::default(),
            cancel,
            Arc::new(|_| {}),
        )
        .await
        .unwrap_err();
    assert_eq!(failure.error.code, "cancelled");
    assert!(server.counts.removal_requests.read().unwrap().is_empty());
    assert_eq!(server.auth_count(), 0);
}

#[tokio::test]
async fn final_links_are_unlinked_without_resolving_or_removing_their_targets() {
    let (server, _data, service, id) = fixture().await;
    server
        .counts
        .files
        .write()
        .unwrap()
        .insert("/alias".into(), b"/".to_vec());
    server.counts.file_attributes.write().unwrap().insert(
        "/alias".into(),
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
        .insert("/alias".into(), "/".into());
    let preview = service
        .preview_removal(
            &id,
            "/alias",
            DirectoryWalkLimits::default(),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    let receipt = service
        .execute_removal(
            RemoteRemovalRequest::from(&preview),
            DirectoryWalkLimits::default(),
            CancellationToken::new(),
            Arc::new(|_| {}),
        )
        .await
        .unwrap();
    assert_eq!((receipt.total_entries, receipt.deleted_entries), (1, 1));
    assert_eq!(server.counts.files.read().unwrap()["/keep"], b"keep");
    assert!(server.counts.directories.read().unwrap().contains("/tree"));
    assert_eq!(
        server
            .counts
            .file_opens
            .load(std::sync::atomic::Ordering::SeqCst),
        0
    );
}

#[tokio::test]
async fn unpreviewed_entries_are_preserved_and_prevent_a_successful_root_removal() {
    let (server, _data, service, id) = fixture().await;
    let request = request(&service, &id).await;
    let counts = server.counts.clone();
    let failure = service
        .execute_removal(
            request,
            DirectoryWalkLimits::default(),
            CancellationToken::new(),
            Arc::new(move |progress| {
                if progress.deleted_entries == 1 {
                    counts
                        .files
                        .write()
                        .unwrap()
                        .insert("/tree/late".into(), b"late".to_vec());
                }
            }),
        )
        .await
        .unwrap_err();
    assert_eq!(failure.error.code, "io");
    assert_eq!(
        (
            failure.receipt.total_entries,
            failure.receipt.deleted_entries
        ),
        (5, 4)
    );
    assert!(failure.receipt.uncertain_path.is_none());
    assert_eq!(server.counts.files.read().unwrap()["/tree/late"], b"late");
    assert!(server.counts.directories.read().unwrap().contains("/tree"));
    assert!(!server
        .counts
        .removal_requests
        .read()
        .unwrap()
        .iter()
        .any(|path| path == "/tree/late"));
}

#[tokio::test]
async fn changed_metadata_and_ancestor_identity_stop_after_the_acknowledged_prefix() {
    for alias in [false, true] {
        let (server, _data, service, id) = fixture().await;
        let request = request(&service, &id).await;
        let counts = server.counts.clone();
        let failure = service
            .execute_removal(
                request,
                DirectoryWalkLimits::default(),
                CancellationToken::new(),
                Arc::new(move |progress| {
                    if progress.deleted_entries == 1 {
                        if alias {
                            counts
                                .canonical_paths
                                .write()
                                .unwrap()
                                .insert("/tree".into(), "/".into());
                        } else {
                            counts.file_attributes.write().unwrap().insert(
                                "/tree/a".into(),
                                FileAttributes {
                                    permissions: Some(0o100600),
                                    ..FileAttributes::empty()
                                },
                            );
                        }
                    }
                }),
            )
            .await
            .unwrap_err();
        assert_eq!(
            failure.error.code,
            if alias { "invalid" } else { "conflict" }
        );
        assert_eq!(failure.receipt.deleted_entries, 1);
        assert!(failure.receipt.uncertain_path.is_none());
        assert_eq!(server.counts.files.read().unwrap()["/tree/a"], b"a");
        assert_eq!(server.counts.files.read().unwrap()["/keep"], b"keep");
    }
}

#[tokio::test]
async fn directory_size_and_mtime_changes_from_child_removal_do_not_break_postorder_execution() {
    let (server, _data, service, id) = fixture().await;
    let request = request(&service, &id).await;
    let counts = server.counts.clone();
    let receipt = service
        .execute_removal(
            request,
            DirectoryWalkLimits::default(),
            CancellationToken::new(),
            Arc::new(move |progress| {
                if progress.deleted_entries == 1 {
                    counts.file_attributes.write().unwrap().insert(
                        "/tree".into(),
                        FileAttributes {
                            permissions: Some(0o040750),
                            size: Some(42),
                            mtime: Some(9),
                            ..FileAttributes::default()
                        },
                    );
                }
            }),
        )
        .await
        .unwrap();
    assert_eq!(receipt.deleted_entries, 5);
}

#[tokio::test]
async fn detailed_paths_are_explicitly_truncated_while_counts_remain_complete() {
    let (server, _data, service, id) = fixture().await;
    server
        .counts
        .directories
        .write()
        .unwrap()
        .insert("/many".into());
    for index in 0..300 {
        server
            .counts
            .files
            .write()
            .unwrap()
            .insert(format!("/many/{index:03}-{}", "x".repeat(180)), vec![]);
    }
    let preview = service
        .preview_removal(
            &id,
            "/many",
            DirectoryWalkLimits::default(),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    let receipt = service
        .execute_removal(
            RemoteRemovalRequest::from(&preview),
            DirectoryWalkLimits::default(),
            CancellationToken::new(),
            Arc::new(|_| {}),
        )
        .await
        .unwrap();
    assert_eq!((receipt.total_entries, receipt.deleted_entries), (301, 301));
    assert!(receipt.deleted_paths_truncated);
    assert!(receipt.deleted_paths.len() < receipt.deleted_entries as usize);
    assert!(serde_json::to_vec(&receipt).unwrap().len() < 256 * 1024);
    assert!(!server.counts.directories.read().unwrap().contains("/many"));
}

#[tokio::test]
async fn unknown_entry_types_are_rejected_before_any_mutation() {
    let (server, _data, service, id) = fixture().await;
    server
        .counts
        .file_attributes
        .write()
        .unwrap()
        .insert("/tree/a".into(), FileAttributes::empty());
    let request = request(&service, &id).await;
    let failure = service
        .execute_removal(
            request,
            DirectoryWalkLimits::default(),
            CancellationToken::new(),
            Arc::new(|_| {}),
        )
        .await
        .unwrap_err();
    assert_eq!(failure.error.code, "invalid");
    assert_eq!(
        (
            failure.receipt.total_entries,
            failure.receipt.deleted_entries
        ),
        (5, 0)
    );
    assert!(server.counts.removal_requests.read().unwrap().is_empty());
    assert_eq!(server.counts.files.read().unwrap()["/tree/nested/b"], b"b");
}
