//! Domain-to-SDK projection. No raw request assembly or provider-name rules.
use super::*;

pub(super) fn project(
    request: &ChatCompletionRequest,
    effort: Option<&str>,
    thinking: Option<&ThinkingToggle>,
) -> Result<sdk::CreateChatCompletionRequest> {
    request.validate()?;
    let reasoning_effort = effort
        .map(|value| {
            serde_json::from_value::<sdk::ReasoningEffort>(value.into()).map_err(|_| {
                CoreError::invalid("configured Chat reasoning effort has no SDK representation")
            })
        })
        .transpose()?;
    let thinking = thinking
        .map(|value| {
            let kind = match value.kind.as_str() {
                "enabled" => sdk::ChatThinkingType::Enabled,
                "disabled" => sdk::ChatThinkingType::Disabled,
                "adaptive" => sdk::ChatThinkingType::Adaptive,
                _ => {
                    return Err(CoreError::invalid(
                        "configured Chat thinking type has no SDK representation",
                    ))
                }
            };
            Ok(sdk::ChatThinking { kind })
        })
        .transpose()?;
    #[allow(deprecated)]
    Ok(sdk::CreateChatCompletionRequest {
        model: request.model.clone(),
        messages: request
            .messages
            .iter()
            .map(|message| project_message(message, request))
            .collect::<Result<_>>()?,
        stream: Some(request.stream),
        stream_options: request.stream.then_some(sdk::ChatCompletionStreamOptions {
            include_usage: Some(request.stream_options_include_usage),
            ..Default::default()
        }),
        max_completion_tokens: request.max_tokens,
        reasoning_effort,
        thinking,
        user: request.user.clone(),
        temperature: request.temperature,
        top_p: request.top_p,
        top_logprobs: request.top_logprobs,
        logprobs: request.top_logprobs.map(|_| true),
        tools: (!request.tools.is_empty())
            .then(|| project_tools(&request.tools))
            .transpose()?,
        tool_choice: request
            .tool_choice
            .as_ref()
            .map(|value| {
                serde_json::from_value(value.clone())
                    .map_err(|_| CoreError::invalid("invalid SDK Chat tool choice"))
            })
            .transpose()?,
        response_format: request
            .response_format
            .as_ref()
            .map(|value| {
                serde_json::from_value(value.clone())
                    .map_err(|_| CoreError::invalid("invalid SDK Chat response format"))
            })
            .transpose()?,
        ..Default::default()
    })
}

pub(super) fn project_tools(tools: &[ToolSchema]) -> Result<Vec<sdk::ChatCompletionTools>> {
    validate_function_tool_schemas(tools)?;
    tools
        .iter()
        .map(|tool| {
            if tool.kind != "function" {
                return Err(CoreError::invalid(
                    "Chat stream supports function tools only",
                ));
            }
            Ok(sdk::ChatCompletionTools::Function(
                sdk::ChatCompletionTool {
                    function: sdk::FunctionObject {
                        name: tool.function.name.clone(),
                        description: Some(tool.function.description.clone()),
                        parameters: Some(tool.function.parameters.clone()),
                        strict: None,
                    },
                },
            ))
        })
        .collect()
}

fn project_message(
    message: &Message,
    request: &ChatCompletionRequest,
) -> Result<sdk::ChatCompletionRequestMessage> {
    Ok(match message.role {
        Role::System => {
            sdk::ChatCompletionRequestSystemMessage::from(message.content.clone()).into()
        }
        Role::User => {
            let mut parts = Vec::new();
            if !message.content.is_empty() {
                parts.push(sdk::ChatCompletionRequestUserMessageContentPart::Text(
                    sdk::ChatCompletionRequestMessageContentPartText {
                        text: message.content.clone(),
                        ..Default::default()
                    },
                ));
            }
            let mut images = false;
            for attachment in message.attachments.iter().filter(|a| a.kind == "image") {
                images = true;
                let part = if let Some(file_id) = request.image_file_ids.get(&attachment.id) {
                    sdk::ChatCompletionRequestUserMessageContentPart::File(
                        sdk::ChatCompletionRequestMessageContentPartFile {
                            file: sdk::FileObject {
                                file_id: Some(file_id.clone()),
                                file_data: None,
                                filename: None,
                            },
                            prompt_cache_breakpoint: None,
                        },
                    )
                } else {
                    sdk::ChatCompletionRequestUserMessageContentPart::ImageUrl(
                        sdk::ChatCompletionRequestMessageContentPartImage {
                            image_url: sdk::ImageUrl {
                                url: request
                                    .attachment_data_urls
                                    .get(&attachment.id)
                                    .cloned()
                                    .ok_or_else(|| {
                                        CoreError::invalid("image_input_message_unresolved")
                                    })?,
                                detail: None,
                            },
                            ..Default::default()
                        },
                    )
                };
                parts.push(part);
            }
            sdk::ChatCompletionRequestUserMessage {
                name: None,
                content: if images {
                    sdk::ChatCompletionRequestUserMessageContent::Array(parts)
                } else {
                    sdk::ChatCompletionRequestUserMessageContent::Text(message.content.clone())
                },
            }
            .into()
        }
        Role::Assistant => {
            let calls = message
                .tool_calls
                .iter()
                .map(|call| {
                    Ok(sdk::ChatCompletionMessageToolCalls::Function(
                        sdk::ChatCompletionMessageToolCall {
                            id: call.id.clone(),
                            function: sdk::FunctionCall {
                                name: call.name.clone(),
                                arguments: serde_json::to_string(&call.arguments)?,
                            },
                        },
                    ))
                })
                .collect::<Result<Vec<_>>>()?;
            sdk::ChatCompletionRequestAssistantMessage {
                content: Some(sdk::ChatCompletionRequestAssistantMessageContent::Text(
                    message.content.clone(),
                )),
                reasoning_content: message.reasoning_content.clone(),
                tool_calls: (!calls.is_empty()).then_some(calls),
                ..Default::default()
            }
            .into()
        }
        Role::Tool => sdk::ChatCompletionRequestToolMessage {
            tool_call_id: message
                .tool_call_id
                .clone()
                .filter(|id| !id.trim().is_empty())
                .ok_or_else(|| CoreError::invalid("Chat tool result requires call identity"))?,
            content: sdk::ChatCompletionRequestToolMessageContent::Text(message.content.clone()),
        }
        .into(),
    })
}
