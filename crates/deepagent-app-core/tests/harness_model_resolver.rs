//! ModelResolver: one explicitly selected, activated harness model resolves to a
//! credential-free route. No fallback to any other model (plan §0.1-7, §8).

use deepagent_app_core::harness_model_resolver::{resolve_active_model, wire_mode_for_protocol};
use deepagent_models::WireMode;
use deepagent_persistence::harness_registry::{HarnessModel, HarnessProvider};
use deepagent_persistence::Database;

#[path = "../../deepagent-models/tests/support/sse_protocol_fixture.rs"]
mod wire_fixture;

#[allow(dead_code)]
#[path = "../../../tests/sdk-protocol-p0/tests/support/http_fixture.rs"]
mod http_fixture;

fn provider(id: &str, protocol: &str, enabled: bool) -> HarnessProvider {
    HarnessProvider {
        id: id.into(),
        channel: format!("{id} channel"),
        logo: String::new(),
        website_url: String::new(),
        model_url: format!("https://{id}.test/v1"),
        protocol: protocol.into(),
        api_key_ref: format!("secret-{id}"),
        balance_kind: "auto".into(),
        enabled,
        revision: 0,
    }
}

fn model(provider_id: &str, name: &str, protocol: Option<&str>) -> HarnessModel {
    HarnessModel {
        provider_id: provider_id.into(),
        model_name: name.into(),
        display_name: name.into(),
        protocol: protocol.map(str::to_string),
        context_window: 1_000_000,
        output_limit: 131_072,
        capabilities: "{}".into(),
        active: false,
    }
}

/// One provider with the given models; each `(name, active)` pair is stored as is.
fn seeded(protocol: &str, enabled: bool, models: &[(&str, bool, Option<&str>)]) -> Database {
    let db = Database::open_in_memory().unwrap();
    db.save_harness_provider(&provider("alpha", protocol, enabled))
        .unwrap();
    let rows: Vec<HarnessModel> = models
        .iter()
        .map(|(name, _, override_protocol)| model("alpha", name, *override_protocol))
        .collect();
    db.save_harness_models("alpha", &rows).unwrap();
    for (name, active, _) in models {
        if *active {
            assert!(db.set_harness_model_active("alpha", name, true).unwrap());
        }
    }
    db
}

#[test]
fn active_model_resolves_to_provider_route_with_its_capacities() {
    let db = seeded("chat_completions", true, &[("m-one", true, None)]);
    let route = resolve_active_model(&db, "alpha", "m-one").unwrap();

    assert_eq!(route.provider_id, "alpha");
    assert_eq!(route.model_name, "m-one");
    assert_eq!(route.base_url, "https://alpha.test/v1");
    assert_eq!(route.wire_mode, WireMode::ChatCompletions);
    assert_eq!(route.context_window, 1_000_000);
    assert_eq!(route.output_limit, 131_072);
    assert_eq!(route.capability.context_window, 1_000_000);
    assert_eq!(route.capability.max_output_tokens, 131_072);
}

#[test]
fn model_protocol_overrides_the_provider_protocol() {
    let db = seeded(
        "responses",
        true,
        &[("m-one", true, Some("chat_completions"))],
    );

    let route = resolve_active_model(&db, "alpha", "m-one").unwrap();

    assert_eq!(route.wire_mode, WireMode::ChatCompletions);
}

#[test]
fn model_without_override_inherits_the_provider_protocol() {
    let db = seeded("responses", true, &[("m-one", true, None)]);

    let route = resolve_active_model(&db, "alpha", "m-one").unwrap();

    assert_eq!(route.wire_mode, WireMode::Responses);
}

#[test]
fn inactive_model_is_refused_even_when_another_model_is_active() {
    let db = seeded(
        "chat_completions",
        true,
        &[("active-one", true, None), ("idle-one", false, None)],
    );

    let error = resolve_active_model(&db, "alpha", "idle-one").unwrap_err();

    assert!(
        error.to_string().contains("not activated"),
        "unexpected error: {error}"
    );
}

#[test]
fn unknown_model_is_refused() {
    let db = seeded("chat_completions", true, &[("m-one", true, None)]);

    let error = resolve_active_model(&db, "alpha", "ghost").unwrap_err();

    assert!(error.to_string().contains("unknown model"), "{error}");
}

#[test]
fn disabled_provider_is_refused_even_with_an_active_model() {
    let db = seeded("chat_completions", false, &[("m-one", true, None)]);

    let error = resolve_active_model(&db, "alpha", "m-one").unwrap_err();

    assert!(error.to_string().contains("is disabled"), "{error}");
}

#[test]
fn unknown_provider_is_refused() {
    let db = seeded("chat_completions", true, &[("m-one", true, None)]);

    let error = resolve_active_model(&db, "beta", "m-one").unwrap_err();

    assert!(error.to_string().contains("provider `beta`"), "{error}");
}

#[test]
fn messages_protocol_resolves_to_the_runtime_codec() {
    let db = seeded("messages", true, &[("m-one", true, None)]);

    let route = resolve_active_model(&db, "alpha", "m-one").unwrap();

    assert_eq!(route.wire_mode, WireMode::Messages);
    assert_eq!(
        wire_mode_for_protocol("messages").unwrap(),
        WireMode::Messages
    );
}

#[test]
fn unknown_protocol_name_is_refused() {
    assert!(wire_mode_for_protocol("gemini").is_err());
    assert_eq!(
        wire_mode_for_protocol("responses").unwrap(),
        WireMode::Responses
    );
}

#[test]
fn registry_columns_own_identity_and_capacities_while_optional_metadata_is_preserved() {
    let db = seeded("responses", true, &[("m-one", true, None)]);
    let mut stored = model("alpha", "m-one", None);
    stored.capabilities = serde_json::json!({
        "model_id":"stale-id", "context_window":3, "max_output_tokens":1,
        "supports_tools":false,
        "effort":{"supported_levels":["low"], "default_level":"low"}
    })
    .to_string();
    db.save_harness_models("alpha", &[stored]).unwrap();
    let route = resolve_active_model(&db, "alpha", "m-one").unwrap();
    assert_eq!(route.capability.model_id, "m-one");
    assert_eq!(route.capability.context_window, 1_000_000);
    assert_eq!(route.capability.max_output_tokens, 131_072);
    assert!(!route.capability.supports_tools);
    assert_eq!(
        route.capability.effort.unwrap().default_level.as_deref(),
        Some("low")
    );
}

#[test]
fn malformed_capabilities_and_nonpositive_limits_fail_without_echoing_stored_values() {
    let db = seeded("responses", true, &[("m-one", true, None)]);
    for bad in [
        "[\"private-fixture\"]",
        "{",
        r#"{"supports_tools":"private-fixture"}"#,
    ] {
        let mut stored = model("alpha", "m-one", None);
        stored.capabilities = bad.into();
        db.save_harness_models("alpha", &[stored]).unwrap();
        let error = resolve_active_model(&db, "alpha", "m-one")
            .unwrap_err()
            .to_string();
        assert!(error.contains("capabilit"));
        assert!(!error.contains("private-fixture"));
    }
    for (context, output) in [(0, 100), (100, 0), (-1, 100), (100, -1)] {
        let mut stored = model("alpha", "m-one", None);
        stored.context_window = context;
        stored.output_limit = output;
        db.save_harness_models("alpha", &[stored]).unwrap();
        assert!(resolve_active_model(&db, "alpha", "m-one").is_err());
    }
}

#[tokio::test]
async fn registry_thinking_contract_controls_dispatch_on_every_protocol() {
    use deepagent_core::{error::Result, message::Message};
    use deepagent_models::{
        transport::{EventSink, HttpTransport, TransportRequest},
        ChatCompletionRequest, ModelClient, ModelConfig, ReasoningEffort, ResponseDefaults,
        ResponseRequest,
    };
    use serde_json::{json, Value};
    use std::sync::{atomic::AtomicBool, Arc};

    struct ObservedTransport(http_fixture::Fixture);
    #[async_trait::async_trait]
    impl HttpTransport for ObservedTransport {
        fn sdk_runtime(&self) -> Result<deepagent_models::sdk::SdkRuntime> {
            deepagent_models::sdk::SdkRuntime::new(
                reqwest_sdk::Client::builder().no_proxy(),
                Default::default(),
            )
        }
        async fn stream(&self, _: TransportRequest, _: &mut dyn EventSink) -> Result<()> {
            panic!("registry admission must execute through SDK HTTP")
        }
    }

    for protocol in ["responses", "chat_completions", "messages"] {
        for (mut capabilities, allowed) in [
            (
                json!({}),
                if protocol == "messages" {
                    vec![]
                } else {
                    vec!["low", "medium", "high", "max"]
                },
            ),
            (
                json!({"effort":{"supported_levels":["low"],"default_level":"low"}}),
                vec!["low"],
            ),
            (
                json!({"thinking_levels":["off","medium"],"thinking_disable":true,
                "effort":{"supported_levels":["high"]}}),
                vec!["none", "medium"],
            ),
            (
                json!({"thinking_levels":["off","medium"],"thinking_disable":false}),
                vec!["medium"],
            ),
            (json!({"thinking_levels":[]}), vec![]),
        ] {
            // This cross-protocol fixture verifies the explicit effort-value
            // channel. Generic Messages endpoints otherwise use token budgets.
            if protocol == "messages" {
                capabilities["thinking_format"] = json!("adaptive");
            }
            let db = seeded(protocol, true, &[("m-one", true, None)]);
            let mut stored = model("alpha", "m-one", None);
            stored.capabilities = capabilities.to_string();
            db.save_harness_models("alpha", &[stored]).unwrap();
            let route = resolve_active_model(&db, "alpha", "m-one").unwrap();
            assert_eq!(route.capability.supports_thinking, !allowed.is_empty());
            for label in ["none", "low", "medium", "high", "max"] {
                for entry in 0..if protocol == "chat_completions" { 4 } else { 2 } {
                    let events = wire_fixture::start(route.wire_mode)
                        .into_iter()
                        .chain([wire_fixture::delta(route.wire_mode, "complete", 0)])
                        .chain(wire_fixture::finish(route.wire_mode, "complete", 1));
                    let server = http_fixture::Fixture::start(http_fixture::Reply::sse(
                        wire_fixture::encode(events),
                    ))
                    .await;
                    let transport = Arc::new(ObservedTransport(server));
                    let client = ModelClient::new(
                        transport.clone(),
                        ModelConfig {
                            base_url: transport.0.url.clone(),
                            api_key: "synthetic".into(),
                            defaults: ResponseDefaults {
                                max_output_tokens: Some(1024),
                                ..Default::default()
                            },
                            wire_mode: route.wire_mode,
                            capabilities: vec![route.capability.clone()],
                            prefer_model_reasoning_default: false,
                        },
                    );
                    let effort = ReasoningEffort::parse(label).unwrap();
                    let request = ResponseRequest::new("m-one", vec![Message::user("fixture")])
                        .with_reasoning_effort(effort);
                    let chat = ChatCompletionRequest::new("m-one", vec![Message::user("fixture")])
                        .with_reasoning_effort(effort);
                    let cancel = Arc::new(AtomicBool::new(false));
                    let result = match entry {
                        0 => client.stream_response(request).await,
                        1 => client.stream_response_cancelled(request, cancel).await,
                        2 => client.stream_chat_completion(chat).await,
                        _ => client.stream_chat_completion_cancelled(chat, cancel).await,
                    };
                    let requests = transport.0.requests();
                    if !allowed.contains(&label) {
                        assert!(
                            result
                                .unwrap_err()
                                .to_string()
                                .contains("does not support reasoning effort"),
                            "{protocol} {label} entry {entry}"
                        );
                        assert!(
                            requests.is_empty(),
                            "a rejected tier must send zero requests"
                        );
                        continue;
                    }
                    assert_eq!(result.unwrap().output_text_projection(), "complete");
                    assert_eq!(requests.len(), 1);
                    assert!(requests[0]
                        .line
                        .contains(wire_fixture::endpoint(route.wire_mode)));
                    let body: Value = serde_json::from_slice(&requests[0].body).unwrap();
                    match route.wire_mode {
                        WireMode::Responses => assert_eq!(body["reasoning"]["effort"], label),
                        WireMode::Messages if label == "none" => {
                            assert_eq!(body["thinking"]["type"], "disabled");
                            assert!(body.get("reasoning_effort").is_none());
                            assert!(body.get("output_config").is_none());
                        }
                        WireMode::ChatCompletions => assert_eq!(body["reasoning_effort"], label),
                        WireMode::Messages => assert_eq!(body["output_config"]["effort"], label),
                    }
                }
            }
        }
    }
}
