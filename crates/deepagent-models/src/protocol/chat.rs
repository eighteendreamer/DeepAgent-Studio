use super::*;
use crate::ResponseInputItem;

pub(crate) struct ChatCompletionsCodec;

#[async_trait::async_trait]
impl WireCodec for ChatCompletionsCodec {
    fn metering_contract(&self, mut metering: TokenMetering) -> TokenMetering {
        metering.remote_input_count = false;
        metering
    }

    async fn stream(
        &self,
        client: &ModelClient,
        mut request: ResponseRequest,
        observer: &mut dyn DeltaObserver,
        cancel: Option<Arc<AtomicBool>>,
    ) -> Result<Response> {
        client.validate_response_image_contract(&request)?;
        client.prepare_tools(&mut request);
        self.stream_chat(
            client,
            response_to_chat_completion(request)?,
            observer,
            cancel,
        )
        .await
    }

    fn validate_image_role(&self, role: &str) -> Result<()> {
        if role == "user" {
            return Ok(());
        }
        Err(deepagent_core::error::CoreError::invalid(
            "image_input_role_unsupported: Chat Completions images require a user message",
        ))
    }

    fn validate_tool_images(&self, request: &ResponseRequest) -> Result<()> {
        if request.input.iter().any(|item| {
            matches!(item,
                ResponseInputItem::FunctionCallOutput { output, .. }
                | ResponseInputItem::CustomToolCallOutput { output, .. }
                if output.attachments().next().is_some())
        }) {
            return Err(deepagent_core::error::CoreError::invalid(
                "image_input_tool_output_unsupported: Chat Completions tool output does not support the Responses image contract; select Responses",
            ));
        }
        Ok(())
    }

    fn name(&self) -> &'static str {
        "chat_completions"
    }

    fn project_tools(
        &self,
        _client: &ModelClient,
        tools: &[ToolSchema],
        _policy: crate::ToolProtocol,
    ) -> Result<Vec<serde_json::Value>> {
        crate::chat_completions::chat_tools_to_wire(tools)
    }

    fn encode_body(&self, client: &ModelClient, mut request: ResponseRequest) -> Result<String> {
        client.prepare_tools(&mut request);
        let mut chat = response_to_chat_completion(request)?;
        chat.stream = true;
        client.apply_chat_defaults(&mut chat)?;
        client.encode_chat_body(&chat)
    }
}

impl ChatCompletionsCodec {
    pub(crate) async fn stream_chat(
        &self,
        client: &ModelClient,
        mut request: crate::ChatCompletionRequest,
        observer: &mut dyn DeltaObserver,
        cancel: Option<Arc<AtomicBool>>,
    ) -> Result<Response> {
        request.stream = true;
        client.apply_chat_defaults(&mut request)?;
        request.validate()?;
        client.validate_chat_image_contract(&request)?;
        crate::image_input::validate_chat_payloads(request.clone(), cancel.clone()).await?;
        let typed = client.project_chat_request(&request)?;
        let mut stream = client
            .stream_sdk_request(
                crate::sdk::SdkRequest::Chat(typed),
                cancel.unwrap_or_else(|| Arc::new(AtomicBool::new(false))),
            )
            .await?;
        let inline_thinking_tags = client.capability(&request.model).inline_thinking_tags;
        let mut accumulator =
            crate::ChatCompletionAccumulator::new().with_inline_thinking_tags(inline_thinking_tags);
        while let Some(event) = stream.next().await? {
            let crate::sdk::SdkEvent::Chat(chunk) = event else {
                return Err(deepagent_core::error::CoreError::invalid(
                    "SDK event protocol mismatch",
                ));
            };
            accumulator
                .push_chunk(chunk, observer)
                .map_err(|error| stream.contextualize(error))?;
        }
        accumulator
            .complete(observer)
            .map_err(|error| stream.contextualize(error))?;
        accumulator
            .finish()
            .map_err(|error| stream.contextualize(error))
    }
}
