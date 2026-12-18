//! Typed SDK entry for P1. Protocol projections migrate here in P2-P4; no wire fallback.
mod diagnostic;
mod errors;
mod http;
mod management;
pub use diagnostic::{identifier as diagnostic_identifier, WireRequest};

use std::pin::Pin;
use std::sync::{atomic::AtomicBool, Arc};

use deepagent_core::error::{CoreError, Result};
use deepagent_tools::ToolExecutionContext;
use futures::{Stream, StreamExt};

use crate::{ModelClient, WireMode};
pub use http::SdkRuntime;

/// Already-typed protocol request. SDK serialization is the only wire encoder here.
pub enum SdkRequest {
    Responses(async_openai::types::responses::CreateResponse),
    Chat(async_openai::types::chat::CreateChatCompletionRequest),
    Messages(anthropic_sdk::MessageCreateParams),
    MessagesWithReferences(anthropic_sdk::resources::beta::messages::BetaMessageCreateParams),
}

impl SdkRequest {
    pub fn wire_mode(&self) -> WireMode {
        match self {
            Self::Responses(_) => WireMode::Responses,
            Self::Chat(_) => WireMode::ChatCompletions,
            Self::Messages(_) | Self::MessagesWithReferences(_) => WireMode::Messages,
        }
    }
}

/// SDK-decoded events, before the existing application's semantic projection.
pub enum SdkEvent {
    Responses(Box<async_openai::types::responses::ResponseStreamEvent>),
    Chat(async_openai::types::chat::CreateChatCompletionStreamResponse),
    Messages(anthropic_sdk::MessageStreamEvent),
}

type EventStream = Pin<Box<dyn Stream<Item = Result<SdkEvent>> + Send>>;

/// Safe, content-free measurements for one physical SDK request attempt.
///
/// Request/response bodies and credentials are deliberately excluded. The
/// runtime adds prompt/context accounting before persisting its own receipt.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SdkAttemptReceipt {
    #[serde(default)]
    pub wire: Option<WireRequest>,
    #[serde(default)]
    pub protocol: Option<WireMode>,
    #[serde(default)]
    pub http_status: Option<u16>,
    #[serde(default)]
    pub retry_after_ms: Option<u64>,
    pub request_bytes: usize,
    pub response_bytes: usize,
    pub first_byte_ms: Option<u64>,
    pub stream_gap_max_ms: Option<u64>,
    pub error_kind: Option<String>,
}

pub struct SdkStream {
    stream: Option<EventStream>,
    execution: ToolExecutionContext,
    context: http::Context,
    receipt_sink: Arc<std::sync::Mutex<Option<SdkAttemptReceipt>>>,
}

impl SdkStream {
    /// SDK decoding and host semantic validation share the same safe HTTP metadata.
    pub(crate) fn contextualize(&self, error: CoreError) -> CoreError {
        match error {
            CoreError::Provider {
                status,
                code,
                message,
                retry_after_ms,
                request_id,
            } => {
                let context = self.context.lock().unwrap();
                CoreError::provider_with_metadata(
                    status.or(context.status),
                    code,
                    message,
                    retry_after_ms.or(context.retry_after_ms),
                    request_id.or_else(|| context.request_id.clone()),
                )
            }
            other => other,
        }
    }
    /// Cancellation comes from the existing run; dropping this stream releases the SDK body.
    /// EOF is not a successful turn: the P2-P4 projector must require its protocol terminal.
    pub async fn next(&mut self) -> Result<Option<SdkEvent>> {
        let Some(stream) = self.stream.as_mut() else {
            return Ok(None);
        };
        let result = tokio::select! {
            biased;
            _ = self.execution.cancelled() => Err(CoreError::other("request cancelled")),
            result = stream.next() => result.transpose(),
        };
        if !matches!(result, Ok(Some(_))) {
            self.stream.take();
        }
        result
    }
}

impl Drop for SdkStream {
    fn drop(&mut self) {
        let receipt = self.context.lock().unwrap().receipt();
        *self.receipt_sink.lock().unwrap() = Some(receipt);
    }
}

impl ModelClient {
    /// Reuse the current registry-bound endpoint/key and protocol. This is the single
    /// typed migration seam; legacy codecs are removed individually in P2-P4.
    pub async fn stream_sdk(
        &self,
        request: SdkRequest,
        cancel: Arc<AtomicBool>,
    ) -> Result<SdkStream> {
        if request.wire_mode() != self.config().wire_mode {
            return Err(CoreError::invalid(
                "SDK request does not match configured protocol",
            ));
        }
        self.stream_sdk_request(request, cancel).await
    }

    /// A concrete native API selects its protocol explicitly; retain the existing
    /// direct Chat entry even when the client's default Response route differs.
    pub(crate) async fn stream_sdk_request(
        &self,
        request: SdkRequest,
        cancel: Arc<AtomicBool>,
    ) -> Result<SdkStream> {
        tracing::debug!(wire_mode = ?request.wire_mode(), "starting typed SDK request");
        let execution = ToolExecutionContext::new(cancel);
        let runtime = self.shared_sdk_runtime()?;
        let context = Arc::new(std::sync::Mutex::new(http::Attempt {
            protocol: Some(request.wire_mode()),
            secret: self.config().api_key.clone(),
            ..Default::default()
        }));
        let receipt_sink = self.sdk_attempt_receipt.clone();
        let make = runtime.start(self.config(), request, context.clone());
        let stream = tokio::select! {
            biased;
            _ = execution.cancelled() => {
                *receipt_sink.lock().unwrap() = Some(context.lock().unwrap().receipt());
                return Err(CoreError::other("request cancelled"));
            }
            result = tokio::time::timeout(runtime.timeouts.first_byte.min(runtime.timeouts.total), make) => {
                match result {
                    Ok(Ok(stream)) => stream,
                    Ok(Err(error)) => {
                        *receipt_sink.lock().unwrap() = Some(context.lock().unwrap().receipt());
                        return Err(error);
                    }
                    Err(_) => {
                        let (code, message, receipt) = {
                            let mut metadata = context.lock().unwrap();
                            metadata.timed_out = true;
                            if runtime.timeouts.total <= runtime.timeouts.first_byte {
                                metadata.total_timed_out = true;
                            } else {
                                metadata.first_byte_timed_out = true;
                            }
                            let code = if metadata.total_timed_out {
                                "total_timeout"
                            } else {
                                "first_byte_timeout"
                            };
                            let message = if metadata.total_timed_out {
                                "SDK total request deadline exceeded"
                            } else {
                                "SDK response headers deadline exceeded"
                            };
                            (code, message, metadata.receipt())
                        };
                        let error = errors::local(&context, code, message);
                        *receipt_sink.lock().unwrap() = Some(receipt);
                        return Err(error);
                    }
                }
            }
        };
        Ok(SdkStream {
            stream: Some(stream),
            execution,
            context,
            receipt_sink,
        })
    }

    pub fn can_count_input_remotely(&self, request: &crate::ResponseRequest) -> bool {
        self.token_metering(&request.model).remote_input_count
            && request.attachment_data_urls.is_empty()
            && request.image_file_ids.is_empty()
            && request
                .input
                .iter()
                .all(|item| item.image_attachments().is_empty())
    }

    /// Budget preflight only. The deployment explicitly declares this optional
    /// endpoint. Do not transmit media twice, probe alternate hosts, or publish
    /// an inference receipt for a measurement.
    pub async fn remote_input_tokens(
        &self,
        request: &crate::ResponseRequest,
        cancel: Option<Arc<AtomicBool>>,
    ) -> Result<Option<u32>> {
        if !self.can_count_input_remotely(request) {
            return Ok(None);
        }
        let execution = ToolExecutionContext::new(cancel.unwrap_or_default());
        let deadline = self
            .shared_sdk_runtime()?
            .timeouts
            .total
            .min(std::time::Duration::from_secs(2));
        let codec = crate::protocol::codec_for(self.config().wire_mode);
        tokio::select! {
            biased;
            _ = execution.cancelled() => Err(CoreError::other("request cancelled by user")),
            result = tokio::time::timeout(deadline, codec.count_input(self, request.clone())) => {
                let count = result.map_err(|_| CoreError::other("input count timed out"))??;
                // A zero count cannot validate a nonempty inference request.
                Ok(count.filter(|n| *n > 0))
            }
        }
    }

    pub(crate) fn shared_sdk_runtime(&self) -> Result<&Arc<SdkRuntime>> {
        self
            .sdk_runtime
            .get_or_init(|| {
                self.transport_sdk_runtime()
                    .map(Arc::new)
                    .map_err(|_| "SDK HTTP runtime is unavailable; custom legacy HTTP clients require explicit with_sdk_runtime configuration".to_string())
            })
            .as_ref()
            .map_err(CoreError::invalid)
    }

    /// Inject proxy/TLS/runtime policy before use; never accepted from model-generated input.
    pub fn with_sdk_runtime(mut self, runtime: SdkRuntime) -> Self {
        self.sdk_runtime = std::sync::OnceLock::from(Ok(Arc::new(runtime)));
        self
    }
}
