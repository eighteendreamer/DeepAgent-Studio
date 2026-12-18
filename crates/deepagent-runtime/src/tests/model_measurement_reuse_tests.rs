// Exercise pressure, UI and dispatch pricing through the real serializers.

fn measurement_agent() -> (ModelAgent, Arc<std::sync::atomic::AtomicUsize>) {
    let computations = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let observed = computations.clone();
    let agent = ModelAgent::new(
        client(vec![]),
        "third-party-model",
        "stable rules",
        "synthetic input",
        vec![ToolSchema::function(
            "inspect",
            "Inspect a file",
            serde_json::json!({"type":"object","properties":{"path":{"type":"string"}}}),
        )],
    )
    .with_context_snapshot(snapshot_estimating(1, 1_000_000))
    .with_preparation_observer(Arc::new(move |phase, _| {
        if phase == "model_agent_context_measurement_computed" {
            observed.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    }));
    (agent, computations)
}

#[tokio::test]
async fn async_dispatch_preserves_budget_policy_and_shares_the_sync_measurement_cache() {
    for model in ["third-party-model", "deepseek-v4-flash"] {
        for budgeted in [false, true] {
            let (mut agent, computations) = measurement_agent();
            agent.model = model.into();
            if budgeted {
                let capability =
                    deepagent_models::ModelCapabilityResolver::new().resolve_model_id(model);
                agent =
                    agent.with_context_policy(deepagent_context::ContextPolicy::for_capability(
                        &capability,
                        ReasoningEffort::None,
                    ));
            }
            let mut request = agent.context_request();
            for change in 0..2 {
                if change == 1 {
                    request
                        .input
                        .push(ResponseInputItem::from_message_content(&Message::user(
                            "后续输入 with changed history",
                        )));
                }
                let expected = if budgeted {
                    deepagent_context::meter::measure_budgeted_response_request(
                        &agent.client,
                        &request,
                        |_| 0,
                    )
                } else {
                    deepagent_context::measure_response_request(&agent.client, &request, |_| 0)
                };
                let first = agent.measure_request_async(&request).await;
                assert_eq!(first.1, expected, "model={model} budgeted={budgeted}");
                assert_eq!(agent.measure_request(&request), first);
                assert_eq!(agent.measure_request_async(&request).await, first);
                assert_eq!(
                    computations.load(std::sync::atomic::Ordering::SeqCst),
                    change + 1
                );
            }
        }
    }
}

#[test]
fn identical_pressure_usage_and_dispatch_share_request_measurement() {
    let (mut agent, computations) = measurement_agent();
    let pressure = agent.estimate_context_tokens();
    agent.publish_context_usage();
    let request = agent
        .request_for_current_history()
        .unwrap()
        .with_tools(agent.tools.clone());
    let (fingerprint, surface) = agent.measure_request(&request);
    assert_eq!(pressure, surface.total() as u64);
    assert_eq!(computations.load(std::sync::atomic::Ordering::SeqCst), 1);

    // Provider calibration is live state; only the local projection is reused.
    agent
        .context_meter
        .anchor(fingerprint, surface.total(), 1234);
    agent.publish_context_usage();
    assert_eq!(agent.estimate_context_tokens(), 1234);
    assert_eq!(
        agent
            .context_snapshot
            .as_ref()
            .unwrap()
            .projected_request_tokens,
        Some(1234)
    );
    assert_eq!(computations.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[test]
fn request_measurement_refreshes_after_each_request_dependency_changes() {
    let (agent, computations) = measurement_agent();
    let original = agent
        .response_history
        .request(agent.model.clone())
        .with_tools(agent.tools.clone());
    let mut request = original.clone();
    let mut expected_computations = 0;
    for change in 0..13 {
        match change {
            0 => {}
            1 => request.instructions = Some("changed rules".into()),
            2 => request
                .input
                .push(ResponseInputItem::from_message_content(&Message::user(
                    "next",
                ))),
            3 => {
                request.input = vec![ResponseInputItem::from_message_content(&Message::user(
                    "compacted",
                ))]
            }
            4 => request.tools[0].function.description = "Changed schema".into(),
            5 => request.model = "another-third-party-model".into(),
            6 => request.reasoning_effort = Some(ReasoningEffort::Low),
            7 => request.max_output_tokens = Some(1000),
            8 => request.temperature = Some(0.4),
            9 => request.top_p = Some(0.8),
            10 => request.tool_choice = Some(serde_json::json!("none")),
            11 => request.text = Some(serde_json::json!({"format":{"type":"json_object"}})),
            12 => request = original.clone(),
            _ => unreachable!(),
        }
        let (fresh, _) = measurement_agent();
        let expected = fresh.measure_request(&request);
        assert_eq!(agent.measure_request(&request), expected, "change {change}");
        assert_eq!(agent.measure_request(&request), expected, "repeat {change}");
        expected_computations += 1;
        assert_eq!(
            computations.load(std::sync::atomic::Ordering::SeqCst),
            expected_computations,
            "change {change}"
        );
    }
}

#[test]
fn p3_same_alias_cannot_reuse_a_different_routes_measurement_or_anchor() {
    let (mut agent, computations) = measurement_agent();
    let request = agent.context_request();
    let mut previous = None;
    for (url, template, image_tokens) in [
        ("https://a.invalid", "deepseek_v41", 700),
        ("https://b.invalid", "deepseek_v41", 700),
        ("https://b.invalid", "deepseek_v41", 701),
        ("https://b.invalid", "estimate", 701),
    ] {
        let info = serde_json::from_value(serde_json::json!({
            "id": request.model,
            "deepagent_metering":{"template":template,"image_tokens":image_tokens}
        }))
        .unwrap();
        let mut config = ModelConfig::deepseek("fixture");
        config.base_url = url.into();
        config.capabilities =
            vec![deepagent_models::ModelCapabilityResolver::new().resolve_model(&info)];
        agent.client = Arc::new(ModelClient::new(
            Arc::new(deepagent_models::MockTransport::default()),
            config,
        ));
        let (key, surface) = agent.measure_request(&request);
        assert_ne!(previous, Some(key));
        assert_eq!(surface.source.contains(":v41:"), template == "deepseek_v41");
        assert_eq!(agent.estimate_context_tokens(), surface.total() as u64);
        agent.context_meter.anchor(key, surface.total(), 12345);
        assert_eq!(agent.estimate_context_tokens(), 12345);
        previous = Some(key);
    }
    assert_eq!(computations.load(std::sync::atomic::Ordering::SeqCst), 4);
}

#[test]
fn request_measurement_rechecks_image_availability_before_reuse() {
    struct AvailableImage {
        available: AtomicBool,
        checks: std::sync::atomic::AtomicUsize,
    }
    impl AttachmentDataResolver for AvailableImage {
        fn data_url(&self, _: &deepagent_core::message::MessageAttachment) -> Option<String> {
            panic!("pricing must not materialize image bytes");
        }
        fn is_resolvable(&self, _: &deepagent_core::message::MessageAttachment) -> bool {
            self.checks
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            self.available.load(std::sync::atomic::Ordering::SeqCst)
        }
    }
    let (mut agent, computations) = measurement_agent();
    let model: deepagent_models::ModelInfo = serde_json::from_value(serde_json::json!({
        "id":"third-party-model",
        "deepagent_metering":{"image_tokens":1536},
    }))
    .unwrap();
    let mut config = ModelConfig::deepseek("synthetic");
    config
        .capabilities
        .push(deepagent_models::ModelCapabilityResolver::new().resolve_model(&model));
    agent.client = Arc::new(ModelClient::new(
        Arc::new(deepagent_models::transport::MockTransport::default()),
        config,
    ));
    let resolver = Arc::new(AvailableImage {
        available: AtomicBool::new(true),
        checks: std::sync::atomic::AtomicUsize::new(0),
    });
    agent.attachment_resolver = Some(resolver.clone());
    let mut message = Message::user("image");
    message
        .attachments
        .push(deepagent_core::message::MessageAttachment {
            id: "synthetic-image".into(),
            kind: "image".into(),
            media_type: Some("image/png".into()),
            path: None,
            sha256: None,
        });
    agent.context_snapshot = None;
    agent.push_message(message);
    let first = agent.context_measurement();
    assert_eq!(first.1.attachments, 1536);
    assert_eq!(first.1.image_source, "image_token_estimate:declared");
    let mut request = agent
        .response_history
        .request(agent.model.clone())
        .with_tools(agent.tools.clone());
    request.reasoning_effort = agent.requested_reasoning_effort;
    let expected = deepagent_context::measure_response_request(&agent.client, &request, |_| {
        agent.client.image_token_reserve(&request.model)
    });
    assert_eq!(first.1, expected);
    assert_eq!(agent.context_measurement(), first);
    assert_eq!(computations.load(std::sync::atomic::Ordering::SeqCst), 1);
    assert_eq!(resolver.checks.load(std::sync::atomic::Ordering::SeqCst), 2);
    resolver
        .available
        .store(false, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(agent.context_measurement().1.attachments, 0);
    assert_eq!(agent.context_measurement().1.attachments, 0);
    assert_eq!(computations.load(std::sync::atomic::Ordering::SeqCst), 2);
    resolver
        .available
        .store(true, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(agent.context_measurement(), first);
    assert_eq!(computations.load(std::sync::atomic::Ordering::SeqCst), 3);
}

#[test]
fn request_measurement_reuses_each_protocols_actual_local_projection() {
    for wire_mode in [
        WireMode::Responses,
        WireMode::ChatCompletions,
        WireMode::Messages,
    ] {
        let (mut agent, computations) = measurement_agent();
        let mut config = ModelConfig::deepseek("synthetic").with_wire_mode(wire_mode);
        config.defaults.max_output_tokens = Some(4096);
        agent.client = Arc::new(ModelClient::new(
            Arc::new(deepagent_models::transport::MockTransport::default()),
            config,
        ));
        let request = agent
            .response_history
            .request(agent.model.clone())
            .with_tools(agent.tools.clone());
        let expected = deepagent_context::measure_response_request(&agent.client, &request, |_| 0);
        assert_eq!(agent.measure_request(&request).1, expected, "{wire_mode:?}");
        assert_eq!(agent.measure_request(&request).1, expected, "{wire_mode:?}");
        assert_eq!(computations.load(std::sync::atomic::Ordering::SeqCst), 1);
    }
}

#[test]
fn request_measurement_excludes_transient_image_bytes_and_stream_flag() {
    let (agent, computations) = measurement_agent();
    let mut request = agent
        .response_history
        .request(agent.model.clone())
        .with_tools(agent.tools.clone());
    let first = agent.measure_request(&request);
    request.stream = !request.stream;
    request.attachment_data_urls.insert(
        "unreferenced".into(),
        "synthetic-sensitive-image-bytes".into(),
    );
    request
        .image_file_ids
        .insert("unreferenced".into(), "transient-file-id".into());
    assert_eq!(agent.measure_request(&request), first);
    let cached = agent.request_measurement.lock().unwrap();
    assert!(cached
        .as_ref()
        .unwrap()
        .request
        .attachment_data_urls
        .is_empty());
    assert!(cached.as_ref().unwrap().request.image_file_ids.is_empty());
    assert_eq!(computations.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[test]
fn concurrent_identical_request_measurement_computes_once() {
    let (agent, computations) = measurement_agent();
    let request = agent
        .response_history
        .request(agent.model.clone())
        .with_tools(agent.tools.clone());
    let agent = Arc::new(agent);
    let barrier = Arc::new(std::sync::Barrier::new(6));
    let handles = (0..6)
        .map(|_| {
            let agent = agent.clone();
            let barrier = barrier.clone();
            let request = request.clone();
            std::thread::spawn(move || {
                barrier.wait();
                agent.measure_request(&request)
            })
        })
        .collect::<Vec<_>>();
    let measurements = handles
        .into_iter()
        .map(|handle| handle.join().unwrap())
        .collect::<Vec<_>>();
    assert!(measurements.windows(2).all(|pair| pair[0] == pair[1]));
    assert_eq!(computations.load(std::sync::atomic::Ordering::SeqCst), 1);
}

#[test]
#[ignore = "explicit local latency benchmark; no network or timing assertion"]
fn request_measurement_latency_probe() {
    let (mut agent, computations) = measurement_agent();
    agent.tools = (0..48)
        .map(|index| {
            ToolSchema::function(
                format!("inspect_{index}"),
                "Synthetic tool description. ".repeat(20),
                serde_json::json!({"type":"object","properties":{
            "path":{"type":"string","description":"Workspace relative path"},
            "mode":{"type":"string","enum":["short","full"]}
        },"required":["path"],"additionalProperties":false}),
            )
        })
        .collect();
    agent.push_message(Message::user("synthetic history 中文 🧪 ".repeat(2000)));
    let started = std::time::Instant::now();
    for _ in 0..100 {
        std::hint::black_box(agent.context_measurement());
    }
    println!(
        "measurement_probe: calls=100 computations={} elapsed_us={}",
        computations.load(std::sync::atomic::Ordering::SeqCst),
        started.elapsed().as_micros()
    );
}

fn counter_agent(status: u16, count: u32) -> (ModelAgent, Arc<std::sync::atomic::AtomicUsize>) {
    let (mut agent, _) = measurement_agent();
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let observed = calls.clone();
    let runtime = crate::test_sdk::routed_response(
        move |request| {
            assert_eq!(request.url().path(), "/v1/responses/input_tokens");
            observed.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            http::Response::builder()
                .status(status)
                .header("content-type", "application/json")
                .body(
                    serde_json::json!({"object":"response.input_tokens","input_tokens":count})
                        .to_string(),
                )
                .unwrap()
                .into()
        },
        |_| {},
        Default::default(),
    )
    .unwrap();
    let mut cfg = ModelConfig {
        base_url: "https://counter.test/v1".into(),
        wire_mode: deepagent_models::WireMode::Responses,
        api_key: "synthetic".into(),
        capabilities: vec![],
        defaults: Default::default(),
        metering_preset: None,
        prefer_model_reasoning_default: true,
    };
    let mut cap = cfg.capability(&agent.model);
    cap.metering = serde_json::from_value(serde_json::json!({"remote_input_count":true})).unwrap();
    agent.context_policy = Some(deepagent_context::ContextPolicy::for_capability(
        &cap,
        ReasoningEffort::None,
    ));
    cfg.capabilities.push(cap);
    agent.client = Arc::new(
        ModelClient::new(Arc::new(crate::test_sequence::mock(vec![])), cfg)
            .with_sdk_runtime(runtime),
    );
    (agent, calls)
}

#[tokio::test]
async fn p35_remote_count_rescues_a_local_overestimate_without_billing() {
    let (mut agent, calls) = counter_agent(200, 17);
    let mut request = agent.context_request();
    let budget = RequestContextBudget {
        input_tokens: 20,
        output_tokens: 100,
    };
    assert!(agent.measure_request(&request).1.total() > budget.input_tokens);
    for _ in 0..2 {
        agent
            .prepare_budgeted_request(&mut request, budget, None)
            .await
            .unwrap();
    }
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
    agent.publish_context_usage();
    let snapshot = agent.context_snapshot.as_ref().unwrap();
    assert_eq!(snapshot.occupancy_tokens(), 17);
    assert_eq!(snapshot.measured_prompt_tokens, None);
    assert_eq!(
        serde_json::to_value(snapshot).unwrap()["projection_source"],
        "remote_input_count"
    );
    assert!(agent.model_usage().is_empty());
    assert!(agent.take_pending_raw_usage().is_empty());

    // An inference receipt supersedes the count, even for identical input.
    let (key, surface) = agent.context_measurement();
    let mut response = deepagent_models::Response {
        output_items: vec![],
        finish_reason: None,
        usage: None,
        raw_usage: None,
    };
    response.usage = Some(deepagent_models::Usage {
        prompt_tokens: 100,
        prompt_cache_miss_tokens: 100,
        ..Default::default()
    });
    response.raw_usage = Some(serde_json::json!({"input_tokens":100}));
    agent.record_provider_response_usage(&response, key, surface);
    let snapshot = agent.context_snapshot.as_ref().unwrap();
    assert_eq!(snapshot.occupancy_tokens(), 100);
    assert_eq!(
        serde_json::to_value(snapshot).unwrap()["projection_source"],
        "provider_calibrated"
    );
    assert_eq!(snapshot.last_request_prompt_tokens, Some(100));
    assert_eq!(snapshot.cache_hit_ratio, None);
    assert_eq!(snapshot.cache_miss_tokens, 0);
    response.raw_usage =
        Some(serde_json::json!({"input_tokens":100,"input_tokens_details":{"cached_tokens":0}}));
    agent.record_provider_response_usage(&response, key, surface);
    let snapshot = agent.context_snapshot.as_ref().unwrap();
    assert_eq!(snapshot.cache_hit_ratio, Some(0.0));
    assert_eq!(snapshot.cache_miss_tokens, 100);
}

#[tokio::test]
async fn p35_budget_checks_near_limit_only_and_invalidates_on_history_change() {
    let (mut agent, calls) = counter_agent(200, 1000);
    let mut request = agent.context_request();
    let local = agent.measure_request(&request).1.total();
    let budget = |input_tokens| RequestContextBudget {
        input_tokens,
        output_tokens: 100,
    };
    agent
        .prepare_budgeted_request(&mut request, budget(local * 2), None)
        .await
        .unwrap();
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 0);
    for _ in 0..2 {
        let error = agent
            .prepare_budgeted_request(&mut request, budget(local + 1), None)
            .await
            .unwrap_err();
        assert!(error.to_string().contains("estimated input 1000"));
    }
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
    request
        .input
        .push(ResponseInputItem::from_message_content(&Message::user(
            "next",
        )));
    assert!(agent
        .prepare_budgeted_request(&mut request, budget(local), None)
        .await
        .is_err());
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 2);
}

#[tokio::test]
async fn p35_failed_preflight_preserves_budget_and_does_not_bypass_admission() {
    for (status, count) in [(404, 0), (200, 0)] {
        let (mut agent, calls) = counter_agent(status, count);
        let mut request = agent.context_request();
        let local = agent.measure_request(&request).1.total();
        let mut budget = RequestContextBudget {
            input_tokens: local,
            output_tokens: 100,
        };
        agent
            .prepare_budgeted_request(&mut request, budget, None)
            .await
            .unwrap();
        budget.input_tokens -= 1;
        assert!(agent
            .prepare_budgeted_request(&mut request, budget, None)
            .await
            .is_err());
        assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert!(agent.model_usage().is_empty());
    }
    let (mut agent, calls) = counter_agent(200, 17);
    let mut request = agent.context_request();
    let budget = RequestContextBudget {
        input_tokens: 20,
        output_tokens: 100,
    };
    let cancel = Arc::new(AtomicBool::new(true));
    let error = agent
        .prepare_budgeted_request(&mut request, budget, Some(cancel))
        .await
        .unwrap_err();
    assert!(error.to_string().contains("cancelled"));
    agent =
        agent.with_tool_schema_observer(Arc::new(|_, _| Err(CoreError::invalid("schema denied"))));
    let error = agent
        .prepare_budgeted_request(&mut request, budget, None)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("schema denied"));
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 0);
}
