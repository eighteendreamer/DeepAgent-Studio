use super::*;
use deepagent_models::transport::MockTransport;

#[test]
fn pending_inputs_are_durable_idempotent_and_never_reissued_after_claim() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("inbox.sqlite");
    let open = || {
        let db = Arc::new(Database::open(&path).unwrap());
        let transport = Arc::new(MockTransport::default());
        let settings = Arc::new(SettingsService::new(
            db.clone(),
            transport.clone(),
            Arc::new(crate::secret_store::MemorySecretStore::new()),
        ));
        ChatService::new(db, settings, transport, dir.path().to_path_buf())
    };
    let chat = open();
    let session = chat.create_session(None).unwrap();
    let request = FollowUpRequest {
        id: "request-one".into(),
        prompt: "first message".into(),
        display: serde_json::json!({"text":"first message"}),
        ..Default::default()
    };
    assert_eq!(
        chat.enqueue_follow_up(&session, request.clone())
            .unwrap()
            .items
            .len(),
        1
    );
    assert_eq!(
        chat.enqueue_follow_up(&session, request)
            .unwrap()
            .items
            .len(),
        1
    );
    drop(chat);
    let chat = open();
    chat.recover_follow_ups().unwrap();
    assert!(chat.follow_up_queue(&session).unwrap().paused);
    assert!(chat.claim_follow_up(&session).unwrap().is_none());
    chat.resume_follow_ups(&session).unwrap();
    let claimed = chat.claim_follow_up(&session).unwrap().unwrap();
    assert_eq!(claimed.prompt, "first message");
    assert!(chat.claim_follow_up(&session).unwrap().is_none());
    drop(chat);
    let chat = open();
    chat.recover_follow_ups().unwrap();
    let queue = chat.follow_up_queue(&session).unwrap();
    assert!(queue.paused);
    assert_eq!(queue.items[0].state, FollowUpState::Uncertain);
    chat.resume_follow_ups(&session).unwrap();
    assert!(
        chat.claim_follow_up(&session).unwrap().is_none(),
        "uncertain delivery requires explicit user recovery"
    );
    chat.retry_follow_up(&session, "request-one").unwrap();
    let retried = chat.claim_follow_up(&session).unwrap().unwrap();
    assert_ne!(retried.id, "request-one");
    assert_eq!(retried.prompt, "first message");
    chat.admit_run(&retried.run_id(), &session).unwrap();
    RunStore::new(&chat.db)
        .finish(
            &retried.run_id(),
            deepagent_runtime::TerminalKind::Succeeded.label(),
            None,
            now(),
        )
        .unwrap();
    drop(chat);
    let chat = open();
    chat.recover_follow_ups().unwrap();
    assert!(
        chat.follow_up_queue(&session).unwrap().items.is_empty(),
        "a committed successful run must not reappear as uncertain after restart"
    );
}

#[test]
fn queued_edits_are_session_scoped_and_failed_turns_pause_delivery() {
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let transport = Arc::new(MockTransport::default());
    let settings = Arc::new(SettingsService::new(
        db.clone(),
        transport.clone(),
        Arc::new(crate::secret_store::MemorySecretStore::new()),
    ));
    let chat = ChatService::new(db, settings, transport, dir.path().to_path_buf());
    let first = chat.create_session(None).unwrap();
    let other = chat.create_session(None).unwrap();
    chat.enqueue_follow_up(
        &first,
        FollowUpRequest {
            id: "a".into(),
            prompt: "before".into(),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(chat.follow_up_queue(&other).unwrap().items.is_empty());
    chat.begin_follow_up_edit(&first, "a").unwrap();
    chat.edit_follow_up(&first, "a", "after").unwrap();
    assert_eq!(
        chat.follow_up_queue(&first).unwrap().items[0]
            .request
            .prompt,
        "after"
    );
    chat.pause_follow_ups(&first).unwrap();
    assert!(chat.claim_follow_up(&first).unwrap().is_none());
    chat.remove_follow_up(&first, "a").unwrap();
    assert!(chat.follow_up_queue(&first).unwrap().items.is_empty());
    let too_large = FollowUpRequest {
        id: "large".into(),
        prompt: "a".repeat(1024 * 1024),
        ..Default::default()
    };
    assert!(chat.enqueue_follow_up(&first, too_large).is_err());
    assert!(chat.follow_up_queue(&first).unwrap().items.is_empty());
}

#[test]
fn failed_guide_preparation_keeps_the_predecessor_running() {
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let transport = Arc::new(MockTransport::default());
    let settings = Arc::new(SettingsService::new(
        db.clone(),
        transport.clone(),
        Arc::new(crate::secret_store::MemorySecretStore::new()),
    ));
    let chat = ChatService::new(db, settings, transport, dir.path().to_path_buf());
    let session = chat.create_session(None).unwrap();
    chat.admit_run("predecessor", &session).unwrap();
    chat.enqueue_follow_up(
        &session,
        FollowUpRequest {
            id: "guide".into(),
            prompt: "change direction".into(),
            behavior: crate::settings::FollowUpBehavior::Guide,
            target_run_id: Some("predecessor".into()),
            ..Default::default()
        },
    )
    .unwrap();
    let request = chat.claim_follow_up(&session).unwrap().unwrap();
    assert!(chat.admit_follow_up_run(&session, &request).is_err());
    let active = chat.coordinator.take_admission("predecessor").unwrap();
    assert!(
        !active.cancellation().is_cancelled(),
        "a model configuration error must not cancel existing work"
    );
}
