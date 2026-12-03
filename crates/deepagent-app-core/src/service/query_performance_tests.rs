use super::*;

#[test]
fn ten_thousand_file_receipts_keep_run_identity_and_failed_cards_unchanged() {
    let mut messages = (0..10_000).map(|i| serde_json::from_value::<ConversationMessageDto>(serde_json::json!({
        "role":"assistant","content":"","turn":{"version":1,"id":format!("r{i}")},
        "parts":[{"kind":"tool","call_id":"same-call","name":"edit_file","args":"{}","status":"ok","duration_ms":1,"detail":null}]
    })).unwrap()).collect::<Vec<_>>();
    let receipts = (0..10_000).map(|i| deepagent_persistence::run_store::StoredRunEvent {
        run_id:format!("r{i}"),sequence:1,timestamp:1,phase:"running_turn".into(),status:"ready".into(),event_type:"tool_completed".into(),
        data:serde_json::json!({"ok":true,"call_id":"same-call","meta":{"client_metadata":{"file_change":{"version":1,"before":"old","after":i.to_string()}}}}),
    }).collect::<Vec<_>>();
    if let ConversationPartDto::Tool { status, .. } = &mut messages[0].parts[0] {
        *status = "error".into();
    }
    let started = std::time::Instant::now();
    hydrate_file_change_receipts(&mut messages, receipts);
    println!(
        "history_10k_receipts_ms={:.3}",
        started.elapsed().as_secs_f64() * 1000.0
    );
    for (i, message) in messages.iter().enumerate() {
        let ConversationPartDto::Tool { meta, .. } = &message.parts[0] else {
            panic!("card changed");
        };
        if i == 0 {
            assert!(meta.is_none());
        } else {
            assert_eq!(
                meta.as_ref()
                    .unwrap()
                    .pointer("/client_metadata/file_change/after")
                    .unwrap(),
                &serde_json::json!(i.to_string())
            );
        }
    }
}
