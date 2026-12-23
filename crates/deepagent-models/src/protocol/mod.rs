//! Wire protocol factory (plan §5).
//!
//! `codec_for` is the single production dispatch point from a `WireMode` to
//! its complete codec: preparation, encoding, sending and semantic decoding.
//! `ModelClient` owns shared transport and delegates protocol behavior here.

use deepagent_core::error::{CoreError, Result};

use std::sync::{atomic::AtomicBool, Arc};

use crate::chat::{ReasoningEffort, Response, ResponseRequest};
use crate::client::{response_to_chat_completion, ModelClient, WireMode};
use crate::stream::DeltaObserver;
use crate::tokenizer::TokenMetering;
use crate::ToolSchema;

pub(crate) fn validate_sampling(
    temperature: Option<f32>,
    top_p: Option<f32>,
    top_logprobs: Option<u8>,
    mode: WireMode,
) -> Result<()> {
    let max_temperature = match mode {
        WireMode::Messages => {
            if top_logprobs.is_some() {
                return Err(CoreError::invalid(
                    "top_logprobs is unsupported by Messages",
                ));
            }
            1.0
        }
        WireMode::ChatCompletions | WireMode::Responses => {
            validate_top_logprobs(top_logprobs)?;
            2.0
        }
    };
    if temperature.is_some_and(|t| !(0.0..=max_temperature).contains(&t)) {
        return Err(CoreError::invalid("temperature outside supported range"));
    }
    if top_p.is_some_and(|p| !(0.0..=1.0).contains(&p)) {
        return Err(CoreError::invalid("top_p must be between 0 and 1"));
    }
    Ok(())
}

pub(crate) fn validate_top_logprobs(value: Option<u8>) -> Result<()> {
    if value.is_some_and(|v| v > 20) {
        return Err(CoreError::invalid("top_logprobs must be between 0 and 20"));
    }
    Ok(())
}

type FormatObject = serde_json::Map<String, serde_json::Value>;

/// Read the common format-only envelope without silently dropping other keys.
pub(crate) fn text_format(text: &serde_json::Value) -> Result<&FormatObject> {
    text.as_object()
        .filter(|object| object.len() == 1)
        .and_then(|object| object.get("format"))
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| CoreError::invalid("expected only a text.format object"))
}

/// Chat and Responses share the named structured output format.
pub(crate) fn validate_named_format(format: &FormatObject) -> Result<()> {
    match format.get("type").and_then(serde_json::Value::as_str) {
        Some("text" | "json_object") if format.len() == 1 => Ok(()),
        Some("json_schema") => validate_named_schema(format),
        _ => Err(CoreError::invalid(
            "unsupported text.format for this protocol",
        )),
    }
}

pub(crate) fn validate_named_schema(format: &FormatObject) -> Result<()> {
    if !format.contains_key("name") {
        return Err(CoreError::invalid("json_schema requires a name"));
    }
    validate_json_schema(format)
}

fn validate_json_schema(format: &FormatObject) -> Result<()> {
    if format
        .get("name")
        .is_some_and(|v| v.as_str().is_none_or(|s| s.trim().is_empty()))
        || !format
            .get("schema")
            .is_some_and(serde_json::Value::is_object)
        || format.get("strict").is_some_and(|v| !v.is_boolean())
        || format.get("description").is_some_and(|v| !v.is_string())
        || format.keys().any(|key| {
            !matches!(
                key.as_str(),
                "type" | "name" | "schema" | "description" | "strict"
            )
        })
    {
        return Err(CoreError::invalid("invalid structured output schema"));
    }
    Ok(())
}

/// Wire representations supported by the locked SDKs. A usable upload
/// endpoint does not imply that an inference request accepts its file IDs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FilesApi {
    OpenAi,
    MessagesBeta,
}

pub(crate) struct MediaContract {
    pub files: FilesApi,
    pub image_file_ids: bool,
    pub tool_images: bool,
}

impl MediaContract {
    pub fn validate(&self, request: &ResponseRequest) -> Result<()> {
        if !self.image_file_ids && !request.image_file_ids.is_empty() {
            return Err(CoreError::invalid(
                "image file IDs are unsupported on this route",
            ));
        }
        if request
            .image_file_ids
            .values()
            .any(|id| !crate::file_references::valid_file_id(id))
        {
            return Err(CoreError::invalid(
                "image_file_reference_invalid: invalid provider file reference",
            ));
        }
        if !self.tool_images
            && request.input.iter().any(|item| {
                matches!(item,
                crate::ResponseInputItem::FunctionCallOutput { output, .. }
                | crate::ResponseInputItem::CustomToolCallOutput { output, .. }
                if output.attachments().next().is_some())
            })
        {
            return Err(CoreError::invalid(
                "image_input_tool_output_unsupported: this protocol cannot encode images in tool results",
            ));
        }
        Ok(())
    }
}

/// Protocol-specific behaviour behind one `WireMode`.
#[async_trait::async_trait]
pub(crate) trait WireCodec: Send + Sync {
    // Stable Chat and Messages SDKs accept a leading function catalog.
    fn tool_contract(&self, mut policy: crate::ToolProtocol) -> crate::ToolProtocol {
        policy.native_search = false;
        policy.namespaces = false;
        policy.messages_tool_reference = false;
        policy.tool_update = Some(crate::ToolUpdate::LeadingOnly);
        policy
    }

    /// Stable protocol name for logs and diagnostics.
    fn name(&self) -> &'static str;

    /// Path to the argument schema within the SDK's function tool.
    fn parameter_path(&self) -> &'static str;

    /// The registry validates published tools. Direct SDK requests enter here
    /// too, before either a capability snapshot or the actual request is built.
    fn validate_tools(&self, tools: &[ToolSchema]) -> Result<()> {
        let mut names = std::collections::BTreeSet::new();
        for (index, tool) in tools.iter().enumerate() {
            let name = &tool.function.name;
            if tool.kind == "function" {
                deepagent_tools::validate_tool_name(name).map_err(|e| {
                    CoreError::invalid(format!("{} tools[{index}]: {e}", self.name()))
                })?;
                deepagent_tools::validate_tool_schema(name, &tool.function.parameters).map_err(
                    |e| {
                        CoreError::invalid(format!(
                            "{} tools[{index}].{}: {e}",
                            self.name(),
                            self.parameter_path()
                        ))
                    },
                )?;
            } else {
                self.validate_native_tool(index, tool)?;
                if tool.kind != "custom" {
                    continue;
                }
            }
            if !names.insert(name) {
                return Err(CoreError::invalid(format!(
                    "tools[{index}]: duplicate tool name"
                )));
            }
        }
        Ok(())
    }

    fn validate_native_tool(&self, index: usize, _: &ToolSchema) -> Result<()> {
        Err(CoreError::invalid(format!(
            "{} tools[{index}]: only function tools are supported",
            self.name()
        )))
    }

    /// Serialize tools into this protocol's tool vocabulary.
    fn project_tools(
        &self,
        client: &ModelClient,
        tools: &[ToolSchema],
        policy: crate::ToolProtocol,
    ) -> Result<Vec<serde_json::Value>>;

    fn tool_kind<'a>(&self, schema: &'a serde_json::Value) -> Result<&'a str> {
        schema
            .get("type")
            .and_then(serde_json::Value::as_str)
            .ok_or_else(|| deepagent_core::error::CoreError::invalid("wire schema has no kind"))
    }

    fn tool_name<'a>(&self, schema: &'a serde_json::Value) -> Option<&'a str> {
        schema
            .get("name")
            .or_else(|| schema.get("function")?.get("name"))
            .and_then(serde_json::Value::as_str)
    }

    /// Own request preparation and stream decoding; the host owns transport/cancellation.
    async fn stream(
        &self,
        client: &ModelClient,
        request: ResponseRequest,
        observer: &mut dyn DeltaObserver,
        cancel: Option<Arc<AtomicBool>>,
    ) -> Result<Response>;

    /// Restrict deployment declarations to what this codec can actually price.
    fn metering_contract(&self, metering: TokenMetering) -> TokenMetering;

    // No remote counter unless the codec supplies an SDK projection.
    async fn count_input(
        &self,
        _client: &ModelClient,
        _request: ResponseRequest,
    ) -> Result<Option<u32>> {
        Ok(None)
    }

    fn validate_image_role(&self, role: &str) -> Result<()>;

    fn media_contract(&self) -> MediaContract;

    fn supports_search_history(&self) -> bool {
        false
    }

    fn legacy_reasoning_default(
        &self,
        _capability: &crate::ModelCapability,
    ) -> Option<ReasoningEffort> {
        None
    }

    fn resolve_reasoning_effort(
        &self,
        capability: &crate::ModelCapability,
        requested: Option<ReasoningEffort>,
    ) -> Result<Option<ReasoningEffort>> {
        if capability.thinking.is_none() {
            Ok(requested)
        } else {
            capability.resolve_reasoning_effort(requested)
        }
    }

    /// Build the streaming request body for one prepared turn.
    fn encode_body(&self, client: &ModelClient, request: ResponseRequest) -> Result<String>;
}

mod chat;
mod messages;
mod responses;
use chat::ChatCompletionsCodec;
use messages::MessagesCodec;
pub(crate) use messages::{has_messages_references, project_messages_references};
#[cfg(test)]
pub(crate) use responses::request::response_input_items_to_wire;
#[cfg(test)]
pub(crate) use responses::request::response_tools_to_wire;
pub(crate) use responses::request::{check_search_budget, serialize as serialize_response_request};
pub(crate) use responses::validate_responses_wire;
use responses::ResponsesCodec;

static RESPONSES: ResponsesCodec = ResponsesCodec;
pub(crate) static CHAT_COMPLETIONS: ChatCompletionsCodec = ChatCompletionsCodec;
static MESSAGES: MessagesCodec = MessagesCodec;

/// DeepSeek Harness provider.ts:48-53: configured protocols select a complete implementation.
static PROTOCOLS: &[(WireMode, &dyn WireCodec)] = &[
    (WireMode::Responses, &RESPONSES),
    (WireMode::ChatCompletions, &CHAT_COMPLETIONS),
    (WireMode::Messages, &MESSAGES),
];

pub(crate) fn codec_for(mode: WireMode) -> &'static dyn WireCodec {
    PROTOCOLS
        .iter()
        .find(|(protocol, _)| *protocol == mode)
        .map(|(_, codec)| *codec)
        .expect("every WireMode must be registered in PROTOCOLS")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ToolSchema;
    use serde_json::json;

    #[test]
    fn each_wire_mode_resolves_to_a_named_codec() {
        assert_eq!(codec_for(WireMode::Responses).name(), "responses");
        assert_eq!(
            codec_for(WireMode::ChatCompletions).name(),
            "chat_completions"
        );
        assert_eq!(codec_for(WireMode::Messages).name(), "messages");
    }

    #[test]
    fn codec_tool_projection_matches_the_existing_serializers() {
        let client = ModelClient::new(
            std::sync::Arc::new(crate::MockTransport::default()),
            crate::ModelConfig::deepseek("synthetic"),
        );
        let tools = vec![ToolSchema::function(
            "read_file",
            "Read one file",
            json!({"type": "object", "properties": {}}),
        )];

        assert_eq!(
            codec_for(WireMode::Responses)
                .project_tools(&client, &tools, Default::default())
                .unwrap(),
            crate::chat::response_tools_to_wire(&tools).unwrap()
        );
        assert_eq!(
            codec_for(WireMode::ChatCompletions)
                .project_tools(&client, &tools, Default::default())
                .unwrap(),
            crate::chat_completions::chat_tools_to_wire(&tools).unwrap()
        );
    }
}
