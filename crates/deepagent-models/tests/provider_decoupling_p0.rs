//! Characterization at be5e6961. Tests named `observed_` document existing
//! coupling. Replace those expectations with route-specific ones during migration.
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
async fn observed_uncatalogued_output_limit_depends_on_dispatch_path() {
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
        let expected = if mode == WireMode::ChatCompletions {
            65536
        } else {
            32000
        };
        assert_eq!(body[output_key(mode)], expected, "{mode:?}");
    }
}

#[tokio::test]
async fn observed_user_validation_differs_between_estimate_and_dispatch() {
    for mode in wire::MODES {
        let (server, client) = local(mode, false).await;
        let mut req = request().with_max_output_tokens(1024);
        req.user = Some("fixture.user".into());
        assert!(
            client.response_prompt_byte_estimate(&req).is_ok(),
            "{mode:?}"
        );
        let result = client.stream_response(req).await;
        if mode == WireMode::ChatCompletions {
            result.unwrap();
            let sent = server.requests();
            assert_eq!(sent.len(), 1);
            let body: Value = serde_json::from_slice(&sent[0].body).unwrap();
            assert_eq!(body["user"], "fixture.user");
        } else {
            let error = result.unwrap_err().to_string();
            assert!(error.contains("Responses user"), "{mode:?}: {error}");
            assert!(!error.contains("fixture.user"));
            assert!(server.requests().is_empty());
        }
    }
}

#[tokio::test]
async fn observed_messages_reaches_responses_validation_before_its_own_codec() {
    let (server, client) = local(WireMode::Messages, false).await;
    let req = request().with_max_output_tokens(1024).with_text(json!({
        "format":{"type":"json_schema","schema":{"type":"object","properties":{}}}
    }));
    assert!(client.response_prompt_byte_estimate(&req).is_ok());
    let error = client.stream_response(req).await.unwrap_err().to_string();
    assert!(
        error.contains("Responses text.format json_schema"),
        "{error}"
    );
    assert!(server.requests().is_empty());
}

#[test]
fn observed_image_count_and_reserve_are_shared_by_all_routes() {
    for mode in wire::MODES {
        let client = client(config(mode, "https://gateway.invalid"));
        assert_eq!(client.image_token_reserve(UNKNOWN), 1024);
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
            let result = client.validate_response_image_contract(&req);
            if n == 600 {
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
fn observed_tokenizer_and_modalities_follow_the_alias_across_hosts() {
    let req = ResponseRequest::new("deepseek-flash", vec![Message::user("fixture")]);
    let official = client(ModelConfig::deepseek("synthetic"));
    let gateway = client(config(WireMode::Responses, "https://gateway.invalid/v1"));
    let count = official.count_response_prompt(&req).unwrap().unwrap();
    assert!(count > 0);
    assert_eq!(gateway.count_response_prompt(&req).unwrap(), Some(count));
    assert_eq!(gateway.count_response_prompt(&request()).unwrap(), None);
    assert_eq!(
        gateway.capability("deepseek-flash").input_modalities,
        Some(vec!["text".into(), "image".into()])
    );
    assert_eq!(gateway.capability(UNKNOWN).input_modalities, None);
    assert_ne!(
        official.cache_scope_fingerprint(&req).unwrap(),
        gateway.cache_scope_fingerprint(&req).unwrap()
    );
}
