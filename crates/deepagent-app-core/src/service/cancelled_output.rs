//! Desktop-only recovery over the canonical run ledger; no provider items or
//! parallel transcript store. See deepseek-harness agent-loop/agent.ts: cancelled
//! streams retain their prefix, while reset attempts are withdrawn.
use std::collections::HashMap;

use deepagent_persistence::run_store::StoredRunEvent;

use crate::dto::{ConversationMessageDto, ConversationPartDto};

pub(super) fn hydrate_cancelled_output(
    messages: &mut Vec<ConversationMessageDto>,
    events: Vec<StoredRunEvent>,
) {
    let mut prefixes = HashMap::<String, Vec<ConversationPartDto>>::new();
    for event in events {
        let parts = prefixes.entry(event.run_id).or_default();
        let text = match event.event_type.as_str() {
            "model_request_started" | "model_attempt_reset" | "model_request_completed" => {
                // A completed request already has native session items. Recover
                // only the unassembled request interrupted by cancellation.
                parts.clear();
                continue;
            }
            "content_delta_batch" | "reasoning_delta_batch" => {
                event.data["text"].as_str().unwrap_or_default()
            }
            _ => continue,
        };
        if text.is_empty() {
            continue;
        }
        let reasoning = event.event_type == "reasoning_delta_batch";
        match parts.last_mut() {
            Some(ConversationPartDto::Reasoning { text: current }) if reasoning => {
                current.push_str(text)
            }
            Some(ConversationPartDto::Text { text: current }) if !reasoning => {
                current.push_str(text)
            }
            _ => parts.push(if reasoning {
                ConversationPartDto::Reasoning { text: text.into() }
            } else {
                ConversationPartDto::Text { text: text.into() }
            }),
        }
    }
    let mut positions = HashMap::<String, (usize, Option<usize>)>::new();
    for (index, message) in messages.iter_mut().enumerate() {
        let Some(turn) = &mut message.turn else {
            continue;
        };
        if turn.terminal_kind.as_deref() != Some("cancelled")
            || prefixes.get(&turn.id).is_none_or(Vec::is_empty)
        {
            continue;
        }
        // A cancellation reason is status metadata, never the answer that
        // replaces a prefix the user already saw.
        turn.final_answer = None;
        let position = positions.entry(turn.id.clone()).or_insert((index, None));
        position.0 = index;
        if message.role == "assistant" {
            position.1 = Some(index);
        }
    }
    let mut insertions = Vec::new();
    for (run_id, (last_owned, last_assistant)) in positions {
        let parts = prefixes.remove(&run_id).unwrap();
        let content = parts
            .iter()
            .filter_map(|part| match part {
                ConversationPartDto::Text { text } => Some(text.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("");
        if let Some(index) = last_assistant {
            let message = &mut messages[index];
            message.parts.extend(parts);
            if !message.content.is_empty() && !content.is_empty() {
                message.content.push('\n');
            }
            message.content.push_str(&content);
        } else {
            insertions.push((
                last_owned + 1,
                ConversationMessageDto {
                    id: Some(format!("{run_id}:interrupted")),
                    turn: messages[last_owned].turn.clone(),
                    role: "assistant".into(),
                    content,
                    parts,
                    attachments: Vec::new(),
                    usage: None,
                },
            ));
        }
    }
    insertions.sort_by_key(|(index, _)| std::cmp::Reverse(*index));
    for (index, message) in insertions {
        messages.insert(index, message);
    }
}
