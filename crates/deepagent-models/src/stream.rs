//! Responses semantic projection over SDK-decoded events. The SDK owns wire decoding.
use crate::chat::{FinishReason, Response, Usage};
use async_openai::types::responses as sdk;
use deepagent_core::error::{CoreError, Result};
use serde::{Deserialize, Serialize};
mod items;
#[path = "stream/stream_metadata.rs"]
mod metadata;
#[path = "stream/stream_sequence.rs"]
mod sequence;

#[derive(Default)]
pub struct ResponseAccumulator {
    sequence: sequence::Sequence,
    items: items::Items,
    response_id: Option<String>,
    provider_model: Option<String>,
    usage: Option<Usage>,
    raw_usage: Option<serde_json::Value>,
    terminal: Option<FinishReason>,
    failed: bool,
    secret: String,
}
impl std::fmt::Debug for ResponseAccumulator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ResponseAccumulator")
            .field("terminal", &self.terminal)
            .finish_non_exhaustive()
    }
}
impl ResponseAccumulator {
    pub fn new() -> Self {
        Self::default()
    }
    pub(crate) fn with_secret(mut self, secret: &str) -> Self {
        self.secret = secret.into();
        self
    }
    pub(crate) fn bind_namespaces(&mut self, request: &crate::ResponseRequest) {
        if request.tool_protocol.namespaces {
            self.items.namespaced.extend(
                request
                    .tools
                    .iter()
                    .filter(|tool| {
                        tool.kind == "function"
                            && crate::tool_protocol::split_name(&tool.function.name).is_some()
                    })
                    .map(|tool| tool.function.name.clone()),
            );
        }
    }
    /// Compatibility for callers already holding decoded SSE data. Production passes SDK events.
    /// The SDK enum is the only schema decoder; malformed/unknown events fail closed.
    pub fn push_sse_data_observed(
        &mut self,
        data: &str,
        observer: &mut dyn DeltaObserver,
    ) -> Result<bool> {
        let event = serde_json::from_str::<sdk::ResponseStreamEvent>(data).map_err(|_| {
            self.failed = true;
            CoreError::provider(
                None,
                Some("sdk_decode_error".into()),
                "SDK Responses event decoding failed",
            )
        })?;
        self.push_event(event, observer)
    }
    pub fn push_event(
        &mut self,
        event: sdk::ResponseStreamEvent,
        observer: &mut dyn DeltaObserver,
    ) -> Result<bool> {
        if self.failed {
            return Err(CoreError::other("Responses accumulator is invalid"));
        }
        let result = self.apply(event, observer);
        if result.is_err() {
            self.failed = true;
        }
        result
    }
    fn apply(
        &mut self,
        event: sdk::ResponseStreamEvent,
        observer: &mut dyn DeltaObserver,
    ) -> Result<bool> {
        use sdk::ResponseStreamEvent as E;
        if self.terminal.is_some() {
            return Err(items::invalid("event after terminal"));
        }
        let (number, kind) = metadata::header(&event);
        let gap = self
            .sequence
            .accept(number, matches!(event, E::ResponseCreated(_)))?;
        let lifecycle = match &event {
            E::ResponseCreated(v) => Some(&v.response),
            E::ResponseInProgress(v) => Some(&v.response),
            E::ResponseQueued(v) => Some(&v.response),
            E::ResponseCompleted(v) => Some(&v.response),
            E::ResponseIncomplete(v) => Some(&v.response),
            E::ResponseFailed(v) => Some(&v.response),
            _ => None,
        };
        if let Some(v) = lifecycle {
            // Numbered streams retain the original lifecycle contract. The compact
            // format omits timestamps together with numbering from response.created.
            if number.is_some() && v.created_at.is_none() {
                return Err(missing_stream_field("created_at"));
            }
            if v.id.trim().is_empty() || v.model.trim().is_empty() || v.object != "response" {
                return Err(CoreError::provider(
                    None,
                    Some("malformed_response_terminal".into()),
                    "invalid Responses lifecycle identity",
                ));
            }
            self.provider_model = Some(v.model.clone());
        }
        let response_id = lifecycle.map(|v| &v.id).or(match &event {
            E::ResponseMetadata(v) => Some(&v.response_id),
            _ => None,
        });
        if let Some(id) = response_id {
            if id.trim().is_empty() || self.response_id.as_ref().is_some_and(|old| old != id) {
                return Err(items::invalid("response identity changed or empty"));
            }
            self.response_id = Some(id.clone());
        }
        let (item_id, item_type, delta_chars) = metadata::detail(&event);
        let safe = |value: Option<String>| {
            value.filter(|v| self.secret.is_empty() || !v.contains(&self.secret))
        };
        observer.on_event(ModelStreamEvent::ResponseStreamEvent {
            event_type: kind.into(),
            response_id: safe(
                self.response_id
                    .as_deref()
                    .and_then(metadata::diagnostic_identifier),
            ),
            provider_model: safe(
                self.provider_model
                    .as_deref()
                    .and_then(metadata::diagnostic_identifier),
            ),
            sequence_number: number,
            sequence_gap: gap,
            item_id: safe(item_id),
            item_type,
            delta_chars,
        });
        match event {
            E::ResponseCreated(v) => self.observe_usage(v.response.usage, observer)?,
            E::ResponseInProgress(v) => self.observe_usage(v.response.usage, observer)?,
            E::ResponseQueued(v) => self.observe_usage(v.response.usage, observer)?,
            E::ResponseMetadata(_) => {}
            E::ResponseOutputItemAdded(v) => {
                if number.is_none() {
                    self.items.prepare_insertion(v.output_index, &v.item)?;
                }
                self.items.item(v.output_index, v.item, false, observer)?
            }
            E::ResponseOutputItemDone(v) => {
                self.items.item(v.output_index, v.item, true, observer)?
            }
            E::ResponseOutputTextDelta(v) => {
                self.items.text(
                    v.output_index,
                    v.item_id.as_deref(),
                    v.content_index,
                    &v.delta,
                    false,
                )?;
                observer.on_event(ModelStreamEvent::ContentDelta { text: v.delta });
            }
            E::ResponseRefusalDelta(v) => {
                self.items.text(
                    v.output_index,
                    Some(&v.item_id),
                    v.content_index,
                    &v.delta,
                    false,
                )?;
                observer.on_event(ModelStreamEvent::ContentDelta { text: v.delta });
            }
            E::ResponseReasoningTextDelta(v) => {
                self.items.text(
                    v.output_index,
                    Some(&v.item_id),
                    v.content_index,
                    &v.delta,
                    true,
                )?;
                observer.on_event(ModelStreamEvent::ReasoningDelta { text: v.delta });
            }
            E::ResponseReasoningSummaryTextDelta(v) => {
                self.items
                    .summary(v.output_index, &v.item_id, v.summary_index, &v.delta, false)?
            }
            E::ResponseReasoningSummaryTextDone(v) => {
                self.items
                    .summary(v.output_index, &v.item_id, v.summary_index, &v.text, true)?
            }
            E::ResponseReasoningSummaryPartAdded(_) => {}
            E::ResponseReasoningSummaryPartDone(v) => {
                let sdk::SummaryPart::SummaryText(part) = v.part;
                self.items.summary(
                    v.output_index,
                    &v.item_id,
                    v.summary_index,
                    &part.text,
                    true,
                )?;
            }
            E::ResponseOutputTextDone(v) => self.items.text_done(
                v.output_index,
                v.item_id.as_deref(),
                v.content_index,
                &v.text,
                false,
            )?,
            E::ResponseRefusalDone(v) => self.items.text_done(
                v.output_index,
                Some(&v.item_id),
                v.content_index,
                &v.refusal,
                false,
            )?,
            E::ResponseReasoningTextDone(v) => self.items.text_done(
                v.output_index,
                Some(&v.item_id),
                v.content_index,
                &v.text,
                true,
            )?,
            E::ResponseContentPartAdded(v) => {
                self.items
                    .content_part(v.output_index, v.item_id.as_deref(), v.part, None)?
            }
            E::ResponseContentPartDone(v) => self.items.content_part(
                v.output_index,
                v.item_id.as_deref(),
                v.part,
                Some(v.content_index),
            )?,
            E::ResponseOutputTextAnnotationAdded(_) => {}
            E::ResponseFunctionCallArgumentsDelta(v) => self.items.arguments(
                v.output_index,
                &v.item_id,
                &v.delta,
                false,
                false,
                observer,
            )?,
            E::ResponseFunctionCallArgumentsDone(v) => self.items.arguments(
                v.output_index,
                &v.item_id,
                &v.arguments,
                false,
                true,
                observer,
            )?,
            E::ResponseCustomToolCallInputDelta(v) => {
                self.items
                    .arguments(v.output_index, &v.item_id, &v.delta, true, false, observer)?
            }
            E::ResponseCustomToolCallInputDone(v) => {
                self.items
                    .arguments(v.output_index, &v.item_id, &v.input, true, true, observer)?
            }
            E::ResponseWebSearchCallInProgress(v) => {
                self.items
                    .web_search(v.output_index, &v.item_id, "in_progress", observer)?
            }
            E::ResponseWebSearchCallSearching(v) => {
                self.items
                    .web_search(v.output_index, &v.item_id, "searching", observer)?
            }
            E::ResponseWebSearchCallCompleted(v) => {
                self.items
                    .web_search(v.output_index, &v.item_id, "completed", observer)?
            }
            E::ResponseCompleted(v) => {
                self.terminal(v.response, sdk::Status::Completed, observer)?
            }
            E::ResponseIncomplete(v) => {
                self.terminal(v.response, sdk::Status::Incomplete, observer)?
            }
            E::ResponseFailed(v) => self.terminal(v.response, sdk::Status::Failed, observer)?,
            E::ResponseError(v) => {
                return Err(stream_error(v.code.as_deref(), &v.message, &self.secret))
            }
            _ => {
                return Err(CoreError::invalid(
                    "SDK event has no configured host projection",
                ))
            }
        }
        Ok(self.terminal.is_some())
    }
    fn observe_usage(
        &mut self,
        value: Option<sdk::ResponseUsage>,
        observer: &mut dyn DeltaObserver,
    ) -> Result<()> {
        if let Some(value) = value {
            let Ok(usage) = project_usage(&value) else {
                tracing::warn!("Ignoring inconsistent Responses usage snapshot");
                return Ok(());
            };
            let raw = crate::usage::sanitized_provider_usage(&serde_json::to_value(value)?);
            observer.on_usage(usage, &raw);
            self.usage = Some(usage);
            self.raw_usage = Some(raw);
        }
        Ok(())
    }
    fn terminal(
        &mut self,
        response: sdk::Response,
        expected: sdk::Status,
        observer: &mut dyn DeltaObserver,
    ) -> Result<()> {
        self.observe_usage(response.usage, observer)?;
        if response.status != expected {
            return Err(CoreError::provider(
                None,
                Some("malformed_response_terminal".into()),
                "Responses terminal status mismatch",
            ));
        }
        if expected == sdk::Status::Failed || response.error.is_some() {
            return Err(match response.error {
                Some(e) => stream_error(
                    serde_json::to_value(e.code)?.as_str(),
                    &e.message,
                    &self.secret,
                ),
                None => stream_error(Some("response_failed"), "", &self.secret),
            });
        }
        let incomplete = expected == sdk::Status::Incomplete;
        let reason = if incomplete {
            match response
                .incomplete_details
                .as_ref()
                .map(|d| d.reason.as_str())
            {
                Some("max_output_tokens") => FinishReason::Length,
                Some("content_filter") => FinishReason::ContentFilter,
                _ => {
                    return Err(CoreError::provider(
                        None,
                        Some("incomplete_reason_unknown".into()),
                        "Responses incomplete cause is unsupported",
                    ))
                }
            }
        } else {
            FinishReason::Stop
        };
        // Event sequence numbers order events, not positions in a final snapshot.
        self.items.align_terminal(&response.output)?;
        self.items.terminal(response.output, incomplete, observer)?;
        self.terminal = Some(reason);
        observer.on_event(ModelStreamEvent::Finished {
            reason: Some(reason),
        });
        Ok(())
    }
    pub fn finish(self) -> Result<Response> {
        if self.failed {
            return Err(CoreError::other("Responses stream failed"));
        }
        let reason = self.terminal.ok_or_else(|| {
            CoreError::provider(
                None,
                Some("response_stream_incomplete".into()),
                "Responses stream closed before a terminal response event",
            )
        })?;
        let items = self.items.finish(matches!(
            reason,
            FinishReason::Length | FinishReason::ContentFilter
        ))?;
        Ok(Response::from_parts(
            items,
            Some(reason),
            self.usage,
            self.raw_usage,
        ))
    }
}
fn missing_stream_field(field: &'static str) -> CoreError {
    CoreError::provider(
        None,
        Some("sdk_decode_error".into()),
        format!("SDK response decoding failed: missing required field {field}"),
    )
}
fn project_usage(value: &sdk::ResponseUsage) -> Result<Usage> {
    if value.input_tokens.checked_add(value.output_tokens) != Some(value.total_tokens) {
        return Err(CoreError::invalid("inconsistent Responses token total"));
    }
    let cached_tokens = value
        .input_tokens_details
        .as_ref()
        .map_or(0, |v| v.cached_tokens);
    if value
        .output_tokens_details
        .as_ref()
        .is_some_and(|v| v.reasoning_tokens > value.output_tokens)
    {
        return Err(CoreError::invalid(
            "Responses usage reasoning_tokens exceeds output_tokens",
        ));
    }
    if cached_tokens > value.input_tokens {
        return Err(CoreError::invalid(
            "Responses usage cached_tokens exceeds input_tokens",
        ));
    }
    Ok(Usage {
        prompt_tokens: value.input_tokens,
        completion_tokens: value.output_tokens,
        total_tokens: value.total_tokens,
        reasoning_tokens: value
            .output_tokens_details
            .as_ref()
            .map_or(0, |v| v.reasoning_tokens),
        prompt_cache_hit_tokens: cached_tokens,
        prompt_cache_miss_tokens: value.input_tokens - cached_tokens,
    })
}
fn stream_error(code: Option<&str>, message: &str, secret: &str) -> CoreError {
    // Classify transient/context failures without retaining untrusted provider text.
    let code = code
        .filter(|s| {
            (secret.is_empty() || !s.contains(secret))
                && s.len() <= 128
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        })
        .map(str::to_owned);
    let temporary = CoreError::provider(None, code.clone(), message);
    let safe = match crate::classify_model_error(&temporary) {
        crate::ModelFailureKind::ContextOverflow => "model context length exceeded",
        crate::ModelFailureKind::Overloaded => "model provider overloaded",
        _ => "Responses stream failed",
    };
    CoreError::provider(None, code, safe)
}
/// Provider-neutral semantic model stream used by Agent Kernel v2.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ModelStreamEvent {
    /// Sanitized metadata for every semantic Responses SSE event. No prompt,
    /// output text, reasoning text, or search query is included.
    ResponseStreamEvent {
        event_type: String,
        /// Latest safe lifecycle snapshot for this physical response, if provided.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        response_id: Option<String>,
        /// Observed server model, not the requested model or billing authority.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        provider_model: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sequence_number: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        sequence_gap: Option<u64>,
        item_id: Option<String>,
        item_type: Option<String>,
        delta_chars: Option<usize>,
    },
    ContentDelta {
        text: String,
    },
    ReasoningDelta {
        text: String,
    },
    ToolCallStarted {
        index: usize,
        id: Option<String>,
        name: String,
    },
    ToolArgumentsDelta {
        index: usize,
        delta: String,
    },
    /// A complete, schema-neutral JSON argument object is available for a
    /// tool call. This can arrive before the provider closes the assistant
    /// stream, allowing the query loop to prepare execution without guessing
    /// where a fragmented JSON value ends.
    ToolCallCompleted {
        index: usize,
        id: String,
        name: String,
        arguments: serde_json::Value,
    },
    /// Provider-owned DeepSeek web-search lifecycle. This is not a local
    /// function call and must never enter the local execution pipeline.
    WebSearchCall {
        id: String,
        status: String,
        action: Option<serde_json::Value>,
    },
    Usage {
        usage: Usage,
    },
    Finished {
        reason: Option<FinishReason>,
    },
}

/// Observes streaming deltas as they arrive (for live UIs / event streams).
///
/// Distinct from the transport-level [`crate::transport::EventSink`] (raw SSE
/// payloads): this receives *semantic* fragments — visible content, Thinking
/// Mode reasoning, and tool-call starts — already decoded from each chunk. The
/// default no-op impl lets callers ignore deltas (the non-streaming path).
pub trait DeltaObserver: Send {
    /// A provider usage snapshot arrived. The default preserves the existing
    /// semantic event; observers needing failure/cancellation accounting may
    /// retain the numeric report before stream assembly can fail.
    fn on_usage(&mut self, usage: Usage, _raw: &serde_json::Value) {
        self.on_event(ModelStreamEvent::Usage { usage });
    }

    /// Unified event entry point. Existing observers overriding the legacy
    /// callbacks continue to work through this default dispatcher.
    fn on_event(&mut self, event: ModelStreamEvent) {
        match event {
            ModelStreamEvent::ResponseStreamEvent { .. } => {}
            ModelStreamEvent::ContentDelta { text } => self.on_content(&text),
            ModelStreamEvent::ReasoningDelta { text } => self.on_reasoning(&text),
            ModelStreamEvent::ToolCallStarted { name, .. } => self.on_tool_call(&name),
            ModelStreamEvent::ToolArgumentsDelta { .. }
            | ModelStreamEvent::ToolCallCompleted { .. }
            | ModelStreamEvent::WebSearchCall { .. }
            | ModelStreamEvent::Usage { .. }
            | ModelStreamEvent::Finished { .. } => {}
        }
    }
    /// A visible content fragment arrived.
    fn on_content(&mut self, _delta: &str) {}
    /// A Thinking Mode reasoning fragment arrived.
    fn on_reasoning(&mut self, _delta: &str) {}
    /// A tool call began (its name became known).
    fn on_tool_call(&mut self, _name: &str) {}
}

/// A `DeltaObserver` that ignores everything (the default for `stream_response`).
pub struct NoopObserver;
impl DeltaObserver for NoopObserver {}

#[cfg(test)]
fn parse_response_usage(value: Option<&serde_json::Value>) -> Result<Option<Usage>> {
    value
        .cloned()
        .map(serde_json::from_value::<sdk::ResponseUsage>)
        .transpose()?
        .as_ref()
        .map(project_usage)
        .transpose()
}
#[cfg(test)]
#[path = "stream/stream_identity_tests.rs"]
mod identity_tests;
#[cfg(test)]
#[path = "stream/accumulator_tests.rs"]
mod tests;
