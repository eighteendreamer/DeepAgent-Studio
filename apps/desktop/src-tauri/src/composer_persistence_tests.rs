use deepagent_app_core::chat_service::FollowUpRequest;
use deepagent_app_core::secret_store::MemorySecretStore;
use deepagent_app_core::settings::{ComposerSettingsPatch, FollowUpBehavior};
use deepagent_app_core::{AppService, ChatService, SettingsService};
use deepagent_models::transport::MockTransport;
use std::sync::Arc;

#[test]
fn restart_restores_preferences_and_pauses_only_unfinished_pending_work() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("composer.sqlite");
    let open = || {
        let app = AppService::open(&path).unwrap();
        let db = app.shared_database();
        let transport = Arc::new(MockTransport::default());
        let settings = Arc::new(SettingsService::new(
            db.clone(),
            transport.clone(),
            Arc::new(MemorySecretStore::new()),
        ));
        let chat = ChatService::new(db, settings.clone(), transport, dir.path().to_path_buf());
        (app, settings, chat)
    };
    let (app, settings, chat) = open();
    let session = chat.create_session(None).unwrap();
    let preferences = settings
        .update_composer_settings(ComposerSettingsPatch {
            long_text_protection: Some(true),
            follow_up_behavior: Some(FollowUpBehavior::Guide),
        })
        .unwrap();
    chat.enqueue_follow_up(
        &session,
        FollowUpRequest {
            id: "completed".into(),
            prompt: "already executed".into(),
            ..Default::default()
        },
    )
    .unwrap();
    let request = chat.claim_follow_up(&session).unwrap().unwrap();
    chat.admit_run(&request.run_id(), &session).unwrap();
    // Simulate a crash after the kernel's success commit but before queue acknowledgement.
    app.database().with_conn(|conn| {
        conn.execute("UPDATE runs SET state='terminal',terminal_kind='succeeded',finished_at=1 WHERE id=?1", [request.run_id()])
            .map(|_| ()).map_err(|e| deepagent_core::CoreError::other(e.to_string()))
    }).unwrap();
    drop((app, settings, chat));
    let (app, settings, chat) = open();
    chat.recover_follow_ups().unwrap();
    assert_eq!(settings.composer_settings().unwrap(), preferences);
    assert!(chat.follow_up_queue(&session).unwrap().items.is_empty());
    chat.enqueue_follow_up(
        &session,
        FollowUpRequest {
            id: "pending".into(),
            prompt: "not yet executed".into(),
            ..Default::default()
        },
    )
    .unwrap();
    drop((app, settings, chat));
    let (_app, settings, chat) = open();
    chat.recover_follow_ups().unwrap();
    assert_eq!(settings.composer_settings().unwrap(), preferences);
    let pending = chat.follow_up_queue(&session).unwrap();
    assert!(pending.paused);
    assert_eq!(pending.items[0].request.prompt, "not yet executed");
    assert!(chat.claim_follow_up(&session).unwrap().is_none());
}
