//! Typed Messages SSE assembly into the existing neutral model result.
use std::collections::HashSet;

use anthropic_sdk::{ContentBlock, ContentBlockDelta, MessageStreamEvent, StopReason};
use deepagent_core::error::{CoreError, Result};

use super::usage::UsageState;
use crate::stream::{DeltaObserver, ModelStreamEvent};
use crate::{FinishReason, Response, ResponseItem};

#[derive(Debug)]
struct Block {
    content: ContentBlock,
    arguments: String,
    closed: bool,
}

/// One physical Messages response. No transport, retries, permissions or store.
#[derive(Debug, Default)]
pub struct MessagesAccumulator {
    started: bool,
    stopped: bool,
    failed: bool,
    terminal: Option<FinishReason>,
    blocks: Vec<Block>,
    tool_ids: HashSet<String>,
    usage: UsageState,
}

impl MessagesAccumulator {
    pub fn new() -> Self {
        Self::default()
    }

    /// Consume an SDK-decoded event. True means message_stop was accepted.
    pub fn push_event(
        &mut self,
        event: MessageStreamEvent,
        observer: &mut dyn DeltaObserver,
    ) -> Result<bool> {
        let result = self.push(event, observer);
        if result.is_err() {
            self.failed = true;
        }
        result
    }

    fn push(
        &mut self,
        event: MessageStreamEvent,
        observer: &mut dyn DeltaObserver,
    ) -> Result<bool> {
        if self.failed || self.stopped {
            return Err(invalid("event after failed or stopped stream"));
        }
        match event {
            MessageStreamEvent::MessageStart { message } => {
                if self.started
                    || message.id.trim().is_empty()
                    || message.role != "assistant"
                    || message.type_name != "message"
                    || !message.content.is_empty()
                    || message.stop_reason.is_some()
                {
                    return Err(invalid("invalid or repeated message_start"));
                }
                self.started = true;
                if let Some(value) = message.usage {
                    match self.usage.start(value) {
                        Ok(usage) => observer.on_usage(usage, &self.usage.raw()),
                        Err(_) => tracing::warn!("Ignoring invalid Messages start usage"),
                    }
                }
            }
            MessageStreamEvent::ContentBlockStart {
                content_block,
                index,
            } => {
                self.require_content_phase()?;
                self.start_block(index, content_block, observer)?;
            }
            MessageStreamEvent::ContentBlockDelta { delta, index } => {
                self.require_content_phase()?;
                self.delta(index, delta, observer)?;
            }
            MessageStreamEvent::ContentBlockStop { index } => {
                self.require_content_phase()?;
                self.close_block(index)?;
            }
            MessageStreamEvent::MessageDelta { delta, usage } => {
                if !self.started {
                    return Err(invalid("message_delta before message_start"));
                }
                if let Some(reason) = delta.stop_reason {
                    let reason = finish_reason(reason)?;
                    if self.terminal.is_some_and(|previous| previous != reason) {
                        return Err(invalid("conflicting stop reasons"));
                    }
                    self.terminal = Some(reason);
                }
                if let Some(value) = usage {
                    match self.usage.delta(value) {
                        Ok(usage) => observer.on_usage(usage, &self.usage.raw()),
                        Err(_) => tracing::warn!("Ignoring invalid Messages usage delta"),
                    }
                }
            }
            MessageStreamEvent::MessageStop => {
                let reason = self
                    .terminal
                    .ok_or_else(|| invalid("message_stop without stop reason"))?;
                if self.blocks.iter().any(|block| !block.closed) && reason != FinishReason::Length {
                    return Err(invalid("message_stop before content blocks stopped"));
                }
                if reason == FinishReason::ToolCalls && self.tool_ids.is_empty() {
                    return Err(invalid("tool_use stop reason without a tool call"));
                }
                if reason == FinishReason::Stop && !self.tool_ids.is_empty() {
                    return Err(invalid("tool blocks require a tool_use stop reason"));
                }
                if reason == FinishReason::ToolCalls {
                    for (index, block) in self.blocks.iter().enumerate() {
                        if let ContentBlock::ToolUse { id, name, input } = &block.content {
                            observer.on_event(ModelStreamEvent::ToolCallCompleted {
                                index,
                                id: id.clone(),
                                name: name.clone(),
                                arguments: input.clone(),
                            });
                        }
                    }
                }
                self.stopped = true;
                observer.on_event(ModelStreamEvent::Finished {
                    reason: Some(reason),
                });
                return Ok(true);
            }
            MessageStreamEvent::Ping => {}
        }
        Ok(false)
    }

    fn require_content_phase(&self) -> Result<()> {
        if !self.started || self.terminal.is_some() {
            return Err(invalid("content event outside message content phase"));
        }
        Ok(())
    }

    fn start_block(
        &mut self,
        index: usize,
        content: ContentBlock,
        observer: &mut dyn DeltaObserver,
    ) -> Result<()> {
        if index != self.blocks.len() {
            return Err(invalid("invalid content block start index"));
        }
        match &content {
            ContentBlock::Text { text, .. } => {
                if !text.is_empty() {
                    observer.on_event(ModelStreamEvent::ContentDelta { text: text.clone() });
                }
            }
            ContentBlock::Thinking { thinking, .. } => {
                if !thinking.is_empty() {
                    observer.on_event(ModelStreamEvent::ReasoningDelta {
                        text: thinking.clone(),
                    });
                }
            }
            ContentBlock::ToolUse { id, name, input } => {
                if id.trim().is_empty()
                    || name.trim().is_empty()
                    || !input.is_object()
                    || !self.tool_ids.insert(id.clone())
                {
                    return Err(invalid("invalid or repeated tool call identity"));
                }
                observer.on_event(ModelStreamEvent::ToolCallStarted {
                    index,
                    id: Some(id.clone()),
                    name: name.clone(),
                });
            }
            _ => {
                return Err(invalid(
                    "content block has no supported neutral representation",
                ));
            }
        }
        self.blocks.push(Block {
            content,
            arguments: String::new(),
            closed: false,
        });
        Ok(())
    }

    fn delta(
        &mut self,
        index: usize,
        delta: ContentBlockDelta,
        observer: &mut dyn DeltaObserver,
    ) -> Result<()> {
        let block = self
            .blocks
            .get_mut(index)
            .filter(|block| !block.closed)
            .ok_or_else(|| invalid("delta for absent or stopped content block"))?;
        match (&mut block.content, delta) {
            (ContentBlock::Text { text, .. }, ContentBlockDelta::TextDelta { text: value }) => {
                text.push_str(&value);
                observer.on_event(ModelStreamEvent::ContentDelta { text: value });
            }
            (
                ContentBlock::Thinking { thinking, .. },
                ContentBlockDelta::ThinkingDelta { thinking: value },
            ) => {
                thinking.push_str(&value);
                observer.on_event(ModelStreamEvent::ReasoningDelta { text: value });
            }
            (
                ContentBlock::Thinking { signature, .. },
                ContentBlockDelta::SignatureDelta { signature: value },
            ) => signature.push_str(&value),
            (
                ContentBlock::ToolUse { input, .. },
                ContentBlockDelta::InputJsonDelta { partial_json },
            ) => {
                if input.as_object().is_some_and(|input| !input.is_empty()) {
                    return Err(invalid("tool argument deltas conflict with initial input"));
                }
                block.arguments.push_str(&partial_json);
                observer.on_event(ModelStreamEvent::ToolArgumentsDelta {
                    index,
                    delta: partial_json,
                });
            }
            _ => return Err(invalid("delta does not match content block kind")),
        }
        Ok(())
    }

    fn close_block(&mut self, index: usize) -> Result<()> {
        let block = self
            .blocks
            .get_mut(index)
            .filter(|block| !block.closed)
            .ok_or_else(|| invalid("stop for absent or stopped content block"))?;
        if let ContentBlock::ToolUse { input, .. } = &mut block.content {
            if !block.arguments.is_empty() {
                *input = serde_json::from_str(&block.arguments).map_err(schema_error)?;
            }
            if !input.is_object() {
                return Err(invalid("tool input must be a JSON object"));
            }
        }
        block.closed = true;
        Ok(())
    }

    /// Require an explicit terminal. Incomplete tools never become executable.
    pub fn finish(self) -> Result<Response> {
        if self.failed {
            return Err(invalid("stream previously failed validation"));
        }
        if !self.stopped {
            return Err(CoreError::provider(
                None,
                Some("response_stream_incomplete".into()),
                "Messages stream ended without an accepted message_stop",
            ));
        }
        let mut items = Vec::with_capacity(self.blocks.len());
        for block in self.blocks {
            let item = match block.content {
                ContentBlock::Text { text, .. } => ResponseItem::Message {
                    role: "assistant".into(),
                    content: text,
                },
                ContentBlock::Thinking {
                    thinking,
                    signature,
                } => ResponseItem::Reasoning {
                    id: None,
                    content: thinking,
                    signature: (!signature.is_empty()).then_some(signature),
                    responses_replay: None,
                },
                ContentBlock::ToolUse { id, name, input }
                    if block.closed && self.terminal == Some(FinishReason::ToolCalls) =>
                {
                    ResponseItem::FunctionCall {
                        call_id: id,
                        name,
                        arguments: input.to_string(),
                    }
                }
                ContentBlock::ToolUse { .. } => continue,
                _ => return Err(invalid("unsupported content block")),
            };
            items.push(item);
        }
        let (usage, raw) = self.usage.into_parts();
        Ok(Response::from_parts(items, self.terminal, usage, raw))
    }
}

fn finish_reason(reason: StopReason) -> Result<FinishReason> {
    match reason {
        StopReason::EndTurn | StopReason::StopSequence => Ok(FinishReason::Stop),
        StopReason::MaxTokens => Ok(FinishReason::Length),
        StopReason::ToolUse => Ok(FinishReason::ToolCalls),
        StopReason::Refusal => Ok(FinishReason::ContentFilter),
        StopReason::PauseTurn => Err(invalid(
            "pause_turn requires server-tool continuation support",
        )),
    }
}

fn invalid(message: &str) -> CoreError {
    CoreError::invalid(format!("Messages stream: {message}"))
}

fn schema_error(error: serde_json::Error) -> CoreError {
    // Serde data errors can embed provider strings. Preserve category/location,
    // never tool arguments, signatures, prompt text or credential-like values.
    CoreError::Serialization(format!(
        "invalid Messages event schema ({:?}, line {}, column {})",
        error.classify(),
        error.line(),
        error.column(),
    ))
}
