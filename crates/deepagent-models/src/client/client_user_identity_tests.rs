//! H-146: defaults and overrides reach the protocol-specific identity boundary.
use super::*;
use async_trait::async_trait;
use deepagent_core::{error::CoreError, message::Message};
use serde_json::Value;
use std::sync::Mutex;

#[derive(Default)]
struct Recorder(Arc<Mutex<Vec<Value>>>);

#[async_trait]
impl HttpTransport for Recorder {
    fn sdk_runtime(&self) -> Result<crate::sdk::SdkRuntime> {
        let requests = self.0.clone();
        crate::test_sdk::runtime(vec![], move |request| {
            requests
                .lock()
                .unwrap()
                .push(crate::test_sdk::body(request))
        })
    }

    async fn stream(
        &self,
        request: TransportRequest,
        _: &mut dyn crate::transport::EventSink,
    ) -> Result<()> {
        self.0
            .lock()
            .unwrap()
            .push(serde_json::from_str(&request.body)?);
        Err(CoreError::other("synthetic-dispatched"))
    }
}

async fn dispatch(
    client: &ModelClient,
    user: Option<String>,
    native_chat: bool,
    cancel_entry: bool,
) -> Result<Response> {
    let cancel = Arc::new(AtomicBool::new(false));
    if native_chat {
        let mut request =
            ChatCompletionRequest::new("deepseek-flash", vec![Message::user("fixture")]);
        request.user = user;
        if cancel_entry {
            client
                .stream_chat_completion_cancelled(request, cancel)
                .await
        } else {
            client.stream_chat_completion(request).await
        }
    } else {
        let mut request = ResponseRequest::new("deepseek-flash", vec![Message::user("fixture")]);
        request.user = user;
        if cancel_entry {
            client.stream_response_cancelled(request, cancel).await
        } else {
            client.stream_response(request).await
        }
    }
}

#[tokio::test]
async fn h146_user_identity_all_chat_entries_preserve_defaults_overrides_and_utf8() {
    // The official limit is bytes, not Unicode scalar values. ASCII is a
    // recommendation, not a reason to reject valid <=512-byte UTF-8 values.
    for native_chat in [false, true] {
        for cancel_entry in [false, true] {
            for (configured, requested) in [
                (None, None),
                (Some("default-user".into()), None),
                (Some("default-user".into()), Some("override-user".into())),
                (Some("x".repeat(513)), Some("override-user".into())),
                (None, Some("x".repeat(512))),
                (None, Some("界".repeat(170) + "ab")),
                (None, Some(String::new())),
            ] {
                let expected = requested.clone().or(configured.clone());
                let transport = Arc::new(Recorder::default());
                let mut config = ModelConfig::deepseek_chat("synthetic");
                config.defaults.user = configured;
                let client = ModelClient::new(transport.clone(), config);
                let result = dispatch(&client, requested, native_chat, cancel_entry).await;
                assert!(result.is_err());
                let bodies = transport.0.lock().unwrap();
                assert_eq!(bodies.len(), 1);
                assert_eq!(
                    bodies[0].get("user"),
                    expected
                        .as_ref()
                        .map(|value| Value::String(value.clone()))
                        .as_ref()
                );
                assert!(bodies[0].get("user_id").is_none());
            }
        }
    }
}

#[tokio::test]
async fn sdk_chat_identity_is_not_subject_to_a_hidden_provider_byte_limit() {
    for native_chat in [false, true] {
        for cancel_entry in [false, true] {
            for defaults in [false, true] {
                for value in ["x".repeat(513), "界".repeat(171)] {
                    let transport = Arc::new(Recorder::default());
                    let mut config = ModelConfig::deepseek_chat("synthetic");
                    if defaults {
                        config.defaults.user = Some(value.clone());
                    }
                    let client = ModelClient::new(transport.clone(), config);
                    let result = dispatch(
                        &client,
                        (!defaults).then(|| value.clone()),
                        native_chat,
                        cancel_entry,
                    )
                    .await;
                    let error = result.unwrap_err();
                    assert!(error.to_string().contains("response_stream_incomplete"));
                    assert!(!error.to_string().contains(&value));
                    assert_eq!(transport.0.lock().unwrap()[0]["user"], value);
                }
            }
        }
    }
}

#[tokio::test]
async fn h146_user_identity_responses_transport_keeps_user_and_omits_user_id() {
    for cancel_entry in [false, true] {
        for (configured, requested) in [
            (None, None),
            (Some("responses-default".into()), None),
            (
                Some("responses-default".into()),
                Some("responses-request".into()),
            ),
            (None, Some("x".repeat(512))),
        ] {
            let expected = requested.clone().or(configured.clone());
            let transport = Arc::new(Recorder::default());
            let mut config = ModelConfig::deepseek("synthetic");
            config.defaults.user = configured;
            let client = ModelClient::new(transport.clone(), config);
            let result = dispatch(&client, requested, false, cancel_entry).await;
            assert!(result.is_err());
            let bodies = transport.0.lock().unwrap();
            assert_eq!(bodies.len(), 1);
            assert_eq!(
                bodies[0].get("user"),
                expected
                    .as_ref()
                    .map(|value| Value::String(value.clone()))
                    .as_ref()
            );
            assert!(bodies[0].get("user_id").is_none());
        }
    }
}

#[tokio::test]
async fn openai_compatible_chat_uses_sdk_fields_and_omits_deepseek_extensions() {
    let transport = Arc::new(Recorder::default());
    let mut config = ModelConfig::deepseek_chat("synthetic");
    config.base_url = "https://api.layso.ai/v1".into();
    let client = ModelClient::new(transport.clone(), config);
    let mut request = ChatCompletionRequest::new(
        "gpt-5.6-sol",
        vec![
            Message::assistant("prior answer").with_reasoning("private reasoning"),
            Message::user("fixture"),
        ],
    );
    request.user = Some("stable-user".into());
    request.max_tokens = Some(1024);
    request.reasoning_effort = Some(crate::ReasoningEffort::High);
    request.thinking = Some(crate::ThinkingToggle {
        kind: "enabled".into(),
    });

    assert_eq!(
        client
            .stream_chat_completion(request)
            .await
            .unwrap_err()
            .to_string(),
        "provider error (HTTP 200) [response_stream_incomplete]: Chat stream ended before [DONE]"
    );
    let bodies = transport.0.lock().unwrap();
    let body = &bodies[0];
    assert_eq!(body["user"], "stable-user");
    assert_eq!(body["max_completion_tokens"], 1024);
    assert_eq!(body["reasoning_effort"], "high");
    assert!(body.get("user_id").is_none());
    assert!(body.get("max_tokens").is_none());
    assert_eq!(body["thinking"]["type"], "enabled");
    assert!(body["messages"][0].get("reasoning_content").is_some());
}

#[tokio::test]
async fn openai_chat_explicit_off_is_not_lost_with_legacy_configuration() {
    for toggle_only in [false, true] {
        let transport = Arc::new(Recorder::default());
        let mut config = ModelConfig::deepseek_chat("synthetic");
        config.base_url = "https://openai-compatible.test/v1".into();
        let client = ModelClient::new(transport.clone(), config);
        let request = ChatCompletionRequest::new("fixture", vec![Message::user("fixture")]);
        let request = if toggle_only {
            request.with_thinking(false)
        } else {
            request.with_reasoning_effort(crate::ReasoningEffort::None)
        };
        assert_eq!(
            client
                .stream_chat_completion(request)
                .await
                .unwrap_err()
                .to_string(),
            "provider error (HTTP 200) [response_stream_incomplete]: Chat stream ended before [DONE]"
        );
        let bodies = transport.0.lock().unwrap();
        assert_eq!(bodies.len(), 1);
        if toggle_only {
            assert_eq!(bodies[0]["thinking"]["type"], "disabled");
        } else {
            assert_eq!(bodies[0]["reasoning_effort"], "none");
            assert!(bodies[0].get("thinking").is_none());
        }
    }
}
