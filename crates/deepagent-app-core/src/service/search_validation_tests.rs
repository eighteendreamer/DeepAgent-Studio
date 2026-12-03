use super::*;
use deepagent_core::clock::Timestamp;
use deepagent_core::event::EventPayload;
use deepagent_core::message::Message;

#[test]
fn manual_search_validation_keeps_ui_visibility_and_exposes_the_requested_scope() {
    let db = std::sync::Arc::new(Database::open_in_memory().unwrap());
    let store = EventStore::new(&db);
    let mut ids = Vec::new();
    for text in ["needle", "unmatched archived", "unmatched visible"] {
        let id = SessionId::new();
        store
            .create_session(id, None, Timestamp::from_millis(1))
            .unwrap();
        store
            .append(
                id,
                EventPayload::MessageAppended {
                    message: Message::user(text),
                },
                Timestamp::from_millis(2),
            )
            .unwrap();
        ids.push(id);
    }
    ArchiveService::new(db.clone())
        .archive_session(&ids[1].to_string())
        .unwrap();
    for id in &ids[1..] {
        let path = std::fs::read_dir(db.session_transcript_dir(*id))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|path| path.to_string_lossy().ends_with(".v1.jsonl.zst"))
            .unwrap();
        let mut bytes = std::fs::read(&path).unwrap();
        *bytes.last_mut().unwrap() ^= 1;
        std::fs::write(path, bytes).unwrap();
    }
    let service = AppService::from_shared(db);
    let fast = service
        .search_sessions_with_status("needle", None, 10)
        .unwrap();
    assert_eq!(fast.validation, "matching_histories");
    assert!(fast.complete);
    let audit = service
        .search_sessions_with_validation("needle", None, 10, true)
        .unwrap();
    assert_eq!(audit.validation, "all_histories");
    assert!(!audit.complete);
    assert_eq!(audit.results.len(), 1);
    assert_eq!(audit.unavailable.len(), 1);
    assert_eq!(audit.unavailable[0].session_id, ids[2].to_string());
    assert_eq!(audit.unavailable[0].kind, "corrupt");
    let wire = serde_json::to_string(&audit).unwrap();
    assert!(!wire.contains(".jsonl") && !wire.contains("checksum"));
}
