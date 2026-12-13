//! Metadata from typed SDK variants; no wire fields are parsed here.
use async_openai::types::responses::ResponseStreamEvent as E;
pub(super) fn header(event: &E) -> Option<(u64, &'static str)> {
    Some(match event {
        // These two SDK variants carry no response identity or sequence position.
        E::CodexResponseMetadata | E::ResponsesWebsocketTiming => return None,
        E::CompactionCompacting(v) => (v.sequence_number, "response.compaction.compacting"),
        E::ResponseAudioDelta(v) => (v.sequence_number, "response.audio.delta"),
        E::ResponseAudioDone(v) => (v.sequence_number, "response.audio.done"),
        E::ResponseAudioTranscriptDelta(v) => {
            (v.sequence_number, "response.audio.transcript.delta")
        }
        E::ResponseAudioTranscriptDone(v) => (v.sequence_number, "response.audio.transcript.done"),
        E::ResponseCreated(v) => (v.sequence_number, "response.created"),
        E::ResponseInProgress(v) => (v.sequence_number, "response.in_progress"),
        E::ResponseMetadata(v) => (v.sequence_number, "response.metadata"),
        E::ResponseCompleted(v) => (v.sequence_number, "response.completed"),
        E::ResponseFailed(v) => (v.sequence_number, "response.failed"),
        E::ResponseIncomplete(v) => (v.sequence_number, "response.incomplete"),
        E::ResponseOutputItemAdded(v) => (v.sequence_number, "response.output_item.added"),
        E::ResponseOutputItemDone(v) => (v.sequence_number, "response.output_item.done"),
        E::ResponseContentPartAdded(v) => (v.sequence_number, "response.content_part.added"),
        E::ResponseContentPartDone(v) => (v.sequence_number, "response.content_part.done"),
        E::ResponseOutputTextDelta(v) => (v.sequence_number, "response.output_text.delta"),
        E::ResponseOutputTextDone(v) => (v.sequence_number, "response.output_text.done"),
        E::ResponseRefusalDelta(v) => (v.sequence_number, "response.refusal.delta"),
        E::ResponseRefusalDone(v) => (v.sequence_number, "response.refusal.done"),
        E::ResponseFunctionCallArgumentsDelta(v) => {
            (v.sequence_number, "response.function_call_arguments.delta")
        }
        E::ResponseFunctionCallArgumentsDone(v) => {
            (v.sequence_number, "response.function_call_arguments.done")
        }
        E::ResponseFileSearchCallInProgress(v) => {
            (v.sequence_number, "response.file_search_call.in_progress")
        }
        E::ResponseFileSearchCallSearching(v) => {
            (v.sequence_number, "response.file_search_call.searching")
        }
        E::ResponseFileSearchCallCompleted(v) => {
            (v.sequence_number, "response.file_search_call.completed")
        }
        E::ResponseWebSearchCallInProgress(v) => {
            (v.sequence_number, "response.web_search_call.in_progress")
        }
        E::ResponseWebSearchCallSearching(v) => {
            (v.sequence_number, "response.web_search_call.searching")
        }
        E::ResponseWebSearchCallCompleted(v) => {
            (v.sequence_number, "response.web_search_call.completed")
        }
        E::ResponseReasoningSummaryPartAdded(v) => {
            (v.sequence_number, "response.reasoning_summary_part.added")
        }
        E::ResponseReasoningSummaryPartDone(v) => {
            (v.sequence_number, "response.reasoning_summary_part.done")
        }
        E::ResponseReasoningSummaryTextDelta(v) => {
            (v.sequence_number, "response.reasoning_summary_text.delta")
        }
        E::ResponseReasoningSummaryTextDone(v) => {
            (v.sequence_number, "response.reasoning_summary_text.done")
        }
        E::ResponseReasoningTextDelta(v) => (v.sequence_number, "response.reasoning_text.delta"),
        E::ResponseReasoningTextDone(v) => (v.sequence_number, "response.reasoning_text.done"),
        E::ResponseImageGenerationCallCompleted(v) => (
            v.sequence_number,
            "response.image_generation_call.completed",
        ),
        E::ResponseImageGenerationCallGenerating(v) => (
            v.sequence_number,
            "response.image_generation_call.generating",
        ),
        E::ResponseImageGenerationCallInProgress(v) => (
            v.sequence_number,
            "response.image_generation_call.in_progress",
        ),
        E::ResponseImageGenerationCallPartialImage(v) => (
            v.sequence_number,
            "response.image_generation_call.partial_image",
        ),
        E::ResponseMCPCallArgumentsDelta(v) => {
            (v.sequence_number, "response.mcp_call_arguments.delta")
        }
        E::ResponseMCPCallArgumentsDone(v) => {
            (v.sequence_number, "response.mcp_call_arguments.done")
        }
        E::ResponseMCPCallCompleted(v) => (v.sequence_number, "response.mcp_call.completed"),
        E::ResponseMCPCallFailed(v) => (v.sequence_number, "response.mcp_call.failed"),
        E::ResponseMCPCallInProgress(v) => (v.sequence_number, "response.mcp_call.in_progress"),
        E::ResponseMCPListToolsCompleted(v) => {
            (v.sequence_number, "response.mcp_list_tools.completed")
        }
        E::ResponseMCPListToolsFailed(v) => (v.sequence_number, "response.mcp_list_tools.failed"),
        E::ResponseMCPListToolsInProgress(v) => {
            (v.sequence_number, "response.mcp_list_tools.in_progress")
        }
        E::ResponseCodeInterpreterCallInProgress(v) => (
            v.sequence_number,
            "response.code_interpreter_call.in_progress",
        ),
        E::ResponseCodeInterpreterCallInterpreting(v) => (
            v.sequence_number,
            "response.code_interpreter_call.interpreting",
        ),
        E::ResponseCodeInterpreterCallCompleted(v) => (
            v.sequence_number,
            "response.code_interpreter_call.completed",
        ),
        E::ResponseCodeInterpreterCallCodeDelta(v) => (
            v.sequence_number,
            "response.code_interpreter_call_code.delta",
        ),
        E::ResponseCodeInterpreterCallCodeDone(v) => (
            v.sequence_number,
            "response.code_interpreter_call_code.done",
        ),
        E::ResponseOutputTextAnnotationAdded(v) => {
            (v.sequence_number, "response.output_text.annotation.added")
        }
        E::ResponseQueued(v) => (v.sequence_number, "response.queued"),
        E::ResponseCustomToolCallInputDelta(v) => {
            (v.sequence_number, "response.custom_tool_call_input.delta")
        }
        E::ResponseCustomToolCallInputDone(v) => {
            (v.sequence_number, "response.custom_tool_call_input.done")
        }
        E::ResponseError(v) => (v.sequence_number, "error"),
        E::ResponseShellCallCommandAdded(v) => {
            (v.sequence_number, "response.shell_call_command.added")
        }
        E::ResponseShellCallCommandDelta(v) => {
            (v.sequence_number, "response.shell_call_command.delta")
        }
        E::ResponseShellCallCommandDone(v) => {
            (v.sequence_number, "response.shell_call_command.done")
        }
        E::ResponseShellCallOutputContentDelta(v) => (
            v.sequence_number,
            "response.shell_call_output_content.delta",
        ),
        E::ResponseShellCallOutputContentDone(v) => {
            (v.sequence_number, "response.shell_call_output_content.done")
        }
    })
}
pub(super) fn diagnostic_identifier(value: &str) -> Option<String> {
    (!value.is_empty()
        && value.len() <= 256
        && !value.to_ascii_lowercase().starts_with("sk-")
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.:/+@".contains(&b)))
    .then(|| value.to_owned())
}

/// Diagnostic projection of supported typed item/delta events; never contains payload text.
pub(super) fn detail(event: &E) -> (Option<String>, Option<String>, Option<usize>) {
    let (id, kind, chars) = match event {
        E::ResponseOutputItemAdded(v) => {
            let (id, kind) = super::items::identity(&v.item).unwrap_or((None, "unsupported"));
            (id, Some(kind), None)
        }
        E::ResponseOutputItemDone(v) => {
            let (id, kind) = super::items::identity(&v.item).unwrap_or((None, "unsupported"));
            (id, Some(kind), None)
        }
        E::ResponseOutputTextDelta(v) => (
            Some(v.item_id.as_str()),
            Some("message"),
            Some(v.delta.chars().count()),
        ),
        E::ResponseReasoningTextDelta(v) => (
            Some(v.item_id.as_str()),
            Some("reasoning"),
            Some(v.delta.chars().count()),
        ),
        E::ResponseFunctionCallArgumentsDelta(v) => (
            Some(v.item_id.as_str()),
            Some("function_call"),
            Some(v.delta.chars().count()),
        ),
        E::ResponseCustomToolCallInputDelta(v) => (
            Some(v.item_id.as_str()),
            Some("custom_tool_call"),
            Some(v.delta.chars().count()),
        ),
        E::ResponseFunctionCallArgumentsDone(v) => {
            (Some(v.item_id.as_str()), Some("function_call"), None)
        }
        E::ResponseCustomToolCallInputDone(v) => {
            (Some(v.item_id.as_str()), Some("custom_tool_call"), None)
        }
        _ => (None, None, None),
    };
    (
        id.and_then(diagnostic_identifier),
        kind.map(str::to_owned),
        chars,
    )
}
