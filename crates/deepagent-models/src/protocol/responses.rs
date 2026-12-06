pub(super) mod request;

use super::*;

pub(super) struct ResponsesCodec;

#[async_trait::async_trait]
impl WireCodec for ResponsesCodec {
    async fn stream(
        &self,
        client: &ModelClient,
        mut request: ResponseRequest,
        observer: &mut dyn DeltaObserver,
        cancel: Option<Arc<AtomicBool>>,
    ) -> Result<Response> {
        request.stream = true;
        client.prepare_response_sampling(&mut request)?;
        request.validate()?;
        client.validate_output_tokens(request.max_output_tokens)?;
        client.validate_response_image_contract(&request)?;
        crate::image_input::validate_response_payloads(request.clone(), cancel.clone()).await?;
        let effort = client.wire_reasoning_effort(&request.model, request.reasoning_effort)?;
        let typed = request::project(&request, effort.as_deref(), request.cache_session)?;
        let cancel = cancel.unwrap_or_else(|| Arc::new(AtomicBool::new(false)));
        let mut stream = client
            .stream_sdk(crate::sdk::SdkRequest::Responses(typed), cancel)
            .await?;
        let mut accumulator =
            crate::ResponseAccumulator::new().with_secret(&client.config().api_key);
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

    fn decoder(&self) -> Result<Box<dyn StreamDecoder>> {
        // Never reachable from the Responses entry; the legacy sender must not dispatch here.
        Err(deepagent_core::error::CoreError::invalid(
            "Responses uses SDK typed events",
        ))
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
    ) -> Result<Vec<serde_json::Value>> {
        crate::chat::response_tools_to_wire(tools)
    }

    fn encode_body(&self, client: &ModelClient, request: ResponseRequest) -> Result<String> {
        let mut request = client.prepare_response_request(request);
        request.reasoning_effort =
            client.effective_reasoning_effort(&request.model, request.reasoning_effort)?;
        client.encode_response_body(&request)
    }
}
