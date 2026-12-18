//! Chat domain request and typed SDK semantic projection. The SDK owns wire encoding/decoding.
use crate::{
    chat::{validate_function_tool_schemas, ReasoningEffort, ThinkingToggle, ToolSchema},
    stream::{DeltaObserver, ModelStreamEvent},
    FinishReason, Response, Usage,
};
use async_openai::types::chat as sdk;
use deepagent_core::{
    error::{CoreError, Result},
    message::{Message, Role},
};
use serde::{Serialize, Serializer};
use std::collections::BTreeMap;
mod accumulator;
mod request;
pub use accumulator::ChatCompletionAccumulator;
#[cfg(test)]
mod tests;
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
    /// SDK Chat response format.
    pub response_format: Option<serde_json::Value>,
    /// Explicit end-user identity, serialized using the SDK user field.
    pub user: Option<String>,
    pub top_logprobs: Option<u8>,
    /// Attachment id → base64 data URL, resolved by the caller that owns
    /// attachment storage (materialized into `image_url` content parts).
    pub attachment_data_urls: BTreeMap<String, String>,
    /// Explicit SDK file identities; durable history keeps only
    /// local attachment references.
    pub image_file_ids: BTreeMap<String, String>,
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
            top_logprobs: None,
            attachment_data_urls: BTreeMap::new(),
            image_file_ids: BTreeMap::new(),
        }
    }

    pub fn streaming(mut self) -> Self {
        self.stream = true;
        self
    }

    pub fn with_reasoning_effort(mut self, effort: ReasoningEffort) -> Self {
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
        crate::protocol::validate_sampling(self.temperature, self.top_p, 2.0)?;
        crate::protocol::validate_top_logprobs(self.top_logprobs)?;
        self.validate_tool_choice()?;
        self.validate_image_roles()?;
        self.validate_image_references()?;
        if let Some(value) = &self.response_format {
            normalize_response_format(value)?;
        }
        if self.tools.iter().any(|tool| tool.kind != "function") {
            return Err(CoreError::invalid(
                "Chat Completions supports function tools only",
            ));
        }
        validate_function_tool_schemas(&self.tools)?;
        Ok(())
    }

    fn validate_tool_choice(&self) -> Result<()> {
        crate::tool_choice::validate_chat_tool_choice(self.tool_choice.as_ref(), &self.tools)?;
        if let Some(value) = &self.tool_choice {
            serde_json::from_value::<sdk::ChatCompletionToolChoiceOption>(value.clone())
                .map_err(|_| CoreError::invalid("invalid SDK Chat tool choice"))?;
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
        if self
            .image_file_ids
            .iter()
            .any(|(id, file_id)| !image_ids.contains(id.as_str()) || file_id.trim().is_empty())
        {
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

impl Serialize for ChatCompletionRequest {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        self.serialize_with_effort(
            serializer,
            self.reasoning_effort.map(ReasoningEffort::label),
        )
    }
}
impl ChatCompletionRequest {
    pub(crate) fn serialize_with_effort<S: Serializer>(
        &self,
        serializer: S,
        effort: Option<&str>,
    ) -> std::result::Result<S::Ok, S::Error> {
        request::project(self, effort, self.thinking.as_ref())
            .map_err(serde::ser::Error::custom)?
            .serialize(serializer)
    }
    pub(crate) fn project(
        &self,
        effort: Option<&str>,
        thinking: Option<&ThinkingToggle>,
    ) -> Result<sdk::CreateChatCompletionRequest> {
        request::project(self, effort, thinking)
    }
}
pub(crate) fn normalize_response_format(value: &serde_json::Value) -> Result<serde_json::Value> {
    if value["type"] == "json_schema" {
        let schema = value["json_schema"]
            .as_object()
            .ok_or_else(|| CoreError::invalid("invalid Chat json_schema"))?;
        crate::protocol::validate_named_schema(schema)?;
    }
    let typed: sdk::ResponseFormat = serde_json::from_value(value.clone())
        .map_err(|_| CoreError::invalid("invalid SDK Chat response format"))?;
    Ok(serde_json::to_value(typed)?)
}
pub(crate) fn chat_tools_to_wire(tools: &[ToolSchema]) -> Result<Vec<serde_json::Value>> {
    request::project_tools(tools)?
        .into_iter()
        .map(|tool| Ok(serde_json::to_value(tool)?))
        .collect()
}
/// Compatibility utility for the independent Canvas provider adapter.
/// Harness inference receives SDK-decoded CompletionUsage and never calls this parser.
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
