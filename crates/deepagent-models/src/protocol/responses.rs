pub(super) mod request;

use super::*;

pub(super) struct ResponsesCodec;

fn validate_text(value: &serde_json::Value) -> Result<()> {
    let text = value
        .as_object()
        .ok_or_else(|| CoreError::invalid("Responses text must be an object"))?;
    if text
        .keys()
        .any(|key| !matches!(key.as_str(), "verbosity" | "format"))
    {
        return Err(CoreError::invalid("unsupported Responses text option"));
    }
    if let Some(verbosity) = text.get("verbosity") {
        if !matches!(verbosity.as_str(), Some("low" | "medium" | "high")) {
            return Err(CoreError::invalid("invalid Responses verbosity"));
        }
        if !text.contains_key("format") {
            return Ok(());
        }
    }
    let format = text
        .get("format")
        .and_then(serde_json::Value::as_object)
        .ok_or_else(|| CoreError::invalid("text.format must be an object"))?;
    validate_named_format(format)
}

pub(crate) fn validate_responses_wire(request: &ResponseRequest) -> Result<()> {
    validate_sampling(
        request.temperature,
        request.top_p,
        request.top_logprobs,
        WireMode::Responses,
    )?;
    if let Some(text) = &request.text {
        validate_text(text)?;
    }
    request.validate_message_roles()?;
    request.validate_image_roles(WireMode::Responses)?;
    request.validate_tool_image_resolution()?;
    crate::tool_choice::validate_host_tool_choice(request.tool_choice.as_ref(), &request.tools)?;
    validate_tools(&request.tools)
}

fn validate_tools(tools: &[ToolSchema]) -> Result<()> {
    crate::chat::validate_function_tool_schemas(tools)?;
    // The host only has a free-form execution contract for apply_patch.
    let mut names = std::collections::BTreeSet::new();
    for (index, tool) in tools.iter().enumerate() {
        if tool.kind == "custom" && tool.function.name != "apply_patch" {
            return Err(CoreError::invalid(format!(
                "tools[{index}]: unsupported custom tool name"
            )));
        }
        if matches!(tool.kind.as_str(), "function" | "custom") && !names.insert(&tool.function.name)
        {
            return Err(CoreError::invalid(format!(
                "tools[{index}]: duplicate tool name"
            )));
        }
    }
    Ok(())
}

fn prepare(client: &ModelClient, request: &mut ResponseRequest) -> Result<()> {
    client.prepare_response_sampling(request)?;
    client.prepare_tools(request);
    client.validate_response_image_contract(request)?;
    request.validate_history()?;
    client.validate_output_tokens(request.max_output_tokens)?;
    crate::provider_validation::ProviderValidation::for_endpoint(&client.config().base_url)
        .responses(request)
}

#[async_trait::async_trait]
impl WireCodec for ResponsesCodec {
    fn media_contract(&self) -> MediaContract {
        MediaContract {
            files: FilesApi::OpenAi,
            image_file_ids: true,
            tool_images: true,
        }
    }

    fn supports_search_history(&self) -> bool {
        true
    }

    fn tool_contract(&self, mut policy: crate::ToolProtocol) -> crate::ToolProtocol {
        use crate::ToolUpdate;
        policy.messages_tool_reference = false;
        // Responses can add definitions via client search. There is no
        // corresponding removal item, so rebuild on revocation.
        policy.native_search &= policy.tool_update != Some(ToolUpdate::LeadingOnly);
        policy.tool_update = Some(if policy.native_search {
            ToolUpdate::AdditionOnly
        } else {
            ToolUpdate::LeadingOnly
        });
        policy
    }

    fn metering_contract(&self, metering: TokenMetering) -> TokenMetering {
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
        prepare(client, &mut request)?;
        crate::image_input::validate_response_payloads(request.clone(), cancel.clone()).await?;
        let effort = client.wire_reasoning_effort(&request.model, request.reasoning_effort)?;
        let typed = request::project(&request, effort.as_deref(), request.cache_session)?;
        let cancel = cancel.unwrap_or_else(|| Arc::new(AtomicBool::new(false)));
        let mut stream = client
            .stream_sdk(crate::sdk::SdkRequest::Responses(typed), cancel)
            .await?;
        let mut accumulator =
            crate::ResponseAccumulator::new().with_secret(&client.config().api_key);
        accumulator.bind_namespaces(&request);
        while let Some(event) = stream.next().await? {
            let crate::sdk::SdkEvent::Responses(event) = event else {
                return Err(deepagent_core::error::CoreError::invalid(
                    "SDK event protocol mismatch",
                ));
            };
            if accumulator
                .push_event(*event, observer)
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
        prepare(client, &mut request)?;
        let effort = client.wire_reasoning_effort(&request.model, request.reasoning_effort)?;
        let body = request::project(&request, effort.as_deref(), request.cache_session)?;
        let params = async_openai::types::responses::TokenCountsBody {
            model: body.model,
            instructions: body.instructions,
            input: Some(body.input),
            reasoning: body.reasoning,
            text: body.text,
            tool_choice: body.tool_choice,
            tools: body.tools,
            parallel_tool_calls: body.parallel_tool_calls,
            ..Default::default()
        };
        client
            .shared_sdk_runtime()?
            .count_response_input(client.config(), params)
            .await
    }

    fn validate_image_role(&self, role: &str) -> Result<()> {
        if matches!(role, "user" | "developer") {
            return Ok(());
        }
        Err(deepagent_core::error::CoreError::invalid("image_input_role_unsupported: Responses images require a user or developer message, or a function/custom tool output"))
    }

    fn legacy_reasoning_default(
        &self,
        capability: &crate::ModelCapability,
    ) -> Option<ReasoningEffort> {
        capability
            .effort
            .as_ref()?
            .default_level
            .as_deref()
            .and_then(ReasoningEffort::parse_responses)
            .filter(|effort| *effort != ReasoningEffort::None)
    }

    fn resolve_reasoning_effort(
        &self,
        capability: &crate::ModelCapability,
        requested: Option<ReasoningEffort>,
    ) -> Result<Option<ReasoningEffort>> {
        capability.resolve_reasoning_effort(requested)
    }

    fn name(&self) -> &'static str {
        "responses"
    }

    fn project_tools(
        &self,
        _client: &ModelClient,
        tools: &[ToolSchema],
        policy: crate::ToolProtocol,
    ) -> Result<Vec<serde_json::Value>> {
        validate_tools(tools)?;
        request::planned_tools(tools, policy, false)?
            .iter()
            .map(|t| Ok(serde_json::to_value(t)?))
            .collect()
    }

    fn encode_body(&self, client: &ModelClient, mut request: ResponseRequest) -> Result<String> {
        prepare(client, &mut request)?;
        client.encode_response_body(&request)
    }
}
