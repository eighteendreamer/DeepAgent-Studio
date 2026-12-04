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
        "editing"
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
    assert_eq!(queue.items[0].state, "editing");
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
        "queued"
    );
}
