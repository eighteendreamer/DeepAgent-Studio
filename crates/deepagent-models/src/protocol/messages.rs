use super::*;
use crate::sdk::SdkRequest;
use anthropic_sdk::resources::beta::messages as beta;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

pub(super) struct MessagesCodec;

#[async_trait::async_trait]
impl WireCodec for MessagesCodec {
    fn tool_contract(&self, mut policy: crate::ToolProtocol) -> crate::ToolProtocol {
        policy.native_search = false;
        policy.namespaces = false;
        policy.messages_tool_reference &=
            policy.tool_update != Some(crate::ToolUpdate::LeadingOnly);
        policy.tool_update = Some(if policy.messages_tool_reference {
            policy
                .tool_update
                .unwrap_or(crate::ToolUpdate::AdditionOnly)
        } else {
            crate::ToolUpdate::LeadingOnly
        });
        policy
    }

    fn metering_contract(&self, mut metering: TokenMetering) -> TokenMetering {
        metering.template = None;
        metering
    }

    async fn stream(
        &self,
        client: &ModelClient,
        mut request: ResponseRequest,
        observer: &mut dyn DeltaObserver,
        cancel: Option<Arc<AtomicBool>>,
    ) -> Result<Response> {
        request.stream = true;
        self.prepare(client, &mut request)?;
        crate::image_input::validate_response_payloads(request.clone(), cancel.clone()).await?;
        let typed = self.project(client, request)?;
        let mut stream = client
            .stream_sdk_request(
                typed,
                cancel.unwrap_or_else(|| Arc::new(AtomicBool::new(false))),
            )
            .await?;
        let mut accumulator = crate::messages::MessagesAccumulator::new();
        while let Some(event) = stream.next().await? {
            let crate::sdk::SdkEvent::Messages(event) = event else {
                return Err(deepagent_core::error::CoreError::invalid(
                    "SDK event protocol mismatch",
                ));
            };
            if accumulator
                .push_event(event, observer)
                .map_err(|error| stream.contextualize(error))?
            {
                break;
            }
        }
        accumulator
            .finish()
            .map_err(|error| stream.contextualize(error))
    }

    async fn count_input(
        &self,
        client: &ModelClient,
        mut request: ResponseRequest,
    ) -> Result<Option<u32>> {
        use anthropic_sdk::{MessageCountTokensParams, MessageCountTokensTool, ToolUnion};
        self.prepare(client, &mut request)?;
        // Stable count_tokens cannot describe beta tool references. Never
        // estimate a cheaper request by dropping them or unsupported tools.
        let SdkRequest::Messages(body) = self.project(client, request)? else {
            return Ok(None);
        };
        let tools = match body.tools {
            Some(tools) => {
                let mut projected = Vec::with_capacity(tools.len());
                for tool in tools {
                    let ToolUnion::Custom(tool) = tool else {
                        return Ok(None);
                    };
                    projected.push(MessageCountTokensTool::Custom(tool));
                }
                Some(projected)
            }
            None => None,
        };
        let params = MessageCountTokensParams {
            model: body.model,
            messages: body.messages,
            system: body.system,
            thinking: body.thinking,
            output_config: body.output_config,
            tool_choice: body.tool_choice,
            tools,
        };
        client
            .shared_sdk_runtime()?
            .count_message_input(client.config(), params)
            .await
    }

    fn validate_image_role(&self, role: &str) -> Result<()> {
        if role == "user" {
            return Ok(());
        }
        Err(deepagent_core::error::CoreError::invalid(
            "image_input_role_unsupported: Messages images require a user message or a tool_result",
        ))
    }

    fn name(&self) -> &'static str {
        "messages"
    }

    fn validate_tool_images(&self, request: &ResponseRequest) -> Result<()> {
        if !request.image_file_ids.is_empty() {
            return Err(CoreError::invalid(
                "Responses file IDs are unsupported by Messages",
            ));
        }
        Ok(())
    }

    fn project_tools(
        &self,
        _client: &ModelClient,
        tools: &[ToolSchema],
        _policy: crate::ToolProtocol,
    ) -> Result<Vec<serde_json::Value>> {
        crate::messages::project_tools(tools)?
            .into_iter()
            .map(|tool| serde_json::to_value(tool).map_err(Into::into))
            .collect()
    }

    fn tool_kind<'a>(&self, schema: &'a serde_json::Value) -> Result<&'a str> {
        if let Some(kind) = schema.get("type").and_then(serde_json::Value::as_str) {
            return Ok(kind);
        }
        if schema
            .get("name")
            .and_then(serde_json::Value::as_str)
            .is_some()
            && schema
                .get("input_schema")
                .is_some_and(serde_json::Value::is_object)
        {
            return Ok("custom");
        }
        Err(deepagent_core::error::CoreError::invalid(
            "invalid Messages tool schema",
        ))
    }

    fn encode_body(&self, client: &ModelClient, mut request: ResponseRequest) -> Result<String> {
        self.prepare(client, &mut request)?;
        match self.project(client, request)? {
            SdkRequest::Messages(body) => crate::client::request_body::encode(&body),
            SdkRequest::MessagesWithReferences(body) => crate::client::request_body::encode(&body),
            _ => unreachable!(),
        }
    }
}

impl MessagesCodec {
    fn prepare(&self, client: &ModelClient, request: &mut ResponseRequest) -> Result<()> {
        client.prepare_response_sampling(request)?;
        client.validate_response_image_contract(request)?;
        request.validate_history()?;
        client.prepare_tools(request);
        request.validate_input_presence()?;
        request.validate_tool_image_resolution()?;
        client.validate_output_tokens(request.max_output_tokens)?;
        crate::tool_choice::validate_host_tool_choice(
            request.tool_choice.as_ref(),
            &request.tools,
        )?;
        validate_sampling(
            request.temperature,
            request.top_p,
            request.top_logprobs,
            WireMode::Messages,
        )?;
        if let Some(text) = &request.text {
            let format = text_format(text)?;
            if format.get("type").and_then(Value::as_str) != Some("json_schema") {
                return Err(CoreError::invalid(
                    "Messages output format requires json_schema",
                ));
            }
            validate_json_schema(format)?;
        }
        Ok(())
    }

    fn project(&self, client: &ModelClient, request: ResponseRequest) -> Result<SdkRequest> {
        if request.tool_protocol.has_budget() {
            client.project_prepared_tools(&request, &request.tools)?;
        }
        let max_tokens = request.max_output_tokens.ok_or_else(|| {
            deepagent_core::error::CoreError::invalid(
                "Messages requests require a positive max_output_tokens value",
            )
        })?;
        let effort = client.wire_reasoning_effort(&request.model, request.reasoning_effort)?;
        let thinking = client
            .capability(&request.model)
            .thinking
            .unwrap_or_default();
        let auto_thinking = request.reasoning_effort.is_none() && thinking.adaptive_on_omission;
        let body = crate::messages::project_request_with_auto(
            &request,
            max_tokens,
            effort.as_deref(),
            thinking.thinking_format,
            auto_thinking,
        )?;
        if request.tool_protocol.messages_tool_reference {
            let refs = loaded_references(&request);
            if !refs.is_empty() {
                return with_references(body, &refs);
            }
        }
        Ok(SdkRequest::Messages(body))
    }
}

// Recompute from the current permission-filtered catalog on every attempt.
// A prior search result is never itself authority to advertise a tool.
fn loaded_references(request: &ResponseRequest) -> BTreeMap<&str, Vec<String>> {
    use deepagent_core::response_item::ResponseItem::*;
    let names: BTreeSet<_> = request
        .tools
        .iter()
        .filter(|t| t.kind == "function")
        .map(|t| t.function.name.as_str())
        .collect();
    if !names.contains("tool_search") {
        return BTreeMap::new();
    }
    let mut searches = BTreeSet::new();
    let mut refs = BTreeMap::new();
    for item in &request.input {
        match item {
            FunctionCall { name, call_id, .. } if name == "tool_search" => {
                searches.insert(call_id);
            }
            FunctionCallOutput { call_id, output } if searches.remove(call_id) => {
                let Ok(result) = serde_json::from_str::<Value>(&output.text()) else {
                    continue;
                };
                if result["status"]
                    .as_str()
                    .is_some_and(|s| !matches!(s, "completed" | "ok" | "success"))
                {
                    continue;
                }
                let candidates = result["loaded"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .filter(|n| *n != "tool_search");
                // Addition-only routes cannot express revocation. Rebuild
                // the leading catalog instead of replaying a partial update.
                if request.tool_protocol.tool_update == Some(crate::ToolUpdate::AdditionOnly)
                    && candidates.clone().any(|name| !names.contains(name))
                {
                    return BTreeMap::new();
                }
                let loaded: Vec<_> = candidates
                    .filter(|n| names.contains(n))
                    .map(str::to_owned)
                    .collect();
                if !loaded.is_empty() {
                    refs.insert(call_id.as_str(), loaded);
                }
            }
            _ => {}
        }
    }
    refs
}

pub(crate) fn has_messages_references(request: &ResponseRequest) -> bool {
    !loaded_references(request).is_empty()
}

pub(crate) fn project_messages_references(request: &ResponseRequest, tools: &mut [Value]) {
    let refs = loaded_references(request);
    for tool in tools {
        if refs.values().flatten().any(|name| tool["name"] == *name) {
            tool["defer_loading"] = true.into();
        }
    }
}

fn with_references(
    body: anthropic_sdk::MessageCreateParams,
    refs: &BTreeMap<&str, Vec<String>>,
) -> Result<SdkRequest> {
    use beta::{
        BetaContentBlockParam, BetaMessageContent, BetaToolReferenceBlockParam,
        BetaToolResultContent, BetaToolResultContentBlockParam, BetaToolUnion,
    };
    // Only use the SDK's optional typed request when conversion is lossless.
    let stable = serde_json::to_value(&body)?;
    let mut typed: beta::BetaMessageCreateParams = serde_json::from_value(stable.clone())?;
    if serde_json::to_value(&typed)? != stable {
        return Err(deepagent_core::CoreError::invalid(
            "incompatible Messages tool reference schema",
        ));
    }
    for tool in typed.tools.iter_mut().flatten() {
        if let BetaToolUnion::Custom(tool) = tool {
            if refs.values().flatten().any(|name| *name == tool.name) {
                tool.defer_loading = Some(true);
            }
        }
    }
    for message in &mut typed.messages {
        let BetaMessageContent::Blocks(blocks) = &mut message.content else {
            continue;
        };
        for block in blocks {
            let BetaContentBlockParam::ToolResult(result) = block else {
                continue;
            };
            let Some(names) = refs.get(result.tool_use_id.as_str()) else {
                continue;
            };
            let mut content = match result.content.take() {
                Some(BetaToolResultContent::Blocks(blocks)) => blocks,
                Some(BetaToolResultContent::Text(text)) => vec![serde_json::from_value(
                    serde_json::json!({"type":"text","text":text}),
                )?],
                None => vec![],
            };
            content.extend(names.iter().map(|name| {
                BetaToolResultContentBlockParam::ToolReference(BetaToolReferenceBlockParam {
                    tool_name: name.clone(),
                    cache_control: None,
                })
            }));
            result.content = Some(BetaToolResultContent::Blocks(content));
        }
    }
    Ok(SdkRequest::MessagesWithReferences(typed))
}
