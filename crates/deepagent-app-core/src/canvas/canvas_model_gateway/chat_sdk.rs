//! Non-streaming Chat uses the same SDK HTTP policy as the main model client.
use super::*;
use deepagent_models::sdk::chat as sdk;
use deepagent_models::{classify_model_error, ModelFailureKind};

pub(super) fn request(
    model: &str,
    input: &CanvasModelRequest,
) -> CanvasResult<sdk::CreateChatCompletionRequest> {
    validate_generation_options(CanvasProtocol::OpenAi, CanvasRequestKind::Chat, input)?;
    validate_native_document_inputs(CanvasProtocol::OpenAi, CanvasRequestKind::Chat, input)?;
    let mut messages = Vec::new();
    if let Some(system) = input
        .system_prompt
        .as_deref()
        .filter(|s| !s.trim().is_empty())
    {
        messages.push(sdk::ChatCompletionRequestSystemMessage::from(system).into());
    }
    let content = if input.images.is_empty() && input.documents.is_none() {
        sdk::ChatCompletionRequestUserMessageContent::Text(input.prompt.clone())
    } else {
        let mut parts = vec![sdk::ChatCompletionRequestUserMessageContentPart::Text(
            sdk::ChatCompletionRequestMessageContentPartText {
                text: input.prompt.clone(),
                ..Default::default()
            },
        )];
        for image in &input.images {
            parts.push(sdk::ChatCompletionRequestUserMessageContentPart::ImageUrl(
                sdk::ChatCompletionRequestMessageContentPartImage {
                    image_url: sdk::ImageUrl {
                        url: image.data_url.clone(),
                        detail: None,
                    },
                    ..Default::default()
                },
            ));
        }
        if let Some(documents) = &input.documents {
            for file in &documents.files {
                parts.push(sdk::ChatCompletionRequestUserMessageContentPart::File(
                    sdk::ChatCompletionRequestMessageContentPartFile {
                        file: sdk::FileObject {
                            filename: Some(file.name.clone()),
                            file_data: Some(format!(
                                "data:{};base64,{}",
                                file.mime,
                                base64::engine::general_purpose::STANDARD.encode(&file.bytes)
                            )),
                            file_id: None,
                        },
                        ..Default::default()
                    },
                ));
            }
        }
        sdk::ChatCompletionRequestUserMessageContent::Array(parts)
    };
    messages.push(
        sdk::ChatCompletionRequestUserMessage {
            content,
            ..Default::default()
        }
        .into(),
    );
    Ok(sdk::CreateChatCompletionRequest {
        model: model.into(),
        messages,
        stream: Some(false),
        temperature: input.temperature,
        max_completion_tokens: input.max_tokens,
        ..Default::default()
    })
}

fn error(error: deepagent_core::error::CoreError) -> CanvasError {
    if matches!(&error, deepagent_core::error::CoreError::Provider { code: Some(code), .. }
        if code == "sdk_response_too_large")
    {
        return CanvasError::new(CanvasErrorCode::ResponseBodyTooLarge, error.to_string());
    }
    let code = match &error {
        deepagent_core::error::CoreError::Provider {
            status: Some(status),
            ..
        } if *status >= 400 => classify_status(*status, "").code,
        _ => match classify_model_error(&error) {
            ModelFailureKind::Authentication | ModelFailureKind::Permission => {
                CanvasErrorCode::SecretMissing
            }
            kind if kind.retryable() => CanvasErrorCode::TransientFailure,
            _ => CanvasErrorCode::ProviderFailure,
        },
    };
    // SDK errors already omit response bodies and redact the configured credential.
    CanvasError::new(code, error.to_string())
}

impl CanvasModelGateway {
    pub(super) async fn call_chat_sdk(
        &self,
        candidate: &ResolvedCanvasModel,
        input: &CanvasModelRequest,
        sink: Option<&dyn CanvasUsageSink>,
    ) -> CanvasResult<GatewayOutput> {
        let request = request(&candidate.model.id, input)?;
        let runtime = self
            .sdk_runtime
            .get_or_init(|| {
                deepagent_models::sdk::SdkRuntime::system(Default::default())
                    .map_err(|error| error.to_string())
            })
            .as_ref()
            .map_err(|message| CanvasError::invalid(message.clone()))?;
        let config = deepagent_models::ModelConfig {
            base_url: candidate.provider.base_url.clone(),
            api_key: provider_api_key(candidate)?,
            defaults: Default::default(),
            wire_mode: deepagent_models::WireMode::ChatCompletions,
            capabilities: vec![],
            prefer_model_reasoning_default: false,
        };
        if let Some(sink) = sink {
            sink.before_call()
                .map_err(|e| CanvasError::invalid(e.to_string()))?;
        }
        let response = runtime
            .complete_chat(
                &config,
                request,
                Duration::from_millis(input.timeout_ms.max(1_000)),
            )
            .await;
        let (usage, raw_usage) = match response.as_ref().ok().and_then(|r| r.usage.as_ref()) {
            Some(typed) => (
                deepagent_models::chat_completions::project_chat_usage(typed).ok(),
                Some(deepagent_models::usage::sanitized_provider_usage(
                    &serde_json::to_value(typed)
                        .map_err(|e| CanvasError::invalid(e.to_string()))?,
                )),
            ),
            None => (None, None),
        };
        if let Some(sink) = sink {
            sink.record(CanvasUsageReport {
                provider_id: Some(candidate.provider.id.clone()),
                model_id: candidate.model.id.clone(),
                usage,
                raw_usage: raw_usage.clone(),
            });
            sink.checkpoint()
                .map_err(|e| CanvasError::invalid(e.to_string()))?;
        }
        let response = response.map_err(error)?;
        if response.id.is_empty()
            || response.model.is_empty()
            || response.object != "chat.completion"
            || response.choices.len() != 1
        {
            return Err(CanvasError::new(
                CanvasErrorCode::ProviderFailure,
                "invalid SDK Chat completion identity or choices",
            ));
        }
        let choice = response.choices.into_iter().next().expect("one choice");
        if choice.index != 0
            || choice.message.role != sdk::Role::Assistant
            || choice.finish_reason != Some(sdk::FinishReason::Stop)
            || choice
                .message
                .tool_calls
                .as_ref()
                .is_some_and(|calls| !calls.is_empty())
        {
            return Err(CanvasError::new(
                CanvasErrorCode::ProviderFailure,
                "canvas text completion did not finish successfully",
            ));
        }
        let text = choice
            .message
            .content
            .filter(|text| !text.trim().is_empty())
            .ok_or_else(|| {
                CanvasError::new(
                    CanvasErrorCode::ProviderFailure,
                    "provider response contained no text",
                )
            })?;
        Ok(GatewayOutput::Model(CanvasModelOutput::Text {
            text,
            reasoning: choice.message.reasoning_content.and_then(non_empty),
            provider_id: candidate.provider.id.clone(),
            model_id: candidate.model.id.clone(),
            usage,
            raw_usage,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{
        deepseek_usage_completion_payload, local_text_gateway, spawn_single_chat_json_responder,
    };
    use super::*;
    #[derive(Default)]
    struct Sink(Mutex<Vec<CanvasUsageReport>>);
    impl CanvasUsageSink for Sink {
        fn record(&self, report: CanvasUsageReport) {
            self.0.lock().unwrap().push(report);
        }
    }
    #[tokio::test]
    async fn canvas_chat_sdk_records_usage_before_rejecting_incomplete_finish() {
        for finish in ["stop", "length", "content_filter", "aborted"] {
            let mut payload = deepseek_usage_completion_payload();
            payload["choices"][0]["finish_reason"] = finish.into();
            let (url, captured) = spawn_single_chat_json_responder(payload);
            let (gateway, id) = local_text_gateway(url, "fixture");
            let candidate = gateway.providers.resolve_model(&id, "fixture").unwrap();
            let sink = Sink::default();
            let mut input = CanvasModelRequest::text("synthetic");
            input.max_tokens = Some(42);
            input.system_prompt = Some("system".into());
            input.images.push(CanvasImageInput {
                data_url: "data:image/png;base64,c3ludGhldGlj".into(),
            });
            let result = gateway.call_chat_sdk(&candidate, &input, Some(&sink)).await;
            assert_eq!(result.is_ok(), finish == "stop");
            let reports = sink.0.lock().unwrap();
            assert_eq!(reports.len(), 1);
            assert_eq!(reports[0].usage.unwrap().total_tokens, 120);
            let captured = captured.lock().unwrap();
            let body = captured.as_ref().unwrap();
            assert_eq!(body["max_completion_tokens"], 42);
            assert_eq!(body["messages"][0]["role"], "system");
            assert_eq!(body["messages"][1]["content"][1]["type"], "image_url");
        }
    }
}
