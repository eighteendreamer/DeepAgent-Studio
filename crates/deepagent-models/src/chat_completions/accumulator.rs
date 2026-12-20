//! Host semantics over SDK-decoded chunks. No permissive/raw wire parser.
use super::*;
use deepagent_core::response_item::ResponseOutputItem;

#[derive(Debug, Default)]
pub struct ChatCompletionAccumulator {
    content: String,
    reasoning: String,
    inline_thinking_tags: bool,
    inline_thinking_open: bool,
    inline_thinking_pending: String,
    calls: BTreeMap<usize, Call>,
    identity: Option<(String, String)>,
    finish_reason: Option<FinishReason>,
    usage: Option<Usage>,
    raw_usage: Option<serde_json::Value>,
    closed: bool,
    failed: bool,
}
#[derive(Debug, Default)]
struct Call {
    id: Option<String>,
    name: Option<String>,
    arguments: String,
    started: bool,
}
fn invalid(detail: &'static str) -> CoreError {
    CoreError::provider(
        None,
        Some("malformed_chat_stream".into()),
        format!("SDK Chat stream: {detail}"),
    )
}

impl ChatCompletionAccumulator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Interpret explicitly declared `<thinking>...</thinking>` blocks in
    /// Chat Completions content as reasoning deltas.
    pub fn with_inline_thinking_tags(mut self, enabled: bool) -> Self {
        self.inline_thinking_tags = enabled;
        self
    }
    /// Compatibility for callers holding SSE data. Production only supplies typed SDK chunks.
    pub fn push_sse_data(&mut self, data: &str) -> Result<bool> {
        self.push_sse_data_observed(data, &mut crate::NoopObserver)
    }
    pub fn push_sse_data_observed(
        &mut self,
        data: &str,
        observer: &mut dyn DeltaObserver,
    ) -> Result<bool> {
        if self.closed || self.failed {
            return Err(invalid("event after stream closure"));
        }
        if data == "[DONE]" {
            self.complete(observer)?;
            return Ok(true);
        }
        let chunk = serde_json::from_str::<sdk::CreateChatCompletionStreamResponse>(data).map_err(
            |_| {
                self.failed = true;
                CoreError::provider(
                    None,
                    Some("sdk_decode_error".into()),
                    "SDK Chat event decoding failed",
                )
            },
        )?;
        self.push_chunk(chunk, observer)?;
        Ok(false)
    }
    pub fn push_chunk(
        &mut self,
        chunk: sdk::CreateChatCompletionStreamResponse,
        observer: &mut dyn DeltaObserver,
    ) -> Result<()> {
        if self.failed || self.closed {
            return Err(invalid("chunk after stream closure"));
        }
        let result = self.apply(chunk, observer);
        if result.is_err() {
            self.failed = true;
        }
        result
    }
    fn apply(
        &mut self,
        chunk: sdk::CreateChatCompletionStreamResponse,
        observer: &mut dyn DeltaObserver,
    ) -> Result<()> {
        // An empty trailer after finish may carry missing or unusable statistics.
        let trailer = chunk.choices.is_empty() && self.finish_reason.is_some();
        if chunk.object != "chat.completion.chunk" || (!trailer && chunk.created.is_none()) {
            return Err(invalid("invalid chunk.object or missing created"));
        }
        match &self.identity {
            Some((id, model)) => {
                if chunk.id.as_ref().map_or(!trailer, |v| v != id) {
                    return Err(invalid("chunk.id changed or missing"));
                }
                if chunk.model.as_ref().map_or(!trailer, |v| v != model) {
                    if trailer && chunk.id.is_some() {
                        tracing::warn!("Ignoring Chat usage trailer for a different model");
                        return Ok(());
                    }
                    return Err(invalid("chunk.model changed or missing"));
                }
            }
            None => {
                let id = chunk
                    .id
                    .filter(|v| !v.trim().is_empty())
                    .ok_or_else(|| invalid("missing chunk.id"))?;
                let model = chunk
                    .model
                    .filter(|v| !v.trim().is_empty())
                    .ok_or_else(|| invalid("missing chunk.model"))?;
                self.identity = Some((id, model));
            }
        }
        // Only account snapshots attributable to this stream, even if later
        // choice or tool validation fails.
        if let Some(value) = chunk.usage {
            if let Ok(usage) = project_usage(&value) {
                let raw = crate::usage::sanitized_provider_usage(&serde_json::to_value(value)?);
                observer.on_usage(usage, &raw);
                self.usage = Some(usage);
                self.raw_usage = Some(raw);
            } else {
                tracing::warn!("Ignoring inconsistent Chat usage snapshot");
            }
        }
        observer.on_event(ModelStreamEvent::ResponseStreamEvent {
            event_type: "chat.completion.chunk".into(),
            response_id: None,
            provider_model: None,
            sequence_number: None,
            sequence_gap: None,
            item_id: None,
            item_type: None,
            delta_chars: None,
        });
        // The host requests one candidate. Never merge alternatives into a single answer/tool plan.
        if chunk.choices.len() > 1 {
            return Err(invalid("multiple choices"));
        }
        for mut choice in chunk.choices {
            if self.finish_reason.is_some() {
                // A usage trailer can repeat the assistant role with no payload.
                // Default also requires index zero and no second finish reason.
                if choice.delta.role == Some(sdk::Role::Assistant) {
                    choice.delta.role = None;
                }
                choice.delta.content = choice.delta.content.filter(|text| !text.is_empty());
                if choice == sdk::ChatChoiceStream::default() {
                    continue;
                }
                return Err(invalid("unexpected choice after finish_reason"));
            }
            if choice.index != 0 {
                return Err(invalid("unexpected choice.index"));
            }
            let delta = choice.delta;
            // Some finish chunks include an empty legacy function_call alongside
            // the real finish reason. Never discard an actual legacy call.
            #[allow(deprecated)]
            let unsupported_call = delta.function_call.is_some_and(|call| {
                choice.finish_reason.is_none()
                    || call.name.is_some_and(|name| !name.is_empty())
                    || call.arguments.is_some_and(|args| !args.is_empty())
            });
            if unsupported_call || delta.audio.is_some() {
                return Err(CoreError::invalid(
                    "SDK Chat delta has no configured host projection",
                ));
            }
            if let Some(text) = delta.reasoning_content.filter(|v| !v.is_empty()) {
                self.reasoning.push_str(&text);
                observer.on_event(ModelStreamEvent::ReasoningDelta { text });
            }
            if let Some(text) = delta.content.filter(|v| !v.is_empty()) {
                self.push_content(&text, observer);
            }
            if let Some(text) = delta.refusal.filter(|v| !v.is_empty()) {
                self.content.push_str(&text);
                observer.on_event(ModelStreamEvent::ContentDelta { text });
            }
            for call in delta.tool_calls.into_iter().flatten() {
                self.push_call(call, observer)?;
            }
            if let Some(reason) = choice.finish_reason {
                self.finish_reason = Some(match reason {
                    sdk::FinishReason::Stop => FinishReason::Stop,
                    sdk::FinishReason::Length => FinishReason::Length,
                    sdk::FinishReason::ContentFilter => FinishReason::ContentFilter,
                    sdk::FinishReason::ToolCalls => FinishReason::ToolCalls,
                    sdk::FinishReason::Aborted => FinishReason::Aborted,
                    sdk::FinishReason::InsufficientSystemResource => {
                        FinishReason::InsufficientSystemResource
                    }
                    sdk::FinishReason::FunctionCall => {
                        return Err(CoreError::invalid(
                            "legacy function_call finish has no configured host projection",
                        ))
                    }
                });
            }
        }
        Ok(())
    }
    fn push_call(
        &mut self,
        call: sdk::ChatCompletionMessageToolCallChunk,
        observer: &mut dyn DeltaObserver,
    ) -> Result<()> {
        let index = call.index as usize;
        let builder = self.calls.entry(index).or_default();
        for (target, value) in [
            (&mut builder.id, call.id),
            (
                &mut builder.name,
                call.function.as_ref().and_then(|f| f.name.clone()),
            ),
        ] {
            // Some relays send empty placeholders on argument continuations.
            // The final validation still requires both a real call ID and a name.
            if let Some(value) = value.filter(|v| !v.is_empty()) {
                if value.trim().is_empty() || target.as_ref().is_some_and(|old| old != &value) {
                    return Err(invalid("tool_calls[].id or function.name changed or blank"));
                }
                *target = Some(value);
            }
        }
        if !builder.started {
            if let Some(name) = &builder.name {
                deepagent_tools::validate_tool_name(name)?;
                observer.on_event(ModelStreamEvent::ToolCallStarted {
                    index,
                    id: builder.id.clone(),
                    name: name.clone(),
                });
                builder.started = true;
            }
        }
        if let Some(fragment) = call
            .function
            .and_then(|f| f.arguments)
            .filter(|v| !v.is_empty())
        {
            builder.arguments.push_str(&fragment);
            observer.on_event(ModelStreamEvent::ToolArgumentsDelta {
                index,
                delta: fragment,
            });
        }
        Ok(())
    }
    /// Called only after the SDK stream confirms [DONE]. Validate all tools before publishing any.
    pub(crate) fn complete(&mut self, observer: &mut dyn DeltaObserver) -> Result<()> {
        if self.failed || self.closed || self.finish_reason.is_none() {
            self.failed = true;
            return Err(invalid("unexpected closure or missing finish_reason"));
        }
        self.flush_inline_thinking_pending(observer);
        let result = self.validate_completion();
        if result.is_err() {
            self.failed = true;
        }
        let calls = result?;
        self.closed = true;
        for event in calls {
            observer.on_event(event);
        }
        observer.on_event(ModelStreamEvent::Finished {
            reason: self.finish_reason,
        });
        Ok(())
    }

    fn push_content(&mut self, text: &str, observer: &mut dyn DeltaObserver) {
        if !self.inline_thinking_tags {
            self.content.push_str(text);
            observer.on_event(ModelStreamEvent::ContentDelta {
                text: text.to_owned(),
            });
            return;
        }

        self.inline_thinking_pending.push_str(text);
        loop {
            let marker = if self.inline_thinking_open {
                "</thinking>"
            } else {
                "<thinking>"
            };
            if self.inline_thinking_pending.starts_with(marker) {
                self.inline_thinking_pending.drain(..marker.len());
                self.inline_thinking_open = !self.inline_thinking_open;
                continue;
            }

            let candidate = self
                .inline_thinking_pending
                .match_indices('<')
                .find(|(index, _)| marker.starts_with(&self.inline_thinking_pending[*index..]));
            match candidate {
                Some((index, _)) if index > 0 => {
                    let text: String = self.inline_thinking_pending.drain(..index).collect();
                    self.emit_inline_segment(text, observer);
                }
                Some((0, _)) => break,
                _ => {
                    let text = std::mem::take(&mut self.inline_thinking_pending);
                    self.emit_inline_segment(text, observer);
                    break;
                }
            }
        }
    }

    fn flush_inline_thinking_pending(&mut self, observer: &mut dyn DeltaObserver) {
        if !self.inline_thinking_pending.is_empty() {
            let text = std::mem::take(&mut self.inline_thinking_pending);
            self.emit_inline_segment(text, observer);
        }
    }

    fn emit_inline_segment(&mut self, text: String, observer: &mut dyn DeltaObserver) {
        if text.is_empty() {
            return;
        }
        if self.inline_thinking_open {
            self.reasoning.push_str(&text);
            observer.on_event(ModelStreamEvent::ReasoningDelta { text });
        } else {
            self.content.push_str(&text);
            observer.on_event(ModelStreamEvent::ContentDelta { text });
        }
    }

    fn validate_completion(&self) -> Result<Vec<ModelStreamEvent>> {
        if self.finish_reason == Some(FinishReason::ToolCalls) {
            if self.calls.is_empty() {
                return Err(invalid("tool_calls finish without calls"));
            }
            let mut ids = std::collections::BTreeSet::new();
            self.calls
                .iter()
                .map(|(index, call)| {
                    let id = call
                        .id
                        .clone()
                        .ok_or_else(|| invalid("missing tool_calls[].id"))?;
                    let name = call
                        .name
                        .clone()
                        .ok_or_else(|| invalid("missing tool_calls[].function.name"))?;
                    deepagent_tools::validate_tool_name(&name)?;
                    if !ids.insert(id.clone()) {
                        return Err(invalid("duplicate tool_calls[].id"));
                    }
                    let arguments: serde_json::Value = serde_json::from_str(&call.arguments)
                        .map_err(|_| {
                            invalid("tool_calls[].function.arguments is not valid JSON")
                        })?;
                    if !arguments.is_object() {
                        return Err(invalid("tool_calls[].function.arguments must be an object"));
                    }
                    Ok(ModelStreamEvent::ToolCallCompleted {
                        index: *index,
                        id,
                        name,
                        arguments,
                    })
                })
                .collect()
        } else {
            if self.finish_reason == Some(FinishReason::Stop)
                && (!self.calls.is_empty()
                    || (self.content.is_empty() && self.reasoning.is_empty()))
            {
                return Err(invalid("stop with pending tools or no content"));
            }
            Ok(vec![])
        }
    }
    pub fn finish(self) -> Result<Response> {
        if !self.closed || self.failed {
            return Err(CoreError::provider(
                None,
                Some("response_stream_incomplete".into()),
                "SDK Chat stream ended without [DONE] or valid completion",
            ));
        }
        let mut items = Vec::new();
        if !self.reasoning.is_empty() {
            items.push(ResponseOutputItem::Reasoning {
                id: None,
                content: self.reasoning,
                signature: None,
                responses_replay: None,
            });
        }
        if self.finish_reason == Some(FinishReason::ToolCalls) {
            for call in self.calls.into_values() {
                items.push(ResponseOutputItem::FunctionCall {
                    call_id: call.id.ok_or_else(|| invalid("missing tool_calls[].id"))?,
                    name: call
                        .name
                        .ok_or_else(|| invalid("missing tool_calls[].function.name"))?,
                    arguments: call.arguments,
                });
            }
        }
        if !self.content.is_empty() || items.is_empty() {
            items.push(ResponseOutputItem::Message {
                role: "assistant".into(),
                content: self.content,
            });
        }
        Ok(Response::from_parts(
            items,
            self.finish_reason,
            self.usage,
            self.raw_usage,
        ))
    }
}

pub(super) fn project_usage(value: &sdk::CompletionUsage) -> Result<Usage> {
    let (hit, miss) = super::cache_split(
        value.prompt_tokens,
        value
            .prompt_tokens_details
            .as_ref()
            .and_then(|d| d.cached_tokens)
            .or(value.prompt_cache_hit_tokens),
        value.prompt_cache_miss_tokens,
    );
    let reasoning = value
        .completion_tokens_details
        .as_ref()
        .and_then(|d| d.reasoning_tokens)
        .unwrap_or(0);
    if value.prompt_tokens.checked_add(value.completion_tokens) != Some(value.total_tokens)
        || hit.checked_add(miss) != Some(value.prompt_tokens)
        || reasoning > value.completion_tokens
        || value.prompt_cache_hit_tokens.is_some_and(|v| v != hit)
    {
        return Err(CoreError::invalid("invalid SDK Chat usage counters"));
    }
    Ok(Usage {
        prompt_tokens: value.prompt_tokens,
        completion_tokens: value.completion_tokens,
        total_tokens: value.total_tokens,
        reasoning_tokens: reasoning,
        prompt_cache_hit_tokens: hit,
        prompt_cache_miss_tokens: miss,
    })
}
