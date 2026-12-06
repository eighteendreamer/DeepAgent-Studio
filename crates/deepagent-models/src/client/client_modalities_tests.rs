//! Image request tests cover protocol encoding and legal image placement.
use super::*;
use async_trait::async_trait;
use deepagent_core::{
    error::CoreError,
    message::{Message, MessageAttachment, ToolCall},
};
use serde_json::{json, Value};
use std::sync::Mutex;

const PIXEL: &str =
    concat!("data:image/png;base64,",
    "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+ip1sAAAAASUVORK5CYII=");

#[derive(Default)]
struct Recorder(Arc<Mutex<Vec<Value>>>);
#[async_trait]
impl HttpTransport for Recorder {
    fn sdk_runtime(&self) -> Result<crate::sdk::SdkRuntime> {
        let requests = self.0.clone();
        crate::test_sdk::runtime(crate::test_sdk::complete(), move |request| {
            requests
                .lock()
                .unwrap()
                .push(crate::test_sdk::body(request))
        })
    }

    async fn stream(
        &self,
        request: TransportRequest,
        sink: &mut dyn crate::transport::EventSink,
    ) -> Result<()> {
        self.0
            .lock()
            .unwrap()
            .push(serde_json::from_str(&request.body)?);
        let events = if request.url.ends_with("/responses") {
            vec![
                r#"{"type":"response.completed","response":{"id":"h71","object":"response","created_at":1,"model":"fixture","output":[],"status":"completed"}}"#,
            ]
        } else {
            vec![
                r#"{"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}]}"#,
                "[DONE]",
            ]
        };
        let mut sequence = crate::test_sequence::FixtureSequence::default();
        for event in events {
            if sink.on_event(&sequence.event(event))? {
                break;
            }
        }
        Ok(())
    }
}

fn client(transport: Arc<Recorder>, route: usize) -> ModelClient {
    let config =
        crate::ModelConfig::deepseek("PRIVATE_SYNTHETIC_KEY").with_wire_mode(if route == 1 {
            WireMode::ChatCompletions
        } else {
            WireMode::Responses
        });
    ModelClient::new(transport, config)
}

fn reference() -> MessageAttachment {
    MessageAttachment {
        id: "PRIVATE_IMAGE_ID".into(),
        kind: "image".into(),
        path: None,
        media_type: Some("image/png".into()),
        sha256: None,
    }
}

fn image(model: &str, role: &str) -> ResponseRequest {
    ResponseRequest::from_response_items(
        model,
        None,
        vec![ResponseInputItem::InputMessage {
            role: role.into(),
            content: "PRIVATE_TEXT".into(),
            attachments: vec![reference()],
        }],
    )
    .with_attachment_data_urls(std::collections::BTreeMap::from([(
        "PRIVATE_IMAGE_ID".into(),
        PIXEL.into(),
    )]))
}

async fn send(
    client: &ModelClient,
    request: ResponseRequest,
    route: usize,
    entry: usize,
    cancelled: bool,
) -> Result<Response> {
    let cancel = Arc::new(AtomicBool::new(cancelled));
    let mut observer = crate::stream::NoopObserver;
    if route == 2 {
        let chat = response_to_chat_completion(request)?;
        match entry {
            0 => client.stream_chat_completion(chat).await,
            1 => {
                client
                    .stream_chat_completion_observed(chat, &mut observer)
                    .await
            }
            2 => client.stream_chat_completion_cancelled(chat, cancel).await,
            3 => {
                client
                    .stream_chat_completion_observed_cancelled(chat, &mut observer, cancel)
                    .await
            }
            _ => unreachable!(),
        }
    } else {
        match entry {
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
        }
    }
}

fn rejected(error: CoreError) {
    assert!(matches!(error, CoreError::Invalid(_)), "{error:?}");
    assert!(error.to_string().contains("image_input_"), "{error}");
    assert!(!error.to_string().contains("PRIVATE"));
    assert!(!error.to_string().contains("data:image"));
    let kind = crate::classify_model_error(&error);
    assert_eq!(kind, crate::ModelFailureKind::InvalidRequest);
    assert!(!kind.retryable());
}

#[tokio::test]
async fn h171_roles_follow_the_selected_protocol_without_losing_images() {
    for route in 0..3 {
        for role in [
            "user",
            "developer",
            "system",
            "assistant",
            "tool",
            "unknown",
        ] {
            for entry in 0..4 {
                let transport = Arc::new(Recorder::default());
                let client = client(transport.clone(), route);
                let request = image("deepseek-flash", role);
                let result = send(&client, request, route, entry, false).await;
                let allowed = role == "user" || route == 0 && role == "developer";
                if allowed {
                    result.unwrap();
                    let requests = transport.0.lock().unwrap();
                    assert_eq!(requests.len(), 1);
                    let message = &requests[0][if route == 0 { "input" } else { "messages" }][0];
                    assert_eq!(message["role"], role);
                    let parts = message["content"]
                        .as_array()
                        .expect("legal image must remain typed");
                    assert_eq!(parts.len(), 2);
                    assert_eq!(parts[0]["text"], "PRIVATE_TEXT");
                    if route == 0 {
                        assert_eq!(parts[1]["type"], "input_image");
                        assert_eq!(parts[1]["image_url"], PIXEL);
                    } else {
                        assert_eq!(parts[1]["type"], "image_url");
                        assert_eq!(parts[1]["image_url"]["url"], PIXEL);
                    }
                } else {
                    rejected(result.unwrap_err());
                    assert!(transport.0.lock().unwrap().is_empty());
                }
            }
        }
    }
}

#[test]
fn h171_public_serialization_rejects_illegal_roles_and_unresolved_images() {
    for role in ["user", "developer", "system", "assistant"] {
        let mut request = image("deepseek-flash", role);
        let result = serde_json::to_value(&request);
        if matches!(role, "user" | "developer") {
            assert_eq!(result.unwrap()["input"][0]["role"], role);
        } else {
            assert!(
                result.is_err(),
                "serializer must not erase illegal {role} images"
            );
        }
        request.attachment_data_urls.clear();
        assert!(
            serde_json::to_value(&request).is_err(),
            "a missing URL is not a text-only message"
        );
    }
    for role in [
        deepagent_core::message::Role::System,
        deepagent_core::message::Role::Assistant,
    ] {
        let mut chat = ChatCompletionRequest::new(
            "deepseek-flash",
            vec![Message::text(role, "PRIVATE_TEXT").with_attachments(vec![reference()])],
        );
        chat.attachment_data_urls
            .insert(reference().id, PIXEL.into());
        assert!(
            serde_json::to_value(&chat).is_err(),
            "Chat serializer must also preserve the rejection boundary"
        );
    }
}

#[tokio::test]
async fn h171_image_only_multiple_images_and_text_controls_keep_their_order() {
    for role in ["user", "developer"] {
        for text in ["", "PRIVATE_TEXT"] {
            let transport = Arc::new(Recorder::default());
            let client = client(transport.clone(), 0);
            let mut request = image("deepseek-flash", role);
            if let ResponseInputItem::InputMessage {
                content,
                attachments,
                ..
            } = &mut request.input[0]
            {
                *content = text.into();
                let mut other = reference();
                other.id = "second-image".into();
                attachments.push(other);
            }
            request.attachment_data_urls.insert(
                "second-image".into(),
                "https://images.example.invalid/second.png".into(),
            );
            client.stream_response(request).await.unwrap();
            let requests = transport.0.lock().unwrap();
            let parts = requests[0]["input"][0]["content"].as_array().unwrap();
            let offset = usize::from(!text.is_empty());
            assert_eq!(parts.len(), offset + 2);
            assert_eq!(parts[offset]["image_url"], PIXEL);
            assert_eq!(
                parts[offset + 1]["image_url"],
                "https://images.example.invalid/second.png"
            );
        }
    }
    for role in ["system", "assistant", "user", "developer"] {
        let transport = Arc::new(Recorder::default());
        let client = client(transport.clone(), 0);
        let request = ResponseRequest::from_response_items(
            "deepseek-flash",
            None,
            vec![ResponseInputItem::Message {
                role: role.into(),
                content: "plain control".into(),
            }],
        );
        client.stream_response(request).await.unwrap();
        assert_eq!(
            transport.0.lock().unwrap()[0]["input"][0],
            json!({"type":"message", "role":role, "content":"plain control"})
        );
    }
}

#[tokio::test]
async fn h171_direct_chat_entries_reject_non_user_images_before_transport() {
    for role in [
        deepagent_core::message::Role::System,
        deepagent_core::message::Role::Assistant,
        deepagent_core::message::Role::Tool,
    ] {
        for entry in 0..4 {
            let transport = Arc::new(Recorder::default());
            let client = client(transport.clone(), 0);
            let mut request = ChatCompletionRequest::new(
                "deepseek-flash",
                vec![Message::text(role, "PRIVATE_TEXT").with_attachments(vec![reference()])],
            );
            request
                .attachment_data_urls
                .insert(reference().id, PIXEL.into());
            let mut observer = crate::stream::NoopObserver;
            let cancel = Arc::new(AtomicBool::new(false));
            let result = match entry {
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
            };
            rejected(result.unwrap_err());
            assert!(transport.0.lock().unwrap().is_empty());
        }
    }
}

#[tokio::test]
async fn images_keep_protocol_role_and_chat_tool_output_boundaries() {
    for mode in [WireMode::Responses, WireMode::ChatCompletions] {
        let transport = Arc::new(Recorder::default());
        let client = client(
            transport.clone(),
            usize::from(mode == WireMode::ChatCompletions),
        );
        for role in ["developer", "assistant", "tool"] {
            let result = client.stream_response(image("PRIVATE_MODEL", role)).await;
            if mode == WireMode::Responses && role == "developer" {
                result.unwrap();
            } else {
                rejected(result.unwrap_err());
            }
        }
        let tool = Message::tool_result("call-image", "synthetic tool result")
            .with_attachments(vec![reference()]);
        let assistant = Message::assistant("").with_tool_calls(vec![ToolCall {
            id: "call-image".into(),
            name: "synthetic_tool".into(),
            arguments: json!({}),
        }]);
        let mut native = ChatCompletionRequest::new(
            "PRIVATE_MODEL",
            vec![Message::user("control"), assistant, tool],
        );
        native
            .attachment_data_urls
            .insert("PRIVATE_IMAGE_ID".into(), PIXEL.into());
        rejected(client.stream_chat_completion(native).await.unwrap_err());
        let requests = transport.0.lock().unwrap();
        assert_eq!(requests.len(), usize::from(mode == WireMode::Responses));
    }
}
