//! SDK Chat images use inline data or explicitly supplied standard file identities.
use super::*;
use deepagent_core::message::{Message, MessageAttachment};
use serde_json::json;
fn image() -> ChatCompletionRequest {
    let mut request = ChatCompletionRequest::new(
        "fixture",
        vec![
            Message::user("image").with_attachments(vec![MessageAttachment {
                id: "image".into(),
                kind: "image".into(),
                sha256: None,
                media_type: Some("image/png".into()),
                path: None,
            }]),
        ],
    );
    request
        .attachment_data_urls
        .insert("image".into(), "data:image/png;base64,AAAA".into());
    request
}
#[test]
fn explicit_standard_file_id_uses_sdk_nested_file_object() {
    let mut request = image();
    request
        .image_file_ids
        .insert("image".into(), "file-standard-id".into());
    let value = serde_json::to_value(request).unwrap();
    assert_eq!(
        value["messages"][0]["content"][1],
        json!({"type":"file","file":{"file_id":"file-standard-id"}})
    );
}
#[test]
fn inline_projection_does_not_invent_provider_file_ids() {
    let value = serde_json::to_value(image()).unwrap();
    assert_eq!(value["messages"][0]["content"][1]["type"], "image_url");
    assert!(!value.to_string().contains("file_id"));
}

#[test]
fn p5_chat_rejects_malformed_provider_ids_without_inline_fallback() {
    for id in ["bad/id", "file?param=value", " ", "a.b"] {
        let mut request = image();
        request.image_file_ids.insert("image".into(), id.into());
        let error = request.validate().unwrap_err().to_string();
        assert!(error.contains("image_file_reference_invalid"));
        assert!(serde_json::to_value(request).is_err());
    }
}
