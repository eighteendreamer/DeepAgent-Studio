//! The protocol factory owns both sides of a physical model call.
use std::sync::{atomic::AtomicBool, Arc};

use deepagent_core::message::Message;
use deepagent_models::{
    ChatCompletionRequest, DeltaObserver, ModelClient, ModelConfig, ModelStreamEvent, Usage,
    WireMode,
};
use serde_json::{json, Value};

#[path = "support/sse_protocol_fixture.rs"]
mod wire;

#[allow(dead_code)]
#[path = "../../../tests/sdk-protocol-p0/tests/support/http_fixture.rs"]
mod fixture;
struct Capture(fixture::Fixture);
impl Capture {
    async fn new(mode: WireMode) -> Self {
        Self(
            fixture::Fixture::start(fixture::Reply::sse(wire::encode(
                wire::start(mode)
                    .into_iter()
                    .chain([wire::delta(mode, "中文 🦀", 0)])
                    .chain(wire::finish(mode, "中文 🦀", 1)),
            )))
            .await,
        )
    }
    fn client(&self, mode: WireMode) -> ModelClient {
        let mut config = ModelConfig::deepseek("synthetic").with_wire_mode(mode);
        config.base_url = self.0.url.clone();
        ModelClient::new(Arc::new(deepagent_models::MockTransport::default()), config)
            .with_sdk_runtime(
                deepagent_models::sdk::SdkRuntime::new(
                    reqwest_sdk::Client::builder().no_proxy(),
                    Default::default(),
                )
                .unwrap(),
            )
    }
}

#[derive(Default)]
struct Observer {
    text: String,
    usage: Option<Usage>,
}

impl DeltaObserver for Observer {
    fn on_event(&mut self, event: ModelStreamEvent) {
        if let ModelStreamEvent::ContentDelta { text } = event {
            self.text.push_str(&text);
        }
    }

    fn on_usage(&mut self, usage: Usage, _: &Value) {
        self.usage = Some(usage);
    }
}

#[tokio::test]
async fn every_factory_route_keeps_pricing_send_decode_and_usage_in_agreement() {
    for mode in wire::MODES {
        for cancelled in [false, true] {
            let transport = Arc::new(Capture::new(mode).await);
            let client = transport.client(mode);
            let request = deepagent_models::ResponseRequest::new(
                "deepseek-v4-flash",
                vec![Message::user("fixture")],
            )
            .with_max_output_tokens(1024)
            .with_tools(vec![deepagent_models::ToolSchema::function(
                "read_file",
                "Read a file",
                json!({"type":"object","properties":{}}),
            )]);
            let size = client.response_prompt_byte_estimate(&request).unwrap();
            let mut observer = Observer::default();
            let response = if cancelled {
                client
                    .stream_response_observed_cancelled(
                        request,
                        &mut observer,
                        Arc::new(AtomicBool::new(false)),
                    )
                    .await
            } else {
                client
                    .stream_response_observed(request, &mut observer)
                    .await
            }
            .unwrap();
            let sent = transport.0.requests();
            assert_eq!(sent.len(), 1, "{mode:?}");
            if mode == WireMode::Messages {
                assert!(sent[0].headers.contains_key("x-api-key"));
            } else {
                assert!(sent[0].headers.contains_key("authorization"));
            }
            assert_eq!(sent[0].body.len(), size, "{mode:?}");
            assert_eq!(response.output_text_projection(), "中文 🦀");
            assert_eq!(observer.text, "中文 🦀");
            assert_eq!(observer.usage, response.usage);
            assert_eq!(response.usage.unwrap().total_tokens, 11);
        }
    }
}

#[tokio::test]
async fn explicit_chat_entry_uses_chat_codec_even_with_a_different_configured_route() {
    for mode in wire::MODES {
        let transport = Arc::new(Capture::new(WireMode::ChatCompletions).await);
        let client = transport.client(mode);
        let response = client
            .stream_chat_completion(ChatCompletionRequest::new(
                "deepseek-v4-flash",
                vec![Message::user("fixture")],
            ))
            .await
            .unwrap();
        assert_eq!(response.output_text_projection(), "中文 🦀");
        assert!(transport.0.requests()[0]
            .line
            .starts_with("POST /chat/completions "));
    }
}

#[test]
fn client_does_not_select_protocol_streams_or_decoders() {
    let client = include_str!("../src/client/mod.rs");
    let client = client
        .split("pub(crate) fn response_to_chat_completion")
        .next()
        .unwrap();
    let client = client.split("impl ModelClient {").nth(1).unwrap();
    for (name, source) in [("client", client)] {
        for owned_by_codec in [
            "ResponseAccumulator::new",
            "ChatCompletionAccumulator::new",
            "MessagesAccumulator::new",
            "wire_mode == WireMode::",
            "wire_mode != WireMode::",
            "matches!(self.config.wire_mode",
        ] {
            assert!(
                !source.contains(owned_by_codec),
                "{name} bypasses the factory with {owned_by_codec}"
            );
        }
    }
}
