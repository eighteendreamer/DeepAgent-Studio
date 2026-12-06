//! Typed SDK entry for P1. Protocol projections migrate here in P2-P4; no wire fallback.
mod errors;
mod http;

use std::pin::Pin;
use std::sync::{atomic::AtomicBool, Arc};

use deepagent_core::error::{CoreError, Result};
use deepagent_tools::ToolExecutionContext;
use futures::{Stream, StreamExt};

use crate::{ModelClient, WireMode};
/// SDK-native Chat types shared with non-streaming host adapters.
pub use async_openai::types::chat;
pub use http::SdkRuntime;

/// Already-typed protocol request. SDK serialization is the only wire encoder here.
pub enum SdkRequest {
    Responses(async_openai::types::responses::CreateResponse),
    Chat(async_openai::types::chat::CreateChatCompletionRequest),
    Messages(anthropic_sdk::MessageCreateParams),
}

impl SdkRequest {
    pub fn wire_mode(&self) -> WireMode {
        match self {
            Self::Responses(_) => WireMode::Responses,
            Self::Chat(_) => WireMode::ChatCompletions,
            Self::Messages(_) => WireMode::Messages,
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

pub struct SdkStream {
    stream: Option<EventStream>,
    execution: ToolExecutionContext,
    context: http::Context,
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
        let runtime = self
            .sdk_runtime
            .get_or_init(|| {
                self.transport_sdk_runtime()
                    .map(Arc::new)
                    .map_err(|_| "SDK HTTP runtime is unavailable; custom legacy HTTP clients require explicit with_sdk_runtime configuration".to_string())
            })
            .as_ref()
            .map_err(CoreError::invalid)?;
        let context = Arc::new(std::sync::Mutex::new(http::Attempt {
            secret: self.config().api_key.clone(),
            ..Default::default()
        }));
        let make = runtime.start(self.config(), request, context.clone());
        let stream = tokio::select! {
            biased;
            _ = execution.cancelled() => return Err(CoreError::other("request cancelled")),
            result = tokio::time::timeout(runtime.timeouts.first_byte.min(runtime.timeouts.total), make) => {
                result.map_err(|_| errors::local(&context, "sdk_header_timeout", "response headers deadline exceeded"))??
            }
        };
        Ok(SdkStream {
            stream: Some(stream),
            execution,
            context,
        })
    }

    /// Inject proxy/TLS/runtime policy before use; never accepted from model-generated input.
    pub fn with_sdk_runtime(mut self, runtime: SdkRuntime) -> Self {
        self.sdk_runtime = std::sync::OnceLock::from(Ok(Arc::new(runtime)));
        self
    }
}
