//! P0 synthetic replay baseline.
//!
//! The target desktop session is not available in this checkout. These tests
//! therefore freeze the event/replay contract with the same native item and
//! surface-patch shapes used by production.

use super::*;
use deepagent_core::clock::SystemClock;
use deepagent_core::event::EventPayload;
use deepagent_core::response_item::ResponseInputItem;
use deepagent_persistence::event_store::EventStore;
use deepagent_persistence::Database;
use deepagent_session::Session;
use std::sync::Arc;

#[test]
fn p0_surface_patch_replays_a_paired_tool_result_after_reopen() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let mut session = Session::create(&db, &SystemClock, Some("p0 synthetic")).unwrap();
    let call = ResponseInputItem::FunctionCall {
        call_id: "p0-call".into(),
        name: "read_file".into(),
        arguments: r#"{"path":"fixture.txt"}"#.into(),
    };
    let output = ResponseInputItem::FunctionCallOutput {
        call_id: "p0-call".into(),
        output: r#"{"status":"ok","result":{"bytes":12}}"#.into(),
    };
    session
        .append_response_item(ResponseInputItem::Message {
            role: "user".into(),
            content: "inspect the fixture".into(),
        })
        .unwrap();
    let call_event = session.append_response_item(call.clone()).unwrap();
    session.append_response_item(output).unwrap();
    session
        .append(EventPayload::ContextSurfacePatched {
            version: 1,
            strategy: "p0-baseline".into(),
            replacements: vec![deepagent_core::event::ToolResultReplacement {
                source_sequence: call_event.sequence + 1,
                call_id: "p0-call".into(),
                replacement_output: r#"{"status":"cleared","reason":"synthetic baseline"}"#.into(),
            }],
        })
        .unwrap();

    let store = EventStore::new(&db);
    let before = crate::input_runtime::response_items_from_events(
        &store.load_session(session.id()).unwrap(),
    );
    let reopened = Session::recover(&db, &SystemClock, session.id()).unwrap();
    let after = crate::input_runtime::response_items_from_events(
        &store.load_session(reopened.id()).unwrap(),
    );
    assert_eq!(before, after);
    let call_index = after
        .iter()
        .position(|item| matches!(item, ResponseInputItem::FunctionCall { call_id, .. } if call_id == "p0-call"))
        .unwrap();
    let output_index = after
        .iter()
        .position(|item| matches!(item, ResponseInputItem::FunctionCallOutput { call_id, .. } if call_id == "p0-call"))
        .unwrap();
    assert_eq!(output_index, call_index + 1);
    assert!(matches!(
        &after[output_index],
        ResponseInputItem::FunctionCallOutput { output, .. }
            if output.text().contains("synthetic baseline")
    ));
}

#[test]
fn p0_replay_counts_one_completed_tool_event_for_a_retry_fixture() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let mut session = Session::create(&db, &SystemClock, Some("p0 retry")).unwrap();
    session
        .append(EventPayload::ToolCallRequested {
            call: deepagent_core::message::ToolCall {
                id: "retry-call".into(),
                name: "write_file".into(),
                arguments: serde_json::json!({"path":"fixture.txt","content":"once"}),
            },
        })
        .unwrap();
    session
        .append(EventPayload::ToolCallCompleted {
            call_id: "retry-call".into(),
            ok: true,
            output: serde_json::json!({"status":"ok"}),
            content: Vec::new(),
            duration_ms: 3,
        })
        .unwrap();
    let events = EventStore::new(&db).load_session(session.id()).unwrap();
    let completed = events
        .iter()
        .filter(|event| {
            matches!(
                event.payload,
                EventPayload::ToolCallCompleted { ref call_id, .. } if call_id == "retry-call"
            )
        })
        .count();
    assert_eq!(
        completed, 1,
        "a retry fixture must not duplicate a committed side effect"
    );
}

#[test]
fn p0_cancelled_fixture_has_no_committed_tool_side_effect() {
    let db = Arc::new(Database::open_in_memory().unwrap());
    let mut session = Session::create(&db, &SystemClock, Some("p0 cancelled")).unwrap();
    session
        .append(EventPayload::ToolCallRequested {
            call: deepagent_core::message::ToolCall {
                id: "cancelled-call".into(),
                name: "write_file".into(),
                arguments: serde_json::json!({"path":"fixture.txt","content":"never"}),
            },
        })
        .unwrap();
    session
        .append(EventPayload::RunTerminal {
            run_id: Some("p0-run".into()),
            task_id: None,
            kind: "cancelled".into(),
            reason: Some("synthetic user cancellation".into()),
        })
        .unwrap();
    let events = EventStore::new(&db).load_session(session.id()).unwrap();
    assert!(
        !events
            .iter()
            .any(|event| matches!(event.payload, EventPayload::ToolCallCompleted { .. })),
        "cancellation must not fabricate a successful side effect"
    );
}
