//! H-297: fresh Kernel hosts price durable native history with pinned templates.
use super::*;
use deepagent_app_core::chat_service::HarnessRunOverrides;
use deepagent_app_core::settings::ResponsesApiSettings;
use deepagent_runtime::RuntimeEvent;
use serde_json::{json, Value};

struct Recorder {
    requests: Arc<Mutex<Vec<Value>>>,
    note_calls: Arc<AtomicUsize>,
}

#[async_trait]
impl HttpTransport for Recorder {
    fn sdk_runtime(&self) -> Result<deepagent_models::sdk::SdkRuntime> {
        let requests = self.requests.clone();
        let notes = self.note_calls.clone();
        sdk_fixture::routed(
            move |request| {
                let body = sdk_fixture::body(request);
                assert!(body.get("deepagent_metering").is_none());
                assert!(body.get("metering").is_none());
                if body.to_string().contains("session-memory.md") {
                    notes.fetch_add(1, Ordering::SeqCst);
                    return sequence_fixture::numbered(response_text(
                        "No note edit in this fixture.",
                    ));
                }
                requests.lock().unwrap().push(body);
                // Already sequenced. The legacy wrapper would fabricate a zero cache count.
                super::responses_fixture::completed(
                    "h297-response",
                    "deepseek-flash",
                    super::responses_fixture::text("h297-text", "H297 持久化答案"),
                    json!({"input_tokens":60000,"output_tokens":10,"total_tokens":60010}),
                )
            },
            |_| {},
        )
    }

    async fn stream(&self, _: TransportRequest, _: &mut dyn EventSink) -> Result<()> {
        panic!("tokenizer audit must exercise the SDK HTTP boundary")
    }
}

#[tokio::test]
async fn h297_kernel_cold_reopen_keeps_history_but_not_a_stale_usage_anchor() {
    let root = tempfile::tempdir().unwrap();
    let workspace = root.path().join("workspace");
    std::fs::create_dir(&workspace).unwrap();
    let path = root.path().join("state.sqlite");
    let secrets = Arc::new(MemorySecretStore::new());
    let prompt = "请保留工具调用结果并核对每一步证据。".repeat(100);
    let mut session = None;
    for (generation, output) in [8192, 4096].into_iter().enumerate() {
        let db = Arc::new(Database::open(&path).unwrap());
        let settings = Arc::new(SettingsService::new(
            db.clone(),
            Arc::new(MockTransport::with_get_json(
                json!({"data":[{"id":"deepseek-flash","deepagent_metering":{"template":"deepseek_v41"}}]}).to_string(),
            )),
            secrets.clone(),
        ));
        if generation == 0 {
            crate::registry_fixture::configure(&settings, "synthetic-h297")
                .await
                .unwrap();
        }
        db.seed_responses_settings(ResponsesApiSettings {
            max_output_tokens: Some(output),
            ..Default::default()
        })
        .unwrap();
        let snapshots = Arc::new(Mutex::new(Vec::new()));
        let model = Arc::new(Recorder {
            requests: Arc::default(),
            note_calls: Arc::default(),
        });
        let chat = ChatService::new(db.clone(), settings, model.clone(), &workspace);
        let captured = snapshots.clone();
        let run_id = format!("h297-kernel-{generation}");
        session = Some(
            chat.run_in_session_with_overrides(
                &prompt,
                session.as_deref(),
                None,
                None,
                Vec::new(),
                None,
                false,
                Some(&run_id),
                HarnessRunOverrides {
                    model: Some("deepseek-flash".into()),
                    ..Default::default()
                },
                move |event| {
                    if let RuntimeEvent::ContextUsage { snapshot } = event {
                        captured.lock().unwrap().push(snapshot.clone());
                    }
                },
                |_| {},
            )
            .await
            .unwrap(),
        );
        assert!(
            chat.wait_for_session_memory_passes(std::time::Duration::from_secs(10))
                .await
        );
        let requests = model.requests.lock().unwrap();
        eprintln!(
            "h297 kernel routes: {}",
            json!({"generation":generation,"notes":model.note_calls.load(Ordering::SeqCst),"requests":requests.iter().map(|body|json!({"model":body["model"],"output":body["max_output_tokens"],"instructions_bytes":body["instructions"].as_str().unwrap_or_default().len(),"items":body["input"].as_array().map(Vec::len),"main_prompt":body["input"].to_string().contains(&prompt),"compaction":body["instructions"].as_str().unwrap_or_default().starts_with("You compress an agent")})).collect::<Vec<_>>()})
        );
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0]["max_output_tokens"], output);
        if generation == 1 {
            assert!(requests[0]["input"].to_string().contains("H297 持久化答案"));
        }
        let snapshots = snapshots.lock().unwrap();
        assert!(snapshots.iter().all(|snapshot| snapshot
            .blocks
            .iter()
            .all(|block| block.source.contains(":v41:"))));
        assert!(snapshots
            .iter()
            .all(|snapshot| snapshot.estimated_prompt_tokens < 60_000));
        assert!(
            snapshots
                .iter()
                .any(|snapshot| snapshot.estimated_prompt_tokens >= 1000
                    && snapshot.occupancy_tokens() == snapshot.estimated_prompt_tokens),
            "cold request must project local tokens before receiving its own usage"
        );
        let last = snapshots.last().unwrap();
        assert_eq!(last.last_request_prompt_tokens, Some(60000));
        assert!(snapshots.iter().all(|s| s.cache_hit_ratio.is_none()));
        assert_eq!(last.cache_miss_tokens, 0);
        assert_eq!(json!(last)["projection_source"], "provider_calibrated");
        assert!(snapshots
            .iter()
            .any(|s| json!(s)["projection_source"] == "local_estimate"));
        assert!(last.occupancy_tokens() >= 60000);
        assert_eq!(
            last.blocks.iter().map(|block| block.tokens).sum::<usize>(),
            last.occupancy_tokens()
        );
        assert_eq!(
            deepagent_persistence::run_store::RunStore::new(&db)
                .events_after(&run_id, None)
                .unwrap()
                .iter()
                .filter(|event| event.event_type == "run_terminal")
                .count(),
            1
        );
        // Every owner is dropped before the next file-DB reopen.
    }
}
