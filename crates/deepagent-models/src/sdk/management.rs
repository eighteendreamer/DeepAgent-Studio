//! Management resources use the same SDK pool, authentication guards and error mapping.
use std::{
    future::Future,
    sync::{Arc, Mutex},
};

use deepagent_core::error::{CoreError, Result};

use super::{
    errors,
    http::{validate_endpoint, Attempt, Context, Guard},
    SdkRuntime,
};
use crate::protocol::{codec_for, FilesApi};
use crate::{discovery::ModelsResponse, ModelConfig, ModelInfo, WireMode};

fn validate_file_reference(id: &str) -> Result<()> {
    if !crate::file_references::valid_file_id(id) {
        return Err(CoreError::invalid("invalid provider file reference"));
    }
    Ok(())
}

impl SdkRuntime {
    fn management_runtime(&self) -> Self {
        let mut runtime = self.clone();
        // Preserve the former bounded management response size independently
        // of the larger streaming-generation budget.
        runtime.stream_limit = runtime.stream_limit.min(16 * 1024 * 1024);
        runtime
    }

    fn management_context(&self, config: &ModelConfig) -> Result<Context> {
        validate_endpoint(&config.base_url)?;
        if config.api_key.trim().is_empty()
            || reqwest_sdk::header::HeaderValue::from_str(&format!("Bearer {}", config.api_key))
                .is_err()
        {
            return Err(CoreError::invalid("invalid SDK credential header"));
        }
        Ok(Arc::new(Mutex::new(Attempt {
            secret: config.api_key.clone(),
            ..Default::default()
        })))
    }

    pub(super) fn anthropic(
        &self,
        config: &ModelConfig,
        context: Context,
    ) -> Result<anthropic_sdk::Anthropic> {
        if self.executor.is_some() {
            return Err(CoreError::invalid(
                "OpenAI HTTP executor cannot send Messages; inject a Messages SDK HTTP runtime",
            ));
        }
        let api_root = crate::messages::api_root(&config.base_url);
        anthropic_sdk::Anthropic::new(anthropic_sdk::ClientOptions {
            api_key: anthropic_sdk::Nullable::Set(config.api_key.clone()),
            auth_token: anthropic_sdk::Nullable::Null,
            base_url: Some(api_root.strip_suffix("/v1").unwrap_or(&api_root).into()),
            timeout: Some(self.timeouts.total.as_millis().min(u64::MAX as u128) as u64),
            max_retries: Some(0),
            http_client: Some(self.client.clone()),
            middlewares: vec![Arc::new(Guard {
                context: context.clone(),
                stream_limit: self.stream_limit,
                idle: self.timeouts.idle,
            })],
            log_level: Some(anthropic_sdk::LogLevel::Off),
            ..Default::default()
        })
        .map_err(|e| errors::anthropic(e, &context))
    }

    async fn management_deadline<T>(
        &self,
        context: &Context,
        operation: impl Future<Output = Result<T>>,
    ) -> Result<T> {
        tokio::time::timeout(self.timeouts.total, operation)
            .await
            .map_err(|_| {
                errors::local(context, "total_timeout", "SDK management request timed out")
            })?
    }

    pub(crate) async fn count_response_input(
        &self,
        config: &ModelConfig,
        params: async_openai::types::responses::TokenCountsBody,
    ) -> Result<Option<u32>> {
        let context = self.management_context(config)?;
        let response = self
            .management_runtime()
            .openai(config, context.clone())
            .responses()
            .get_input_token_counts(params)
            .await
            .map_err(|e| errors::openai(e, &context))?;
        Ok(Some(response.input_tokens))
    }

    pub(crate) async fn count_message_input(
        &self,
        config: &ModelConfig,
        params: anthropic_sdk::MessageCountTokensParams,
    ) -> Result<Option<u32>> {
        let context = self.management_context(config)?;
        let response = self
            .management_runtime()
            .anthropic(config, context.clone())?
            .messages()
            .count_tokens(&params)
            .await
            .map_err(|e| errors::anthropic(e, &context))?;
        Ok(u32::try_from(response.input_tokens).ok())
    }

    pub async fn list_models(&self, config: &ModelConfig) -> Result<Vec<ModelInfo>> {
        let mut runtime = self.management_runtime();
        runtime.timeouts.total = runtime
            .timeouts
            .total
            .min(std::time::Duration::from_secs(30));
        let context = self.management_context(config)?;
        runtime
            .management_deadline(&context, async {
                if config.wire_mode != WireMode::Messages {
                    // SDK Model omits the published capacity/modality/effort extensions.
                    // Its documented BYOT endpoint decodes those into the existing domain
                    // catalog directly; no raw JSON parser or second HTTP client is used.
                    let response: ModelsResponse = runtime
                        .openai(config, context.clone())
                        .models()
                        .list_byot()
                        .await
                        .map_err(|e| errors::openai(e, &context))?;
                    return Ok(response.data);
                }
                let client = runtime.anthropic(config, context.clone())?;
                let mut output = Vec::new();
                let mut after = None;
                let native_result = async {
                    loop {
                        let page = client
                            .models()
                            .list(Some(&anthropic_sdk::resources::models::ModelListParams {
                                after_id: after.clone(),
                                ..Default::default()
                            }))
                            .await
                            .map_err(|e| errors::anthropic(e, &context))?;
                        output.extend(page.data.into_iter().map(|model| {
                            ModelInfo {
                                deepagent_metering: crate::tokenizer::TokenMetering {
                                    remote_input_count: model
                                        .deepagent_metering
                                        .is_some_and(|m| m.remote_input_count),
                                    ..Default::default()
                                },
                                supports_tools: model.supports_tools,
                                tool_protocol: model.tool_protocol.map(|policy| {
                                    use anthropic_sdk::resources::models::ModelToolUpdate;
                                    crate::ToolProtocol {
                                        messages_tool_reference: policy.messages_tool_reference,
                                        tool_update: policy.tool_update.map(
                                            |update| match update {
                                                ModelToolUpdate::LeadingOnly => {
                                                    crate::ToolUpdate::LeadingOnly
                                                }
                                                ModelToolUpdate::AdditionOnly => {
                                                    crate::ToolUpdate::AdditionOnly
                                                }
                                                ModelToolUpdate::InHistory => {
                                                    crate::ToolUpdate::InHistory
                                                }
                                            },
                                        ),
                                        max_schema_bytes: policy.max_schema_bytes,
                                        max_total_bytes: policy.max_total_bytes,
                                        max_description_chars: policy.max_description_chars,
                                        ..Default::default()
                                    }
                                }),
                                id: model.id,
                                object: model.type_name,
                                owned_by: String::new(),
                                context_window: model.context_window,
                                max_output_tokens: model.max_output_tokens,
                                input_modalities: model.input_modalities,
                                effort: model.effort.map(|effort| {
                                    crate::discovery::ModelEffortMetadata {
                                        supported_levels: effort.supported_levels,
                                        default_level: effort.default_level,
                                    }
                                }),
                            }
                        }));
                        if !page.has_more {
                            break;
                        }
                        let next = page
                            .last_id
                            .filter(|id| !id.is_empty() && Some(id) != after.as_ref())
                            .ok_or_else(|| {
                                CoreError::invalid("SDK model catalog pagination did not advance")
                            })?;
                        after = Some(next);
                    }
                    Ok::<_, CoreError>(output)
                }
                .await;
                match native_result {
                    Ok(output) => Ok(output),
                    Err(error) if is_sdk_decode_error(&error) => {
                        // Some local gateways expose an OpenAI-compatible registry while
                        // inference remains configured for the Messages wire. Retry model
                        // discovery through the generic `/v1/models` decoder only after the
                        // native Anthropic shape has proved incompatible.
                        let mut fallback_config = config.clone();
                        fallback_config.base_url = crate::messages::api_root(&config.base_url);
                        runtime
                            .openai(&fallback_config, context.clone())
                            .models()
                            .list_byot()
                            .await
                            .map(|response: ModelsResponse| response.data)
                            .map_err(|e| errors::openai(e, &context))
                    }
                    Err(error) => Err(error),
                }
            })
            .await
    }

    /// Explicit SDK Files operation. Callers supply the purpose/expiration; inference
    /// never probes uploads automatically or changes image representation after failure.
    pub async fn create_file(
        &self,
        config: &ModelConfig,
        request: async_openai::types::files::CreateFileRequest,
    ) -> Result<async_openai::types::files::OpenAIFile> {
        let runtime = self.management_runtime();
        if codec_for(config.wire_mode).media_contract().files == FilesApi::MessagesBeta {
            return Err(CoreError::invalid(
                "OpenAI Files request requires an OpenAI protocol",
            ));
        }
        let context = self.management_context(config)?;
        let file = self
            .management_deadline(&context, async {
                runtime
                    .openai(config, context.clone())
                    .files()
                    .create(request)
                    .await
                    .map_err(|e| errors::openai(e, &context))
            })
            .await?;
        validate_file_reference(&file.id)?;
        Ok(file)
    }

    pub async fn upload_message_file(
        &self,
        config: &ModelConfig,
        request: anthropic_sdk::resources::beta::files::FileUploadParams,
    ) -> Result<anthropic_sdk::resources::beta::files::FileMetadata> {
        let runtime = self.management_runtime();
        if codec_for(config.wire_mode).media_contract().files != FilesApi::MessagesBeta {
            return Err(CoreError::invalid(
                "Messages Files request requires the Messages protocol",
            ));
        }
        let context = self.management_context(config)?;
        let file = self
            .management_deadline(&context, async {
                runtime
                    .anthropic(config, context.clone())?
                    .beta()
                    .files()
                    .upload(&request)
                    .await
                    .map_err(|e| errors::anthropic(e, &context))
            })
            .await?;
        validate_file_reference(&file.id)?;
        Ok(file)
    }

    pub async fn delete_file(&self, config: &ModelConfig, id: &str) -> Result<()> {
        let runtime = self.management_runtime();
        validate_file_reference(id)?;
        let context = self.management_context(config)?;
        self.management_deadline(&context, async {
            if codec_for(config.wire_mode).media_contract().files == FilesApi::MessagesBeta {
                let deleted = runtime
                    .anthropic(config, context.clone())?
                    .beta()
                    .files()
                    .delete(id, None)
                    .await
                    .map_err(|e| errors::anthropic(e, &context))?;
                if deleted.id != id {
                    return Err(CoreError::invalid(
                        "SDK file deletion identity does not match",
                    ));
                }
            } else {
                let deleted = runtime
                    .openai(config, context.clone())
                    .files()
                    .delete(id)
                    .await
                    .map_err(|e| errors::openai(e, &context))?;
                if !deleted.deleted || deleted.id != id {
                    return Err(CoreError::invalid("SDK file deletion was not confirmed"));
                }
            }
            Ok(())
        })
        .await
    }
}

fn is_sdk_decode_error(error: &CoreError) -> bool {
    matches!(
        error,
        CoreError::Provider {
            code: Some(code),
            ..
        } if code == "sdk_decode_error"
    )
}
