//! P0 characterization and P1 regression cases. `observed_` marks remaining coupling.
use deepagent_core::message::{Message, MessageAttachment};
use deepagent_models::{
    MockTransport, ModelClient, ModelConfig, ResponseDefaults, ResponseRequest, ToolSchema,
    WireMode,
};
use serde_json::{json, Value};
use std::sync::Arc;

#[allow(dead_code)]
#[path = "../../../tests/sdk-protocol-p0/tests/support/http_fixture.rs"]
mod fixture;
#[path = "support/sse_protocol_fixture.rs"]
mod wire;

const UNKNOWN: &str = "fixture-neutral";

fn config(mode: WireMode, url: &str) -> ModelConfig {
    ModelConfig {
        base_url: url.into(),
        api_key: "synthetic".into(),
        defaults: ResponseDefaults::default(),
        wire_mode: mode,
        capabilities: vec![],
        metering_preset: None,
        prefer_model_reasoning_default: true,
    }
}

fn client(config: ModelConfig) -> ModelClient {
    ModelClient::new(Arc::new(MockTransport::default()), config)
}

async fn local(mode: WireMode, declared: bool) -> (fixture::Fixture, ModelClient) {
    let events = wire::start(mode)
        .into_iter()
        .chain([wire::delta(mode, "ok", 0)])
        .chain(wire::finish(mode, "ok", 1));
    let server = fixture::Fixture::start(fixture::Reply::sse(wire::encode(events))).await;
    let mut cfg = config(mode, &server.url);
    if declared {
        let mut cap = cfg.capability(UNKNOWN);
        cap.context_window = 8192;
        cap.max_output_tokens = 4096;
        cfg.capabilities.push(cap);
    }
    let sdk = deepagent_models::sdk::SdkRuntime::new(
        reqwest_sdk::Client::builder().no_proxy(),
        Default::default(),
    )
    .unwrap();
    (server, client(cfg).with_sdk_runtime(sdk))
}

fn request() -> ResponseRequest {
    ResponseRequest::new(UNKNOWN, vec![Message::user("synthetic")])
}

fn output_key(mode: WireMode) -> &'static str {
    match mode {
        WireMode::Responses => "max_output_tokens",
        WireMode::ChatCompletions => "max_completion_tokens",
        WireMode::Messages => "max_tokens",
    }
}

#[tokio::test]
async fn declared_limit_and_plain_tools_survive_each_sdk() {
    for mode in wire::MODES {
        let (server, client) = local(mode, true).await;
        let schema = json!({"type":"object","properties":{"q":{"type":"string"}},"required":["q"]});
        let req = request()
            .with_max_output_tokens(65536)
            .with_top_p(0.75)
            .with_tools(vec![ToolSchema::function(
                "lookup",
                "fixture",
                schema.clone(),
            )]);
        let size = client.response_prompt_byte_estimate(&req).unwrap();
        let reply = client.stream_response(req).await.unwrap();
        assert_eq!(reply.output_text_projection(), "ok");
        assert_eq!(reply.usage.unwrap().total_tokens, 11);
        let sent = server.requests();
        assert_eq!(sent.len(), 1);
        assert!(sent[0]
            .line
            .starts_with(&format!("POST {} ", wire::endpoint(mode))));
        assert_eq!(sent[0].body.len(), size);
        let body: Value = serde_json::from_slice(&sent[0].body).unwrap();
        assert_eq!(body[output_key(mode)], 4096, "{mode:?}");
        assert_eq!(body["top_p"], 0.75);
        for key in ["thinking", "reasoning", "reasoning_effort", "tool_protocol"] {
            assert!(body.get(key).is_none(), "{mode:?} leaked {key}");
        }
        let tool = &body["tools"][0];
        let params = match mode {
            WireMode::Responses => &tool["parameters"],
            WireMode::ChatCompletions => &tool["function"]["parameters"],
            WireMode::Messages => &tool["input_schema"],
        };
        assert_eq!(params, &schema, "{mode:?}");
    }
}

#[tokio::test]
async fn uncatalogued_output_limit_matches_preparation_on_every_wire() {
    for mode in wire::MODES {
        let (server, client) = local(mode, false).await;
        let cap = client.capability(UNKNOWN);
        assert_eq!(
            (cap.context_window, cap.max_output_tokens),
            (1_000_000, 32_000)
        );
        assert!(cap.supports_tools && cap.supports_json_output && !cap.supports_thinking);
        let req = request().with_max_output_tokens(65536);
        assert_eq!(
            client
                .prepare_response_request(req.clone())
                .max_output_tokens,
            Some(32000)
        );
        client.stream_response(req).await.unwrap();
        let sent = server.requests();
        assert_eq!(sent.len(), 1);
        let body: Value = serde_json::from_slice(&sent[0].body).unwrap();
        assert_eq!(body[output_key(mode)], 32000, "{mode:?}");
    }
}

#[tokio::test]
async fn user_identity_is_projected_by_destination_without_deepseek_restrictions() {
    for mode in wire::MODES {
        let (server, client) = local(mode, false).await;
        let mut req = request().with_max_output_tokens(1024);
        req.user = Some("fixture.user".into());
        assert!(
            client.response_prompt_byte_estimate(&req).is_ok(),
            "{mode:?}"
        );
        client.stream_response(req).await.unwrap();
        let sent = server.requests();
        assert_eq!(sent.len(), 1);
        let body: Value = serde_json::from_slice(&sent[0].body).unwrap();
        let identity = match mode {
            WireMode::Messages => &body["metadata"]["user_id"],
            _ => &body["user"],
        };
        assert_eq!(identity, "fixture.user", "{mode:?}");
    }
}

#[tokio::test]
async fn messages_schema_without_responses_name_reaches_sdk() {
    let req = request().with_max_output_tokens(1024).with_text(json!({
        "format":{"type":"json_schema","schema":{"type":"object","properties":{}}}
    }));
    for mode in [WireMode::Responses, WireMode::ChatCompletions] {
        let (server, client) = local(mode, false).await;
        assert!(client.response_prompt_byte_estimate(&req).is_err());
        assert!(client.stream_response(req.clone()).await.is_err());
        assert!(server.requests().is_empty());
    }
    let (server, client) = local(WireMode::Messages, false).await;
    assert!(client.response_prompt_byte_estimate(&req).is_ok());
    client.stream_response(req).await.unwrap();
    let sent = server.requests();
    assert_eq!(sent.len(), 1);
    let body: Value = serde_json::from_slice(&sent[0].body).unwrap();
    assert_eq!(body["output_config"]["format"]["schema"]["type"], "object");
    assert!(body.get("text").is_none());
}

#[test]
fn deepseek_responses_checks_are_scoped_by_endpoint_and_wire() {
    for url in ["https://api.deepseek.com", "https://api.deepseek.com/v1/"] {
        for mode in wire::MODES {
            let mut cfg = config(mode, url);
            cfg.defaults.user = Some("fixture.user".into());
            let req = request().with_max_output_tokens(128);
            let estimate = client(cfg).response_prompt_byte_estimate(&req);
            assert_eq!(estimate.is_err(), mode == WireMode::Responses, "{mode:?}");
        }
    }
    for url in [
        "https://api.deepseek.com.example/v1",
        "https://gateway.invalid/v1",
    ] {
        let mut req = ResponseRequest::new("deepseek-flash", vec![Message::user("fixture")]);
        req.user = Some("fixture.user".into());
        req.validate().unwrap();
        let c = client(config(WireMode::Responses, url));
        assert!(c.response_prompt_byte_estimate(&req).is_ok());
    }
}

#[tokio::test]
async fn unsupported_parameters_and_missing_named_tools_never_reach_http() {
    for mode in wire::MODES {
        let (server, client) = local(mode, false).await;
        let req = request().with_max_output_tokens(128);
        for invalid in [
            req.clone().with_top_p(f32::NAN),
            req.clone().with_top_logprobs(21),
            req.clone()
                .with_tool_choice(json!({"type":"function","name":"absent"})),
            req.clone().with_max_output_tokens(0),
            req.clone()
                .with_text(json!({"format":{"type":"json_schema","name":"x","schema":[]}})),
        ] {
            assert!(
                client.response_prompt_byte_estimate(&invalid).is_err(),
                "{mode:?}"
            );
            assert!(client
                .stream_response_cancelled(
                    invalid,
                    Arc::new(std::sync::atomic::AtomicBool::new(false))
                )
                .await
                .is_err());
        }
        assert!(server.requests().is_empty());
    }
}

#[tokio::test]
async fn sampling_bounds_follow_the_destination_protocol() {
    for mode in wire::MODES {
        let (server, client) = local(mode, false).await;
        let req = request().with_max_output_tokens(128);
        for candidate in [
            req.clone().with_temperature(1.5),
            req.clone().with_top_logprobs(20),
        ] {
            let estimate = client.response_prompt_byte_estimate(&candidate);
            let result = client.stream_response(candidate).await;
            if mode == WireMode::Messages {
                assert!(estimate.is_err() && result.is_err());
                assert!(server.requests().is_empty());
            } else {
                result.unwrap();
                let sent = server.requests();
                assert_eq!(estimate.unwrap(), sent.last().unwrap().body.len());
            }
        }
    }
}

#[tokio::test]
async fn verbosity_only_reaches_compatible_responses_routes() {
    for mode in wire::MODES {
        let (server, gateway) = local(mode, false).await;
        let req = request()
            .with_max_output_tokens(256)
            .with_text(json!({"format":{"type":"text"},"verbosity":"low"}));
        let estimate = gateway.response_prompt_byte_estimate(&req);
        let result = gateway.stream_response(req.clone()).await;
        let sent = server.requests();
        if mode == WireMode::Responses {
            result.unwrap();
            assert_eq!(sent.len(), 1);
            assert_eq!(estimate.unwrap(), sent[0].body.len());
            let body: Value = serde_json::from_slice(&sent[0].body).unwrap();
            assert_eq!(body["text"]["verbosity"], "low");
            let official = client(ModelConfig::deepseek("fixture"));
            assert!(official.response_prompt_byte_estimate(&req).is_err());
        } else {
            assert!(estimate.is_err() && result.is_err());
            assert!(sent.is_empty());
        }
    }
}

#[tokio::test]
async fn responses_can_use_verbosity_without_overriding_the_default_format() {
    let (server, client) = local(WireMode::Responses, false).await;
    let req = request().with_text(json!({"verbosity":"low"}));
    let estimate = client.response_prompt_byte_estimate(&req).unwrap();
    client.stream_response(req).await.unwrap();
    let sent = server.requests();
    assert_eq!(sent.len(), 1);
    assert_eq!(estimate, sent[0].body.len());
    let body: Value = serde_json::from_slice(&sent[0].body).unwrap();
    assert_eq!(body["text"]["verbosity"], "low");
    assert_eq!(body["text"]["format"]["type"], "text");
}

#[test]
fn image_count_is_scoped_to_the_configured_provider_and_wire() {
    for mode in wire::MODES {
        let gateway = client(config(mode, "https://gateway.invalid"));
        let official = client(ModelConfig::deepseek("fixture").with_wire_mode(mode));
        assert_eq!(gateway.image_token_reserve(UNKNOWN), 1024);
        for n in [600, 601] {
            let images = (0..n)
                .map(|i| MessageAttachment {
                    id: format!("fixture-{i}"),
                    kind: "image".into(),
                    media_type: Some("image/png".into()),
                    path: None,
                    sha256: None,
                })
                .collect();
            let req = ResponseRequest::new(
                UNKNOWN,
                vec![Message::user("fixture").with_attachments(images)],
            );
            gateway.validate_response_image_contract(&req).unwrap();
            let result = official.validate_response_image_contract(&req);
            if n == 600 || mode == WireMode::Messages {
                result.unwrap();
            } else {
                let error = result.unwrap_err().to_string();
                assert!(
                    error.contains("image_input_count_exceeded"),
                    "{mode:?}: {error}"
                );
            }
        }
    }
}

#[test]
fn p3_unqualified_alias_never_selects_a_template_by_hostname() {
    let req = ResponseRequest::new("deepseek-flash", vec![Message::user("fixture")]);
    let official = client(ModelConfig::deepseek("synthetic"));
    let gateway = client(config(WireMode::Responses, "https://gateway.invalid/v1"));
    let count = official.count_response_prompt(&req).unwrap().unwrap();
    assert!(count > 0);
    for url in ["https://gateway.invalid/v1", "https://api.deepseek.com"] {
        let mut cfg = config(WireMode::Responses, url);
        let neutral = client(cfg.clone());
        assert_eq!(neutral.count_response_prompt(&req).unwrap(), None);
        cfg.metering_preset = Some(deepagent_models::tokenizer::MeteringPreset {
            base_url: url.into(),
            vendor: "deepseek".into(),
        });
        assert_eq!(
            client(cfg).count_response_prompt(&req).unwrap(),
            Some(count)
        );
    }
    assert_eq!(gateway.count_response_prompt(&request()).unwrap(), None);
    assert_eq!(gateway.capability("deepseek-flash").input_modalities, None);
    assert_eq!(gateway.capability(UNKNOWN).input_modalities, None);
    assert_ne!(
        official.cache_scope_fingerprint(&req).unwrap(),
        gateway.cache_scope_fingerprint(&req).unwrap()
    );
}

#[test]
fn p3_catalog_metering_uses_the_declared_template_and_image_reserve() {
    for mode in wire::MODES {
        let mut cfg = config(mode, "https://fixture.invalid/v1");
        let info = serde_json::from_value(json!({
            "id":"opaque",
            "deepagent_metering":{"template":"deepseek_v41","image_tokens":1536}
        }))
        .unwrap();
        cfg.capabilities
            .push(deepagent_models::ModelCapabilityResolver::new().resolve_model(&info));
        let client = client(cfg);
        assert_eq!(client.image_token_reserve("opaque"), 1536);
        assert_eq!(client.image_token_reserve(UNKNOWN), 1024);
        let req = ResponseRequest::new("opaque", vec![Message::user("fixture")]);
        let result = client.count_response_prompt(&req).unwrap();
        if mode == WireMode::Messages {
            assert_eq!(result, None);
        } else {
            assert!(result.is_some_and(|count| count > 0));
        }
    }
}

#[test]
fn p3_unknown_template_cannot_activate_a_preset_and_zero_is_not_a_price() {
    let model = |tokens: u32| {
        serde_json::from_value::<deepagent_models::ModelInfo>(json!({
            "id":"deepseek-flash","owned_by":"deepseek",
            "deepagent_metering":{"template":"future_unknown","image_tokens":tokens}
        }))
    };
    assert!(model(0).is_err());
    let mut cfg = ModelConfig::deepseek("fixture");
    let cap = deepagent_models::ModelCapabilityResolver::new().resolve_model(&model(256).unwrap());
    cfg.capabilities.push(cap);
    let request = ResponseRequest::new("deepseek-flash", vec![Message::user("fixture")]);
    let configured = client(cfg);
    assert_eq!(configured.count_response_prompt(&request).unwrap(), None);
    assert_eq!(configured.image_token_reserve("deepseek-flash"), 256);
    let mut switched = ModelConfig::deepseek("fixture");
    switched.base_url = "https://other.invalid".into();
    assert_eq!(
        client(switched).count_response_prompt(&request).unwrap(),
        None
    );
}

#[tokio::test]
async fn p4_sampling_matches_the_sdk_body_and_preserves_overrides_for_all_protocols() {
    use deepagent_models::sampling::ParameterSource;
    for mode in wire::MODES {
        let (server, _) = local(mode, false).await;
        let mut cfg = config(mode, &server.url);
        cfg.defaults.temperature = Some(0.25);
        cfg.defaults.top_p = Some(0.9);
        cfg.defaults.max_output_tokens = Some(128);
        let sdk = deepagent_models::sdk::SdkRuntime::new(
            reqwest_sdk::Client::builder().no_proxy(),
            Default::default(),
        )
        .unwrap();
        let client = client(cfg).with_sdk_runtime(sdk);
        let req = request().with_top_p(0.5);
        let evidence = client.response_sampling(&req).unwrap();
        assert_eq!(
            evidence.temperature_source,
            Some(ParameterSource::ClientDefault)
        );
        assert_eq!(evidence.top_p_source, Some(ParameterSource::Request));
        assert_eq!(evidence.protocol, Some(mode));
        let previous = client.cache_prefix_diagnostics(&req, None).unwrap();
        let same = client
            .cache_prefix_diagnostics(&req.clone().with_temperature(0.25), Some(&previous))
            .unwrap();
        assert_eq!(same.local_change_reason, "identical_request");
        let different = client
            .cache_prefix_diagnostics(&req.clone().with_temperature(0.75), Some(&previous))
            .unwrap();
        assert_eq!(
            different.local_change_reason,
            "request_configuration_changed"
        );
        client.stream_response(req).await.unwrap();
        let sent = server.requests();
        assert_eq!(sent.len(), 1);
        let body: Value = serde_json::from_slice(&sent[0].body).unwrap();
        assert_eq!(body["temperature"], json!(evidence.temperature));
        assert_eq!(body["top_p"], json!(evidence.wire_top_p));
        assert!(body.get("sampling").is_none());
        assert!(client
            .response_sampling(&request().with_top_p(1.1))
            .is_none());
    }
}

#[tokio::test]
async fn p35_input_count_requires_an_explicit_route_and_projects_only_countable_fields() {
    for mode in wire::MODES {
        for declared in [false, true] {
            let server = fixture::Fixture::start(fixture::Reply::json(
                200,
                json!({
                    "object":"response.input_tokens","input_tokens":123
                }),
            ))
            .await;
            let mut cfg = config(mode, &server.url);
            let mut cap = cfg.capability(UNKNOWN);
            cap.metering.remote_input_count = declared;
            cfg.capabilities.push(cap);
            let sdk = deepagent_models::sdk::SdkRuntime::new(
                reqwest_sdk::Client::builder().no_proxy(),
                Default::default(),
            )
            .unwrap();
            let client = client(cfg).with_sdk_runtime(sdk);
            let mut req = request()
                .with_max_output_tokens(512)
                .with_temperature(0.3)
                .with_tools(vec![ToolSchema::function(
                    "lookup",
                    "synthetic",
                    json!({"type":"object"}),
                )]);
            req.instructions = Some("test system".into());
            let result = client.remote_input_tokens(&req, None).await.unwrap();
            if !declared || mode == WireMode::ChatCompletions {
                assert!(result.is_none());
                assert!(server.requests().is_empty());
                continue;
            }
            assert_eq!(result, Some(123));
            let mut media = req.clone();
            media
                .image_file_ids
                .insert("file".into(), "private-canary".into());
            assert!(client
                .remote_input_tokens(&media, None)
                .await
                .unwrap()
                .is_none());
            let flag = Arc::new(std::sync::atomic::AtomicBool::new(true));
            assert!(client.remote_input_tokens(&req, Some(flag)).await.is_err());
            let sent = server.requests();
            assert_eq!(sent.len(), 1);
            let (endpoint, input) = if mode == WireMode::Messages {
                ("/v1/messages/count_tokens", "messages")
            } else {
                ("/responses/input_tokens", "input")
            };
            assert!(sent[0].line.starts_with(&format!("POST {endpoint} ")));
            let body: Value = serde_json::from_slice(&sent[0].body).unwrap();
            assert_eq!(body["model"], UNKNOWN);
            assert!(body[input].to_string().contains("synthetic"));
            assert!(body.to_string().contains("test system"));
            assert_eq!(body["tools"][0]["name"], "lookup");
            for key in [
                "max_tokens",
                "max_output_tokens",
                "temperature",
                "stream",
                "deepagent_metering",
            ] {
                assert!(body.get(key).is_none());
            }
        }
    }
}

#[tokio::test]
async fn p35_stalled_input_counter_has_a_separate_short_deadline() {
    use std::time::Duration;
    let mut reply = fixture::Reply::json(
        200,
        json!({"object":"response.input_tokens","input_tokens":123}),
    );
    reply.header_delay = Duration::from_secs(6);
    let server = fixture::Fixture::start(reply).await;
    let mut cfg = config(WireMode::Responses, &server.url);
    let mut cap = cfg.capability(UNKNOWN);
    cap.metering.remote_input_count = true;
    cfg.capabilities.push(cap);
    let sdk = deepagent_models::sdk::SdkRuntime::new(
        reqwest_sdk::Client::builder().no_proxy(),
        Default::default(),
    )
    .unwrap();
    let client = client(cfg).with_sdk_runtime(sdk);
    let error = tokio::time::timeout(
        Duration::from_secs(4),
        client.remote_input_tokens(&request(), None),
    )
    .await
    .expect("preflight must not wait for the inference deadline")
    .unwrap_err();
    assert!(error.to_string().contains("input count timed out"));
    assert_eq!(server.requests().len(), 1);
}

#[tokio::test]
async fn p5_tool_denial_removes_skill_mcp_and_discovery_on_every_wire() {
    for mode in wire::MODES {
        let events = wire::start(mode)
            .into_iter()
            .chain([wire::delta(mode, "ok", 0)])
            .chain(wire::finish(mode, "ok", 1));
        let server = fixture::Fixture::start(fixture::Reply::sse(wire::encode(events))).await;
        let mut cfg = config(mode, &server.url);
        let mut cap = cfg.capability(UNKNOWN);
        cap.supports_tools = false;
        cap.tool_protocol = Some(deepagent_models::ToolProtocol {
            native_search: true,
            namespaces: true,
            messages_tool_reference: true,
            ..Default::default()
        });
        cfg.capabilities.push(cap);
        let sdk = deepagent_models::sdk::SdkRuntime::new(
            reqwest_sdk::Client::builder().no_proxy(),
            Default::default(),
        )
        .unwrap();
        let client = client(cfg).with_sdk_runtime(sdk);
        let tools = ["skill", "mcp__local__lookup", "tool_search"]
            .into_iter()
            .map(|name| ToolSchema::function(name, "synthetic-tool", json!({"type":"object"})))
            .collect();
        let req = request().with_max_output_tokens(512).with_tools(tools);
        let (source, schemas) = client.project_request_tools(&req).unwrap();
        assert!(source.is_empty() && schemas.tools.is_empty());
        let forced = req.clone().with_tool_choice(json!("required"));
        for error in [
            client.response_prompt_byte_estimate(&forced).unwrap_err(),
            client.stream_response(forced).await.unwrap_err(),
        ] {
            assert!(
                error.to_string().contains("tools disabled"),
                "{mode:?}: {error}"
            );
        }
        assert!(server.requests().is_empty());
        let req = req.with_tool_choice(json!("auto"));
        let bytes = client.response_prompt_byte_estimate(&req).unwrap();
        let reply = client.stream_response(req).await.unwrap();
        assert_eq!(reply.output_text_projection(), "ok");
        let sent = server.requests();
        assert_eq!(sent.len(), 1);
        assert_eq!(bytes, sent[0].body.len());
        let body: Value = serde_json::from_slice(&sent[0].body).unwrap();
        for key in [
            "tools",
            "tool_choice",
            "parallel_tool_calls",
            "supports_tools",
            "tool_protocol",
        ] {
            assert!(body.get(key).is_none(), "{mode:?} leaked {key}");
        }
        assert!(!body.to_string().contains("synthetic-tool"));
    }
}

#[tokio::test]
async fn p5_enabled_catalog_preserves_skill_and_mcp_names_and_budget() {
    for mode in wire::MODES {
        let (server, client) = local(mode, true).await;
        let tools = ["skill", "mcp__local__lookup", "tool_search"]
            .into_iter()
            .map(|name| ToolSchema::function(name, "synthetic-tool", json!({"type":"object"})))
            .collect();
        let req = request().with_max_output_tokens(512).with_tools(tools);
        let (_, schemas) = client.project_request_tools(&req).unwrap();
        let bytes = client.response_prompt_byte_estimate(&req).unwrap();
        client.stream_response(req).await.unwrap();
        let sent = server.requests();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].body.len(), bytes);
        let body: Value = serde_json::from_slice(&sent[0].body).unwrap();
        assert_eq!(body["tools"], json!(schemas.tools), "{mode:?}");
        let names = schemas
            .tools
            .iter()
            .map(|t| schemas.tool_name(t).unwrap())
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(
            names,
            ["skill", "mcp__local__lookup", "tool_search"]
                .into_iter()
                .collect()
        );
    }
}

#[test]
fn p5_user_file_references_and_tool_images_are_independent() {
    for mode in wire::MODES {
        let client = client(config(mode, "https://fixture.invalid"));
        let attachment = MessageAttachment {
            id: "image".into(),
            kind: "image".into(),
            media_type: Some("image/png".into()),
            path: None,
            sha256: None,
        };
        let mut request = ResponseRequest::new(
            UNKNOWN,
            vec![Message::user("test").with_attachments(vec![attachment])],
        );
        client.validate_response_image_contract(&request).unwrap();
        request
            .image_file_ids
            .insert("image".into(), "opaque-id".into());
        assert_eq!(
            client.validate_response_image_contract(&request).is_ok(),
            mode != WireMode::Messages
        );
        request
            .image_file_ids
            .insert("image".into(), "bad/id".into());
        assert!(client.validate_response_image_contract(&request).is_err());
        assert!(client.response_prompt_byte_estimate(&request).is_err());
        assert_eq!(
            mode.accepts_tool_images(),
            mode != WireMode::ChatCompletions
        );
    }
}
