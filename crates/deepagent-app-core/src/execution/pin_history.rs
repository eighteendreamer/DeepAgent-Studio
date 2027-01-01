//! Explicit, session-scoped retention. Only a local slash action can change
//! the set. The model receives the original portable items, never a directive.
use deepagent_context::{ContextPolicy, HeuristicTokenizer, TokenCounter};
use deepagent_core::{
    clock::{Clock, SystemClock},
    error::{CoreError, Result},
    event::{Event, EventPayload},
    id::SessionId,
    message::Message,
    response_item::ResponseItem as Item,
};
use deepagent_persistence::{event_store::EventStore, Database};
use deepagent_session::SessionState;
use std::collections::BTreeMap;

pub(crate) type Pins = BTreeMap<u64, Vec<Item>>;

pub(crate) fn load(db: &Database, id: SessionId) -> Result<Pins> {
    for_window(db, id, &EventStore::new(db).load_model_window(id)?)
}

pub(crate) fn for_window(db: &Database, id: SessionId, events: &[Event]) -> Result<Pins> {
    if let Some(state) = SessionState::from_window(id, events) {
        return Ok(state.pinned_items);
    }
    let full = EventStore::new(db).load_session_for_model(id)?;
    Ok(SessionState::replay(id, full.iter().map(|e| &e.payload)).pinned_items)
}

fn label(item: &Item) -> Option<&str> {
    match item {
        Item::InputMessage { role, content, .. } | Item::Message { role, content }
            if matches!(role.as_str(), "user" | "assistant")
                && !content.starts_with(deepagent_core::response_item::HOOK_CONTEXT_PREFIX)
                && !content.starts_with("<system-reminder>") =>
        {
            Some(role)
        }
        Item::FunctionCall { .. } | Item::CustomToolCall { .. } => Some("tool"),
        Item::FunctionCallOutput { .. } | Item::CustomToolCallOutput { .. } => Some("result"),
        _ => None,
    }
}

fn group(indexed: &[(u64, Item)], sequence: u64) -> Result<(u64, Vec<Item>)> {
    let invalid = || CoreError::invalid("请选择当前会话 /pin 列出的消息或完整的工具调用");
    let (_, item) = indexed
        .iter()
        .find(|(n, _)| *n == sequence)
        .ok_or_else(invalid)?;
    label(item).ok_or_else(invalid)?;
    let Some(id) = item
        .client_tool_call_id()
        .or_else(|| item.client_tool_output_call_id())
    else {
        return Ok((sequence, vec![item.clone()]));
    };
    // Never bind an output to a recycled id or an incomplete call.
    let mut pair = indexed.iter().filter(|(_, i)| {
        i.client_tool_call_id() == Some(id) || i.client_tool_output_call_id() == Some(id)
    });
    let (source, request) = pair.next().ok_or_else(invalid)?;
    let (_, output) = pair.next().ok_or_else(invalid)?;
    if pair.next().is_some()
        || !matches!(
            (request, output),
            (Item::FunctionCall { .. }, Item::FunctionCallOutput { .. })
                | (
                    Item::CustomToolCall { .. },
                    Item::CustomToolCallOutput { .. }
                )
        )
    {
        return Err(invalid());
    }
    Ok((*source, vec![request.clone(), output.clone()]))
}

pub(crate) fn list(db: &Database, id: SessionId, before: u64) -> Result<String> {
    let events = EventStore::new(db).load_session_for_model(id)?;
    let pins = SessionState::replay(id, events.iter().map(|e| &e.payload)).pinned_items;
    let indexed = crate::input_runtime::indexed_response_items(&events);
    let active = pins
        .keys()
        .map(u64::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    let mut rows = indexed
        .iter()
        .rev()
        .filter_map(|(n, i)| {
            if *n >= before {
                return None;
            }
            let role = label(i)?;
            let preview = match i {
                Item::Message { content, .. } | Item::InputMessage { content, .. } => content
                    .chars()
                    .take(40)
                    .collect::<String>()
                    .replace(['\n', '\r'], " "),
                Item::FunctionCall { name, .. } | Item::CustomToolCall { name, .. } => name.clone(),
                _ => String::new(),
            };
            Some((*n, format!("{n} {role} {preview}")))
        })
        .take(51)
        .collect::<Vec<_>>();
    let next = if rows.len() > 50 {
        rows.pop();
        format!("更早的消息请用 /pin before {}", rows[49].0)
    } else {
        String::new()
    };
    rows.reverse();
    Ok(format!(
        "已固定 [{}]。使用 /pin <序号> 或 /unpin <序号>。{}\n{}",
        active,
        next,
        rows.into_iter()
            .map(|(_, line)| line)
            .collect::<Vec<_>>()
            .join("\n")
    ))
}

pub(crate) fn command(db: &Database, id: SessionId, sequence: u64, remove: bool) -> Result<String> {
    let store = EventStore::new(db);
    let expected = store.session_version(id)?;
    // Resolve against the original transcript so even a retired item can be pinned.
    let events = store.load_session_for_model(id)?;
    let pins = SessionState::replay(id, events.iter().map(|e| &e.payload)).pinned_items;
    let indexed = crate::input_runtime::indexed_response_items(&events);
    let (source_sequence, mut items) = group(&indexed, sequence)?;
    if remove {
        if !pins.contains_key(&source_sequence) {
            return Err(CoreError::invalid("该消息未固定"));
        }
        items.clear();
    } else {
        if pins.contains_key(&source_sequence) {
            return Ok(format!("消息 {source_sequence} 已固定"));
        }
        let counter = HeuristicTokenizer::new();
        let cost: usize = pins
            .values()
            .flatten()
            .chain(&items)
            .map(|i| counter.count(&crate::context_runtime::render_response_item_for_compaction(i)))
            .sum();
        if cost > ContextPolicy::KEEP_WINDOW.max_tokens {
            return Err(CoreError::invalid(
                "固定内容超过上下文保留预算，请先取消其他固定项",
            ));
        }
    }
    if store
        .append_if_current(
            id,
            expected,
            EventPayload::ContextPinChanged {
                source_sequence,
                items,
            },
            SystemClock.now(),
        )?
        .is_none()
    {
        return Err(CoreError::invalid("会话已更新，请重新选择消息"));
    }
    Ok(format!(
        "已{}消息 {source_sequence}",
        if remove { "取消固定" } else { "固定" }
    ))
}

/// Consume each matching occurrence at most once. A live tail wins over
/// reinsertion. Replace a budgeted receipt in place, without repeating its id.
pub(crate) fn retain(items: &mut Vec<Item>, pins: &Pins) {
    if pins.is_empty() {
        return;
    }
    let mut used = vec![false; items.len()];
    let mut missing = Vec::new();
    for group in pins.values() {
        if let [request, output] = group.as_slice() {
            let id = request.client_tool_call_id();
            if id.is_some() && items.iter().any(|i| i.client_tool_call_id() == id) {
                if !items.contains(request) {
                    // A different live invocation now owns this identifier.
                    continue;
                }
                if let Some(found) = items
                    .iter_mut()
                    .find(|i| i.client_tool_output_call_id() == id)
                {
                    *found = output.clone();
                }
                continue;
            }
        }
        if let [one] = group.as_slice() {
            if let Some(index) = items
                .iter()
                .enumerate()
                .position(|(n, i)| !used[n] && i == one)
            {
                used[index] = true;
                continue;
            }
        }
        missing.extend_from_slice(group);
    }
    items.splice(0..0, missing);
}

pub(crate) fn retain_legacy(messages: &mut Vec<Message>, at: usize, pins: &Pins) {
    if pins.is_empty() {
        return;
    }
    let mut missing = Vec::new();
    let mut used = vec![false; messages.len()];
    for group in pins.values() {
        let projected = deepagent_models::messages_from_response_items(None, group);
        if projected.is_empty() {
            continue;
        }
        if let Some(start) = messages
            .windows(projected.len())
            .enumerate()
            .position(|(n, w)| !used[n] && w == projected)
        {
            used[start] = true;
        } else {
            missing.extend(projected);
        }
    }
    messages.splice(at..at, missing);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        input_runtime::{recover_turn, response_items_from_events},
        slash_runtime::append_heuristic_compaction,
    };
    use deepagent_session::Session;

    #[test]
    fn large_checkpoint_restores_pins_then_replays_a_broken_cache_and_repairs_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pins.sqlite");
        let clock = SystemClock;
        let goal = "large task ".repeat(36000);
        let pinned = Item::Message {
            role: "assistant".into(),
            content: "original answer".into(),
        };
        let (id, seq, task) = {
            let db = Database::open(&path).unwrap();
            let mut session = Session::create(&db, &clock, Some("test")).unwrap();
            let task = session.create_task(&goal).unwrap();
            session
                .append(EventPayload::MessageAppended {
                    message: Message::user("question"),
                })
                .unwrap();
            let seq = session
                .append_response_item(pinned.clone())
                .unwrap()
                .sequence;
            let id = session.id();
            assert!(list(&db, id, u64::MAX)
                .unwrap()
                .contains(&format!("{seq} assistant")));
            assert!(command(&db, id, 99999, false).is_err());
            command(&db, id, seq, false).unwrap();
            for _ in 0..2 {
                append_heuristic_compaction(&db, &session, "manual").unwrap();
            }
            (id, seq, task)
        };
        let db = Database::open(&path).unwrap();
        let store = EventStore::new(&db);
        let raw = store.load_session_for_model(id).unwrap();
        let refs = raw
            .iter()
            .filter_map(|e| match &e.payload {
                EventPayload::CompactionCheckpoint { checkpoint } => {
                    checkpoint.resume_metadata.as_ref()
                }
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(refs.len(), 2);
        assert!(refs
            .iter()
            .all(|v| v["schema"] == 4 && v.to_string().len() < 1024));
        let (resumed, events) = Session::recover_window(&db, &clock, id).unwrap();
        assert!(events[0].sequence > 0);
        assert_eq!(resumed.state().task(task).unwrap().goal, goal);
        assert_eq!(resumed.state().pinned_items[&seq], vec![pinned.clone()]);
        assert_eq!(
            response_items_from_events(&events)
                .iter()
                .filter(|i| **i == pinned)
                .count(),
            1
        );
        let cache = db.session_transcript_dir(id).join("model-resume.json.zst");
        std::fs::write(&cache, b"corrupt").unwrap();
        let (recovered, full) = recover_turn(&db, &clock, id).unwrap();
        assert_eq!(full[0].sequence, 0);
        assert_eq!(recovered.state(), resumed.state());
        command(&db, id, seq, true).unwrap();
        append_heuristic_compaction(&db, &recovered, "manual").unwrap();
        let (after, events) = Session::recover_window(&db, &clock, id).unwrap();
        assert!(events[0].sequence > 0);
        assert!(after.state().pinned_items.is_empty());
        assert!(!response_items_from_events(&events).contains(&pinned));
    }

    #[test]
    fn pairs_are_atomic_and_private_context_is_ineligible() {
        let request = Item::FunctionCall {
            call_id: "c".into(),
            name: "read".into(),
            arguments: "{}".into(),
        };
        let output = Item::FunctionCallOutput {
            call_id: "c".into(),
            output: "body".into(),
        };
        let data = vec![
            (2, request.clone()),
            (3, output.clone()),
            (
                4,
                Item::Message {
                    role: "system".into(),
                    content: "private".into(),
                },
            ),
        ];
        assert!(group(&data[..1], 2).is_err());
        assert!(group(&data, 4).is_err());
        assert_eq!(group(&data, 2).unwrap(), group(&data, 3).unwrap());
        let pins = Pins::from([group(&data, 3).unwrap()]);
        let mut window = Vec::new();
        retain(&mut window, &pins);
        retain(&mut window, &pins);
        assert_eq!(window, vec![request, output]);
        let mut legacy = Vec::new();
        retain_legacy(&mut legacy, 0, &pins);
        retain_legacy(&mut legacy, 0, &pins);
        assert_eq!(
            legacy,
            deepagent_models::messages_from_response_items(None, &window)
        );
    }
}
