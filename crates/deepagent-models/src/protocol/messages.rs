use super::*;

pub(super) struct MessagesCodec;

#[async_trait::async_trait]
impl WireCodec for MessagesCodec {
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
        let typed = self.project(client, request)?;
        let mut stream = client
            .stream_sdk_request(
                crate::sdk::SdkRequest::Messages(typed),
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

    fn encode_body(&self, client: &ModelClient, request: ResponseRequest) -> Result<String> {
        crate::client::request_body::encode(&self.project(client, request)?)
    }
}

impl MessagesCodec {
    fn project(
        &self,
        client: &ModelClient,
        request: ResponseRequest,
    ) -> Result<anthropic_sdk::MessageCreateParams> {
        let mut request = client.prepare_response_request(request);
        if request.tool_protocol.has_budget() {
            client.project_tool_schemas(&request.model, &request.tools)?;
        }
        let auto_thinking = request.reasoning_effort.is_none();
        request.reasoning_effort =
            client.effective_reasoning_effort(&request.model, request.reasoning_effort)?;
        let max_tokens = request.max_output_tokens.ok_or_else(|| {
            deepagent_core::error::CoreError::invalid(
                "Messages requests require a positive max_output_tokens value",
            )
        })?;
        let effort = client.wire_reasoning_effort(&request.model, request.reasoning_effort)?;
        let format = client
            .capability(&request.model)
            .thinking
            .map(|thinking| thinking.thinking_format)
            .unwrap_or_default();
        crate::messages::project_request_with_auto(
            &request,
            max_tokens,
            effort.as_deref(),
            format,
            auto_thinking,
        )
    }
}
