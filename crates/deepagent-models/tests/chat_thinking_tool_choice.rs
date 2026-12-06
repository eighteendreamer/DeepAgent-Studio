use std::sync::{atomic::AtomicBool, Arc, Mutex};

use async_trait::async_trait;
use deepagent_core::{error::Result, message::Message};
use deepagent_models::{
    transport::EventSink, ChatCompletionRequest, HttpTransport, ModelClient, ModelConfig,
    NoopObserver, ReasoningEffort, Response, ResponseRequest, ThinkingToggle, ToolSchema,
    TransportRequest,
};
use serde_json::{json, Value};

fn tools() -> Vec<ToolSchema> {
    vec![ToolSchema::function(
        "lookup",
        "fixture",
        json!({"type":"object","properties":{}}),
    )]
}

fn named(native: bool) -> Value {
    if native {
        json!({"type":"function","function":{"name":"lookup"}})
    } else {
        json!({"type":"function","name":"lookup"})
    }
}

#[derive(Default)]
struct Recorder(Arc<Mutex<Vec<Value>>>);

#[async_trait]
impl HttpTransport for Recorder {
    fn sdk_runtime(&self) -> deepagent_core::Result<deepagent_models::sdk::SdkRuntime> {
        let requests = self.0.clone();
        sdk_capture::success(move |request| {
            requests.lock().unwrap().push(sdk_capture::body(request))
        })
    }

    async fn stream(&self, request: TransportRequest, sink: &mut dyn EventSink) -> Result<()> {
        self.0
            .lock()
            .unwrap()
            .push(serde_json::from_str(&request.body)?);
        if request.url.ends_with("/chat/completions") {
            sink.on_event(r#"{"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]}"#)?;
            sink.on_event("[DONE]")?;
        } else {
            sink.on_event(r#"{"type":"response.completed","sequence_number":0,"response":{"id":"fixture","object":"response","created_at":1,"model":"deepseek-flash","output":[],"status":"completed"}}"#)?;
        }
        Ok(())
    }
}

enum Request {
    Chat(ChatCompletionRequest),
    Responses(ResponseRequest),
}

fn request(native: bool, effort: Option<ReasoningEffort>, choice: Option<Value>) -> Request {
    if native {
        let mut request =
            ChatCompletionRequest::new("deepseek-flash", vec![Message::user("fixture")])
                .with_tools(tools());
        if let Some(effort) = effort {
            request = request.with_reasoning_effort(effort);
        }
        request.tool_choice = choice;
        Request::Chat(request)
    } else {
        let mut request = ResponseRequest::new("deepseek-flash", vec![Message::user("fixture")])
            .with_tools(tools());
        request.reasoning_effort = effort;
        request.tool_choice = choice;
        Request::Responses(request)
    }
}

async fn send(client: &ModelClient, request: Request, entry: usize) -> Result<Response> {
    let cancel = Arc::new(AtomicBool::new(false));
    let mut observer = NoopObserver;
    match request {
        Request::Chat(request) => match entry {
            0 => client.stream_chat_completion(request).await,
            1 => {
                client
                    .stream_chat_completion_observed(request, &mut observer)
                    .await
            }
            2 => {
                client
                    .stream_chat_completion_cancelled(request, cancel)
                    .await
            }
            3 => {
                client
                    .stream_chat_completion_observed_cancelled(request, &mut observer, cancel)
                    .await
            }
            _ => unreachable!(),
        },
        Request::Responses(request) => match entry {
            0 => client.stream_response(request).await,
            1 => {
                client
                    .stream_response_observed(request, &mut observer)
                    .await
            }
            2 => client.stream_response_cancelled(request, cancel).await,
            3 => {
                client
                    .stream_response_observed_cancelled(request, &mut observer, cancel)
                    .await
            }
            _ => unreachable!(),
        },
    }
}

#[tokio::test]
async fn sdk_chat_choices_are_not_rejected_by_implicit_thinking_modes() {
    for native in [false, true] {
        for entry in 0..4 {
            for effort in [
                None,
                Some(ReasoningEffort::None),
                Some(ReasoningEffort::High),
                Some(ReasoningEffort::Max),
            ] {
                for choice in [
                    json!("auto"),
                    json!("none"),
                    json!("required"),
                    named(native),
                ] {
                    let transport = Arc::new(Recorder::default());
                    let client = ModelClient::new(
                        transport.clone(),
                        ModelConfig::deepseek_chat("synthetic"),
                    );
                    send(&client, request(native, effort, Some(choice)), entry)
                        .await
                        .unwrap();
                    let wire = transport.0.lock().unwrap();
                    assert_eq!(wire.len(), 1);
                    assert!(wire[0].get("thinking").is_none());
                    assert_eq!(
                        wire[0].get("reasoning_effort"),
                        effort.map(|v| json!(v.label())).as_ref()
                    );
                }
            }
        }
    }
}
#[test]
fn explicit_chat_thinking_and_reasoning_use_finite_sdk_fields() {
    for kind in ["enabled", "disabled", "adaptive"] {
        let mut request = ChatCompletionRequest::new("fixture", vec![Message::user("synthetic")])
            .with_tools(tools());
        request.thinking = Some(ThinkingToggle { kind: kind.into() });
        request.tool_choice = Some(named(true));
        request.validate().unwrap();
        let wire = serde_json::to_value(request).unwrap();
        assert_eq!(wire["thinking"]["type"], kind);
    }
    let mut request = ChatCompletionRequest::new("fixture", vec![Message::user("synthetic")]);
    request.thinking = Some(ThinkingToggle {
        kind: "future-secret".into(),
    });
    assert!(serde_json::to_value(request).is_err());
}
#[tokio::test]
async fn explicit_toggle_does_not_inherit_unused_effort_defaults() {
    let transport = Arc::new(Recorder::default());
    let mut config = ModelConfig::deepseek_chat("synthetic");
    config.defaults.reasoning_effort = Some(ReasoningEffort::High);
    let client = ModelClient::new(transport.clone(), config);
    client
        .stream_chat_completion(
            ChatCompletionRequest::new("fixture", vec![Message::user("synthetic")])
                .with_thinking(false),
        )
        .await
        .unwrap();
    let wire = transport.0.lock().unwrap();
    assert_eq!(wire[0]["thinking"]["type"], "disabled");
    assert!(wire[0].get("reasoning_effort").is_none());
}
#[path = "support/sdk_capture.rs"]
mod sdk_capture;
