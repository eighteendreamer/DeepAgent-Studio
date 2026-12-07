//! Interrupted output is a desktop projection of the existing run ledger.
//! It must survive reopening without turning failed attempts into final answers.
use deepagent_app_core::{dto::ConversationPartDto, AppService};
use deepagent_core::{
    clock::{Clock, FixedClock},
    event::EventPayload,
    message::Message,
};
use deepagent_persistence::{event_store::EventStore, run_store::RunStore, Database};
use deepagent_session::Session;
use serde_json::json;

#[test]
fn cancelled_prefix_restores_after_reopen_in_order_and_does_not_reenter_model_history() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("cancelled.sqlite");
    let db = Database::open(&path).unwrap();
    let clock = FixedClock::new(1000);
    let mut session = Session::create(&db, &clock, None).unwrap();
    let id = session.id().to_string();
    session
        .append(EventPayload::MessageAppended {
            message: Message::user("first"),
        })
        .unwrap();
    let task = session.create_task("first").unwrap();
    let runs = RunStore::new(&db);
    runs.create("cancelled", &id, Some(&task.to_string()), 1000)
        .unwrap();
    let rows = [
        ("model_request_started", json!({"step":0})),
        ("content_delta_batch", json!({"text":"discarded attempt"})),
        ("model_attempt_reset", json!({"step":0,"attempt":1})),
        ("reasoning_delta_batch", json!({"text":"checking "})),
        ("reasoning_delta_batch", json!({"text":"details"})),
        ("content_delta_batch", json!({"text":"partial "})),
        ("content_delta_batch", json!({"text":"answer"})),
        (
            "model_tool_progress",
            json!({"name":"write_file","argument_chars":99}),
        ),
    ];
    for (kind, data) in rows {
        runs.append_event("cancelled", 1001, "running_turn", "progress", kind, &data)
            .unwrap();
    }
    runs.finish_with_event(
        "cancelled",
        "cancelled",
        Some("cancelled by user"),
        &json!({"kind":"cancelled","reason":"cancelled by user","message":null}),
        None,
        1002,
    )
    .unwrap();
    EventStore::new(&db)
        .project_run_terminal("cancelled", clock.now())
        .unwrap();
    session
        .append(EventPayload::MessageAppended {
            message: Message::user("second"),
        })
        .unwrap();
    let next_task = session.create_task("second").unwrap();
    runs.create("next", &id, Some(&next_task.to_string()), 1003)
        .unwrap();
    session
        .append(EventPayload::MessageAppended {
            message: Message::assistant("next answer"),
        })
        .unwrap();
    let before = AppService::new(Database::open(&path).unwrap())
        .session_conversation(&id)
        .unwrap();
    let restored = AppService::new(Database::open(&path).unwrap())
        .session_conversation(&id)
        .unwrap();
    assert_eq!(
        before, restored,
        "repeated reopening cannot duplicate partial output"
    );
    assert_eq!(
        AppService::new(Database::open(&path).unwrap())
            .session_history_page(&id, None)
            .unwrap()
            .conversation,
        restored
    );
    let assistant = restored
        .iter()
        .find(|m| m.role == "assistant" && m.turn.as_ref().is_some_and(|t| t.id == "cancelled"))
        .expect("cancelled assistant prefix");
    assert!(
        matches!(&assistant.parts[..], [ConversationPartDto::Reasoning { text }, ConversationPartDto::Text { text: body }] if text == "checking details" && body == "partial answer")
    );
    assert_eq!(assistant.content, "partial answer");
    assert_eq!(
        assistant.turn.as_ref().unwrap().terminal_kind.as_deref(),
        Some("cancelled")
    );
    assert!(assistant.turn.as_ref().unwrap().final_answer.is_none());
    assert!(
        restored
            .iter()
            .position(|m| m.content == "partial answer")
            .unwrap()
            < restored.iter().position(|m| m.content == "second").unwrap()
    );
    let history = EventStore::new(&db)
        .load_session_for_model(session.id())
        .unwrap();
    assert!(
        !serde_json::to_string(&history)
            .unwrap()
            .contains("partial answer"),
        "UI recovery must not invent provider replay items"
    );
}

#[test]
fn reset_completed_requests_and_failed_runs_do_not_resurrect_withdrawn_output() {
    for (boundary, terminal) in [
        ("model_attempt_reset", "cancelled"),
        ("model_request_completed", "cancelled"),
        ("model_tool_progress", "failed"),
    ] {
        let db = Database::open_in_memory().unwrap();
        let clock = FixedClock::new(1000);
        let mut session = Session::create(&db, &clock, None).unwrap();
        let id = session.id().to_string();
        session
            .append(EventPayload::MessageAppended {
                message: Message::user("question"),
            })
            .unwrap();
        let task = session.create_task("question").unwrap();
        let runs = RunStore::new(&db);
        runs.create("run", &id, Some(&task.to_string()), 1000)
            .unwrap();
        for (kind, data) in [
            ("model_request_started", json!({"step":0})),
            ("content_delta_batch", json!({"text":"withdrawn"})),
            (boundary, json!({"step":0})),
        ] {
            runs.append_event("run", 1001, "running_turn", "progress", kind, &data)
                .unwrap();
        }
        runs.finish_with_event(
            "run",
            terminal,
            Some("cancelled by user"),
            &json!({"kind":terminal,"reason":"cancelled by user","message":null}),
            None,
            1002,
        )
        .unwrap();
        EventStore::new(&db)
            .project_run_terminal("run", clock.now())
            .unwrap();
        let conversation = AppService::new(db).session_conversation(&id).unwrap();
        assert!(
            !serde_json::to_string(&conversation)
                .unwrap()
                .contains("withdrawn"),
            "{boundary}"
        );
    }
}

#[test]
fn reasoning_only_cancelled_prefix_is_retained() {
    let db = Database::open_in_memory().unwrap();
    let clock = FixedClock::new(1000);
    let mut session = Session::create(&db, &clock, None).unwrap();
    let id = session.id().to_string();
    session
        .append(EventPayload::MessageAppended {
            message: Message::user("question"),
        })
        .unwrap();
    let task = session.create_task("question").unwrap();
    let runs = RunStore::new(&db);
    runs.create("run", &id, Some(&task.to_string()), 1000)
        .unwrap();
    runs.append_event(
        "run",
        1001,
        "running_turn",
        "progress",
        "reasoning_delta_batch",
        &json!({"text":"partial thought"}),
    )
    .unwrap();
    runs.finish_with_event(
        "run",
        "cancelled",
        Some("cancelled by user"),
        &json!({"kind":"cancelled","reason":"cancelled by user","message":null}),
        None,
        1002,
    )
    .unwrap();
    EventStore::new(&db)
        .project_run_terminal("run", clock.now())
        .unwrap();
    let conversation = AppService::new(db).session_conversation(&id).unwrap();
    assert!(conversation.iter().flat_map(|m| &m.parts).any(
        |p| matches!(p, ConversationPartDto::Reasoning { text } if text == "partial thought")
    ));
}
