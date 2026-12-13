//! Typed domain-to-SDK projection. SDK owns the complete Messages wire schema.
use crate::chat::{ResponseRequest, ToolSchema};
use anthropic_sdk::{
    CacheControlEphemeral, ContentBlockParam, Effort, ImageBlockParam, ImageSource,
    JsonOutputFormat, MessageContent, MessageCreateParams, MessageParam, Metadata, OutputConfig,
    SystemPrompt, TextBlockParam, ThinkingBlockParam, ThinkingConfig, Tool, ToolChoice,
    ToolResultBlockParam, ToolResultContent, ToolUnion, ToolUseBlockParam,
};
use deepagent_core::error::{CoreError, Result};
use deepagent_core::message::MessageAttachment;
use deepagent_core::response_item::ResponseItem;
use deepagent_core::tool_content::{ToolResultBody, ToolResultPart};
use serde_json::Value;
#[cfg(test)]
use serde_json::json;
use std::collections::{HashMap, HashSet};

#[cfg(test)]
pub(crate) fn project_request(
    request: &ResponseRequest,
    max_tokens: u32,
    wire_effort: Option<&str>,
    format: crate::thinking::ThinkingFormat,
) -> Result<MessageCreateParams> {
    project_request_with_auto(request, max_tokens, wire_effort, format, false, None)
}

pub(crate) fn project_request_with_auto(
    request: &ResponseRequest,
    max_tokens: u32,
    wire_effort: Option<&str>,
    format: crate::thinking::ThinkingFormat,
    auto_thinking: bool,
    cacheable_prefix: Option<usize>,
) -> Result<MessageCreateParams> {
    if request.top_logprobs.is_some() {
        return Err(invalid("top_logprobs is unsupported by Messages"));
    }
    if !request.image_file_ids.is_empty() {
        return Err(invalid("Responses file IDs are unsupported by Messages"));
    }
    let (mut systems, messages) = project_messages(request)?;
    if let Some(end) = cacheable_prefix {
        let suffix = systems[0].split_off(end);
        if !suffix.is_empty() {
            systems.insert(1, suffix);
        }
    }
    let mut body = MessageCreateParams {
        model: request.model.clone(),
        max_tokens: i64::from(max_tokens),
        messages,
        stream: Some(request.stream),
        system: (!systems.is_empty()).then(|| {
            SystemPrompt::Blocks(
                systems
                    .into_iter()
                    .enumerate()
                    .map(|(index, text)| TextBlockParam {
                        text,
                        cache_control: (index == 0 && cacheable_prefix.is_some())
                            .then(CacheControlEphemeral::default),
                        citations: None,
                        type_name: Some("text".into()),
                    })
                    .collect(),
            )
        }),
        temperature: request.temperature.map(f64::from),
        top_p: request.top_p.map(f64::from),
        metadata: request.user.clone().map(|user_id| Metadata {
            user_id: Some(user_id),
        }),
        tools: (!request.tools.is_empty())
            .then(|| project_tools(&request.tools))
            .transpose()?,
        tool_choice: request
            .tool_choice
            .as_ref()
            .map(messages_tool_choice)
            .transpose()?,
        ..Default::default()
    };
    let effort = wire_effort
        .filter(|_| request.reasoning_effort != Some(crate::ReasoningEffort::None))
        .filter(|_| format != crate::thinking::ThinkingFormat::Budget)
        .filter(|_| !(format == crate::thinking::ThinkingFormat::Adaptive && auto_thinking))
        .map(|value| match value {
            "low" => Ok(Effort::Low),
            "medium" => Ok(Effort::Medium),
            "high" => Ok(Effort::High),
            "max" => Ok(Effort::Max),
            _ => Err(invalid(
                "configured reasoning effort has no SDK representation",
            )),
        })
        .transpose()?;
    let output_format = request
        .text
        .as_ref()
        .map(|text| {
            let format = text
                .get("format")
                .ok_or_else(|| invalid("text configuration requires a format"))?;
            if format.get("type").and_then(Value::as_str) != Some("json_schema") {
                return Err(invalid("Messages output format requires json_schema"));
            }
            let schema = format
                .get("schema")
                .filter(|v| v.is_object())
                .ok_or_else(|| invalid("json_schema requires an object schema"))?;
            Ok(JsonOutputFormat {
                schema: schema.clone(),
                ..Default::default()
            })
        })
        .transpose()?;
    if effort.is_some() || output_format.is_some() {
        body.output_config = Some(OutputConfig {
            effort,
            format: output_format,
        });
    }
    if let Some(effort) = request.reasoning_effort {
        body.thinking = if effort == crate::ReasoningEffort::None {
            Some(ThinkingConfig::Disabled)
        } else {
            match format {
                crate::thinking::ThinkingFormat::Adaptive => Some(ThinkingConfig::Adaptive),
                crate::thinking::ThinkingFormat::Budget => Some(ThinkingConfig::Enabled {
                    budget_tokens: i64::from(crate::thinking::thinking_budget(
                        effort.into(),
                        max_tokens,
                    )?),
                }),
                crate::thinking::ThinkingFormat::EffortOnly => None,
                crate::thinking::ThinkingFormat::Enabled => {
                    return Err(invalid(
                        "enabled thinking requires an explicit budget configuration supported by the SDK",
                    ));
                }
            }
        };
    } else if format == crate::thinking::ThinkingFormat::Adaptive && auto_thinking {
        body.thinking = Some(ThinkingConfig::Adaptive);
    }
    Ok(body)
}

pub(crate) fn project_tools(tools: &[ToolSchema]) -> Result<Vec<ToolUnion>> {
    crate::chat::validate_function_tool_schemas(tools)?;
    tools
        .iter()
        .map(|tool| {
            if tool.kind != "function" {
                return Err(invalid("Messages supports function tool schemas only"));
            }
            Ok(ToolUnion::Custom(Tool {
                name: tool.function.name.clone(),
                description: Some(tool.function.description.clone()),
                input_schema: tool.function.parameters.clone(),
                cache_control: None,
                eager_input_streaming: None,
                strict: None,
                type_name: None,
            }))
        })
        .collect()
}

#[cfg(test)]
fn encode_request(
    request: &ResponseRequest,
    max_tokens: u32,
    wire_effort: Option<&str>,
) -> Result<String> {
    crate::client::request_body::encode(&project_request(
        request,
        max_tokens,
        wire_effort,
        crate::thinking::ThinkingFormat::Adaptive,
    )?)
}

fn messages_tool_choice(choice: &Value) -> Result<ToolChoice> {
    match choice {
        Value::String(value) if value == "auto" => Ok(ToolChoice::Auto {
            disable_parallel_tool_use: None,
        }),
        Value::String(value) if value == "none" => Ok(ToolChoice::None),
        Value::String(value) if value == "required" => Ok(ToolChoice::Any {
            disable_parallel_tool_use: None,
        }),
        Value::Object(value)
            if matches!(value.get("type").and_then(Value::as_str), Some("function")) =>
        {
            let name = value
                .get("name")
                .and_then(Value::as_str)
                .filter(|name| !name.is_empty())
                .ok_or_else(|| invalid("named Messages tool choice requires a name"))?;
            Ok(ToolChoice::Tool {
                name: name.to_owned(),
                disable_parallel_tool_use: None,
            })
        }
        _ => Err(invalid("unsupported Messages tool choice")),
    }
}

fn project_messages(request: &ResponseRequest) -> Result<(Vec<String>, Vec<MessageParam>)> {
    request.validate_image_roles(crate::WireMode::Messages)?;
    let mut systems = Vec::new();
    if let Some(instructions) = request
        .instructions
        .as_deref()
        .filter(|value| !value.is_empty())
    {
        systems.push(instructions.to_owned());
    }
    let mut messages = Vec::<MessageParam>::new();
    let mut pending_tool_ids = Vec::new();
    let mut index = 0;
    while index < request.input.len() {
        let item = &request.input[index];
        match item {
            ResponseItem::Message { role, content }
            | ResponseItem::InputMessage { role, content, .. } => {
                ensure_no_pending_tools(&pending_tool_ids)?;
                if deepagent_core::runtime_snapshot::RuntimeSnapshot::from_item(item).is_some() {
                    // Like Tianshu's user appendix, host updates stay at their
                    // original conversation boundary rather than changing the
                    // system head when the next snapshot is appended.
                    push_message(&mut messages, "user", text_block(content.clone()))?;
                } else if role == "system" {
                    if !content.is_empty() {
                        systems.push(content.clone());
                    }
                } else {
                    push_message(&mut messages, role, text_block(content.clone()))?;
                }
                if let ResponseItem::InputMessage { attachments, .. } = item {
                    for attachment in attachments {
                        push_message(&mut messages, role, image_block(request, attachment)?)?;
                    }
                }
            }
            ResponseItem::Reasoning {
                content, signature, ..
            } => {
                ensure_no_pending_tools(&pending_tool_ids)?;
                push_message(
                    &mut messages,
                    "assistant",
                    ContentBlockParam::Thinking(ThinkingBlockParam {
                        thinking: content.clone(),
                        signature: signature.clone().unwrap_or_default(),
                    }),
                )?;
            }
            ResponseItem::FunctionCall {
                call_id,
                name,
                arguments,
            } => {
                let input: Value = serde_json::from_str(arguments)
                    .map_err(|_| invalid("Messages function arguments must be valid JSON"))?;
                if !input.is_object() {
                    return Err(invalid("Messages function arguments must be a JSON object"));
                }
                pending_tool_ids.push(call_id.clone());
                push_message(
                    &mut messages,
                    "assistant",
                    ContentBlockParam::ToolUse(ToolUseBlockParam {
                        id: call_id.clone(),
                        name: name.clone(),
                        input,
                        cache_control: None,
                    }),
                )?;
            }
            ResponseItem::CustomToolCall { .. } | ResponseItem::CustomToolCallOutput { .. } => {
                return Err(invalid(
                    "arbitrary-text custom tools have no Messages representation",
                ));
            }
            ResponseItem::FunctionCallOutput { .. } => {
                if pending_tool_ids.is_empty() {
                    return Err(invalid(
                        "Messages tool_result must follow an assistant tool_use",
                    ));
                }
                let mut results = Vec::new();
                while index < request.input.len() {
                    let (call_id, output) = match &request.input[index] {
                        ResponseItem::FunctionCallOutput { call_id, output } => {
                            (call_id.clone(), output)
                        }
                        _ => break,
                    };
                    results.push((call_id, tool_result_content(request, output)?));
                    index += 1;
                }
                let order: HashMap<&str, usize> = pending_tool_ids
                    .iter()
                    .enumerate()
                    .map(|(position, call_id)| (call_id.as_str(), position))
                    .collect();
                if results.len() != pending_tool_ids.len()
                    || results
                        .iter()
                        .map(|(call_id, _)| call_id)
                        .collect::<HashSet<_>>()
                        .len()
                        != results.len()
                    || results
                        .iter()
                        .any(|(call_id, _)| !order.contains_key(call_id.as_str()))
                    || order.len() != results.len()
                {
                    return Err(invalid(
                        "Messages tool_result set must match the preceding tool_use set",
                    ));
                }
                results.sort_by_key(|(call_id, _)| order[call_id.as_str()]);
                for (call_id, content) in results {
                    push_message(
                        &mut messages,
                        "user",
                        ContentBlockParam::ToolResult(ToolResultBlockParam {
                            tool_use_id: call_id,
                            content: Some(content),
                            cache_control: None,
                            is_error: None,
                        }),
                    )?;
                }
                pending_tool_ids.clear();
                continue;
            }
            ResponseItem::WebSearchCall { .. }
            | ResponseItem::ToolSearchCall { .. }
            | ResponseItem::ToolSearchOutput { .. } => {
                ensure_no_pending_tools(&pending_tool_ids)?;
                return Err(invalid("Messages does not support host discovery items"));
            }
        }
        index += 1;
    }
    if !pending_tool_ids.is_empty() {
        return Err(invalid(
            "Messages assistant tool_use set has no matching tool_result set",
        ));
    }
    if messages.is_empty() {
        return Err(invalid(
            "Messages request requires at least one user or assistant message",
        ));
    }
    Ok((systems, messages))
}

/// The shared raster gate validates bytes before dispatch. Projection only
/// separates the data URL envelope; it never fetches or re-encodes an image.
fn image_block(
    request: &ResponseRequest,
    attachment: &MessageAttachment,
) -> Result<ContentBlockParam> {
    if attachment.kind != "image" {
        return Err(invalid("only image attachments are supported"));
    }
    let url = request
        .attachment_data_urls
        .get(&attachment.id)
        .filter(|url| !url.is_empty())
        .ok_or_else(|| {
            invalid("image_input_unresolved: Messages requires an inline or remote image source")
        })?;
    let source = if url.starts_with("https://") || url.starts_with("http://") {
        ImageSource::Url { url: url.clone() }
    } else {
        let (header, data) = url
            .split_once(',')
            .ok_or_else(|| invalid("image_input_invalid: expected an image data URL"))?;
        let media_type = header
            .strip_prefix("data:")
            .and_then(|header| header.strip_suffix(";base64"))
            .filter(|mime| crate::image_input::SUPPORTED_IMAGE_MIMES.contains(mime))
            .ok_or_else(|| invalid("image_input_unsupported_format: unsupported image data URL"))?;
        ImageSource::Base64 {
            data: data.to_owned(),
            media_type: media_type.to_owned(),
        }
    };
    Ok(ContentBlockParam::Image(ImageBlockParam {
        source,
        cache_control: None,
    }))
}

fn tool_result_content(
    request: &ResponseRequest,
    output: &ToolResultBody,
) -> Result<ToolResultContent> {
    match output {
        ToolResultBody::Text(text) => Ok(ToolResultContent::Text(text.clone())),
        ToolResultBody::Parts(parts) => parts
            .iter()
            .filter(|part| !matches!(part, ToolResultPart::Text { text } if text.is_empty()))
            .map(|part| {
                let block = match part {
                    ToolResultPart::Text { text } => text_block(text.clone()),
                    ToolResultPart::Image { attachment } => image_block(request, attachment)?,
                };
                // SDK ToolResultContent::Blocks exposes Value, so serialize its
                // own ContentBlockParam rather than duplicate the block schema.
                serde_json::to_value(block).map_err(Into::into)
            })
            .collect::<Result<Vec<_>>>()
            .map(ToolResultContent::Blocks),
    }
}

fn ensure_no_pending_tools(pending_tool_ids: &[String]) -> Result<()> {
    if pending_tool_ids.is_empty() {
        Ok(())
    } else {
        Err(invalid(
            "Messages tool_result must immediately follow the assistant tool_use set",
        ))
    }
}

fn text_block(text: String) -> ContentBlockParam {
    ContentBlockParam::Text(TextBlockParam {
        text,
        cache_control: None,
        citations: None,
        type_name: None,
    })
}

fn push_message(
    messages: &mut Vec<MessageParam>,
    role: &str,
    block: ContentBlockParam,
) -> Result<()> {
    if !matches!(role, "user" | "assistant") {
        return Err(invalid(
            "Messages message role is unsupported; use tool_result for tools",
        ));
    }
    if matches!(&block, ContentBlockParam::Text(text) if text.text.is_empty()) {
        return Ok(());
    }
    if let Some(last) = messages.last_mut().filter(|last| last.role == role) {
        let MessageContent::Blocks(blocks) = &mut last.content else {
            return Err(invalid("internal content projection failed"));
        };
        blocks.push(block);
    } else {
        messages.push(MessageParam {
            role: role.into(),
            content: MessageContent::Blocks(vec![block]),
        });
    }
    Ok(())
}

fn invalid(message: &str) -> CoreError {
    CoreError::invalid(format!("Messages request: {message}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use deepagent_models::responses::ResponseInputItem;

    #[test]
    fn explicit_parameters_use_sdk_fields_and_unsupported_effort_is_rejected() {
        let mut request = ResponseRequest::new(
            "fixture",
            vec![deepagent_core::message::Message::user("hello")],
        );
        request.stream = true;
        request.user = Some("synthetic-user".into());
        request.temperature = Some(0.4);
        request.top_p = Some(0.8);
        request.reasoning_effort = Some(crate::ReasoningEffort::High);
        request.text = Some(
            json!({"format":{"type":"json_schema","name":"result","schema":{"type":"object"}}}),
        );
        let body = project_request(
            &request,
            4096,
            Some("high"),
            crate::thinking::ThinkingFormat::Adaptive,
        )
        .unwrap();
        assert_eq!(
            body.metadata.unwrap().user_id.as_deref(),
            Some("synthetic-user")
        );
        assert_eq!(body.temperature, request.temperature.map(f64::from));
        assert_eq!(body.top_p, request.top_p.map(f64::from));
        assert!(matches!(body.thinking, Some(ThinkingConfig::Adaptive)));
        let config = body.output_config.unwrap();
        assert!(matches!(config.effort, Some(Effort::High)));
        assert_eq!(config.format.unwrap().schema, json!({"type":"object"}));
        assert!(
            project_request(
                &request,
                4096,
                Some("ultra"),
                crate::thinking::ThinkingFormat::Adaptive
            )
            .is_err()
        );
        assert!(
            project_request(
                &request,
                4096,
                Some("high"),
                crate::thinking::ThinkingFormat::Enabled
            )
            .is_err()
        );
    }

    #[test]
    fn adaptive_auto_omits_output_effort_and_uses_adaptive_thinking() {
        let request = ResponseRequest::new(
            "claude-opus-5-5",
            vec![deepagent_core::message::Message::user("hello")],
        );
        let body = project_request_with_auto(
            &request,
            4096,
            Some("medium"),
            crate::thinking::ThinkingFormat::Adaptive,
            true,
            None,
        )
        .unwrap();

        assert!(matches!(body.thinking, Some(ThinkingConfig::Adaptive)));
        assert!(body.output_config.is_none());
    }

    #[test]
    fn arbitrary_text_tools_are_not_reencoded_as_patch_objects() {
        let request = ResponseRequest::from_response_items(
            "fixture",
            None,
            vec![
                ResponseInputItem::CustomToolCall {
                    call_id: "a".into(),
                    name: "apply_patch".into(),
                    input: "opaque text".into(),
                },
                ResponseInputItem::CustomToolCallOutput {
                    call_id: "a".into(),
                    output: ToolResultBody::Text("ok".into()),
                },
            ],
        );
        assert!(
            project_request(
                &request,
                4096,
                None,
                crate::thinking::ThinkingFormat::EffortOnly
            )
            .unwrap_err()
            .to_string()
            .contains("no Messages representation")
        );
        let mut schema = ToolSchema::function("apply_patch", "Apply", json!({"type":"object"}));
        schema.kind = "custom".into();
        assert!(project_tools(&[schema]).is_err());
    }

    #[test]
    fn system_projection_preserves_message_and_tool_boundaries() {
        let system = ResponseInputItem::Message {
            role: "system".into(),
            content: "rules".into(),
        };
        let request =
            ResponseRequest::from_response_items("claude-fixture", None, vec![system.clone()]);
        assert!(
            project_messages(&request)
                .unwrap_err()
                .to_string()
                .contains("requires at least one user or assistant message")
        );

        let mut request = ResponseRequest::from_response_items("claude-fixture", None, vec![]);
        // Check the codec boundary directly; the constructor repairs tool order.
        request.input = vec![
            ResponseInputItem::FunctionCall {
                call_id: "call-a".into(),
                name: "read_file".into(),
                arguments: "{}".into(),
            },
            system,
            ResponseInputItem::FunctionCallOutput {
                call_id: "call-a".into(),
                output: deepagent_core::tool_content::ToolResultBody::Text("ok".into()),
            },
        ];
        assert!(
            project_messages(&request)
                .unwrap_err()
                .to_string()
                .contains("must immediately follow")
        );
    }

    #[test]
    fn projects_system_reasoning_tool_use_and_results_without_lossy_chat_conversion() {
        let mut request = ResponseRequest::from_response_items(
            "claude-fixture",
            None,
            vec![
                ResponseInputItem::Message {
                    role: "user".into(),
                    content: "read".into(),
                },
                ResponseInputItem::Reasoning {
                    id: None,
                    content: "think".into(),
                    signature: Some("sig".into()),
                    responses_replay: None,
                },
                ResponseInputItem::FunctionCall {
                    call_id: "call-1".into(),
                    name: "read_file".into(),
                    arguments: r#"{"path":"a.txt"}"#.into(),
                },
                ResponseInputItem::FunctionCallOutput {
                    call_id: "call-1".into(),
                    output: deepagent_core::tool_content::ToolResultBody::Text("ok".into()),
                },
            ],
        );
        request.instructions = Some("rules".into());
        request.tools = vec![ToolSchema::function(
            "read_file",
            "Read",
            json!({"type":"object"}),
        )];
        let body: Value = serde_json::from_str(
            &encode_request(
                &request,
                128,
                request.reasoning_effort.map(crate::ReasoningEffort::label),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(body["system"][0]["text"], "rules");
        assert_eq!(body["messages"][0]["role"], "user");
        assert_eq!(body["messages"][1]["content"][0]["type"], "thinking");
        assert_eq!(body["messages"][1]["content"][0]["signature"], "sig");
        assert_eq!(body["messages"][1]["content"][1]["type"], "tool_use");
        assert_eq!(body["messages"][2]["content"][0]["type"], "tool_result");
        assert_eq!(body["tools"][0]["input_schema"]["type"], "object");
    }

    #[test]
    fn orders_multiple_tool_results_by_the_preceding_tool_use_order() {
        let request = ResponseRequest::from_response_items(
            "claude-fixture",
            None,
            vec![
                ResponseInputItem::Message {
                    role: "user".into(),
                    content: "read".into(),
                },
                ResponseInputItem::FunctionCall {
                    call_id: "call-a".into(),
                    name: "read_file".into(),
                    arguments: "{}".into(),
                },
                ResponseInputItem::FunctionCall {
                    call_id: "call-b".into(),
                    name: "list_directory".into(),
                    arguments: "{}".into(),
                },
                ResponseInputItem::FunctionCallOutput {
                    call_id: "call-b".into(),
                    output: deepagent_core::tool_content::ToolResultBody::Text("b".into()),
                },
                ResponseInputItem::FunctionCallOutput {
                    call_id: "call-a".into(),
                    output: deepagent_core::tool_content::ToolResultBody::Text("a".into()),
                },
            ],
        );
        let body: Value = serde_json::from_str(
            &encode_request(
                &request,
                128,
                request.reasoning_effort.map(crate::ReasoningEffort::label),
            )
            .unwrap(),
        )
        .unwrap();
        let results = body["messages"][2]["content"].as_array().unwrap();
        assert_eq!(results[0]["tool_use_id"], "call-a");
        assert_eq!(results[1]["tool_use_id"], "call-b");
    }

    #[test]
    fn rejects_a_tool_result_set_that_does_not_match_the_tool_uses() {
        let mut request = ResponseRequest::from_response_items("claude-fixture", None, vec![]);
        request.input = vec![
            ResponseInputItem::FunctionCall {
                call_id: "call-a".into(),
                name: "read_file".into(),
                arguments: "{}".into(),
            },
            ResponseInputItem::FunctionCallOutput {
                call_id: "call-unknown".into(),
                output: deepagent_core::tool_content::ToolResultBody::Text("x".into()),
            },
        ];
        assert!(
            encode_request(
                &request,
                128,
                request.reasoning_effort.map(crate::ReasoningEffort::label)
            )
            .unwrap_err()
            .to_string()
            .contains("must match")
        );
    }

    #[test]
    fn rejects_duplicate_tool_results_even_when_the_count_matches() {
        let request = ResponseRequest::from_response_items(
            "claude-fixture",
            None,
            vec![
                ResponseInputItem::FunctionCall {
                    call_id: "call-a".into(),
                    name: "read_file".into(),
                    arguments: "{}".into(),
                },
                ResponseInputItem::FunctionCall {
                    call_id: "call-b".into(),
                    name: "list_directory".into(),
                    arguments: "{}".into(),
                },
                ResponseInputItem::FunctionCallOutput {
                    call_id: "call-a".into(),
                    output: deepagent_core::tool_content::ToolResultBody::Text("a".into()),
                },
                ResponseInputItem::FunctionCallOutput {
                    call_id: "call-a".into(),
                    output: deepagent_core::tool_content::ToolResultBody::Text("duplicate".into()),
                },
            ],
        );
        assert!(
            encode_request(
                &request,
                128,
                request.reasoning_effort.map(crate::ReasoningEffort::label)
            )
            .unwrap_err()
            .to_string()
            .contains("must match")
        );
    }

    #[test]
    fn required_tool_choice_uses_messages_any_variant() {
        let mut request = ResponseRequest::new(
            "claude-fixture",
            vec![deepagent_core::message::Message::user("read")],
        );
        request.tools = vec![ToolSchema::function(
            "read_file",
            "Read",
            json!({"type":"object"}),
        )];
        request.tool_choice = Some(json!("required"));
        let body: Value = serde_json::from_str(
            &encode_request(
                &request,
                128,
                request.reasoning_effort.map(crate::ReasoningEffort::label),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(body["tool_choice"], json!({"type":"any"}));
    }

    #[test]
    fn explicit_none_disables_thinking_without_an_invalid_effort() {
        let mut request = ResponseRequest::new(
            "claude-fixture",
            vec![deepagent_core::message::Message::user("hello")],
        );
        request.reasoning_effort = Some(crate::ReasoningEffort::None);
        let body: Value = serde_json::from_str(
            &encode_request(
                &request,
                128,
                request.reasoning_effort.map(crate::ReasoningEffort::label),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(body["thinking"], json!({"type":"disabled"}));
        assert!(body.get("output_config").is_none());
    }
}
