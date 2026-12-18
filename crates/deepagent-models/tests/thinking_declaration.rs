//! Per-model reasoning declarations must drive admission and the actual wire.
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use deepagent_core::{error::Result, message::Message};
use deepagent_models::{
    ModelCapabilityResolver, ModelClient, ModelConfig, ReasoningEffort, ResponseDefaults,
    ResponseRequest, WireMode,
    thinking::ThinkingCapabilities,
    transport::{EventSink, HttpTransport, TransportRequest},
};
use serde_json::{Value, json};

#[allow(dead_code)]
#[path = "../../../tests/sdk-protocol-p0/tests/support/http_fixture.rs"]
mod fixture;
struct Capture(Arc<Mutex<Vec<Value>>>, Option<fixture::Fixture>);
impl Capture {
    async fn new(mode: WireMode) -> Self {
        Self(
            Default::default(),
            if mode == WireMode::Messages {
                Some(fixture::Fixture::start(fixture::Reply::sse(Vec::new())).await)
            } else {
                None
            },
        )
    }
    fn base_url(&self, fallback: &str) -> String {
        self.1
            .as_ref()
            .map(|f| f.url.clone())
            .unwrap_or_else(|| fallback.into())
    }
    fn requests(&self) -> Vec<Value> {
        if let Some(f) = &self.1 {
            f.requests()
                .iter()
                .map(|r| serde_json::from_slice(&r.body).unwrap())
                .collect()
        } else {
            self.0.lock().unwrap().clone()
        }
    }
}

#[async_trait]
impl HttpTransport for Capture {
    fn sdk_runtime(&self) -> deepagent_core::Result<deepagent_models::sdk::SdkRuntime> {
        if self.1.is_some() {
            return deepagent_models::sdk::SdkRuntime::new(
                reqwest_sdk::Client::builder().no_proxy(),
                Default::default(),
            );
        }
        let requests = self.0.clone();
        sdk_capture::runtime(vec![], move |request| {
            requests.lock().unwrap().push(sdk_capture::body(request))
        })
    }

    async fn get_json(&self, _: &str, _: &str) -> Result<String> {
        unreachable!("no discovery is required for a declared model")
    }

    async fn stream(&self, _: TransportRequest, _: &mut dyn EventSink) -> Result<()> {
        panic!("thinking declarations must be observed through the SDK HTTP boundary")
    }
}

async fn client(mode: WireMode, mut declaration: Value) -> (ModelClient, Arc<Capture>) {
    // These fixtures explicitly exercise the Messages effort channel. Native
    // budget projection has separate tests and cannot carry arbitrary strings.
    if mode == WireMode::Messages && declaration.get("thinking_format").is_none() {
        declaration["thinking_format"] = json!("adaptive");
    }
    let transport = Arc::new(Capture::new(mode).await);
    let mut capability = ModelCapabilityResolver::new().resolve_model_id("declared-model");
    capability.thinking = Some(
        ThinkingCapabilities::for_route(
            "https://example.test/v1",
            "declared-model",
            mode,
            &declaration,
        )
        .unwrap(),
    );
    let client = ModelClient::new(
        transport.clone(),
        ModelConfig {
            base_url: transport.base_url("https://example.test/v1"),
            api_key: "fixture".into(),
            defaults: ResponseDefaults {
                max_output_tokens: Some(1024),
                ..Default::default()
            },
            wire_mode: mode,
            capabilities: vec![capability],
            metering_preset: None,
            prefer_model_reasoning_default: false,
        },
    );
    (client, transport)
}

#[tokio::test]
async fn h029_messages_projects_runtime_system_items_and_the_selected_effort_together() {
    use deepagent_core::response_item::ResponseItem;

    let (client, transport) = client(
        WireMode::Messages,
        json!({"reasoning_efforts":{"high":"high"}}),
    )
    .await;
    let mut request = ResponseRequest::from_response_items(
        "declared-model",
        None,
        vec![
            ResponseItem::Message {
                role: "system".into(),
                content: "stable rules".into(),
            },
            ResponseItem::InputMessage {
                role: "system".into(),
                content: "environment".into(),
                attachments: vec![],
            },
            ResponseItem::Message {
                role: "user".into(),
                content: "greeting".into(),
            },
        ],
    )
    .with_reasoning_effort(ReasoningEffort::High);
    request.instructions = Some("instructions".into());
    let _ = client.stream_response(request).await;
    let requests = transport.requests();
    assert_eq!(
        requests.len(),
        1,
        "runtime system messages must reach the Messages transport"
    );
    assert_eq!(
        requests[0]["system"],
        json!([
            {"type":"text","text":"instructions"},
            {"type":"text","text":"stable rules"},
            {"type":"text","text":"environment"}
        ])
    );
    assert_eq!(
        requests[0]["messages"],
        json!([{"role":"user","content":[{"type":"text","text":"greeting"}]}])
    );
    assert_eq!(requests[0]["thinking"]["type"], "adaptive");
    assert_eq!(requests[0]["output_config"]["effort"], "high");
}

#[tokio::test]
async fn thinking_declaration_maps_wire_values_on_every_protocol_and_cancel_entry() {
    for mode in [
        WireMode::Responses,
        WireMode::ChatCompletions,
        WireMode::Messages,
    ] {
        for cancelled in [false, true] {
            let (client, transport) = client(
                mode,
                json!({
                    "reasoning_efforts": {"off":null,"low":"low","max":"high"}
                }),
            )
            .await;
            let request = ResponseRequest::new("declared-model", vec![Message::user("fixture")])
                .with_reasoning_effort(ReasoningEffort::Max);
            let _ = if cancelled {
                client
                    .stream_response_cancelled(request, Arc::new(false.into()))
                    .await
            } else {
                client.stream_response(request).await
            };
            let requests = transport.requests();
            assert_eq!(requests.len(), 1, "{mode:?} cancelled={cancelled}");
            let wire = match mode {
                WireMode::Responses => &requests[0]["reasoning"]["effort"],
                WireMode::ChatCompletions => &requests[0]["reasoning_effort"],
                WireMode::Messages => &requests[0]["output_config"]["effort"],
            };
            assert_eq!(wire, "high", "{mode:?} cancelled={cancelled}");
        }
    }
}

#[tokio::test]
async fn thinking_declaration_rejects_unoffered_levels_before_transport() {
    for mode in [
        WireMode::Responses,
        WireMode::ChatCompletions,
        WireMode::Messages,
    ] {
        for declaration in [
            json!({"reasoning_efforts":false}),
            json!({"reasoning_efforts":{"off":null,"max":"high"}}),
        ] {
            let (client, transport) = client(mode, declaration).await;
            let error = client
                .stream_response(
                    ResponseRequest::new("declared-model", vec![Message::user("fixture")])
                        .with_reasoning_effort(ReasoningEffort::High),
                )
                .await
                .unwrap_err();
            assert!(transport.requests().is_empty(), "{mode:?}: {error}");
            assert!(
                error
                    .to_string()
                    .contains("does not support reasoning effort")
            );
        }
    }
}

#[tokio::test]
async fn declared_default_uses_the_same_wire_mapping_as_an_explicit_choice() {
    for mode in [
        WireMode::Responses,
        WireMode::ChatCompletions,
        WireMode::Messages,
    ] {
        for (default, expected) in [("max", json!("high")), ("off", Value::Null)] {
            let (client, transport) = client(
                mode,
                json!({
                    "reasoning_efforts":{"off":null,"max":"high"}, "reasoning_default":default
                }),
            )
            .await;
            let _ = client
                .stream_response(ResponseRequest::new(
                    "declared-model",
                    vec![Message::user("fixture")],
                ))
                .await;
            let requests = transport.requests();
            assert_eq!(requests.len(), 1, "{mode:?} {default}");
            let wire = match mode {
                WireMode::Responses => &requests[0]["reasoning"]["effort"],
                WireMode::ChatCompletions => &requests[0]["reasoning_effort"],
                WireMode::Messages => &requests[0]["output_config"]["effort"],
            };
            assert_eq!(wire, &expected, "{mode:?} {default}");
            if default == "off" && mode == WireMode::Messages {
                assert_eq!(requests[0]["thinking"]["type"], "disabled");
            }
        }
    }
    for default in [json!("high"), json!("high"), Value::Null] {
        assert!(
            ThinkingCapabilities::from_registry_json(&json!({
                "reasoning_efforts":{"max":"high"},"reasoning_default":default
            }))
            .is_err()
        );
    }
}

#[tokio::test]
async fn thinking_declaration_distinguishes_off_omission_from_explicit_none() {
    for (off, expected) in [(Value::Null, Value::Null), (json!("none"), json!("none"))] {
        let (client, transport) = client(
            WireMode::Responses,
            json!({
                "reasoning_efforts":{"off":off,"high":"high"}
            }),
        )
        .await;
        let _ = client
            .stream_response(
                ResponseRequest::new("declared-model", vec![Message::user("fixture")])
                    .with_reasoning_effort(ReasoningEffort::None),
            )
            .await;
        assert_eq!(transport.requests()[0]["reasoning"]["effort"], expected);
    }
}

#[tokio::test]
async fn provider_defaults_ignore_global_fallback_and_match_the_wire_on_all_protocols() {
    for mode in [
        WireMode::Responses,
        WireMode::ChatCompletions,
        WireMode::Messages,
    ] {
        for declared_default in [false, true] {
            let transport = Arc::new(Capture::new(mode).await);
            let mut capability = ModelCapabilityResolver::new().resolve_model_id("declared-model");
            capability.thinking = Some(
                ThinkingCapabilities::from_registry_json(&if declared_default {
                    json!({"reasoning_efforts":{"low":"low"},"reasoning_default":"low",
                        "thinking_format":if mode == WireMode::Messages { "adaptive" } else { "effort_only" }})
                } else {
                    json!({"reasoning_efforts":false})
                })
                .unwrap(),
            );
            capability.effort = Some(deepagent_models::discovery::ModelEffortMetadata {
                supported_levels: vec!["low".into()],
                default_level: Some("low".into()),
            });
            let client = ModelClient::new(
                transport.clone(),
                ModelConfig {
                    base_url: transport.base_url("https://example.test/v1"),
                    api_key: "fixture".into(),
                    defaults: ResponseDefaults {
                        max_output_tokens: Some(1024),
                        reasoning_effort: Some(ReasoningEffort::High),
                        ..Default::default()
                    },
                    wire_mode: mode,
                    capabilities: vec![capability],
                    metering_preset: None,
                    prefer_model_reasoning_default: true,
                },
            );
            let expected = declared_default.then_some(ReasoningEffort::Low);
            assert_eq!(
                client
                    .effective_reasoning_effort("declared-model", None)
                    .unwrap(),
                expected
            );
            let _ = client
                .stream_response(ResponseRequest::new(
                    "declared-model",
                    vec![Message::user("fixture")],
                ))
                .await;
            let requests = transport.requests();
            assert_eq!(requests.len(), 1, "{mode:?} default={declared_default}");
            let wire = match mode {
                WireMode::Responses => &requests[0]["reasoning"]["effort"],
                WireMode::ChatCompletions => &requests[0]["reasoning_effort"],
                WireMode::Messages => &requests[0]["output_config"]["effort"],
            };
            assert_eq!(
                wire,
                &if declared_default {
                    json!("low")
                } else {
                    Value::Null
                },
                "{mode:?}"
            );
        }
    }
}

#[test]
fn thinking_declaration_rejects_empty_null_and_invalid_maps() {
    for efforts in [
        json!({}),
        Value::Null,
        json!(true),
        json!({"off":null}),
        json!({"low":null}),
        json!({"max":""}),
        json!({"unsupported-level":"high"}),
    ] {
        assert!(
            ThinkingCapabilities::from_registry_json(&json!({"reasoning_efforts":efforts}))
                .is_err(),
            "invalid declaration was accepted: {efforts}"
        );
    }
}

#[tokio::test]
async fn discovered_efforts_are_exact_and_do_not_gain_model_name_aliases() {
    use deepagent_models::thinking::ThinkingLevel;

    let base_url = "https://api.deepseek.com";
    let model = "deepseek-flash";
    let mode = WireMode::Responses;
    let transport = Arc::new(Capture::new(mode).await);
    let mut capability = ModelCapabilityResolver::new().resolve_model_id(model);
    let thinking = ThinkingCapabilities::for_route(
        base_url,
        model,
        mode,
        &json!({"effort":{"supported_levels":["low","high","max"],"default_level":"high"}}),
    )
    .unwrap();
    assert_eq!(
        thinking.distinct_levels(),
        [ThinkingLevel::Low, ThinkingLevel::High, ThinkingLevel::Max]
    );
    assert_eq!(thinking.default_effort, Some(ThinkingLevel::High));
    capability.thinking = Some(thinking);
    let client = ModelClient::new(
        transport.clone(),
        ModelConfig {
            base_url: transport.base_url(base_url),
            api_key: "fixture".into(),
            defaults: ResponseDefaults::default(),
            wire_mode: mode,
            capabilities: vec![capability],
            metering_preset: None,
            prefer_model_reasoning_default: true,
        },
    );
    let request = ResponseRequest::new(model, vec![Message::user("fixture")])
        .with_reasoning_effort(ReasoningEffort::Medium);
    assert!(client.stream_response(request).await.is_err());
    assert!(transport.requests().is_empty());
    let request = ResponseRequest::new(model, vec![Message::user("fixture")])
        .with_reasoning_effort(ReasoningEffort::High);
    let result = client.stream_response(request).await;
    let bodies = transport.requests();
    assert_eq!(bodies.len(), 1, "{result:?}");
    assert_eq!(bodies[0]["reasoning"]["effort"], "high");
    let request = ResponseRequest::new(model, vec![Message::user("fixture")])
        .with_reasoning_effort(ReasoningEffort::Low);
    let result = client.stream_response(request).await;
    let bodies = transport.requests();
    assert_eq!(bodies.len(), 2, "{result:?}");
    assert_eq!(bodies[1]["reasoning"]["effort"], "low");
}

#[tokio::test]
async fn h029_user_choices_reach_each_protocol_without_provider_default() {
    for (model, mode, format) in [
        ("deepseek-flash", WireMode::Responses, "effort_only"),
        ("deepseek-flash", WireMode::ChatCompletions, "enabled"),
        ("gpt-6.2-sol", WireMode::Responses, "effort_only"),
        ("grok-4.7", WireMode::Responses, "effort_only"),
        ("custom", WireMode::Messages, "adaptive"),
    ] {
        for requested in [
            None,
            Some(ReasoningEffort::Max),
            Some(ReasoningEffort::None),
        ] {
            let transport = Arc::new(Capture::new(mode).await);
            let mut capability = ModelCapabilityResolver::new().resolve_model_id(model);
            capability.thinking = Some(
                ThinkingCapabilities::for_route(
                    "https://gateway.test/v1",
                    model,
                    mode,
                    &json!({
                        "reasoning_efforts":{"off":null,"low":"low","max":"max"},
                        "thinking_format":format
                    }),
                )
                .unwrap(),
            );
            let client = ModelClient::new(
                transport.clone(),
                ModelConfig {
                    base_url: transport.base_url("https://gateway.test/v1"),
                    api_key: "fixture".into(),
                    defaults: ResponseDefaults {
                        max_output_tokens: Some(8192),
                        ..Default::default()
                    },
                    wire_mode: mode,
                    capabilities: vec![capability],
                    metering_preset: None,
                    prefer_model_reasoning_default: true,
                },
            );
            let mut request = ResponseRequest::new(model, vec![Message::user("fixture")]);
            request.reasoning_effort = requested;
            let result = client.stream_response(request).await;
            let bodies = transport.requests();
            assert_eq!(
                bodies.len(),
                1,
                "{model} {mode:?} {requested:?}: {result:?}"
            );
            let body = &bodies[0];
            let effort = match mode {
                WireMode::Responses => &body["reasoning"]["effort"],
                WireMode::ChatCompletions => &body["reasoning_effort"],
                WireMode::Messages => &body["output_config"]["effort"],
            };
            assert_eq!(
                effort,
                &if requested == Some(ReasoningEffort::Max) {
                    json!("max")
                } else {
                    Value::Null
                }
            );
            if requested == Some(ReasoningEffort::None) && format != "effort_only" {
                assert_eq!(body["thinking"]["type"], "disabled");
            } else if requested.is_some() && format != "effort_only" {
                assert_eq!(body["thinking"]["type"], format);
            } else {
                assert!(body.get("thinking").is_none());
            }
        }
    }
}

#[tokio::test]
async fn h029_direct_chat_uses_the_same_control_projection() {
    for (format, expected) in [
        ("effort_only", Value::Null),
        ("enabled", json!("enabled")),
        ("adaptive", json!("adaptive")),
    ] {
        let (client, transport) = client(
            WireMode::ChatCompletions,
            json!({
                "reasoning_efforts":{"off":"low","low":"low","high":"high"},
                "thinking_format":format
            }),
        )
        .await;
        let _ = client
            .stream_chat_completion(
                deepagent_models::ChatCompletionRequest::new(
                    "declared-model",
                    vec![Message::user("fixture")],
                )
                .with_reasoning_effort(ReasoningEffort::None),
            )
            .await;
        let requests = transport.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(requests[0]["reasoning_effort"], "low");
        assert_eq!(requests[0]["thinking"]["type"], expected);
    }
}

#[tokio::test]
async fn declared_claude_efforts_send_only_configured_values() {
    for mode in [
        WireMode::Responses,
        WireMode::ChatCompletions,
        WireMode::Messages,
    ] {
        for requested in [None, Some(ReasoningEffort::Low)] {
            let transport = Arc::new(Capture::new(mode).await);
            let model = "claude-opus-5-5";
            let mut capability = ModelCapabilityResolver::new().resolve_model_id(model);
            let mut declaration = json!({
                "reasoning_efforts":{"low":"low","medium":"medium","high":"high","max":"max"},
                "thinking_format":"effort_only"
            });
            if mode == WireMode::Messages {
                declaration["thinking_format"] = json!("adaptive");
            }
            capability.thinking = Some(
                ThinkingCapabilities::for_route(
                    "https://gateway.test/v1",
                    model,
                    mode,
                    &declaration,
                )
                .unwrap(),
            );
            let client = ModelClient::new(
                transport.clone(),
                ModelConfig {
                    base_url: transport.base_url("https://gateway.test/v1"),
                    api_key: "synthetic".into(),
                    defaults: ResponseDefaults {
                        max_output_tokens: Some(4096),
                        ..Default::default()
                    },
                    wire_mode: mode,
                    capabilities: vec![capability],
                    metering_preset: None,
                    prefer_model_reasoning_default: true,
                },
            );
            let mut request = ResponseRequest::new(model, vec![Message::user("synthetic")]);
            request.reasoning_effort = requested;
            let _ = client.stream_response(request).await;
            let requests = transport.requests();
            assert_eq!(requests.len(), 1, "{mode:?} {requested:?}");
            let body = &requests[0];
            let effort = match mode {
                WireMode::Responses => &body["reasoning"]["effort"],
                WireMode::ChatCompletions => &body["reasoning_effort"],
                WireMode::Messages => &body["output_config"]["effort"],
            };
            assert_eq!(
                effort,
                &if requested == Some(ReasoningEffort::Low) {
                    json!("low")
                } else {
                    Value::Null
                }
            );
            if mode == WireMode::Messages && requested == Some(ReasoningEffort::Low) {
                assert_eq!(body["thinking"]["type"], "adaptive");
            } else {
                assert!(body.get("thinking").is_none());
            }
        }
    }
}

#[tokio::test]
async fn h029_messages_budget_choices_match_the_actual_request_budgets() {
    for (effort, budget) in [
        (ReasoningEffort::Low, 1024),
        (ReasoningEffort::Medium, 1024),
        (ReasoningEffort::High, 1228),
        (ReasoningEffort::Max, 2047),
    ] {
        let (client, transport) = client(
            WireMode::Messages,
            json!({
                "thinking_format":"budget", "max_output_tokens":2048,
                "reasoning_efforts":{"off":"none","low":"low","medium":"medium","high":"high","max":"max"}
            }),
        ).await;
        let mut request = ResponseRequest::new("declared-model", vec![Message::user("fixture")])
            .with_reasoning_effort(effort);
        request.max_output_tokens = Some(2048);
        let _ = client.stream_response(request).await;
        let requests = transport.requests();
        assert_eq!(requests.len(), 1);
        assert_eq!(
            requests[0]["thinking"],
            json!({"type":"enabled","budget_tokens":budget})
        );
        assert!(requests[0].get("output_config").is_none());
    }
}

#[path = "support/sdk_capture.rs"]
mod sdk_capture;

#[tokio::test]
async fn responses_sdk_rejects_unsupported_wire_effort_before_http() {
    let (client, transport) = client(
        WireMode::Responses,
        json!({"reasoning_efforts":{"max":"ultra"}}),
    )
    .await;
    let result = client
        .stream_response(
            ResponseRequest::new("declared-model", vec![Message::user("synthetic")])
                .with_reasoning_effort(ReasoningEffort::Max),
        )
        .await;
    assert!(result.is_err());
    assert!(transport.requests().is_empty());
}

#[tokio::test]
async fn p4_messages_adaptive_needs_an_explicit_auto_policy() {
    for auto in [false, true] {
        for requested in [
            None,
            Some(ReasoningEffort::None),
            Some(ReasoningEffort::High),
        ] {
            let (client, capture) = client(
                WireMode::Messages,
                json!({
                    "thinking_format":"adaptive", "adaptive_on_omission":auto,
                    "reasoning_efforts":{"off":null,"high":"high"}
                }),
            )
            .await;
            let mut request =
                ResponseRequest::new("declared-model", vec![Message::user("fixture")]);
            request.reasoning_effort = requested;
            let _ = client.stream_response(request).await;
            let bodies = capture.requests();
            assert_eq!(bodies.len(), 1);
            let body = &bodies[0];
            match requested {
                Some(ReasoningEffort::None) => assert_eq!(body["thinking"]["type"], "disabled"),
                Some(_) => assert_eq!(body["thinking"]["type"], "adaptive"),
                None if auto => assert_eq!(body["thinking"]["type"], "adaptive"),
                None => assert!(body.get("thinking").is_none()),
            }
            assert_eq!(
                body["output_config"]["effort"],
                if requested == Some(ReasoningEffort::High) {
                    json!("high")
                } else {
                    Value::Null
                }
            );
        }
    }
}

#[tokio::test]
async fn p4_saved_effort_aliases_use_the_same_declared_wire_value_on_every_protocol() {
    for mode in [
        WireMode::Responses,
        WireMode::ChatCompletions,
        WireMode::Messages,
    ] {
        for (legacy, expected) in [
            (ReasoningEffort::Minimal, "low"),
            (ReasoningEffort::Xhigh, "high"),
        ] {
            let (client, capture) = client(
                mode,
                json!({
                    "reasoning_efforts":{"low":"low","max":"high"}
                }),
            )
            .await;
            let req = ResponseRequest::new("declared-model", vec![Message::user("fixture")])
                .with_reasoning_effort(legacy);
            assert!(
                client.response_prompt_byte_estimate(&req).is_ok(),
                "{mode:?} {legacy:?}"
            );
            let _ = client.stream_response(req).await;
            let sent = capture.requests();
            assert_eq!(sent.len(), 1);
            let body = &sent[0];
            let effort = match mode {
                WireMode::Responses => &body["reasoning"]["effort"],
                WireMode::ChatCompletions => &body["reasoning_effort"],
                WireMode::Messages => &body["output_config"]["effort"],
            };
            assert_eq!(effort, expected);
        }
    }
}
