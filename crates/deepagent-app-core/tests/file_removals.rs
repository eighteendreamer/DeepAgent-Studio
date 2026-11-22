use deepagent_app_core::file_transfer_service::{
    FileOperationRequest, TransferCoordinator, TransferRequest, TransferState,
};
use deepagent_persistence::{document_store::DocumentStore, Database};
use deepagent_ssh::{DirectoryWalkLimits, RemoteRemovalRequest, SshService};
use std::sync::{atomic::Ordering, Arc};
use tokio_util::sync::CancellationToken;

#[path = "../../deepagent-ssh/tests/support/mod.rs"]
mod support;

async fn fixture() -> (
    support::SshServer,
    tempfile::TempDir,
    Arc<SshService>,
    String,
    Arc<Database>,
    TransferCoordinator,
) {
    let server = support::SshServer::start("127.0.0.1").await;
    let data = tempfile::tempdir().unwrap();
    let trust = data.path().join("known_hosts");
    server.write_trust(&trust);
    let ssh = Arc::new(SshService::new(data.path().to_owned()));
    let id = server.create(&ssh, Some(&trust)).await.id;
    server
        .counts
        .directories
        .write()
        .unwrap()
        .insert("/tree".into());
    server.counts.files.write().unwrap().extend([
        ("/tree/a".into(), b"a".to_vec()),
        ("/tree/b".into(), b"b".to_vec()),
        ("/keep".into(), b"keep".to_vec()),
    ]);
    let db = Arc::new(Database::open(data.path().join("queue.sqlite")).unwrap());
    let queue = TransferCoordinator::new(db.clone(), ssh.clone()).unwrap();
    (server, data, ssh, id, db, queue)
}

async fn confirmation(ssh: &SshService, id: &str, path: &str) -> RemoteRemovalRequest {
    RemoteRemovalRequest::from(
        &ssh.preview_removal(
            id,
            path,
            DirectoryWalkLimits::default(),
            CancellationToken::new(),
        )
        .await
        .unwrap(),
    )
}

async fn terminal(queue: &TransferCoordinator, id: &str) -> serde_json::Value {
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        let mut cursor = None;
        loop {
            let snapshot = queue
                .watch(cursor.as_deref(), std::time::Duration::from_secs(1))
                .await
                .unwrap();
            if let Some(task) = snapshot
                .tasks
                .iter()
                .find(|task| task.id == id && task.state.terminal())
            {
                break serde_json::to_value(task).unwrap();
            }
            cursor = Some(snapshot.revision);
        }
    })
    .await
    .expect("removal must reach a durable terminal state")
}

#[tokio::test]
async fn confirmed_removal_uses_the_existing_queue_and_persists_its_own_operation() {
    let (server, _data, ssh, id, db, queue) = fixture().await;
    let task = queue
        .submit_removal(confirmation(&ssh, &id, "/tree").await)
        .await
        .unwrap();
    let saved = terminal(&queue, &task.id).await;
    assert_eq!(saved["request"]["operation"], "remove");
    assert!(
        saved["request"].get("transfer").is_none(),
        "removal cannot impersonate an upload"
    );
    assert_eq!(saved["request"]["removal"]["path"], "/tree");
    assert_eq!(saved["state"], "completed");
    assert_eq!(saved["removalReceipt"]["deletedEntries"], 3);
    assert_eq!(saved["removalReceipt"]["totalEntries"], 3);
    assert_eq!(saved["bytes"], "0");
    assert!(saved["speedBps"].is_null());
    assert_eq!(saved["removedEntries"], 3);
    assert_eq!(saved["totalEntries"], 3);
    assert_eq!(server.counts.files.read().unwrap().len(), 1);
    assert_eq!(server.counts.files.read().unwrap()["/keep"], b"keep");
    assert_eq!(server.counts.commands.load(Ordering::SeqCst), 0);
    assert_eq!(server.auth_count(), 1);
    let requests = server.counts.removal_requests.read().unwrap().clone();
    drop(queue);
    let restored = TransferCoordinator::new(db, ssh).unwrap();
    assert_eq!(
        serde_json::to_value(restored.snapshot().await.unwrap().remove(0)).unwrap(),
        saved
    );
    assert_eq!(*server.counts.removal_requests.read().unwrap(), requests);
    restored.clear_finished().await.unwrap();
    assert!(restored.snapshot().await.unwrap().is_empty());
}

#[tokio::test]
async fn removal_waits_for_the_existing_transfer_lane_and_queued_cancel_has_no_remote_effect() {
    let (server, data, ssh, id, _db, queue) = fixture().await;
    let input = data.path().join("upload");
    std::fs::write(&input, b"upload").unwrap();
    let release = Arc::new(tokio::sync::Notify::new());
    *server.counts.stage_open_gate.write().unwrap() = Some(release.clone());
    let request: TransferRequest = serde_json::from_value(serde_json::json!({
        "connectionId":id,"transfer":{"direction":"upload","localPath":input.to_str().unwrap(),"remotePath":"/upload","conflict":"ask"}
    })).unwrap();
    let upload = queue.submit(request).await.unwrap();
    tokio::time::timeout(
        std::time::Duration::from_secs(3),
        server.counts.stage_created.notified(),
    )
    .await
    .unwrap();
    let confirmed = confirmation(&ssh, &id, "/tree").await;
    let removal = queue.submit_removal(confirmed.clone()).await.unwrap();
    assert_eq!(
        queue.submit_removal(confirmed).await.unwrap().id,
        removal.id
    );
    assert_eq!(
        queue
            .snapshot()
            .await
            .unwrap()
            .iter()
            .find(|task| task.id == removal.id)
            .unwrap()
            .state,
        TransferState::Queued
    );
    queue.cancel(&removal.id).await.unwrap();
    assert_eq!(terminal(&queue, &removal.id).await["state"], "cancelled");
    assert!(server.counts.removal_requests.read().unwrap().is_empty());
    *server.counts.stage_open_gate.write().unwrap() = None;
    release.notify_one();
    assert_eq!(terminal(&queue, &upload.id).await["state"], "completed");
    assert_eq!(server.counts.files.read().unwrap()["/tree/a"], b"a");
}

#[tokio::test]
async fn partial_removal_requires_a_new_confirmation_and_preserves_acknowledged_facts() {
    let (server, _data, ssh, id, _db, queue) = fixture().await;
    server
        .counts
        .reject_removal_paths
        .write()
        .unwrap()
        .insert("/tree/b".into());
    let task = queue
        .submit_removal(confirmation(&ssh, &id, "/tree").await)
        .await
        .unwrap();
    let saved = terminal(&queue, &task.id).await;
    assert_eq!(saved["state"], "failed");
    assert_eq!(saved["removalReceipt"]["deletedEntries"], 1);
    assert_eq!(saved["removalReceipt"]["deletedPaths"][0], "/tree/a");
    assert!(saved["removalReceipt"]["uncertainPath"].is_null());
    assert!(queue
        .retry(&task.id, deepagent_ssh::FileConflictPolicy::Ask)
        .await
        .is_err());
    assert_eq!(
        serde_json::to_value(queue.snapshot().await.unwrap().remove(0)).unwrap(),
        saved
    );
    server.counts.reject_removal_paths.write().unwrap().clear();
    let next = confirmation(&ssh, &id, "/tree").await;
    let retried = queue.retry_removal(&task.id, next).await.unwrap();
    assert_eq!(retried.attempt, 2);
    let done = terminal(&queue, &task.id).await;
    assert_eq!(done["state"], "completed");
    assert_eq!(done["removalReceipt"]["deletedEntries"], 2);
    assert_eq!(
        server
            .counts
            .removal_requests
            .read()
            .unwrap()
            .iter()
            .filter(|path| *path == "/tree/a")
            .count(),
        1
    );
}

#[tokio::test]
async fn unacknowledged_cancelled_removal_persists_unknown_outcome_without_replay() {
    for (blocked, known) in [("/tree/a", 0), ("/tree/b", 1)] {
        let (server, _data, ssh, id, db, queue) = fixture().await;
        let release = Arc::new(tokio::sync::Notify::new());
        *server.counts.removal_reply_gate.write().unwrap() =
            Some((blocked.into(), release.clone()));
        let task = queue
            .submit_removal(confirmation(&ssh, &id, "/tree").await)
            .await
            .unwrap();
        tokio::time::timeout(std::time::Duration::from_secs(3), async {
            while server.counts.files.read().unwrap().contains_key(blocked) {
                server.counts.removal_applied.notified().await;
            }
        })
        .await
        .unwrap();
        queue.cancel(&task.id).await.unwrap();
        let saved = terminal(&queue, &task.id).await;
        assert_eq!(saved["state"], "cancelled");
        assert_eq!(saved["removalReceipt"]["deletedEntries"], known);
        assert_eq!(saved["removedEntries"], known);
        assert_eq!(saved["removalReceipt"]["uncertainPath"], blocked);
        if known != 0 {
            assert_eq!(saved["removalReceipt"]["deletedPaths"][0], "/tree/a");
        }
        assert!(!server.counts.files.read().unwrap().contains_key(blocked));
        release.notify_one();
        let before = server.counts.removal_requests.read().unwrap().clone();
        drop(queue);
        let restored = TransferCoordinator::new(db, ssh).unwrap();
        assert_eq!(
            serde_json::to_value(restored.snapshot().await.unwrap().remove(0)).unwrap(),
            saved
        );
        assert_eq!(*server.counts.removal_requests.read().unwrap(), before);
    }
}

#[tokio::test]
async fn recovering_a_queued_removal_does_not_invent_a_remote_effect_or_replay_work() {
    let (server, data, ssh, id, db, queue) = fixture().await;
    let confirmed = confirmation(&ssh, &id, "/tree").await;
    let input = data.path().join("upload");
    std::fs::write(&input, b"upload").unwrap();
    let gate = Arc::new(tokio::sync::Notify::new());
    *server.counts.stage_open_gate.write().unwrap() = Some(gate.clone());
    let upload=queue.submit(serde_json::from_value(serde_json::json!({
        "connectionId":id,"transfer":{"direction":"upload","localPath":input,"remotePath":"/upload"}
    })).unwrap()).await.unwrap();
    tokio::time::timeout(
        std::time::Duration::from_secs(3),
        server.counts.stage_created.notified(),
    )
    .await
    .unwrap();
    let queued = queue.submit_removal(confirmed).await.unwrap();
    let copy = Arc::new(Database::open_in_memory().unwrap());
    for row in DocumentStore::new(&db).list("remote_transfers_v1").unwrap() {
        DocumentStore::new(&copy)
            .put(
                "remote_transfers_v1",
                &row.id,
                &row.body,
                None,
                deepagent_core::clock::Timestamp::EPOCH,
            )
            .unwrap();
    }
    let restored = TransferCoordinator::new(copy, ssh).unwrap();
    let saved = serde_json::to_value(
        restored
            .snapshot()
            .await
            .unwrap()
            .into_iter()
            .find(|task| task.id == queued.id)
            .unwrap(),
    )
    .unwrap();
    assert_eq!(saved["state"], "failed");
    assert_eq!(saved["error"]["code"], "interrupted");
    assert_eq!(saved["removedEntries"], 0);
    assert!(saved["removalReceipt"].is_null());
    assert!(saved["totalEntries"].is_null());
    assert!(server.counts.removal_requests.read().unwrap().is_empty());
    queue.cancel(&queued.id).await.unwrap();
    *server.counts.stage_open_gate.write().unwrap() = None;
    gate.notify_one();
    assert_eq!(terminal(&queue, &upload.id).await["state"], "completed");
    assert_eq!(server.counts.files.read().unwrap()["/tree/a"], b"a");
}

#[test]
fn operation_wire_rejects_mixed_shapes_and_preserves_legacy_transfers() {
    let transfer = serde_json::json!({
        "connectionId":"fixture",
        "transfer":{"direction":"upload","localPath":"D:\\input","remotePath":"/file"}
    });
    let original: TransferRequest = serde_json::from_value(transfer.clone()).unwrap();
    let operation: FileOperationRequest = serde_json::from_value(transfer.clone()).unwrap();
    assert_eq!(
        serde_json::to_value(operation).unwrap(),
        serde_json::to_value(original).unwrap()
    );
    let removal = serde_json::json!({
        "operation":"remove",
        "removal":{"version":1,"connectionId":"fixture","connectionGeneration":"1",
            "path":"/tree","fingerprint":"a".repeat(64)}
    });
    assert!(
        serde_json::from_value::<FileOperationRequest>(removal.clone())
            .unwrap()
            .as_transfer()
            .is_none()
    );
    for invalid in [
        {
            let mut value = removal.clone();
            value["operation"] = "upload".into();
            value
        },
        {
            let mut value = removal.clone();
            value["transfer"] = transfer["transfer"].clone();
            value
        },
        {
            let mut value = transfer.clone();
            value["removal"] = removal["removal"].clone();
            value
        },
        {
            let mut value = removal.clone();
            value["connectionId"] = "other".into();
            value
        },
        {
            let mut value = removal;
            value["removal"]["unrecognized"] = true.into();
            value
        },
    ] {
        assert!(serde_json::from_value::<FileOperationRequest>(invalid).is_err());
    }
}

#[tokio::test]
async fn invalid_confirmations_never_enter_the_queue_or_touch_remote_files() {
    let (server, _data, ssh, id, db, queue) = fixture().await;
    let valid = confirmation(&ssh, &id, "/tree").await;
    for invalid in [
        {
            let mut request = valid.clone();
            request.version = 2;
            request
        },
        {
            let mut request = valid.clone();
            request.path = "/".into();
            request
        },
        {
            let mut request = valid.clone();
            request.path = "/tree/../keep".into();
            request
        },
        {
            let mut request = valid.clone();
            request.path = "relative".into();
            request
        },
        {
            let mut request = valid.clone();
            request.connection_id.clear();
            request
        },
        {
            let mut request = valid.clone();
            request.connection_generation = "01".into();
            request
        },
        {
            let mut request = valid.clone();
            request.fingerprint = "a".repeat(63);
            request
        },
    ] {
        assert!(queue.submit_removal(invalid).await.is_err());
    }
    assert!(queue.snapshot().await.unwrap().is_empty());
    assert!(DocumentStore::new(&db)
        .list("remote_transfers_v1")
        .unwrap()
        .is_empty());
    assert!(server.counts.removal_requests.read().unwrap().is_empty());
    assert_eq!(server.auth_count(), 1);
}

#[tokio::test]
async fn removal_admission_must_be_durable_before_any_remote_mutation() {
    let (server, _data, ssh, id, db, queue) = fixture().await;
    let confirmed = confirmation(&ssh, &id, "/tree").await;
    db.with_conn(|connection| {
        connection.execute_batch("CREATE TRIGGER reject_removal BEFORE INSERT ON documents WHEN NEW.collection='remote_transfers_v1' BEGIN SELECT RAISE(FAIL,'fixture admission failure'); END;").unwrap();
        Ok(())
    }).unwrap();
    assert!(queue.submit_removal(confirmed).await.is_err());
    assert!(queue.snapshot().await.unwrap().is_empty());
    assert!(DocumentStore::new(&db)
        .list("remote_transfers_v1")
        .unwrap()
        .is_empty());
    assert!(server.counts.removal_requests.read().unwrap().is_empty());
    assert_eq!(server.counts.files.read().unwrap()["/tree/a"], b"a");
}

#[tokio::test]
async fn retry_confirmation_cannot_change_the_selected_connection_or_path() {
    let (server, _data, ssh, id, _db, queue) = fixture().await;
    server
        .counts
        .reject_removal_paths
        .write()
        .unwrap()
        .insert("/tree/b".into());
    let confirmed = confirmation(&ssh, &id, "/tree").await;
    let task = queue.submit_removal(confirmed.clone()).await.unwrap();
    let saved = terminal(&queue, &task.id).await;
    assert_eq!(saved["removalReceipt"]["deletedEntries"], 1);
    let other_path = confirmation(&ssh, &id, "/keep").await;
    let mut other_connection = confirmed.clone();
    other_connection.connection_id = "another-connection".into();
    for invalid in [other_path, other_connection] {
        assert!(queue.retry_removal(&task.id, invalid).await.is_err());
        assert_eq!(
            serde_json::to_value(queue.snapshot().await.unwrap().remove(0)).unwrap(),
            saved
        );
    }
    let requests = server.counts.removal_requests.read().unwrap().clone();
    queue.retry_removal(&task.id, confirmed).await.unwrap();
    let stale = terminal(&queue, &task.id).await;
    assert_eq!(stale["state"], "failed");
    assert_eq!(stale["error"]["code"], "conflict");
    assert_eq!(*server.counts.removal_requests.read().unwrap(), requests);
}

#[tokio::test]
async fn queued_removal_revalidates_facts_after_the_connection_lane_is_released() {
    let (server, data, ssh, id, _db, queue) = fixture().await;
    let confirmed = confirmation(&ssh, &id, "/tree").await;
    let input = data.path().join("upload");
    std::fs::write(&input, b"upload").unwrap();
    let gate = Arc::new(tokio::sync::Notify::new());
    *server.counts.stage_open_gate.write().unwrap() = Some(gate.clone());
    let upload=queue.submit(serde_json::from_value(serde_json::json!({
        "connectionId":id,"transfer":{"direction":"upload","localPath":input,"remotePath":"/upload"}
    })).unwrap()).await.unwrap();
    tokio::time::timeout(
        std::time::Duration::from_secs(3),
        server.counts.stage_created.notified(),
    )
    .await
    .unwrap();
    let task = queue.submit_removal(confirmed).await.unwrap();
    assert_eq!(task.state, TransferState::Queued);
    server
        .counts
        .files
        .write()
        .unwrap()
        .insert("/tree/b".into(), b"changed after preview".to_vec());
    *server.counts.stage_open_gate.write().unwrap() = None;
    gate.notify_one();
    assert_eq!(terminal(&queue, &upload.id).await["state"], "completed");
    let rejected = terminal(&queue, &task.id).await;
    assert_eq!(rejected["state"], "failed");
    assert_eq!(rejected["error"]["code"], "conflict");
    assert!(server.counts.removal_requests.read().unwrap().is_empty());
    assert_eq!(server.counts.files.read().unwrap()["/tree/a"], b"a");
}

#[tokio::test]
async fn lost_terminal_persistence_recovers_an_explicitly_unknown_removal_without_replay() {
    let (server, _data, ssh, id, db, queue) = fixture().await;
    let confirmed = confirmation(&ssh, &id, "/tree").await;
    let gate = Arc::new(tokio::sync::Notify::new());
    *server.counts.removal_reply_gate.write().unwrap() = Some(("/tree/a".into(), gate.clone()));
    let task = queue.submit_removal(confirmed.clone()).await.unwrap();
    tokio::time::timeout(
        std::time::Duration::from_secs(3),
        server.counts.removal_applied.notified(),
    )
    .await
    .unwrap();
    db.with_conn(|connection| {
        connection.execute_batch("CREATE TRIGGER reject_terminal BEFORE UPDATE ON documents WHEN NEW.collection='remote_transfers_v1' BEGIN SELECT RAISE(FAIL,'fixture terminal persistence failure'); END;").unwrap();
        Ok(())
    }).unwrap();
    gate.notify_one();
    let error = tokio::time::timeout(std::time::Duration::from_secs(3), async {
        let mut cursor = None;
        loop {
            match queue
                .watch(cursor.as_deref(), std::time::Duration::from_secs(1))
                .await
            {
                Ok(snapshot) => cursor = Some(snapshot.revision),
                Err(error) => break error,
            }
        }
    })
    .await
    .expect("terminal save failure must wake the observer");
    assert!(error.to_string().contains("reload"));
    assert!(queue.submit_removal(confirmed).await.is_err());
    let before = server.counts.removal_requests.read().unwrap().clone();
    assert_eq!(
        before.len(),
        3,
        "the service completed but its result was not saved"
    );
    db.with_conn(|connection| {
        connection
            .execute_batch("DROP TRIGGER reject_terminal")
            .unwrap();
        Ok(())
    })
    .unwrap();
    drop(queue);
    let restored = TransferCoordinator::new(db, ssh).unwrap();
    let recovered = serde_json::to_value(restored.snapshot().await.unwrap().remove(0)).unwrap();
    assert_eq!(recovered["id"], task.id);
    assert_eq!(recovered["state"], "failed");
    assert_eq!(recovered["error"]["code"], "interrupted");
    assert_eq!(recovered["removalReceipt"]["uncertainPath"], "/tree");
    assert_eq!(
        recovered["removedEntries"], 0,
        "only durably known acknowledgements may be reported"
    );
    assert!(restored
        .retry(&task.id, deepagent_ssh::FileConflictPolicy::Ask)
        .await
        .is_err());
    assert_eq!(*server.counts.removal_requests.read().unwrap(), before);
}

#[tokio::test]
async fn an_untrusted_removal_status_cannot_overflow_the_durable_terminal_result() {
    let (server, _data, ssh, id, db, queue) = fixture().await;
    let confirmed = confirmation(&ssh, &id, "/tree").await;
    let prefix = "删除被服务端拒绝";
    server.counts.status_messages.write().unwrap().insert(
        "remove".into(),
        format!("{prefix}{}", "\u{1}".repeat(200_000)),
    );
    let task = queue.submit_removal(confirmed).await.unwrap();
    let saved = terminal(&queue, &task.id).await;
    assert_eq!(saved["state"], "failed");
    assert_eq!(saved["error"]["code"], "io");
    let message = saved["error"]["message"].as_str().unwrap();
    assert!(message.contains(prefix));
    assert!(message.contains("PermissionDenied"));
    assert!(message.contains("diagnostic truncated"));
    assert!(serde_json::to_vec(&saved).unwrap().len() < 64 * 1024);
    assert_eq!(saved["removalReceipt"]["deletedEntries"], 0);
    assert!(saved["removalReceipt"]["uncertainPath"].is_null());
    assert_eq!(server.counts.files.read().unwrap()["/tree/a"], b"a");
    let before = server.counts.removal_requests.read().unwrap().clone();
    drop(queue);
    let restored = TransferCoordinator::new(db, ssh).unwrap();
    assert_eq!(
        serde_json::to_value(restored.snapshot().await.unwrap().remove(0)).unwrap(),
        saved
    );
    assert_eq!(*server.counts.removal_requests.read().unwrap(), before);
}

#[tokio::test]
async fn removals_and_transfers_share_the_existing_global_four_permits() {
    let (server, data, ssh, id, _db, queue) = fixture().await;
    let trust = data.path().join("known_hosts");
    let mut ids = vec![id];
    for _ in 0..4 {
        ids.push(server.create(&ssh, Some(&trust)).await.id);
    }
    let confirmed = confirmation(&ssh, &ids[3], "/tree").await;
    let input = data.path().join("input");
    std::fs::write(&input, b"upload").unwrap();
    let stage_gate = Arc::new(tokio::sync::Notify::new());
    let removal_gate = Arc::new(tokio::sync::Notify::new());
    *server.counts.stage_open_gate.write().unwrap() = Some(stage_gate.clone());
    *server.counts.removal_reply_gate.write().unwrap() =
        Some(("/tree/a".into(), removal_gate.clone()));
    let mut uploads = Vec::new();
    for (index, id) in ids.iter().take(3).enumerate() {
        uploads.push(queue.submit(serde_json::from_value(serde_json::json!({
            "connectionId":id,"transfer":{"direction":"upload","localPath":input,"remotePath":format!("/upload-{index}")}
        })).unwrap()).await.unwrap());
    }
    let removal = queue.submit_removal(confirmed).await.unwrap();
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        let mut cursor = None;
        loop {
            let snapshot = queue
                .watch(cursor.as_deref(), std::time::Duration::from_secs(1))
                .await
                .unwrap();
            if snapshot
                .tasks
                .iter()
                .filter(|task| task.state == TransferState::Running)
                .count()
                == 4
            {
                break;
            }
            cursor = Some(snapshot.revision);
        }
    })
    .await
    .unwrap();
    tokio::time::timeout(
        std::time::Duration::from_secs(3),
        server.counts.removal_applied.notified(),
    )
    .await
    .unwrap();
    let fifth=queue.submit(serde_json::from_value(serde_json::json!({
        "connectionId":ids[4],"transfer":{"direction":"upload","localPath":input,"remotePath":"/upload-fifth"}
    })).unwrap()).await.unwrap();
    let premature = tokio::time::timeout(std::time::Duration::from_millis(100), async {
        let mut cursor = None;
        loop {
            let snapshot = queue
                .watch(cursor.as_deref(), std::time::Duration::from_secs(1))
                .await
                .unwrap();
            if snapshot
                .tasks
                .iter()
                .any(|task| task.id == fifth.id && task.state != TransferState::Queued)
            {
                break;
            }
            cursor = Some(snapshot.revision);
        }
    })
    .await;
    assert!(
        premature.is_err(),
        "a removal must occupy the same global quota as an upload"
    );
    *server.counts.stage_open_gate.write().unwrap() = None;
    stage_gate.notify_waiters();
    removal_gate.notify_one();
    for task in uploads.iter().chain([&removal, &fifth]) {
        assert_eq!(terminal(&queue, &task.id).await["state"], "completed");
    }
    assert_eq!(server.auth_count(), 5);
}
