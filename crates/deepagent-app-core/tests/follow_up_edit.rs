use deepagent_app_core::chat_service::FollowUpRequest;
use deepagent_app_core::{ChatService, SettingsService};
use deepagent_models::transport::MockTransport;
use deepagent_persistence::Database;
use std::sync::Arc;

#[test]
fn withdrawing_for_edit_blocks_delivery_and_restores_the_original_slot_and_context() {
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let transport = Arc::new(MockTransport::default());
    let settings = Arc::new(SettingsService::new(
        db.clone(),
        transport.clone(),
        Arc::new(deepagent_app_core::secret_store::MemorySecretStore::new()),
    ));
    let chat = ChatService::new(db, settings, transport, dir.path().to_path_buf());
    let session = chat.create_session(None).unwrap();
    for id in ["first", "second", "third"] {
        let request: FollowUpRequest = serde_json::from_value(serde_json::json!({
            "id": id, "prompt": format!("<skill>keep</skill>\n{id}\n<attachments>keep</attachments>"),
            "display": {"text": id},
            "editor": {"prefix":"<skill>keep</skill>\n", "text":id, "suffix":"\n<attachments>keep</attachments>"},
            "attachments":[{"type":"image","id":"image","path":"fixture.png","media_type":"image/png","sha256":"digest"}],
            "goal_input":{"type":"start","objective":id}
        })).unwrap();
        chat.enqueue_follow_up(&session, request).unwrap();
    }
    chat.begin_follow_up_edit(&session, "second").unwrap();
    assert!(chat.claim_follow_up(&session).unwrap().is_none());
    assert!(chat.begin_follow_up_edit(&session, "third").is_err());
    chat.enqueue_follow_up(
        &session,
        FollowUpRequest {
            id: "fourth".into(),
            prompt: "fourth".into(),
            ..Default::default()
        },
    )
    .unwrap();
    chat.edit_follow_up(&session, "second", "revised").unwrap();
    let queue = chat.follow_up_queue(&session).unwrap();
    assert!(!queue.paused);
    assert_eq!(
        queue
            .items
            .iter()
            .map(|item| item.request.id.as_str())
            .collect::<Vec<_>>(),
        ["first", "second", "third", "fourth"]
    );
    assert_eq!(
        queue.items[1].request.prompt,
        "<skill>keep</skill>\nrevised\n<attachments>keep</attachments>"
    );
    assert_eq!(queue.items[1].request.attachments.len(), 1);
    assert_eq!(queue.items[1].request.display["text"], "revised");
    assert!(matches!(&queue.items[1].request.goal_input,
        Some(deepagent_app_core::goal_mode::GoalRunInput::Start { objective }) if objective == "revised"));
    assert!(chat
        .edit_follow_up(&session, "second", "stale write")
        .is_err());
    chat.pause_follow_ups(&session).unwrap();
    chat.begin_follow_up_edit(&session, "second").unwrap();
    chat.recover_follow_ups().unwrap();
    assert_eq!(
        chat.follow_up_queue(&session).unwrap().items[1].state,
        deepagent_app_core::chat_service::FollowUpState::Editing
    );
    chat.cancel_follow_up_edit(&session, "second").unwrap();
    let queue = chat.follow_up_queue(&session).unwrap();
    assert!(queue.paused);
    assert_eq!(
        queue.items[1].request.editor.as_ref().unwrap().text,
        "revised"
    );
}

#[test]
fn legacy_edit_state_survives_reopening_and_ambiguous_text_is_not_rewritten() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("queue.sqlite");
    let open = || {
        let db = Arc::new(Database::open(&path).unwrap());
        let transport = Arc::new(MockTransport::default());
        let settings = Arc::new(SettingsService::new(
            db.clone(),
            transport.clone(),
            Arc::new(deepagent_app_core::secret_store::MemorySecretStore::new()),
        ));
        ChatService::new(db, settings, transport, dir.path().to_path_buf())
    };
    let chat = open();
    let session = chat.create_session(None).unwrap();
    chat.enqueue_follow_up(
        &session,
        FollowUpRequest {
            id: "legacy".into(),
            prompt: "context\noriginal\nattachment".into(),
            display: serde_json::json!({"text":"original"}),
            ..Default::default()
        },
    )
    .unwrap();
    chat.begin_follow_up_edit(&session, "legacy").unwrap();
    drop(chat);
    let chat = open();
    chat.recover_follow_ups().unwrap();
    let queue = chat.follow_up_queue(&session).unwrap();
    assert!(queue.paused);
    assert_eq!(
        queue.items[0].state,
        deepagent_app_core::chat_service::FollowUpState::Editing
    );
    assert_eq!(
        queue.items[0].request.editor.as_ref().unwrap().text,
        "original"
    );
    chat.cancel_follow_up_edit(&session, "legacy").unwrap();
    assert_eq!(
        chat.follow_up_queue(&session).unwrap().items[0]
            .request
            .prompt,
        "context\noriginal\nattachment"
    );
    chat.enqueue_follow_up(
        &session,
        FollowUpRequest {
            id: "ambiguous".into(),
            prompt: "same\nsame".into(),
            display: serde_json::json!({"text":"same"}),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(chat.begin_follow_up_edit(&session, "ambiguous").is_err());
    assert_eq!(
        chat.follow_up_queue(&session).unwrap().items[1]
            .request
            .prompt,
        "same\nsame"
    );
    assert_eq!(
        chat.follow_up_queue(&session).unwrap().items[1].state,
        deepagent_app_core::chat_service::FollowUpState::Queued
    );
}

#[test]
fn passive_claims_do_not_write_and_claims_are_not_run_receipts() {
    use deepagent_app_core::chat_service::FollowUpState;
    use deepagent_persistence::document_store::DocumentStore;
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(Database::open_in_memory().unwrap());
    let transport = Arc::new(MockTransport::default());
    let settings = Arc::new(SettingsService::new(
        db.clone(),
        transport.clone(),
        Arc::new(deepagent_app_core::secret_store::MemorySecretStore::new()),
    ));
    let chat = ChatService::new(db.clone(), settings, transport, dir.path().to_path_buf());
    let session = chat.create_session(None).unwrap();
    assert!(chat.claim_follow_up(&session).unwrap().is_none());
    assert!(DocumentStore::new(&db)
        .get("chat_follow_ups", &session)
        .unwrap()
        .is_none());
    let request = FollowUpRequest {
        id: "receipt".into(),
        prompt: "input".into(),
        ..Default::default()
    };
    let first = chat.enqueue_follow_up(&session, request.clone()).unwrap();
    assert_eq!(
        chat.enqueue_follow_up(&session, request.clone())
            .unwrap()
            .revision,
        first.revision
    );
    let mut different = request;
    different.display = serde_json::json!({"text":"different attachment or UI input"});
    assert!(chat.enqueue_follow_up(&session, different).is_err());
    let claimed = chat.claim_follow_up(&session).unwrap().unwrap();
    let revision = chat.follow_up_queue(&session).unwrap().revision;
    assert!(chat.claim_follow_up(&session).unwrap().is_none());
    assert_eq!(chat.follow_up_queue(&session).unwrap().revision, revision);
    assert!(chat
        .acknowledge_follow_up_admission(&session, &claimed.id)
        .is_err());
    chat.admit_run(&claimed.run_id(), &session).unwrap();
    chat.acknowledge_follow_up_admission(&session, &claimed.id)
        .unwrap();
    assert_eq!(
        chat.follow_up_queue(&session).unwrap().items[0].state,
        FollowUpState::Running
    );
    assert!(chat.remove_follow_up(&session, &claimed.id).is_err());
    let other = chat.create_session(None).unwrap();
    DocumentStore::new(&db)
        .put(
            "chat_follow_ups",
            &other,
            "invalid",
            None,
            deepagent_core::clock::Timestamp::from_millis(1),
        )
        .unwrap();
    assert!(chat.recover_follow_up_session(&other).is_err());
    chat.recover_follow_up_session(&session).unwrap();
    assert_eq!(
        chat.follow_up_queue(&session).unwrap().items[0].state,
        FollowUpState::Uncertain
    );
}
