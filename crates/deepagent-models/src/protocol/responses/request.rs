//! Domain history/configuration → SDK types. No wire JSON overlays or provider inference.
use crate::{
    chat::{ResponseRequest, ToolSchema},
    ResponseInputItem,
};
use async_openai::types::responses as sdk;
use deepagent_core::{
    error::{CoreError, Result},
    message::MessageAttachment,
    tool_content::{ToolResultBody, ToolResultPart},
};
use serde::{Serialize, Serializer};
use serde_json::Value;
use std::collections::BTreeMap;

pub(crate) fn serialize<S: Serializer>(
    request: &ResponseRequest,
    serializer: S,
    effort: Option<&str>,
    cache_session: Option<deepagent_core::id::SessionId>,
) -> std::result::Result<S::Ok, S::Error> {
    project(request, effort, cache_session)
        .map_err(serde::ser::Error::custom)?
        .serialize(serializer)
}

pub(crate) fn project(
    request: &ResponseRequest,
    effort: Option<&str>,
    cache_session: Option<deepagent_core::id::SessionId>,
) -> Result<sdk::CreateResponse> {
    request.validate_wire_parameters()?;
    request.validate_image_roles(crate::WireMode::Responses)?;
    request.validate_message_roles()?;
    let policy = request.tool_protocol;
    let top = planned_tools(&request.top_level_tools(), policy, false)?;
    let input = input_items(
        &request.input,
        &request.attachment_data_urls,
        &request.image_file_ids,
        policy,
    )?;
    if policy.has_budget() {
        let top = top
            .iter()
            .map(serde_json::to_value)
            .collect::<std::result::Result<Vec<_>, _>>()?;
        check_projected_budget(policy, &top, &input)?;
    }
    let reasoning = effort
        .map(|value| {
            let effort = match value {
                "none" => sdk::ReasoningEffort::None,
                "minimal" => sdk::ReasoningEffort::Minimal,
                "low" => sdk::ReasoningEffort::Low,
                "medium" => sdk::ReasoningEffort::Medium,
                "high" => sdk::ReasoningEffort::High,
                "xhigh" => sdk::ReasoningEffort::Xhigh,
                "max" => sdk::ReasoningEffort::Max,
                _ => {
                    return Err(CoreError::invalid(
                        "configured reasoning effort is not supported by the Responses SDK",
                    ))
                }
            };
            Ok(sdk::Reasoning {
                effort: Some(effort),
                ..Default::default()
            })
        })
        .transpose()?;
    Ok(sdk::CreateResponse {
        model: Some(request.model.clone()),
        input: sdk::InputParam::Items(input),
        instructions: request.instructions.clone(),
        stream: Some(request.stream),
        user: request.user.clone(),
        prompt_cache_key: cache_session.map(|id| id.to_string()),
        reasoning,
        temperature: request.temperature,
        top_p: request.top_p,
        max_output_tokens: request.max_output_tokens,
        top_logprobs: request.top_logprobs,
        text: request
            .text
            .clone()
            .map(serde_json::from_value)
            .transpose()?,
        tool_choice: request
            .tool_choice
            .clone()
            .map(serde_json::from_value)
            .transpose()?,
        parallel_tool_calls: request
            .tool_choice
            .as_ref()
            .is_some_and(Value::is_object)
            .then_some(false),
        tools: (!top.is_empty()).then_some(top),
        ..Default::default()
    })
}

pub(crate) fn check_search_budget(
    policy: crate::ToolProtocol,
    top: &[Value],
    items: &[ResponseInputItem],
) -> Result<()> {
    let mut projected = Vec::new();
    for item in items
        .iter()
        .filter(|item| matches!(item, ResponseInputItem::ToolSearchOutput { .. }))
    {
        projected.extend(input_items(
            std::slice::from_ref(item),
            &BTreeMap::new(),
            &BTreeMap::new(),
            policy,
        )?);
    }
    if projected.is_empty() {
        return Ok(());
    }
    check_projected_budget(policy, top, &projected)
}

fn check_projected_budget(
    policy: crate::ToolProtocol,
    top: &[Value],
    items: &[sdk::InputItem],
) -> Result<()> {
    let mut results = Vec::new();
    for item in items {
        if let sdk::InputItem::Item(sdk::Item::ToolSearchOutput(result)) = item {
            results.push(
                result
                    .tools
                    .iter()
                    .map(serde_json::to_value)
                    .collect::<std::result::Result<Vec<_>, _>>()?,
            );
        }
    }
    let mut groups = vec![top];
    groups.extend(results.iter().map(Vec::as_slice));
    policy.check_budget(&groups)
}

pub(super) fn planned_tools(
    tools: &[ToolSchema],
    policy: crate::ToolProtocol,
    loaded: bool,
) -> Result<Vec<sdk::Tool>> {
    let mut direct = Vec::new();
    let mut groups = BTreeMap::<&str, Vec<sdk::NamespaceToolParamTool>>::new();
    for schema in tools {
        let f = &schema.function;
        if schema.kind == "tool_search"
            || (schema.kind == "function" && f.name == "tool_search" && policy.native_search)
        {
            direct.push(sdk::Tool::ToolSearch(sdk::ToolSearchToolParam {
                execution: Some(sdk::ToolSearchExecutionType::Client),
                description: Some(f.description.clone()),
                parameters: Some(f.parameters.clone()),
            }));
            continue;
        }
        if policy.namespaces && schema.kind == "function" {
            if let Some((namespace, local)) = crate::tool_protocol::split_name(&f.name) {
                groups
                    .entry(namespace)
                    .or_default()
                    .push(sdk::NamespaceToolParamTool::Function(
                        sdk::FunctionToolParam {
                            name: local.to_owned(),
                            description: Some(f.description.clone()),
                            parameters: Some(f.parameters.clone()),
                            strict: Some(false),
                            defer_loading: loaded.then_some(true),
                            ..Default::default()
                        },
                    ));
                continue;
            }
        }
        let mut projected = tool(schema)?;
        if loaded {
            if let sdk::Tool::Function(f) = &mut projected {
                f.defer_loading = Some(true);
                f.strict = Some(false);
            }
        }
        direct.push(projected);
    }
    for (name, mut tools) in groups {
        tools.sort_by(|a, b| member_name(a).cmp(member_name(b)));
        direct.push(sdk::Tool::Namespace(sdk::NamespaceToolParam {
            name: name.to_owned(),
            description: format!("Tools from {name}"),
            tools,
        }));
    }
    Ok(direct)
}

fn member_name(item: &sdk::NamespaceToolParamTool) -> &str {
    match item {
        sdk::NamespaceToolParamTool::Function(f) => &f.name,
        sdk::NamespaceToolParamTool::Custom(f) => &f.name,
    }
}

fn tool(value: &ToolSchema) -> Result<sdk::Tool> {
    Ok(match value.kind.as_str() {
        "function" => sdk::Tool::Function(sdk::FunctionTool {
            name: value.function.name.clone(),
            description: Some(value.function.description.clone()),
            parameters: Some(value.function.parameters.clone()),
            ..Default::default()
        }),
        "custom" => sdk::Tool::Custom(sdk::CustomToolParam {
            name: value.function.name.clone(),
            description: Some(value.function.description.clone()),
            ..Default::default()
        }),
        "web_search" => sdk::Tool::WebSearch(Default::default()),
        _ => {
            return Err(CoreError::invalid(
                "tool requires a supported, explicitly configured Responses SDK definition",
            ))
        }
    })
}

#[cfg(test)]
pub(crate) fn response_tools_to_wire(tools: &[ToolSchema]) -> Result<Vec<Value>> {
    planned_tools(tools, Default::default(), false)?
        .iter()
        .map(|value| Ok(serde_json::to_value(value)?))
        .collect()
}

#[cfg(test)]
pub(crate) fn response_input_items_to_wire(
    items: &[ResponseInputItem],
    data_urls: &BTreeMap<String, String>,
    file_ids: &BTreeMap<String, String>,
) -> Result<Vec<Value>> {
    input_items(items, data_urls, file_ids, Default::default())?
        .into_iter()
        .map(|v| Ok(serde_json::to_value(v)?))
        .collect()
}

fn input_items(
    items: &[ResponseInputItem],
    data_urls: &BTreeMap<String, String>,
    file_ids: &BTreeMap<String, String>,
    policy: crate::ToolProtocol,
) -> Result<Vec<sdk::InputItem>> {
    items
        .iter()
        .map(|item| {
            let structured = match item {
                ResponseInputItem::Message { role, content } => {
                    return message(role, sdk::EasyInputContent::Text(content.clone()))
                }
                ResponseInputItem::InputMessage {
                    role,
                    content,
                    attachments,
                } => {
                    let mut parts = Vec::new();
                    for attachment in attachments.iter().filter(|a| a.kind == "image") {
                        if !file_ids.contains_key(&attachment.id)
                            && data_urls.get(&attachment.id).is_none_or(|s| s.is_empty())
                        {
                            return Err(CoreError::invalid(
                                "image_input_message_unresolved: image reference is missing",
                            ));
                        }
                        parts.push(image_part(attachment, data_urls, file_ids));
                    }
                    if parts.is_empty() {
                        return message(role, sdk::EasyInputContent::Text(content.clone()));
                    }
                    if !content.is_empty() {
                        parts.insert(0, text_part(content));
                    }
                    return message(role, sdk::EasyInputContent::ContentList(parts));
                }
                ResponseInputItem::FunctionCall {
                    call_id,
                    name,
                    arguments,
                } => {
                    let member =
                        crate::tool_protocol::split_name(name).filter(|_| policy.namespaces);
                    sdk::Item::FunctionCall(sdk::FunctionToolCall {
                        call_id: call_id.clone(),
                        namespace: member.map(|(ns, _)| ns.into()),
                        name: member.map_or_else(|| name.clone(), |(_, local)| local.into()),
                        arguments: arguments.clone(),
                        ..Default::default()
                    })
                }
                ResponseInputItem::FunctionCallOutput { call_id, output } => {
                    sdk::Item::FunctionCallOutput(sdk::FunctionCallOutputItemParam {
                        call_id: Some(call_id.clone()),
                        output: tool_output(output, data_urls, file_ids),
                        id: None,
                        status: None,
                        name: None,
                        namespace: None,
                        caller: None,
                    })
                }
                ResponseInputItem::CustomToolCall {
                    call_id,
                    name,
                    input,
                } => {
                    let mut call = sdk::CustomToolCall::default();
                    call.call_id = call_id.clone();
                    call.name = name.clone();
                    call.input = input.clone();
                    sdk::Item::CustomToolCall(call)
                }
                ResponseInputItem::CustomToolCallOutput { call_id, output } => {
                    sdk::Item::CustomToolCallOutput(sdk::CustomToolCallOutput {
                        call_id: call_id.clone(),
                        output: match tool_output(output, data_urls, file_ids) {
                            sdk::FunctionCallOutput::Text(t) => {
                                sdk::CustomToolCallOutputOutput::Text(t)
                            }
                            sdk::FunctionCallOutput::Content(p) => {
                                sdk::CustomToolCallOutputOutput::List(p)
                            }
                        },
                        id: None,
                        caller: None,
                    })
                }
                ResponseInputItem::Reasoning {
                    id,
                    content,
                    responses_replay,
                    ..
                } => {
                    let mut value = sdk::ReasoningItem {
                        id: id.clone(),
                        ..Default::default()
                    };
                    if let Some(replay) = responses_replay {
                        value.summary = replay
                            .summary
                            .clone()
                            .map(|parts| {
                                parts
                                    .into_iter()
                                    .map(serde_json::from_value::<sdk::SummaryPart>)
                                    .collect::<std::result::Result<Vec<_>, _>>()
                            })
                            .transpose()?
                            .unwrap_or_default();
                        value.content = replay
                            .content
                            .clone()
                            .map(|parts| {
                                parts
                                    .into_iter()
                                    .map(serde_json::from_value::<sdk::ReasoningItemContent>)
                                    .collect::<std::result::Result<Vec<_>, _>>()
                            })
                            .transpose()?;
                        value.encrypted_content = replay.encrypted_content.clone();
                        value.status = replay.status.as_deref().map(status).transpose()?;
                    } else if !content.is_empty() {
                        value.content = Some(vec![sdk::ReasoningItemContent::ReasoningText(
                            sdk::ReasoningTextContent {
                                text: content.clone(),
                            },
                        )]);
                    }
                    sdk::Item::Reasoning(value)
                }
                ResponseInputItem::WebSearchCall {
                    id,
                    status: state,
                    action,
                } => sdk::Item::WebSearchCall(sdk::WebSearchToolCall {
                    id: id.clone(),
                    status: serde_json::from_value(Value::String(state.clone()))?,
                    action: action.clone().map(serde_json::from_value).transpose()?,
                }),
                ResponseInputItem::ToolSearchCall {
                    id,
                    call_id,
                    status: state,
                    execution,
                    arguments,
                } => sdk::Item::ToolSearchCall(sdk::ToolSearchCallItemParam {
                    id: id.clone(),
                    call_id: call_id.clone(),
                    status: state.as_deref().map(status).transpose()?,
                    execution: Some(execution_type(*execution)),
                    arguments: arguments.clone(),
                }),
                ResponseInputItem::ToolSearchOutput {
                    id,
                    call_id,
                    status: state,
                    execution,
                    tools,
                } => sdk::Item::ToolSearchOutput(sdk::ToolSearchOutputItemParam {
                    id: id.clone(),
                    call_id: call_id.clone(),
                    status: Some(serde_json::from_value(Value::String(state.clone()))?),
                    execution: Some(execution_type(*execution)),
                    tools: if policy.native_search
                        && *execution == deepagent_core::response_item::ToolSearchExecution::Client
                    {
                        let definitions = tools
                            .iter()
                            .map(|t| {
                                ToolSchema::function(
                                    t["name"].as_str().unwrap_or_default(),
                                    t["description"].as_str().unwrap_or_default(),
                                    t["parameters"].clone(),
                                )
                            })
                            .collect::<Vec<_>>();
                        planned_tools(&definitions, policy, true)?
                            .into_iter()
                            .map(|t| match t {
                                sdk::Tool::Function(f) => {
                                    Ok(sdk::ToolSearchOutputTool::Function(f))
                                }
                                sdk::Tool::Namespace(ns) => {
                                    Ok(sdk::ToolSearchOutputTool::Namespace(
                                        sdk::ToolSearchOutputNamespaceToolParam {
                                            name: ns.name,
                                            description: ns.description,
                                            tools: ns.tools,
                                        },
                                    ))
                                }
                                _ => Err(CoreError::invalid("unsupported client search result")),
                            })
                            .collect::<Result<_>>()?
                    } else {
                        tools
                            .iter()
                            .cloned()
                            .map(serde_json::from_value)
                            .collect::<std::result::Result<_, _>>()?
                    },
                }),
            };
            Ok(sdk::InputItem::Item(structured))
        })
        .collect()
}

fn status(value: &str) -> Result<sdk::OutputStatus> {
    Ok(match value {
        "completed" => sdk::OutputStatus::Completed,
        "in_progress" => sdk::OutputStatus::InProgress,
        "incomplete" => sdk::OutputStatus::Incomplete,
        _ => {
            return Err(CoreError::invalid(
                "historical item has unsupported SDK output status",
            ))
        }
    })
}
fn execution_type(
    value: deepagent_core::response_item::ToolSearchExecution,
) -> sdk::ToolSearchExecutionType {
    match value {
        deepagent_core::response_item::ToolSearchExecution::Client => {
            sdk::ToolSearchExecutionType::Client
        }
        deepagent_core::response_item::ToolSearchExecution::Server => {
            sdk::ToolSearchExecutionType::Server
        }
    }
}
fn message(role: &str, content: sdk::EasyInputContent) -> Result<sdk::InputItem> {
    if matches!(&content,sdk::EasyInputContent::ContentList(parts) if parts.iter().any(|p|matches!(p,sdk::InputContent::InputImage(_))))
    {
        crate::WireMode::Responses.validate_image_role(role)?;
    }

    let role = match role {
        "user" => sdk::Role::User,
        "assistant" => sdk::Role::Assistant,
        "system" => sdk::Role::System,
        "developer" => sdk::Role::Developer,
        _ => return Err(CoreError::invalid("unsupported Responses message role")),
    };
    Ok(sdk::InputItem::EasyMessage(sdk::EasyInputMessage {
        role,
        content,
        ..Default::default()
    }))
}
fn text_part(text: &str) -> sdk::InputContent {
    sdk::InputContent::InputText(sdk::InputTextContent {
        text: text.into(),
        prompt_cache_breakpoint: None,
    })
}
fn image_part(
    attachment: &MessageAttachment,
    data_urls: &BTreeMap<String, String>,
    file_ids: &BTreeMap<String, String>,
) -> sdk::InputContent {
    let file_id = file_ids.get(&attachment.id).cloned();
    sdk::InputContent::InputImage(sdk::InputImageContent {
        image_url: if file_id.is_none() {
            data_urls.get(&attachment.id).cloned()
        } else {
            None
        },
        file_id,
        ..Default::default()
    })
}
fn tool_output(
    output: &ToolResultBody,
    data_urls: &BTreeMap<String, String>,
    file_ids: &BTreeMap<String, String>,
) -> sdk::FunctionCallOutput {
    match output {
        ToolResultBody::Text(text) => sdk::FunctionCallOutput::Text(text.clone()),
        ToolResultBody::Parts(parts) => sdk::FunctionCallOutput::Content(
            parts
                .iter()
                .map(|p| match p {
                    ToolResultPart::Text { text } => text_part(text),
                    ToolResultPart::Image { attachment } => {
                        image_part(attachment, data_urls, file_ids)
                    }
                })
                .collect(),
        ),
    }
}
