//! OpenAI-compatible Chat Completions request serialization and stream assembly.
//!
//! This module owns the provider wire format. The runtime consumes the
//! provider-neutral [`ModelStreamEvent`] and [`Response`] types, so adding the
//! Chat Completions route does not create a second agent loop or event model.

use std::collections::BTreeMap;

use async_openai::types::chat as sdk;
use deepagent_core::error::{CoreError, Result};
use deepagent_core::message::{Message, Role};
use deepagent_core::response_item::ResponseOutputItem;
use serde::ser::SerializeSeq;
use serde::{Serialize, Serializer};

use crate::chat::{
    validate_function_tool_schemas, FinishReason, ReasoningEffort, Response, ThinkingToggle,
    ToolSchema, Usage,
};
use crate::stream::{DeltaObserver, ModelStreamEvent};

/// DeepSeek Chat user_id is bounded by UTF-8 bytes, not JSON-escaped length.
const MAX_USER_ID_BYTES: usize = 512;

/// A canonical Chat Completions request before provider-specific projection.
#[derive(Debug, Clone, PartialEq)]
pub struct ChatCompletionRequest {
    pub model: String,
    pub messages: Vec<Message>,
    pub stream: bool,
    pub stream_options_include_usage: bool,
    pub thinking: Option<ThinkingToggle>,
    pub reasoning_effort: Option<ReasoningEffort>,
    pub tools: Vec<ToolSchema>,
    pub temperature: Option<f32>,
    pub max_tokens: Option<u32>,
    pub top_p: Option<f32>,
    /// Native Chat choice: strings or {type:function,function:{name}}.
    /// Canonical Responses choices are converted by the client boundary.
    pub tool_choice: Option<serde_json::Value>,
    /// DeepSeek Chat response format (`text` or `json_object`).
    pub response_format: Option<serde_json::Value>,
    /// Internal end-user identity, serialized as Chat's `user_id` (Responses
    /// uses `user`). Kept named `user` for source/defaults compatibility.
    pub user: Option<String>,
    /// Attachment id → base64 data URL, resolved by the caller that owns
    /// attachment storage (materialized into `image_url` content parts).
    pub attachment_data_urls: BTreeMap<String, String>,
    /// Per-request DeepSeek Files API identities; durable history keeps only
    /// local attachment references.
    pub image_file_ids: BTreeMap<String, String>,
}

impl Serialize for ChatCompletionRequest {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        self.serialize_with_effort(
            serializer,
            self.reasoning_effort
                .filter(|effort| *effort != ReasoningEffort::None)
                .map(ReasoningEffort::label),
        )
    }
}

#[derive(Serialize)]
struct ChatWireRequest {
    #[serde(flatten)]
    body: serde_json::Value,
    // Keep f32 sampling typed through final serialization, as in Responses.
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    top_p: Option<f32>,
}

impl ChatCompletionRequest {
    pub(crate) fn serialize_with_effort<S: Serializer>(
        &self,
        serializer: S,
        effort: Option<&str>,
    ) -> std::result::Result<S::Ok, S::Error> {
        self.serialize_with_thinking(serializer, effort, self.thinking.as_ref())
    }

    pub(crate) fn serialize_with_thinking<S: Serializer>(
        &self,
        serializer: S,
        effort: Option<&str>,
        thinking: Option<&ThinkingToggle>,
    ) -> std::result::Result<S::Ok, S::Error> {
        self.serialize_for_provider(serializer, effort, thinking, true)
    }

    pub(crate) fn serialize_for_provider<S: Serializer>(
        &self,
        serializer: S,
        effort: Option<&str>,
        thinking: Option<&ThinkingToggle>,
        deepseek_extensions: bool,
    ) -> std::result::Result<S::Ok, S::Error> {
        self.wire_value(effort, thinking, deepseek_extensions)
            .map_err(serde::ser::Error::custom)?
            .serialize(serializer)
    }

    fn wire_value(
        &self,
        effort: Option<&str>,
        thinking: Option<&ThinkingToggle>,
        deepseek_extensions: bool,
    ) -> serde_json::Result<ChatWireRequest> {
        self.validate_tool_choice()
            .map_err(|error| serde::ser::Error::custom(error.to_string()))?;
        self.validate_user_identity()
            .map_err(|error| serde::ser::Error::custom(error.to_string()))?;
        self.validate_image_roles()
            .map_err(|error| serde::ser::Error::custom(error.to_string()))?;
        self.validate_image_references()
            .map_err(|error| serde::ser::Error::custom(error.to_string()))?;
        let mut object = serde_json::Map::new();
        object.insert(
            "model".into(),
            serde_json::Value::String(self.model.clone()),
        );
        object.insert(
            "messages".into(),
            serde_json::to_value(ChatMessages(
                &self.messages,
                &self.attachment_data_urls,
                &self.image_file_ids,
            ))?,
        );
        object.insert("stream".into(), serde_json::Value::Bool(self.stream));
        if self.stream_options_include_usage {
            object.insert(
                "stream_options".into(),
                serde_json::json!({"include_usage": true}),
            );
        }
        if let Some(value) = &self.response_format {
            object.insert(
                "response_format".into(),
                normalize_response_format(value)
                    .map_err(|error| serde::ser::Error::custom(error.to_string()))?,
            );
        }
        if let Some(thinking) = thinking {
            object.insert("thinking".into(), serde_json::to_value(thinking)?);
        }
        if let Some(effort) = effort {
            object.insert(
                "reasoning_effort".into(),
                serde_json::Value::String(effort.to_string()),
            );
        }
        if !self.tools.is_empty() {
            object.insert(
                "tools".into(),
                serde_json::to_value(chat_tools_to_wire(&self.tools))?,
            );
        }
        if let Some(value) = self.temperature {
            object.insert("temperature".into(), serde_json::json!(value));
        }
        if let Some(value) = self.max_tokens {
            let field = if deepseek_extensions {
                "max_tokens"
            } else {
                "max_completion_tokens"
            };
            object.insert(field.into(), serde_json::json!(value));
        }
        if let Some(value) = self.top_p {
            object.insert("top_p".into(), serde_json::json!(value));
        }
        if let Some(value) = &self.tool_choice {
            object.insert("tool_choice".into(), value.clone());
            if value.is_object() {
                object.insert("parallel_tool_calls".into(), serde_json::Value::Bool(false));
            }
        }
        if let Some(value) = &self.user {
            let field = if deepseek_extensions {
                "user_id"
            } else {
                "user"
            };
            object.insert(field.into(), serde_json::json!(value));
        }
        let mut wire = serde_json::Value::Object(object);
        canonicalize_chat_request(&mut wire, deepseek_extensions)
            .map_err(serde::ser::Error::custom)?;
        let object = wire
            .as_object_mut()
            .ok_or_else(|| serde::ser::Error::custom("SDK Chat request must be an object"))?;
        object.remove("temperature");
        object.remove("top_p");
        Ok(ChatWireRequest {
            body: wire,
            temperature: self.temperature,
            top_p: self.top_p,
        })
    }
}

/// Round-trip the standard Chat Completions surface through async-openai's
/// pinned request DTOs. Preserve only the existing DeepSeek extensions that
/// the SDK intentionally does not model.
fn canonicalize_chat_request(
    wire: &mut serde_json::Value,
    deepseek_extensions: bool,
) -> serde_json::Result<()> {
    let object = wire
        .as_object_mut()
        .ok_or_else(|| serde::de::Error::custom("Chat request must be an object"))?;

    let mut reasoning_content = Vec::new();
    let mut file_references = Vec::new();
    let messages = object
        .get_mut("messages")
        .and_then(serde_json::Value::as_array_mut)
        .ok_or_else(|| serde::de::Error::custom("Chat request messages must be an array"))?;
    for message in messages.iter_mut() {
        let message_object = message
            .as_object_mut()
            .ok_or_else(|| serde::de::Error::custom("Chat request message must be an object"))?;
        reasoning_content.push(if deepseek_extensions {
            message_object.remove("reasoning_content")
        } else {
            None
        });
        let mut message_file_references = Vec::new();
        if let Some(parts) = message_object
            .get_mut("content")
            .and_then(serde_json::Value::as_array_mut)
        {
            for (index, part) in parts.iter_mut().enumerate() {
                let Some(part_object) = part.as_object_mut() else {
                    continue;
                };
                if part_object.get("type").and_then(serde_json::Value::as_str) == Some("file") {
                    if let Some(file_id) = part_object.remove("file_id") {
                        part_object.insert("file".into(), serde_json::json!({"file_id": file_id}));
                        if deepseek_extensions {
                            message_file_references.push((index, file_id));
                        }
                    }
                }
            }
        }
        file_references.push(message_file_references);
    }

    // Ultra and provider-specific switches are extensions; standard effort
    // values are parsed and serialized by the SDK request type below.
    let custom_effort = object
        .get("reasoning_effort")
        .and_then(serde_json::Value::as_str)
        .filter(|effort| {
            serde_json::from_value::<sdk::ReasoningEffort>(serde_json::json!(effort)).is_err()
        })
        .map(str::to_owned);
    if custom_effort.is_some() {
        object.remove("reasoning_effort");
    }

    let mut extensions = object
        .remove("thinking")
        .map(|value| vec![("thinking", value)])
        .unwrap_or_default();
    if deepseek_extensions {
        extensions.extend(
            ["user_id"]
                .into_iter()
                .filter_map(|key| object.remove(key).map(|value| (key, value))),
        );
    }
    let typed: sdk::CreateChatCompletionRequest = serde_json::from_value(std::mem::take(wire))?;
    *wire = serde_json::to_value(typed)?;
    let object = wire
        .as_object_mut()
        .ok_or_else(|| serde::de::Error::custom("SDK Chat request must be an object"))?;
    if let Some(effort) = custom_effort {
        object.insert("reasoning_effort".into(), serde_json::Value::String(effort));
    }
    for (key, value) in extensions {
        object.insert(key.into(), value);
    }
    let messages = object
        .get_mut("messages")
        .and_then(serde_json::Value::as_array_mut)
        .ok_or_else(|| serde::de::Error::custom("SDK Chat request messages must be an array"))?;
    if messages.len() != reasoning_content.len() || messages.len() != file_references.len() {
        return Err(serde::de::Error::custom(
            "SDK Chat request changed the message count",
        ));
    }
    for ((message, reasoning), references) in messages
        .iter_mut()
        .zip(reasoning_content)
        .zip(file_references)
    {
        if let Some(parts) = message
            .as_object_mut()
            .and_then(|message| message.get_mut("content"))
            .and_then(serde_json::Value::as_array_mut)
        {
            for (index, file_id) in references {
                let part = parts.get_mut(index).ok_or_else(|| {
                    serde::de::Error::custom("SDK Chat request changed the file part count")
                })?;
                let part_object = part.as_object_mut().ok_or_else(|| {
                    serde::de::Error::custom("SDK Chat file content must be an object")
                })?;
                part_object.remove("file");
                part_object.insert("file_id".into(), file_id);
            }
        } else if !references.is_empty() {
            return Err(serde::de::Error::custom(
                "SDK Chat request removed the file content parts",
            ));
        }
        if let Some(reasoning) = reasoning {
            message
                .as_object_mut()
                .ok_or_else(|| serde::de::Error::custom("SDK Chat message must be an object"))?
                .insert("reasoning_content".into(), reasoning);
        }
    }
    Ok(())
}

/// The one Chat Completions tool serializer; kinds are normalized here, not
/// reinterpreted by a host capability catalog.
pub(crate) fn chat_tools_to_wire(tools: &[ToolSchema]) -> Vec<serde_json::Value> {
    tools
        .iter()
        .map(|tool| {
            serde_json::json!({
                "type": "function",
                "function": {
                    "name": tool.function.name,
                    "description": tool.function.description,
                    "parameters": tool.function.parameters,
                }
            })
        })
        .collect()
}

impl ChatCompletionRequest {
    pub fn new(model: impl Into<String>, messages: Vec<Message>) -> Self {
        Self {
            model: model.into(),
            messages,
            stream: false,
            stream_options_include_usage: true,
            thinking: None,
            reasoning_effort: None,
            tools: Vec::new(),
            temperature: None,
            max_tokens: None,
            top_p: None,
            tool_choice: None,
            response_format: None,
            user: None,
            attachment_data_urls: BTreeMap::new(),
            image_file_ids: BTreeMap::new(),
        }
    }

    pub fn streaming(mut self) -> Self {
        self.stream = true;
        self
    }

    pub fn with_reasoning_effort(mut self, effort: ReasoningEffort) -> Self {
        self.thinking = Some(ThinkingToggle {
            kind: if effort == ReasoningEffort::None {
                "disabled".to_string()
            } else {
                "enabled".to_string()
            },
        });
        self.reasoning_effort = Some(effort);
        self
    }

    pub fn with_thinking(mut self, enabled: bool) -> Self {
        self.thinking = Some(ThinkingToggle {
            kind: if enabled { "enabled" } else { "disabled" }.to_string(),
        });
        if !enabled {
            self.reasoning_effort = None;
        }
        self
    }

    pub fn with_tools(mut self, tools: Vec<ToolSchema>) -> Self {
        self.tools = tools;
        self
    }

    pub fn with_temperature(mut self, value: f32) -> Self {
        self.temperature = Some(value);
        self
    }

    pub fn with_max_tokens(mut self, value: u32) -> Self {
        self.max_tokens = Some(value);
        self
    }

    pub fn with_top_p(mut self, value: f32) -> Self {
        self.top_p = Some(value);
        self
    }

    pub fn with_tool_choice(mut self, value: serde_json::Value) -> Self {
        self.tool_choice = Some(value);
        self
    }

    pub fn with_response_format(mut self, value: serde_json::Value) -> Self {
        self.response_format = Some(value);
        self
    }

    pub fn validate(&self) -> Result<()> {
        self.validate_tool_choice()?;
        self.validate_user_identity()?;
        self.validate_image_roles()?;
        self.validate_image_references()?;
        if let Some(value) = &self.response_format {
            normalize_response_format(value)?;
        }
        if self
            .thinking
            .as_ref()
            .is_some_and(|thinking| thinking.kind == "disabled")
            && self
                .reasoning_effort
                .is_some_and(|effort| effort != ReasoningEffort::None)
        {
            return Err(CoreError::invalid(
                "reasoning effort cannot be enabled when thinking is disabled",
            ));
        }
        if self.reasoning_effort == Some(ReasoningEffort::None)
            && self
                .thinking
                .as_ref()
                .is_none_or(|thinking| thinking.kind != "disabled")
        {
            return Err(CoreError::invalid(
                "none reasoning effort requires thinking to be disabled",
            ));
        }
        if self.tools.iter().any(|tool| tool.kind != "function") {
            return Err(CoreError::invalid(
                "DeepSeek Chat Completions supports function tools only",
            ));
        }
        validate_function_tool_schemas(&self.tools)?;
        Ok(())
    }

    fn validate_tool_choice(&self) -> Result<()> {
        // Match the final Chat wire: non-none effort enables thinking, while
        // none effort is omitted by the serializer. Valid non-thinking requests
        // explicitly carry thinking=disabled (the builder does this for None).
        // Omitted mode defaults to thinking, not to an invented model-name rule.
        let thinking_enabled = self
            .thinking
            .as_ref()
            .is_none_or(|thinking| thinking.kind != "disabled");
        crate::tool_choice::validate_chat_tool_choice(self.tool_choice.as_ref(), thinking_enabled)
    }

    fn validate_user_identity(&self) -> Result<()> {
        if self
            .user
            .as_ref()
            .is_some_and(|user| user.len() > MAX_USER_ID_BYTES)
        {
            return Err(CoreError::invalid(
                "Chat Completions user_id must not exceed 512 UTF-8 bytes",
            ));
        }
        Ok(())
    }

    fn validate_image_references(&self) -> Result<()> {
        let image_ids: std::collections::BTreeSet<_> = self
            .messages
            .iter()
            .flat_map(|message| &message.attachments)
            .filter(|attachment| attachment.kind == "image")
            .map(|attachment| attachment.id.as_str())
            .collect();
        if self.image_file_ids.iter().any(|(id, file_id)| {
            !image_ids.contains(id.as_str()) || !crate::file_references::valid_file_id(file_id)
        }) {
            return Err(CoreError::invalid(
                "image_file_reference_invalid: file reference must identify a valid provider image and attachment",
            ));
        }
        for message in &self.messages {
            if message.role == Role::User
                && message.attachments.iter().any(|attachment| {
                    attachment.kind == "image"
                        && !self.image_file_ids.contains_key(&attachment.id)
                        && !self.attachment_data_urls.contains_key(&attachment.id)
                })
            {
                return Err(CoreError::invalid(
                    "image_input_message_unresolved: user image requires a resolved image reference",
                ));
            }
        }
        Ok(())
    }

    pub(crate) fn validate_image_roles(&self) -> Result<()> {
        for message in &self.messages {
            if message
                .attachments
                .iter()
                .any(|attachment| attachment.kind == "image")
            {
                crate::client::WireMode::ChatCompletions
                    .validate_image_role(message.role.as_str())?;
            }
        }
        Ok(())
    }
}

/// Normalize the small response-format vocabulary supported by DeepSeek Chat.
/// Responses JSON Schema objects must not leak onto the Chat wire.
pub(crate) fn normalize_response_format(value: &serde_json::Value) -> Result<serde_json::Value> {
    let kind = value
        .as_object()
        .and_then(|object| object.get("type"))
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| CoreError::invalid("Chat response_format must contain a string type"))?;
    if !matches!(kind, "text" | "json_object") {
        return Err(CoreError::invalid(
            "DeepSeek Chat response_format supports only text or json_object",
        ));
    }
    Ok(serde_json::json!({"type": kind}))
}

struct ChatMessages<'a>(
    &'a [Message],
    &'a BTreeMap<String, String>,
    &'a BTreeMap<String, String>,
);

impl Serialize for ChatMessages<'_> {
    fn serialize<S>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut sequence = serializer.serialize_seq(Some(self.0.len()))?;
        for message in self.0 {
            let value = serialize_message(message, self.1, self.2)
                .map_err(|error| serde::ser::Error::custom(error.to_string()))?;
            sequence.serialize_element(&value)?;
        }
        sequence.end()
    }
}

fn serialize_message(
    message: &Message,
    data_urls: &BTreeMap<String, String>,
    file_ids: &BTreeMap<String, String>,
) -> serde_json::Result<serde_json::Value> {
    let mut value = serde_json::Map::new();
    value.insert(
        "role".to_string(),
        serde_json::Value::String(message.role.as_str().to_string()),
    );
    match message.role {
        Role::Assistant => {
            value.insert(
                "content".to_string(),
                serde_json::Value::String(message.content.clone()),
            );
            if let Some(reasoning) = message
                .reasoning_content
                .as_deref()
                .filter(|reasoning| !reasoning.is_empty())
            {
                value.insert(
                    "reasoning_content".to_string(),
                    serde_json::Value::String(reasoning.to_string()),
                );
            }
            if !message.tool_calls.is_empty() {
                let calls = message
                    .tool_calls
                    .iter()
                    .map(|call| {
                        let arguments = serde_json::to_string(&call.arguments)?;
                        Ok(serde_json::json!({
                            "id": call.id,
                            "type": "function",
                            "function": {
                                "name": call.name,
                                "arguments": arguments,
                            }
                        }))
                    })
                    .collect::<serde_json::Result<Vec<_>>>()?;
                value.insert("tool_calls".to_string(), serde_json::Value::Array(calls));
            }
        }
        Role::Tool => {
            value.insert(
                "tool_call_id".to_string(),
                serde_json::Value::String(message.tool_call_id.clone().unwrap_or_default()),
            );
            value.insert(
                "content".to_string(),
                serde_json::Value::String(if message.content.is_empty() {
                    "(no output)".to_string()
                } else {
                    message.content.clone()
                }),
            );
        }
        Role::System | Role::User => {
            // User messages may carry image attachments: emit a content-parts
            // array (text part + one `image_url` data-URL part per image).
            // Images are only valid on user messages per the provider.
            let image_parts: Vec<serde_json::Value> = if message.role == Role::User {
                message
                    .attachments
                    .iter()
                    .filter(|att| att.kind == "image")
                    .map(|att| {
                        if let Some(file_id) = file_ids.get(&att.id) {
                            serde_json::json!({"type":"file","file_id":file_id})
                        } else {
                            serde_json::json!({
                                "type":"image_url",
                                "image_url":{"url":data_urls.get(&att.id)}
                            })
                        }
                    })
                    .collect()
            } else {
                Vec::new()
            };
            if image_parts.is_empty() {
                value.insert(
                    "content".to_string(),
                    serde_json::Value::String(message.content.clone()),
                );
            } else {
                let mut parts = Vec::new();
                if !message.content.is_empty() {
                    parts.push(serde_json::json!({
                        "type": "text",
                        "text": message.content,
                    }));
                }
                parts.extend(image_parts);
                value.insert("content".to_string(), serde_json::Value::Array(parts));
            }
        }
    }
    Ok(serde_json::Value::Object(value))
}

#[derive(Debug, Default)]
pub struct ChatCompletionAccumulator {
    content: String,
    reasoning: String,
    tool_calls: BTreeMap<usize, ChatToolCallBuilder>,
    usage: Option<Usage>,
    raw_usage: Option<serde_json::Value>,
    finish_reason: Option<FinishReason>,
    saw_done: bool,
}

#[derive(Debug, Default)]
struct ChatToolCallBuilder {
    id: Option<String>,
    name: Option<String>,
    arguments: String,
    started: bool,
    completed: bool,
}

impl ChatCompletionAccumulator {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push_sse_data(&mut self, data: &str) -> Result<bool> {
        let mut observer = crate::stream::NoopObserver;
        self.push_sse_data_observed(data, &mut observer)
    }

    pub fn push_sse_data_observed(
        &mut self,
        data: &str,
        observer: &mut dyn DeltaObserver,
    ) -> Result<bool> {
        if self.saw_done {
            return Err(CoreError::invalid(
                "Chat Completions emitted data after [DONE]",
            ));
        }
        if data.trim() == "[DONE]" {
            self.saw_done = true;
            if self.finish_reason.is_none() {
                self.finish_reason = Some(FinishReason::Stop);
            }
            // An interrupted generation stopped the current assistant turn
            // without authorizing its tools. Chat Completions has no separate
            // `arguments.done` event, so a tool-call builder cannot be
            // distinguished from a call whose JSON was cut off.  Do not
            // promote such builders to completed calls: doing so would make
            // the runtime prepare/commit an invocation that never finished.
            if permits_tool_completion(self.finish_reason) {
                self.complete_tool_calls(observer);
            }
            let permits_empty = matches!(
                self.finish_reason,
                Some(
                    FinishReason::ContentFilter
                        | FinishReason::Aborted
                        | FinishReason::InsufficientSystemResource
                )
            );
            if !permits_empty
                && self.content.is_empty()
                && self.reasoning.is_empty()
                && self.tool_calls.is_empty()
            {
                return Err(CoreError::provider(
                    None,
                    Some("empty_response".into()),
                    "model returned a completed response with no content",
                ));
            }
            observer.on_event(ModelStreamEvent::Finished {
                reason: self.finish_reason,
            });
            return Ok(true);
        }

        let value: serde_json::Value = serde_json::from_str(data.trim()).map_err(|error| {
            CoreError::Serialization(format!("bad Chat Completions chunk: {error}"))
        })?;
        observer.on_event(ModelStreamEvent::ResponseStreamEvent {
            event_type: "chat.completion.chunk".to_string(),
            response_id: None,
            provider_model: None,
            sequence_number: None,
            sequence_gap: None,
            item_id: value
                .get("id")
                .and_then(serde_json::Value::as_str)
                .map(str::to_string),
            item_type: None,
            delta_chars: None,
        });

        if let Some(usage) = value.get("usage").filter(|usage| !usage.is_null()) {
            let parsed = parse_chat_usage(usage);
            self.usage = Some(parsed);
            self.raw_usage = Some(usage.clone());
            observer.on_usage(parsed, usage);
        }

        // Typed fast path: canonical chunks parse into the async-openai stream
        // types, whose delta carries the relay-compatible `reasoning_content`
        // extension (upstream SDK types silently drop it — this fork keeps it).
        // Non-canonical chunks (unknown finish_reason variants, exotic usage
        // shapes) fall back to the permissive hand-rolled projection below.
        if let Ok(chunk) =
            serde_json::from_value::<sdk::CreateChatCompletionStreamResponse>(value.clone())
        {
            let raw_choices =
                value.get("choices").and_then(serde_json::Value::as_array);
            for (choice_index, choice) in chunk.choices.iter().enumerate() {
                if let Some(text) = choice
                    .delta
                    .reasoning_content
                    .as_deref()
                    .filter(|text| !text.is_empty())
                {
                    self.reasoning.push_str(text);
                    observer.on_event(ModelStreamEvent::ReasoningDelta {
                        text: text.to_string(),
                    });
                }
                if let Some(text) = choice.delta.content.as_deref().filter(|text| !text.is_empty())
                {
                    self.content.push_str(text);
                    observer.on_event(ModelStreamEvent::ContentDelta {
                        text: text.to_string(),
                    });
                }
                for tool_call in choice.delta.tool_calls.iter().flatten() {
                    self.push_tool_call_sdk(tool_call, observer)?;
                }
                if let Some(reason) = raw_choices
                    .and_then(|choices| choices.get(choice_index))
                    .and_then(|raw| raw.get("finish_reason"))
                    .and_then(serde_json::Value::as_str)
                {
                    // Permissive: non-standard finish_reason variants
                    // (aborted, provider-specific) must not fail the chunk.
                    self.finish_reason = Some(map_finish_reason(reason)?);
                }
            }
            if let Some(usage) = value.get("usage").filter(|usage| !usage.is_null()) {
                let parsed = parse_chat_usage(usage);
                self.usage = Some(parsed);
                self.raw_usage = Some(usage.clone());
                observer.on_usage(parsed, usage);
            }
            return Ok(false);
        }

        if let Some(choices) = value.get("choices").and_then(serde_json::Value::as_array) {
            for choice in choices {
                let delta = choice.get("delta").cloned().unwrap_or_default();
                if let Some(text) = delta
                    .get("reasoning_content")
                    .and_then(serde_json::Value::as_str)
                    .filter(|text| !text.is_empty())
                {
                    self.reasoning.push_str(text);
                    observer.on_event(ModelStreamEvent::ReasoningDelta {
                        text: text.to_string(),
                    });
                }
                if let Some(text) = delta
                    .get("content")
                    .and_then(serde_json::Value::as_str)
                    .filter(|text| !text.is_empty())
                {
                    self.content.push_str(text);
                    observer.on_event(ModelStreamEvent::ContentDelta {
                        text: text.to_string(),
                    });
                }
                if let Some(tool_calls) = delta
                    .get("tool_calls")
                    .and_then(serde_json::Value::as_array)
                {
                    for tool_call in tool_calls {
                        self.push_tool_call(tool_call, observer)?;
                    }
                }
                if let Some(reason) = choice
                    .get("finish_reason")
                    .and_then(serde_json::Value::as_str)
                {
                    self.finish_reason = Some(map_finish_reason(reason)?);
                }
            }
        }
        Ok(false)
    }

    fn push_tool_call(
        &mut self,
        value: &serde_json::Value,
        observer: &mut dyn DeltaObserver,
    ) -> Result<()> {
        let index = value
            .get("index")
            .and_then(serde_json::Value::as_u64)
            .ok_or_else(|| CoreError::invalid("tool call delta is missing index"))?
            as usize;
        let builder = self.tool_calls.entry(index).or_default();
        if let Some(id) = value.get("id").and_then(serde_json::Value::as_str) {
            builder.id = Some(id.to_string());
        }
        let function = value.get("function").cloned().unwrap_or_default();
        if let Some(name) = function.get("name").and_then(serde_json::Value::as_str) {
            builder.name = Some(name.to_string());
        }
        if !builder.started {
            if let Some(name) = builder.name.clone() {
                builder.started = true;
                observer.on_event(ModelStreamEvent::ToolCallStarted {
                    index,
                    id: builder.id.clone(),
                    name,
                });
            }
        }
        let fragment = function
            .get("arguments")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        if !fragment.is_empty() {
            builder.arguments.push_str(fragment);
            observer.on_event(ModelStreamEvent::ToolArgumentsDelta {
                index,
                delta: fragment.to_string(),
            });
        }
        Ok(())
    }

    /// Typed counterpart of [`Self::push_tool_call`] fed from the async-openai
    /// stream chunk types.
    fn push_tool_call_sdk(
        &mut self,
        value: &sdk::ChatCompletionMessageToolCallChunk,
        observer: &mut dyn DeltaObserver,
    ) -> Result<()> {
        let index = value.index as usize;
        let builder = self.tool_calls.entry(index).or_default();
        if let Some(id) = &value.id {
            builder.id = Some(id.clone());
        }
        let function = value.function.as_ref();
        if let Some(name) = function.and_then(|function| function.name.as_deref()) {
            builder.name = Some(name.to_string());
        }
        if !builder.started {
            if let Some(name) = builder.name.clone() {
                builder.started = true;
                observer.on_event(ModelStreamEvent::ToolCallStarted {
                    index,
                    id: builder.id.clone(),
                    name,
                });
            }
        }
        let fragment = function
            .and_then(|function| function.arguments.as_deref())
            .unwrap_or("");
        if !fragment.is_empty() {
            builder.arguments.push_str(fragment);
            observer.on_event(ModelStreamEvent::ToolArgumentsDelta {
                index,
                delta: fragment.to_string(),
            });
        }
        Ok(())
    }

    fn complete_tool_calls(&mut self, observer: &mut dyn DeltaObserver) {
        for (index, builder) in &mut self.tool_calls {
            if builder.completed {
                continue;
            }
            let id = builder
                .id
                .clone()
                .unwrap_or_else(|| format!("call_stream_{index}"));
            let name = builder.name.clone().unwrap_or_else(|| "tool".to_string());
            let arguments = parse_tool_arguments(&builder.arguments);
            builder.completed = true;
            observer.on_event(ModelStreamEvent::ToolCallCompleted {
                index: *index,
                id,
                name,
                arguments,
            });
        }
    }

    pub fn finish(self) -> Result<Response> {
        if !self.saw_done {
            return Err(CoreError::other(
                "Chat Completions stream ended without [DONE]",
            ));
        }
        let mut output_items = Vec::new();
        if !self.reasoning.is_empty() {
            output_items.push(ResponseOutputItem::Reasoning {
                id: None,
                content: self.reasoning,
                signature: None,
                responses_replay: None,
            });
        }
        // There is no explicit tool-call completion event in this protocol.
        // Interrupted terminals invalidate buffered calls; retain
        // text/reasoning without promoting rejected or incomplete
        // arguments into executable invocations. Runtime decides recovery.
        if permits_tool_completion(self.finish_reason) {
            for (index, builder) in self.tool_calls {
                output_items.push(ResponseOutputItem::FunctionCall {
                    call_id: builder.id.unwrap_or_else(|| format!("call_stream_{index}")),
                    name: builder.name.unwrap_or_else(|| "tool".to_string()),
                    arguments: if builder.arguments.trim().is_empty() {
                        "{}".to_string()
                    } else {
                        builder.arguments
                    },
                });
            }
        }
        if !self.content.is_empty() || output_items.is_empty() {
            output_items.push(ResponseOutputItem::Message {
                role: "assistant".to_string(),
                content: self.content,
            });
        }
        Ok(Response::from_parts(
            output_items,
            self.finish_reason,
            self.usage,
            self.raw_usage,
        ))
    }
}

fn parse_tool_arguments(raw: &str) -> serde_json::Value {
    if raw.trim().is_empty() {
        return serde_json::json!({});
    }
    serde_json::from_str(raw).unwrap_or_else(|error| {
        serde_json::json!({
            "__invalid_tool_arguments__": true,
            "raw": raw,
            "parse_error": error.to_string(),
        })
    })
}

// Both semantic completion events and the returned projection must obey the
// same Chat boundary. This protocol has no separate arguments.done authority.
fn permits_tool_completion(reason: Option<FinishReason>) -> bool {
    !matches!(
        reason,
        Some(
            FinishReason::Length
                | FinishReason::ContentFilter
                | FinishReason::Aborted
                | FinishReason::InsufficientSystemResource
        )
    )
}

fn map_finish_reason(reason: &str) -> Result<FinishReason> {
    match reason {
        "stop" => Ok(FinishReason::Stop),
        "tool_calls" => Ok(FinishReason::ToolCalls),
        "length" => Ok(FinishReason::Length),
        "content_filter" => Ok(FinishReason::ContentFilter),
        "aborted" => Ok(FinishReason::Aborted),
        "insufficient_system_resource" => Ok(FinishReason::InsufficientSystemResource),
        other => Err(CoreError::provider(
            None,
            Some(other.to_string()),
            format!("model stopped with unsupported finish reason: {other}"),
        )),
    }
}

/// Parse Chat Completions usage, including DeepSeek cache and reasoning buckets.
/// Responses API usage uses a different wire shape and must not call this parser.
pub fn parse_chat_usage(value: &serde_json::Value) -> Usage {
    let prompt_tokens = value
        .get("prompt_tokens")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0) as u32;
    let cache_hit = value
        .get("prompt_tokens_details")
        .and_then(|details| details.get("cached_tokens"))
        .or_else(|| value.get("prompt_cache_hit_tokens"))
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0) as u32;
    let cache_miss = value
        .get("prompt_cache_miss_tokens")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or_else(|| prompt_tokens.saturating_sub(cache_hit) as u64)
        as u32;
    let completion_tokens = value
        .get("completion_tokens")
        .and_then(serde_json::Value::as_u64)
        .unwrap_or(0) as u32;
    Usage {
        // DeepSeek reports prompt_tokens as the complete input, including
        // cached input. Cache hit/miss are separate accounting dimensions and
        // must not be subtracted from the context-window measurement.
        prompt_tokens,
        completion_tokens,
        reasoning_tokens: value
            .get("completion_tokens_details")
            .and_then(|details| details.get("reasoning_tokens"))
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(0) as u32,
        total_tokens: value
            .get("total_tokens")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or((prompt_tokens + completion_tokens) as u64) as u32,
        prompt_cache_hit_tokens: cache_hit,
        prompt_cache_miss_tokens: cache_miss,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deepagent_core::message::MessageAttachment;

    #[test]
    fn chat_wire_materializes_user_image_attachment() {
        let mut request = ChatCompletionRequest::new(
            "deepseek-flash",
            vec![
                Message::user("look at this").with_attachments(vec![MessageAttachment {
                    sha256: None,
                    id: "att_1".into(),
                    kind: "image".into(),
                    media_type: Some("image/png".into()),
                    path: None,
                }]),
            ],
        );
        request.attachment_data_urls.insert(
            "att_1".to_string(),
            "data:image/png;base64,AAAA".to_string(),
        );
        let json = serde_json::to_value(&request).unwrap();
        let content = &json["messages"][0]["content"];
        assert!(content.is_array(), "image → content parts array");
        assert_eq!(content[0]["type"], "text");
        assert_eq!(content[1]["type"], "image_url");
        assert_eq!(content[1]["image_url"]["url"], "data:image/png;base64,AAAA");
    }

    #[test]
    fn chat_wire_keeps_string_content_without_images() {
        let request = ChatCompletionRequest::new("deepseek-flash", vec![Message::user("plain")]);
        let json = serde_json::to_value(&request).unwrap();
        assert_eq!(json["messages"][0]["content"], "plain");
    }

    #[test]
    fn chat_wire_serializes_supported_response_format() {
        let request = ChatCompletionRequest::new("deepseek-flash", vec![Message::user("json")])
            .with_response_format(serde_json::json!({"type":"json_object"}));
        let json = serde_json::to_value(request).unwrap();
        assert_eq!(
            json["response_format"],
            serde_json::json!({"type":"json_object"})
        );
    }

    #[test]
    fn h146_user_identity_utf8_byte_limit_applies_to_validation_and_serialization() {
        for (value, valid) in [
            ("x".repeat(512), true),
            ("界".repeat(170) + "ab", true),
            ("x".repeat(513), false),
            ("界".repeat(171), false),
        ] {
            let mut request =
                ChatCompletionRequest::new("deepseek-flash", vec![Message::user("fixture")]);
            request.user = Some(value);
            assert_eq!(request.validate().is_ok(), valid);
            assert_eq!(serde_json::to_value(request).is_ok(), valid);
        }
    }

    #[test]
    fn chat_request_validation_rejects_invalid_function_schema_before_wire() {
        let request = ChatCompletionRequest::new("deepseek-flash", vec![Message::user("hi")])
            .with_tools(vec![ToolSchema::function(
                "invalid",
                "invalid",
                serde_json::Value::Null,
            )]);
        assert!(request.validate().is_err());
    }
    use crate::stream::{DeltaObserver, ModelStreamEvent};
    use crate::{FinishReason, ToolSchema, Usage};
    use deepagent_core::message::{Message, ToolCall};

    #[test]
    fn serializes_deepseek_thinking_request_and_reasoning_passback() {
        let request = ChatCompletionRequest::new(
            "deepseek-v4-pro",
            vec![
                Message::system("Follow the policy."),
                Message::assistant("")
                    .with_reasoning("I should inspect the file first.")
                    .with_tool_calls(vec![ToolCall {
                        id: "call-1".into(),
                        name: "read_file".into(),
                        arguments: serde_json::json!({"path": "README.md"}),
                    }]),
                Message::tool_result("call-1", "file contents"),
                Message::user("Continue."),
            ],
        )
        .with_reasoning_effort(ReasoningEffort::High)
        .with_tools(vec![ToolSchema::function(
            "read_file",
            "Read a file",
            serde_json::json!({"type": "object"}),
        )])
        .streaming();

        let json = serde_json::to_value(&request).unwrap();
        assert_eq!(json["model"], "deepseek-v4-pro");
        assert_eq!(json["stream"], true);
        assert_eq!(json["stream_options"]["include_usage"], true);
        assert_eq!(json["thinking"]["type"], "enabled");
        assert_eq!(json["reasoning_effort"], "high");
        assert_eq!(json["messages"][1]["role"], "assistant");
        assert_eq!(
            json["messages"][1]["reasoning_content"],
            "I should inspect the file first."
        );
        assert_eq!(
            json["messages"][1]["tool_calls"][0]["function"]["arguments"],
            "{\"path\":\"README.md\"}"
        );
        assert_eq!(json["messages"][2]["role"], "tool");
        assert_eq!(json["messages"][2]["tool_call_id"], "call-1");
    }

    #[test]
    fn none_reasoning_disables_thinking_without_serializing_effort() {
        let request = ChatCompletionRequest::new("deepseek-v4-flash", vec![Message::user("hi")])
            .with_reasoning_effort(ReasoningEffort::None);

        let json = serde_json::to_value(&request).unwrap();
        assert_eq!(json["thinking"]["type"], "disabled");
        assert!(json.get("reasoning_effort").is_none());
    }

    #[test]
    fn serializes_supported_reasoning_efforts() {
        for effort in [
            ReasoningEffort::Low,
            ReasoningEffort::High,
            ReasoningEffort::Max,
        ] {
            let request =
                ChatCompletionRequest::new("deepseek-v4-flash", vec![Message::user("hi")])
                    .with_reasoning_effort(effort);

            let json = serde_json::to_value(&request).unwrap();
            assert_eq!(json["thinking"]["type"], "enabled");
            assert_eq!(json["reasoning_effort"], effort.label());
            request.validate().unwrap();
        }
    }

    #[test]
    fn accumulates_reasoning_content_and_parallel_tool_call_fragments() {
        let mut accumulator = ChatCompletionAccumulator::new();
        let mut observer = RecordingObserver::default();
        for payload in [
            r#"{"choices":[{"delta":{"reasoning_content":""},"finish_reason":null}]}"#
                .to_string(),
            r#"{"choices":[{"delta":{"reasoning_content":"think ","content":null},"finish_reason":null}]}"#
                .to_string(),
            r#"{"choices":[{"delta":{"reasoning_content":"first","content":"answer "},"finish_reason":null},{"delta":{"content":"now"},"finish_reason":null}]}"#
                .to_string(),
            serde_json::json!({
                "choices": [{
                    "delta": {
                        "tool_calls": [
                            {"index": 0, "id": "call-a", "type": "function", "function": {"name": "search", "arguments": "{\"q\":"}},
                            {"index": 1, "id": "call-b", "type": "function", "function": {"name": "read", "arguments": "{\"p\":"}}
                        ]
                    },
                    "finish_reason": null
                }]
            })
            .to_string(),
            serde_json::json!({
                "choices": [
                    {"delta": {"tool_calls": [{"index": 0, "function": {"arguments": "\"rust\"}"}}]}, "finish_reason": null},
                    {"delta": {"tool_calls": [{"index": 1, "function": {"arguments": "\"a\"}"}}]}, "finish_reason": "tool_calls"}
                ]
            })
            .to_string(),
            r#"{"usage":{"prompt_tokens":10,"completion_tokens":7,"prompt_tokens_details":{"cached_tokens":3},"completion_tokens_details":{"reasoning_tokens":4}},"choices":[]}"#
                .to_string(),
            "[DONE]".to_string(),
        ] {
            accumulator
                .push_sse_data_observed(&payload, &mut observer)
                .unwrap();
        }

        let response = accumulator.finish().unwrap();
        assert_eq!(response.output_text_projection(), "answer now");
        assert_eq!(
            response.reasoning_text_projection().as_deref(),
            Some("think first")
        );
        assert_eq!(response.finish_reason, Some(FinishReason::ToolCalls));
        assert_eq!(
            response.usage,
            Some(Usage {
                prompt_tokens: 10,
                completion_tokens: 7,
                reasoning_tokens: 4,
                total_tokens: 17,
                prompt_cache_hit_tokens: 3,
                prompt_cache_miss_tokens: 7,
            })
        );
        let calls = response.tool_invocations_from_items();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].0, "call-a");
        assert_eq!(calls[0].2, serde_json::json!({"q": "rust"}));
        assert_eq!(calls[1].0, "call-b");
        assert_eq!(calls[1].2, serde_json::json!({"p": "a"}));
        assert!(observer.events.iter().any(
            |event| matches!(event, ModelStreamEvent::ReasoningDelta { text } if text == "think ")
        ));
    }

    #[test]
    fn requires_done_sentinel_and_rejects_unknown_finish_reason() {
        let mut accumulator = ChatCompletionAccumulator::new();
        accumulator
            .push_sse_data(
                r#"{"choices":[{"delta":{"content":"x"},"finish_reason":"future_unknown_reason"}]}"#,
            )
            .expect_err("unknown reason must still be surfaced as a provider failure");

        let mut closed = ChatCompletionAccumulator::new();
        closed
            .push_sse_data(r#"{"choices":[{"delta":{"content":"x"},"finish_reason":"stop"}]}"#)
            .unwrap();
        let error = closed.finish().unwrap_err();
        assert!(error.to_string().contains("[DONE]"));
    }

    #[test]
    fn maps_top_level_cache_hit_and_miss_usage() {
        let mut accumulator = ChatCompletionAccumulator::new();
        accumulator
            .push_sse_data(
                r#"{"choices":[{"delta":{"content":"ok"},"finish_reason":"stop"}],"usage":{"prompt_tokens":9,"completion_tokens":5,"prompt_cache_hit_tokens":4,"prompt_cache_miss_tokens":5,"completion_tokens_details":{"reasoning_tokens":2}}}"#,
            )
            .unwrap();
        accumulator.push_sse_data("[DONE]").unwrap();

        let response = accumulator.finish().unwrap();
        assert_eq!(
            response.usage,
            Some(Usage {
                prompt_tokens: 9,
                completion_tokens: 5,
                reasoning_tokens: 2,
                total_tokens: 14,
                prompt_cache_hit_tokens: 4,
                prompt_cache_miss_tokens: 5,
            })
        );
        assert_eq!(
            response.raw_usage.as_ref().unwrap()["prompt_cache_hit_tokens"],
            4
        );
    }

    #[test]
    fn length_terminal_drops_unfinished_tool_calls_but_keeps_text() {
        let mut accumulator = ChatCompletionAccumulator::new();
        let mut observer = RecordingObserver::default();
        accumulator
            .push_sse_data_observed(
                r#"{"choices":[{"delta":{"content":"partial","tool_calls":[{"index":0,"id":"cut","type":"function","function":{"name":"write_file","arguments":""}}]},"finish_reason":null}]}"#,
                &mut observer,
            )
            .unwrap();
        accumulator
            .push_sse_data_observed(
                r#"{"choices":[{"delta":{},"finish_reason":"length"}]}"#,
                &mut observer,
            )
            .unwrap();
        accumulator.push_sse_data("[DONE]").unwrap();

        let response = accumulator.finish().unwrap();
        assert_eq!(response.finish_reason, Some(FinishReason::Length));
        assert_eq!(response.output_text_projection(), "partial");
        assert!(response.tool_invocations_from_items().is_empty());
        assert!(!observer
            .events
            .iter()
            .any(|event| matches!(event, ModelStreamEvent::ToolCallCompleted { .. })));
    }

    #[derive(Default)]
    struct RecordingObserver {
        events: Vec<ModelStreamEvent>,
    }

    impl DeltaObserver for RecordingObserver {
        fn on_event(&mut self, event: ModelStreamEvent) {
            self.events.push(event);
        }
    }
}
