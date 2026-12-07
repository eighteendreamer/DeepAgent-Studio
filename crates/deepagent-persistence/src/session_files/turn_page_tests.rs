use super::*;
use crate::event_store::EventStore;
use crate::Database;
use deepagent_core::event::EventPayload;
use deepagent_core::message::Message;

fn fixture(count: usize) -> (Database, SessionId) {
    let db = Database::open_in_memory().unwrap();
    let id = SessionId::new();
    let store = EventStore::new(&db);
    store
        .create_session(id, None, Timestamp::from_millis(1))
        .unwrap();
    for i in 0..count {
        for message in [
            Message::user(format!("user-{i}")),
            Message::assistant(format!("answer-{i}")),
        ] {
            store
                .append_with_response_projection(
                    id,
                    EventPayload::MessageAppended { message },
                    true,
                    Timestamp::from_millis(2 + i as i64),
                )
                .unwrap();
        }
    }
    (db, id)
}

#[test]
fn turn_history_newest_first_then_older_is_gapless_and_frozen_across_append() {
    let (db, id) = fixture(53);
    let store = EventStore::new(&db);
    let expected = store.load_session(id).unwrap();
    let newest = store.read_turn_history(id, None, 20).unwrap();
    assert!(newest.events.len() < expected.len());
    assert!(
        matches!(&newest.events[0].payload, EventPayload::MessageAppended {message}
        if message.content == "user-33")
    );
    let cursor = newest.older_cursor.clone().unwrap();
    store
        .append(
            id,
            EventPayload::MessageAppended {
                message: Message::user("later"),
            },
            Timestamp::from_millis(100),
        )
        .unwrap();
    // Returning after another session evicted the disposable index must rebuild
    // only the frozen cut, excluding the newly appended turn.
    *db.turn_history.lock().unwrap() = None;
    let older = store
        .read_turn_history(id, Some(cursor.clone()), 20)
        .unwrap();
    let retry = store.read_turn_history(id, Some(cursor), 20).unwrap();
    assert_eq!(older.events, retry.events);
    let oldest = store.read_turn_history(id, older.older_cursor, 20).unwrap();
    assert!(oldest.older_cursor.is_none());
    let actual = [oldest.events, older.events, newest.events].concat();
    assert_eq!(actual, expected);
}

#[test]
fn turn_history_cursor_rejects_foreign_session_and_rewrite() {
    let (db, id) = fixture(25);
    let store = EventStore::new(&db);
    let cursor = store
        .read_turn_history(id, None, 10)
        .unwrap()
        .older_cursor
        .unwrap();
    let other = SessionId::new();
    store
        .create_session(other, None, Timestamp::from_millis(1))
        .unwrap();
    assert!(store
        .read_turn_history(other, Some(cursor.clone()), 10)
        .is_err());
    store.truncate_after(id, 3).unwrap();
    assert!(store.read_turn_history(id, Some(cursor), 10).is_err());
}

#[test]
fn turn_history_warm_page_seeks_without_another_authority_scan() {
    let (db, id) = fixture(120);
    let store = EventStore::new(&db);
    let first = store.read_turn_history(id, None, 10).unwrap();
    let index = db.turn_history.lock().unwrap();
    let identity = index.as_ref().unwrap().built_at;
    drop(index);
    let second = store.read_turn_history(id, first.older_cursor, 10).unwrap();
    assert_eq!(
        db.turn_history.lock().unwrap().as_ref().unwrap().built_at,
        identity
    );
    assert_eq!(first.events.len(), second.events.len());
}

#[test]
fn turn_history_read_does_not_wait_for_the_database_wide_writer_gate() {
    let (db, id) = fixture(25);
    // The per-session OS lock is sufficient for this read-only file snapshot.
    // A different session's writer gate must not delay history navigation.
    let _writer = db.lock_session_io().unwrap();
    let page = std::thread::scope(|scope| {
        scope
            .spawn(|| EventStore::new(&db).read_turn_history(id, None, 20))
            .join()
            .unwrap()
    });
    assert!(page.is_ok());
}

#[test]
fn turn_history_legacy_native_first_pair_stays_on_the_same_page() {
    let (db, id) = fixture(23);
    let root = db.session_files_root();
    let current = load(&root, id).unwrap().unwrap();
    let mut events = current.events.clone();
    for pair in events.as_chunks_mut::<2>().0 {
        pair.swap(0, 1);
    }
    for (sequence, event) in events.iter_mut().enumerate() {
        event.sequence = sequence as u64;
    }
    let generation = current.generation + 1;
    let path = generation_path(&session_dir(&root, id), generation);
    write_generation(&path, generation, &current.header, &events, &[]).unwrap();
    let page = EventStore::new(&db)
        .read_turn_history(id, None, 20)
        .unwrap();
    assert!(matches!(
        page.events[0].payload,
        EventPayload::ResponseItemAppended { .. }
    ));
    let older = EventStore::new(&db)
        .read_turn_history(id, page.older_cursor, 20)
        .unwrap();
    assert_eq!([older.events, page.events].concat(), events);
}

#[test]
fn turn_history_identical_legacy_source_first_users_do_not_capture_the_previous_native_item() {
    let db = Database::open_in_memory().unwrap();
    let id = SessionId::new();
    let store = EventStore::new(&db);
    store
        .create_session(id, None, Timestamp::from_millis(1))
        .unwrap();
    for _ in 0..23 {
        store
            .append_with_response_projection(
                id,
                EventPayload::MessageAppended {
                    message: Message::user("same repeated user text"),
                },
                true,
                Timestamp::from_millis(2),
            )
            .unwrap();
    }
    let root = db.session_files_root();
    let current = load(&root, id).unwrap().unwrap();
    let generation = current.generation + 1;
    let path = generation_path(&session_dir(&root, id), generation);
    write_generation(&path, generation, &current.header, &current.events, &[]).unwrap();
    let page = store.read_turn_history(id, None, 20).unwrap();
    assert_eq!(page.events.len(), 40);
    assert!(matches!(
        page.events[0].payload,
        EventPayload::MessageAppended { .. }
    ));
    let older = store.read_turn_history(id, page.older_cursor, 20).unwrap();
    assert_eq!([older.events, page.events].concat(), current.events);
}

#[test]
fn turn_history_large_single_turn_fails_explicitly_without_truncating() {
    let (db, id) = fixture(1);
    let store = EventStore::new(&db);
    store
        .append(
            id,
            EventPayload::MessageAppended {
                message: Message::assistant("x".repeat(2 * 1024 * 1024)),
            },
            Timestamp::from_millis(100),
        )
        .unwrap();
    assert!(store
        .read_turn_history(id, None, 20)
        .err()
        .unwrap()
        .to_string()
        .contains("history_turn_too_large"));
    assert_eq!(
        store.load_session(id).unwrap().last().unwrap().payload,
        EventPayload::MessageAppended {
            message: Message::assistant("x".repeat(2 * 1024 * 1024))
        }
    );
}

#[test]
fn turn_history_ten_thousand_turns_bounds_payload_and_measures_cold_and_warm() {
    let (db, id) = fixture(1);
    let root = db.session_files_root();
    let current = load(&root, id).unwrap().unwrap();
    let mut events = Vec::new();
    for i in 0..10_000 {
        for message in [
            Message::user(format!("user-{i}")),
            Message::assistant(format!("answer-{i}-{}", "x".repeat(256))),
        ] {
            events.push(Event {
                id: deepagent_core::id::EventId::new(),
                session_id: id,
                sequence: events.len() as u64,
                timestamp: Timestamp::from_millis(2),
                payload: EventPayload::MessageAppended { message },
            });
        }
    }
    let generation = current.generation + 1;
    let path = generation_path(&session_dir(&root, id), generation);
    write_generation(&path, generation, &current.header, &events, &[]).unwrap();
    let store = EventStore::new(&db);
    let started = Instant::now();
    let first = store.read_turn_history(id, None, 20).unwrap();
    let cold = started.elapsed();
    let started = Instant::now();
    let older = store.read_turn_history(id, first.older_cursor, 20).unwrap();
    let warm = started.elapsed();
    let bytes = serde_json::to_vec(&older.events).unwrap().len();
    assert_eq!(older.events.len(), 40);
    assert!(bytes < 40_000);
    assert_eq!(older.events[0].sequence, 19_920);
    println!(
        "turn_history_10k_legacy_frame cold_ms={:.2} warm_ms={:.2} response_bytes={bytes}",
        cold.as_secs_f64() * 1000.0,
        warm.as_secs_f64() * 1000.0
    );
}
