use super::*;
use deepagent_core::clock::Timestamp;
use deepagent_core::event::EventPayload;
use deepagent_core::message::Message;

#[test]
fn desktop_history_pages_reconstruct_the_same_conversation_and_timeline() {
    let db = std::sync::Arc::new(Database::open_in_memory().unwrap());
    let store = EventStore::new(&db);
    let id = SessionId::new();
    store
        .create_session(id, None, Timestamp::from_millis(1))
        .unwrap();
    for i in 0..45 {
        for message in [
            Message::user(format!("question-{i}")),
            Message::assistant(format!("answer-{i}")),
        ] {
            store
                .append_with_response_projection(
                    id,
                    EventPayload::MessageAppended { message },
                    true,
                    Timestamp::from_millis(2 + i),
                )
                .unwrap();
        }
    }
    let service = AppService::from_shared(db);
    let id = id.to_string();
    let full = service.session_detail(&id).unwrap();
    let first = service.session_history_page(&id, None).unwrap();
    assert_eq!(first.version, 2);
    assert!(first.conversation.len() < full.conversation.len());
    let token = first
        .history_page
        .as_ref()
        .unwrap()
        .older_cursor
        .as_ref()
        .unwrap();
    assert!(service
        .session_history_page(&SessionId::new().to_string(), Some(token))
        .is_err());
    let mut bad = token.clone().into_bytes();
    bad[10] = if bad[10] == b'A' { b'B' } else { b'A' };
    assert!(service
        .session_history_page(&id, Some(std::str::from_utf8(&bad).unwrap()))
        .is_err());
    let mut pages = vec![first];
    while let Some(cursor) = pages
        .last()
        .unwrap()
        .history_page
        .as_ref()
        .unwrap()
        .older_cursor
        .as_ref()
    {
        pages.push(service.session_history_page(&id, Some(cursor)).unwrap());
    }
    pages.reverse();
    assert_eq!(
        pages
            .iter()
            .flat_map(|p| p.conversation.clone())
            .collect::<Vec<_>>(),
        full.conversation
    );
    assert_eq!(
        pages
            .iter()
            .flat_map(|p| p.timeline.clone())
            .collect::<Vec<_>>(),
        full.timeline
    );
}

#[test]
fn desktop_history_pages_keep_tools_reasoning_legacy_costs_late_receipts_and_compaction() {
    use deepagent_core::message::ToolCall;
    use deepagent_core::response_item::ResponseItem;
    use deepagent_persistence::cost_store::CostEntry;
    let db = std::sync::Arc::new(Database::open_in_memory().unwrap());
    let store = EventStore::new(&db);
    let id = SessionId::new();
    let source = SessionId::new();
    let sid = id.to_string();
    let source_id = source.to_string();
    store
        .create_session(id, None, Timestamp::from_millis(1))
        .unwrap();
    store
        .create_session(source, None, Timestamp::from_millis(1))
        .unwrap();
    let mut receipts = Vec::new();
    let mut tasks = Vec::new();
    for i in 0..45 {
        let task = TaskId::new();
        tasks.push(task);
        let append = |payload| {
            store
                .append_with_response_projection(id, payload, true, Timestamp::from_millis(10 + i))
                .unwrap()
        };
        append(EventPayload::MessageAppended {
            message: Message::user(format!("turn-{i}")),
        });
        append(EventPayload::TaskCreated {
            task_id: task,
            goal: format!("goal-{i}"),
        });
        append(EventPayload::ResponseItemAppended {
            item: ResponseItem::Reasoning {
                id: Some("reused-native-id".into()),
                content: format!("thought-{i}"),
                signature: None,
                responses_replay: None,
            },
            origin: None,
        });
        append(EventPayload::ToolCallRequested {
            call: ToolCall {
                id: "reused-call-id".into(),
                name: "read_file".into(),
                arguments: serde_json::json!({"path":format!("{i}.txt")}),
            },
        });
        append(EventPayload::ToolCallCompleted {
            call_id: "reused-call-id".into(),
            ok: i % 2 == 0,
            output: serde_json::json!({"text":i}),
            content: Vec::new(),
            duration_ms: i as u64,
        });
        append(EventPayload::MessageAppended {
            message: Message::assistant(format!("answer-{i}")),
        });
        append(EventPayload::UsageRecorded {
            prompt_tokens: 10,
            completion_tokens: 5,
            reasoning_tokens: 2,
            total_tokens: 15,
            prompt_cache_hit_tokens: 0,
            prompt_cache_miss_tokens: 10,
            duration_ms: 20,
            raw_responses_usage: None,
            last_request_completion_tokens: None,
            last_request_reasoning_tokens: None,
            turn_total_prompt_tokens: None,
            turn_total_prompt_cache_hit_tokens: None,
            turn_total_prompt_cache_miss_tokens: None,
        });
        if i == 30 {
            let from = store.load_session(id).unwrap().last().unwrap().sequence;
            append(EventPayload::ContextCompacted {
                tokens_before: 500,
                tokens_after: 50,
                strategy: "synthetic".into(),
                summary: Some("synthetic summary".into()),
                first_kept_sequence: Some(from),
            });
        }
        let ledger_session = if i % 4 == 2 { &source_id } else { &sid };
        let ledger = CostStore::new(&db)
            .insert_with_id(&CostEntry {
                session_id: ledger_session,
                timestamp: 10 + i,
                model: "synthetic-priced",
                input_tokens: 10,
                output_tokens: 5,
                cache_hit_tokens: 0,
                cache_miss_tokens: 10,
                total_tokens: 15,
                cost_usd: Some(i as f64 + 0.25),
                input_cache_hit_price: None,
                input_cache_miss_price: None,
                output_price: None,
                cache_write_price: None,
                cache_write_long_price: None,
                pricing_source: None,
            })
            .unwrap();
        if i % 4 != 0 {
            receipts.push(EventPayload::RunCostRecorded {
                version: if i % 4 == 3 { 99 } else { 2 },
                run_id: format!("synthetic-run-{i}"),
                task_id: Some(task),
                ledger_session_id: ledger_session.clone(),
                ledger_ids: vec![ledger],
                cost_usd: None,
            });
        }
    }
    // Deliberately outside the older pages: neither cost attribution nor terminal
    // state may depend on whether its receipt happens to be inside a UI window.
    for receipt in receipts {
        store
            .append(id, receipt, Timestamp::from_millis(100))
            .unwrap();
    }
    store
        .append(
            id,
            EventPayload::RunTerminal {
                run_id: None,
                task_id: Some(tasks[0]),
                kind: "cancelled".into(),
                reason: Some("synthetic late terminal".into()),
            },
            Timestamp::from_millis(101),
        )
        .unwrap();
    let service = AppService::from_shared(db);
    let full = service.session_detail(&sid).unwrap();
    let mut pages = vec![service.session_history_page(&sid, None).unwrap()];
    while let Some(cursor) = pages
        .last()
        .unwrap()
        .history_page
        .as_ref()
        .unwrap()
        .older_cursor
        .as_ref()
    {
        pages.push(service.session_history_page(&sid, Some(cursor)).unwrap());
    }
    pages.reverse();
    assert_eq!(
        pages
            .iter()
            .flat_map(|p| p.conversation.clone())
            .collect::<Vec<_>>(),
        full.conversation
    );
    assert_eq!(
        pages
            .iter()
            .flat_map(|p| p.timeline.clone())
            .collect::<Vec<_>>(),
        full.timeline
    );
    assert_eq!(
        full.conversation[1].usage.as_ref().unwrap().cost_usd,
        Some(0.25)
    );
    assert_eq!(
        full.conversation[3].usage.as_ref().unwrap().cost_usd,
        Some(1.25)
    );
    assert_eq!(
        full.conversation[0]
            .turn
            .as_ref()
            .unwrap()
            .terminal_kind
            .as_deref(),
        Some("cancelled")
    );
}
