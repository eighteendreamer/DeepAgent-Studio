use super::*;
use std::time::Instant;

fn fixture() -> Database {
    let db = Database::open_in_memory().unwrap();
    db.with_conn(|connection| {
        connection
            .execute(
                "INSERT INTO sessions(id,created_at,updated_at) VALUES('snapshot-session',1,1)",
                [],
            )
            .unwrap();
        Ok(())
    })
    .unwrap();
    db
}

#[test]
fn latest_snapshot_reads_only_requested_type_from_the_latest_run() {
    let db = fixture();
    let store = RunStore::new(&db);
    store.create("old", "snapshot-session", None, 1).unwrap();
    store
        .append_event(
            "old",
            1,
            "running_turn",
            "ready",
            "context_usage",
            &serde_json::json!({"snapshot":1}),
        )
        .unwrap();
    store.create("new", "snapshot-session", None, 2).unwrap();
    assert!(
        store
            .latest_event_for_session_run("snapshot-session", "context_usage")
            .unwrap()
            .is_none(),
        "must not restore a previous run's snapshot"
    );
    store
        .append_event(
            "new",
            2,
            "running_turn",
            "ready",
            "context_usage",
            &serde_json::json!({"snapshot":2}),
        )
        .unwrap();
    store
        .append_event(
            "new",
            3,
            "running_turn",
            "ready",
            "context_usage",
            &serde_json::json!({"snapshot":3}),
        )
        .unwrap();
    db.with_conn(|connection| {
        connection.execute("INSERT INTO run_events(run_id,sequence,timestamp,phase,status,event_type,data) VALUES('new',99,4,'running_turn','ready','text_delta','not-json')", []).unwrap();
        Ok(())
    }).unwrap();
    let snapshot = store
        .latest_event_for_session_run("snapshot-session", "context_usage")
        .unwrap()
        .unwrap();
    assert_eq!(snapshot.data["snapshot"], 3);
    assert_eq!(snapshot.timestamp, 3);
    assert!(store
        .latest_event_for_session_run("other", "context_usage")
        .unwrap()
        .is_none());
    db.with_conn(|connection| {
        connection
            .execute(
                "UPDATE run_events SET data='invalid' WHERE run_id='new' AND sequence=?1",
                [snapshot.sequence as i64],
            )
            .unwrap();
        Ok(())
    })
    .unwrap();
    // Preserve the ledger decoder's existing malformed-JSON representation;
    // the AppCore snapshot validator logs and discards this null payload.
    assert!(store
        .latest_event_for_session_run("snapshot-session", "context_usage")
        .unwrap()
        .unwrap()
        .data
        .is_null());
}

#[test]
fn snapshot_query_uses_type_index_and_avoids_loading_ten_thousand_deltas() {
    let db = fixture();
    let store = RunStore::new(&db);
    store.create("large", "snapshot-session", None, 1).unwrap();
    db.with_conn(|connection| {
        let tx = connection.unchecked_transaction().unwrap();
        {
            let mut insert = tx.prepare("INSERT INTO run_events(run_id,sequence,timestamp,phase,status,event_type,data) VALUES('large',?1,?1,'running_turn','ready',?2,?3)").unwrap();
            let delta = serde_json::json!({"text": "x".repeat(2048)}).to_string();
            for sequence in 1..=10_000 {
                let is_snapshot = sequence == 5_000;
                insert.execute(params![sequence, if is_snapshot {"context_usage"} else {"text_delta"}, if is_snapshot {"{\"snapshot\":1}"} else {&delta}]).unwrap();
            }
        }
        tx.commit().unwrap();
        let plan: String = connection.query_row("EXPLAIN QUERY PLAN SELECT run_id,sequence,timestamp,phase,status,event_type,data FROM run_events WHERE run_id='large' AND event_type='context_usage' ORDER BY sequence DESC LIMIT 1", [], |row| row.get(3)).unwrap();
        assert!(plan.contains("idx_run_events_run_type_seq"), "{plan}");
        Ok(())
    }).unwrap();
    let started = Instant::now();
    let full = store.events_after("large", None).unwrap();
    let full_ms = started.elapsed().as_secs_f64() * 1000.0;
    let full_bytes = serde_json::to_vec(&full).unwrap().len();
    let mut timings = Vec::new();
    for _ in 0..100 {
        let started = Instant::now();
        let snapshot = store
            .latest_event_for_session_run("snapshot-session", "context_usage")
            .unwrap()
            .unwrap();
        timings.push(started.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(snapshot.sequence, 5_000);
    }
    timings.sort_by(f64::total_cmp);
    println!("snapshot_query_10k full_ms={full_ms:.3} full_bytes={full_bytes} filtered_p50_ms={:.3} filtered_p95_ms={:.3}", timings[49], timings[94]);
}

#[test]
fn session_tool_receipts_exclude_other_sessions_and_streamed_deltas() {
    let db = fixture();
    db.with_conn(|c| {
        c.execute(
            "INSERT INTO sessions(id,created_at,updated_at) VALUES('other',1,1)",
            [],
        )
        .unwrap();
        Ok(())
    })
    .unwrap();
    let store = RunStore::new(&db);
    for (run, session) in [
        ("a", "snapshot-session"),
        ("b", "snapshot-session"),
        ("foreign", "other"),
    ] {
        store.create(run, session, None, 1).unwrap();
        store
            .append_event(
                run,
                1,
                "running_turn",
                "ready",
                "tool_completed",
                &serde_json::json!({"call_id":"reused","ok":true}),
            )
            .unwrap();
        store
            .append_event(
                run,
                2,
                "running_turn",
                "ready",
                "text_delta",
                &serde_json::json!({"text":"unrelated"}),
            )
            .unwrap();
    }
    let rows = store
        .tool_completions_for_session("snapshot-session")
        .unwrap();
    assert_eq!(
        rows.iter()
            .map(|row| row.run_id.as_str())
            .collect::<Vec<_>>(),
        ["a", "b"]
    );
    assert!(rows.iter().all(|row| row.event_type == "tool_completed"));
    let selected = vec!["a".to_string(), "foreign".to_string()];
    let rows = store
        .tool_completions_for_runs("snapshot-session", Some(&selected))
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].run_id, "a");
    assert!(store
        .tool_completions_for_runs("snapshot-session", Some(&[]))
        .unwrap()
        .is_empty());
    for run in ["a", "b", "foreign"] {
        store
            .append_event(
                run,
                3,
                "running_turn",
                "progress",
                "subagent_started",
                &serde_json::json!({"id":"synthetic-child"}),
            )
            .unwrap();
    }
    let rows = store
        .subagent_events_for_runs("snapshot-session", Some(&selected))
        .unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].run_id, "a");
    assert!(store
        .subagent_events_for_runs("snapshot-session", Some(&[]))
        .unwrap()
        .is_empty());
}
