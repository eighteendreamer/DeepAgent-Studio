use super::*;
use deepagent_core::message::Message;

fn fixture() -> (Database, SessionId, SessionId) {
    let db = Database::open_in_memory().unwrap();
    let store = EventStore::new(&db);
    let ids = [SessionId::new(), SessionId::new()];
    for (id, text) in [(ids[0], "needle"), (ids[1], "unmatched")] {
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
    }
    (db, ids[0], ids[1])
}

#[test]
fn indexed_search_never_reindexes_clean_files_and_reports_its_validation_scope() {
    let (db, good, _) = fixture();
    db.with_conn(|c| {
        c.execute_batch("CREATE TRIGGER deny_reindex BEFORE DELETE ON session_search_docs BEGIN SELECT RAISE(ABORT, 'unexpected clean reindex'); END;").map_err(map_sqlite)
    }).unwrap();
    let store = EventStore::new(&db);
    for _ in 0..2 {
        let report = store
            .search_with_status("needle", SessionSearchScope::All, 10)
            .unwrap();
        assert_eq!(report.validation, SearchValidation::MatchingHistories);
        assert_eq!(report.hits[0].session.id, good);
        assert!(report.unavailable.is_empty());
    }
    // Manual validation also verifies clean bytes without rewriting their index.
    let report = store
        .search_with_control(
            "needle",
            SessionSearchScope::All,
            10,
            &SessionSearchControl::default().with_full_validation(),
        )
        .unwrap();
    assert_eq!(report.validation, SearchValidation::AllHistories);
    assert!(report.unavailable.is_empty());
}

#[test]
fn clean_history_audit_does_not_hold_or_wait_for_the_database_writer_gate() {
    let (db, _, _) = fixture();
    let _writer = db.lock_session_io().unwrap();
    let report = std::thread::scope(|scope| {
        scope
            .spawn(|| {
                EventStore::new(&db).search_with_control(
                    "no-candidates",
                    SessionSearchScope::All,
                    10,
                    &SessionSearchControl::default().with_full_validation(),
                )
            })
            .join()
            .unwrap()
    })
    .unwrap();
    assert!(report.unavailable.is_empty());
}

#[test]
fn manual_validation_reads_unmatched_authority_and_defers_explicitly_when_budget_is_zero() {
    let (db, _, bad) = fixture();
    let path = std::fs::read_dir(db.session_transcript_dir(bad))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.to_string_lossy().ends_with(".v1.jsonl.zst"))
        .unwrap();
    let mut bytes = std::fs::read(&path).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    std::fs::write(&path, &bytes).unwrap();
    let store = EventStore::new(&db);
    let fast = store
        .search_with_status("needle", SessionSearchScope::All, 10)
        .unwrap();
    assert_eq!(fast.validation, SearchValidation::MatchingHistories);
    assert!(fast.unavailable.is_empty());
    let audit = store
        .search_with_control(
            "needle",
            SessionSearchScope::All,
            10,
            &SessionSearchControl::new(std::time::Duration::ZERO, &|| false).with_full_validation(),
        )
        .unwrap();
    assert_eq!(audit.validation, SearchValidation::AllHistories);
    assert_eq!(audit.unavailable.len(), 2);
    assert!(audit
        .unavailable
        .iter()
        .all(|issue| issue.kind == SessionSearchIssueKind::Deferred));
    let audit = store
        .search_with_control(
            "needle",
            SessionSearchScope::All,
            10,
            &SessionSearchControl::default().with_full_validation(),
        )
        .unwrap();
    assert_eq!(audit.hits.len(), 1);
    assert_eq!(
        audit.unavailable,
        vec![SessionSearchIssue {
            session_id: bad,
            kind: SessionSearchIssueKind::Corrupt
        }]
    );
    assert_eq!(std::fs::read(path).unwrap(), bytes);
}

#[test]
fn an_empty_query_never_claims_that_an_integrity_audit_completed() {
    let (db, _, _) = fixture();
    assert!(EventStore::new(&db)
        .search_with_control(
            " ",
            SessionSearchScope::All,
            10,
            &SessionSearchControl::default().with_full_validation()
        )
        .is_err());
}

#[test]
fn explicit_validation_repairs_external_append_without_changing_authority_bytes() {
    let (db, good, _) = fixture();
    let store = EventStore::new(&db);
    let cursor = store.projected_cursor(good).unwrap().unwrap();
    // Existing file owner writes valid bytes, but SQLite projection is deliberately
    // left behind, as after a crash between file commit and projection commit.
    session_files::append_projection(
        &db.session_files_root(),
        good,
        Event {
            id: EventId::new(),
            session_id: good,
            sequence: cursor.last_sequence.unwrap() + 1,
            timestamp: Timestamp::from_millis(3),
            payload: EventPayload::MessageAppended {
                message: Message::user("externalneedle"),
            },
        },
        None,
        Some(cursor),
    )
    .unwrap();
    let path = std::fs::read_dir(db.session_transcript_dir(good))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|path| path.to_string_lossy().ends_with(".v1.jsonl.zst"))
        .unwrap();
    let before = std::fs::read(&path).unwrap();
    let fast = store
        .search_with_status("externalneedle", SessionSearchScope::All, 10)
        .unwrap();
    assert!(fast.hits.is_empty());
    let audit = store
        .search_with_control(
            "externalneedle",
            SessionSearchScope::All,
            10,
            &SessionSearchControl::default().with_full_validation(),
        )
        .unwrap();
    assert_eq!(audit.hits.len(), 1);
    assert_eq!(audit.hits[0].sequence, 1);
    assert!(audit.unavailable.is_empty());
    assert!(store.projected_cursor(good).unwrap().unwrap().byte_len > cursor.byte_len);
    assert_eq!(std::fs::read(path).unwrap(), before);
}
