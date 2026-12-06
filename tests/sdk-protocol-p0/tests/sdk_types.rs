//! These are type/gap probes, not evidence of production migration or full HTTP coverage.
use async_openai::types::{chat, responses};
use serde_json::json;

#[test]
fn responses_native_tools_and_reasoning_replay_already_have_sdk_types() {
    for value in [
        json!({"type":"tool_search","execution":"client"}),
        json!({"type":"custom","name":"apply_patch","format":{"type":"text"}}),
        json!({"type":"web_search"}),
    ] {
        let tool: responses::Tool = serde_json::from_value(value.clone()).unwrap();
        let result = serde_json::to_value(tool).unwrap();
        assert_eq!(result["type"], value["type"]);
    }
    let replay: responses::ReasoningItem = serde_json::from_value(json!({
        "id":"reasoning-p0","summary":[{"type":"summary_text","text":"summary"}],
        "content":[{"type":"reasoning_text","text":"thought"}],"encrypted_content":"opaque-p0"
    }))
    .unwrap();
    assert_eq!(replay.encrypted_content.as_deref(), Some("opaque-p0"));
    // Construct a named variant: avoid untagged InputItem round trips choosing ItemReference.
    let item = responses::InputItem::Item(responses::Item::Reasoning(replay));
    let value = serde_json::to_value(item).unwrap();
    assert_eq!(value["type"], "reasoning");
    assert_eq!(value["content"][0]["text"], "thought");
}

#[test]
fn chat_assistant_replay_retains_registered_reasoning_extension() {
    let assistant: chat::ChatCompletionRequestAssistantMessage = serde_json::from_value(json!({
        "content":"answer", "reasoning_content":"retained thought"
    }))
    .unwrap();
    assert!(serde_json::to_value(assistant)
        .unwrap()
        .get("reasoning_content")
        .is_some());
}

#[test]
fn standard_chat_tool_chunks_support_functions_but_not_custom_input() {
    let result = serde_json::from_value::<chat::ChatCompletionMessageToolCallChunk>(json!({
        "index":0,"id":"p0-call","type":"custom","custom":{"name":"apply_patch","input":"patch"}
    }));
    assert!(result.is_err());
}
