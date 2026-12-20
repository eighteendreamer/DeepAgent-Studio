//! Semantic identity/order state over SDK-decoded output items, never wire parsing.
use super::{DeltaObserver, ModelStreamEvent};
use async_openai::types::responses as sdk;
use deepagent_core::{
    error::{CoreError, Result},
    response_item::{ResponseOutputItem as Item, ResponsesReasoningReplay, ToolSearchExecution},
    tool_content::ToolResultBody,
};
use std::collections::{BTreeMap, HashSet};

#[derive(Debug, Default)]
pub(super) struct Items {
    slots: BTreeMap<u32, Slot>,
    tool_count: usize,
    pub(super) namespaced: HashSet<String>,
}
#[derive(Debug, Default)]
struct Slot {
    id: Option<String>,
    kind: Option<&'static str>,
    item: Option<sdk::OutputItem>,
    text: BTreeMap<u32, String>,
    reasoning: BTreeMap<u32, String>,
    summary: BTreeMap<u32, String>,
    arguments: String,
    completed_arguments: Option<String>,
    done: bool,
    tool_index: Option<usize>,
    emitted: bool,
}

impl Slot {
    // A relay may reissue item IDs in response.completed. Only a finished
    // item at the same position can be rebound. Items::item still checks the
    // complete message, namespace, call_id, name and committed arguments.
    fn reconcile_id(
        &mut self,
        item: &sdk::OutputItem,
        retired: &mut HashSet<String>,
    ) -> Result<()> {
        use sdk::OutputItem::{FunctionCall, Message, Reasoning};
        let (Some(id), _) = identity(item)? else {
            return Ok(());
        };
        // slot() checks active IDs. Also reject reuse of a just-replaced ID.
        if retired.contains(id) {
            return Err(invalid("item id moved to another output index"));
        }
        if !self.done || self.id.as_deref().is_none_or(|old| old == id) {
            return Ok(());
        }
        match (self.item.as_mut(), item) {
            (Some(Message(old)), Message(new)) => old.id.clone_from(&new.id),
            (Some(FunctionCall(_)), FunctionCall(_)) => {}
            (Some(Reasoning(old)), Reasoning(new))
                if old.summary == new.summary
                    && (new.content.is_none() || old.content == new.content)
                    && (new.encrypted_content.is_none()
                        || old.encrypted_content == new.encrypted_content) => {}
            _ => return Err(invalid("completed output item changed")),
        }
        retired.extend(self.id.take());
        Ok(())
    }
}

pub(super) fn invalid(detail: &str) -> CoreError {
    CoreError::provider(
        None,
        Some("response_item_identity_conflict".into()),
        format!("Responses {detail}"),
    )
}
fn nonblank(value: &str) -> Result<&str> {
    if value.trim().is_empty() {
        Err(invalid("item/call identity is empty"))
    } else {
        Ok(value)
    }
}
pub(super) fn identity(item: &sdk::OutputItem) -> Result<(Option<&str>, &'static str)> {
    Ok(match item {
        sdk::OutputItem::Message(v) => {
            let id =
                v.id.as_deref()
                    .ok_or_else(|| invalid("missing message identity"))?;
            (Some(nonblank(id)?), "message")
        }
        sdk::OutputItem::Reasoning(v) => (v.id.as_deref(), "reasoning"),
        sdk::OutputItem::FunctionCall(v) => {
            nonblank(&v.call_id)?;
            nonblank(&v.name)?;
            (v.id.as_deref(), "function_call")
        }
        sdk::OutputItem::CustomToolCall(v) => {
            nonblank(&v.call_id)?;
            nonblank(&v.name)?;
            (
                (!v.id.is_empty()).then_some(v.id.as_str()),
                "custom_tool_call",
            )
        }
        sdk::OutputItem::WebSearchCall(v) => (Some(nonblank(&v.id)?), "web_search_call"),
        sdk::OutputItem::ToolSearchCall(v) => (Some(nonblank(&v.id)?), "tool_search_call"),
        sdk::OutputItem::ToolSearchOutput(v) => (Some(nonblank(&v.id)?), "tool_search_output"),
        sdk::OutputItem::FunctionCallOutput(v) => (Some(nonblank(&v.id)?), "function_call_output"),
        sdk::OutputItem::CustomToolCallOutput(v) => {
            (Some(nonblank(&v.id)?), "custom_tool_call_output")
        }
        _ => {
            return Err(CoreError::invalid(
                "Responses SDK item has no configured host projection; refusing to discard it",
            ))
        }
    })
}
fn call_identity(item: &sdk::OutputItem) -> Option<(&str, &str)> {
    match item {
        sdk::OutputItem::FunctionCall(v) => Some((&v.call_id, &v.name)),
        sdk::OutputItem::CustomToolCall(v) => Some((&v.call_id, &v.name)),
        sdk::OutputItem::ToolSearchCall(v)
            if v.execution == sdk::ToolSearchExecutionType::Client =>
        {
            v.call_id.as_deref().map(|id| (id, "tool_search"))
        }
        _ => None,
    }
}
fn args(item: &sdk::OutputItem) -> Option<&str> {
    match item {
        sdk::OutputItem::FunctionCall(v) => Some(&v.arguments),
        sdk::OutputItem::CustomToolCall(v) => Some(&v.input),
        _ => None,
    }
}

impl Items {
    // Unnumbered streams can insert an assistant message ahead of pending
    // functions. Move the drafts intact, never their arguments in isolation.
    pub fn prepare_insertion(&mut self, index: u32, item: &sdk::OutputItem) -> Result<()> {
        if !matches!(item, sdk::OutputItem::Message(_))
            || !self
                .slots
                .get(&index)
                .is_some_and(|s| s.tool_index.is_some())
        {
            return Ok(());
        }
        if self
            .slots
            .range(index..)
            .any(|(_, slot)| slot.done || slot.id.is_none() || slot.kind != Some("function_call"))
        {
            return Err(invalid("ambiguous insertion before tool calls"));
        }
        self.insert_space(index)
    }

    // A final snapshot may add reasoning before an already completed item.
    // Only shift when the next item confirms the same ID and kind. The normal
    // terminal path still compares call IDs, names, arguments and snapshots.
    pub fn align_terminal(&mut self, output: &[sdk::OutputItem]) -> Result<()> {
        for (pos, pair) in output.windows(2).enumerate() {
            let index = u32::try_from(pos).map_err(|_| invalid("output index overflow"))?;
            let Some(slot) = self.slots.get(&index) else {
                continue;
            };
            let (Some(id), Some(kind)) = (slot.id.as_deref(), slot.kind) else {
                continue;
            };
            if slot.done
                && kind != "reasoning"
                && matches!(pair[0], sdk::OutputItem::Reasoning(_))
                && identity(&pair[1])? == (Some(id), kind)
            {
                self.insert_space(index)?;
            }
        }
        Ok(())
    }

    fn insert_space(&mut self, index: u32) -> Result<()> {
        for (pos, slot) in self.slots.split_off(&index) {
            let next = pos
                .checked_add(1)
                .ok_or_else(|| invalid("output index overflow"))?;
            self.slots.insert(next, slot);
        }
        Ok(())
    }

    fn slot(
        &mut self,
        index: u32,
        id: Option<&str>,
        kind: Option<&'static str>,
    ) -> Result<&mut Slot> {
        if let Some(id) = id {
            nonblank(id)?;
            if self
                .slots
                .iter()
                .any(|(i, s)| *i != index && s.id.as_deref() == Some(id))
            {
                return Err(invalid("item id moved to another output index"));
            }
        }
        let slot = self.slots.entry(index).or_default();
        if id.zip(slot.id.as_deref()).is_some_and(|(a, b)| a != b)
            || kind.zip(slot.kind).is_some_and(|(a, b)| a != b)
        {
            return Err(invalid("output index changed identity or kind"));
        }
        if slot.id.is_none() {
            slot.id = id.map(str::to_owned);
        }
        if slot.kind.is_none() {
            slot.kind = kind;
        }
        Ok(slot)
    }

    fn text_slot(&mut self, index: u32, id: Option<&str>, reasoning: bool) -> Result<&mut Slot> {
        // Only a previously announced message can bind text by output index alone.
        if id.is_none()
            && !matches!(
                self.slots.get(&index).and_then(|s| s.item.as_ref()),
                Some(sdk::OutputItem::Message(_))
            )
        {
            return Err(invalid("text without an announced message identity"));
        }
        self.slot(
            index,
            id,
            Some(if reasoning { "reasoning" } else { "message" }),
        )
    }

    pub fn content_part(
        &mut self,
        index: u32,
        id: Option<&str>,
        part: sdk::OutputContent,
        done_index: Option<u32>,
    ) -> Result<()> {
        let (text, reasoning) = match part {
            sdk::OutputContent::OutputText(part) => (part.text, false),
            _ if id.is_none() => return Err(invalid("missing non-text part identity")),
            sdk::OutputContent::Refusal(part) => (part.refusal, false),
            sdk::OutputContent::ReasoningText(part) => (part.text, true),
        };
        if let Some(part_index) = done_index {
            self.text_done(index, id, part_index, &text, reasoning)
        } else {
            self.text_slot(index, id, reasoning)?;
            Ok(())
        }
    }

    pub fn text(
        &mut self,
        index: u32,
        id: Option<&str>,
        part: u32,
        text: &str,
        reasoning: bool,
    ) -> Result<()> {
        let slot = self.text_slot(index, id, reasoning)?;
        if slot.done {
            return Err(invalid("text delta after item completion"));
        }
        if reasoning {
            slot.reasoning.entry(part).or_default().push_str(text);
        } else {
            slot.text.entry(part).or_default().push_str(text);
        }
        Ok(())
    }

    pub fn text_done(
        &mut self,
        index: u32,
        id: Option<&str>,
        part: u32,
        text: &str,
        reasoning: bool,
    ) -> Result<()> {
        let slot = self.text_slot(index, id, reasoning)?;
        let parts = if reasoning {
            &mut slot.reasoning
        } else {
            &mut slot.text
        };
        if parts.get(&part).is_some_and(|old| !text.starts_with(old)) {
            return Err(invalid("text snapshot conflicts with deltas"));
        }
        parts.insert(part, text.into());
        Ok(())
    }
    pub fn summary(
        &mut self,
        index: u32,
        id: &str,
        part: u32,
        text: &str,
        done: bool,
    ) -> Result<()> {
        let slot = self.slot(index, Some(id), Some("reasoning"))?;
        let entry = slot.summary.entry(part).or_default();
        if done {
            // Summary text is display metadata. A final part can revise the draft.
            // The authoritative output item's explicit empty summary still wins.
            if !text.is_empty() {
                if !text.starts_with(entry.as_str()) {
                    tracing::debug!(
                        index,
                        part,
                        "Responses reasoning summary revised at completion"
                    );
                }
                *entry = text.into();
            }
        } else {
            entry.push_str(text);
        }
        Ok(())
    }
    pub fn web_search(
        &mut self,
        index: u32,
        id: &str,
        status: &str,
        observer: &mut dyn DeltaObserver,
    ) -> Result<()> {
        self.slot(index, Some(id), Some("web_search_call"))?;
        observer.on_event(ModelStreamEvent::WebSearchCall {
            id: id.into(),
            status: status.into(),
            action: None,
        });
        Ok(())
    }
    pub fn item(
        &mut self,
        index: u32,
        mut item: sdk::OutputItem,
        done: bool,
        observer: &mut dyn DeltaObserver,
    ) -> Result<()> {
        match &mut item {
            sdk::OutputItem::FunctionCall(call) => {
                if let Some(ns) = call.namespace.take() {
                    let host = format!("{ns}__{}", call.name);
                    if !self.namespaced.contains(&host)
                        || crate::tool_protocol::split_name(&host)
                            != Some((ns.as_str(), call.name.as_str()))
                    {
                        return Err(invalid("unknown function namespace or member"));
                    }
                    call.name = host;
                } else if self.namespaced.contains(&call.name) {
                    return Err(invalid("missing function namespace"));
                }
            }
            sdk::OutputItem::CustomToolCall(call) if call.namespace.is_some() => {
                return Err(invalid("custom tool namespaces are unsupported"));
            }
            _ => {}
        }
        let (id, kind) = identity(&item)?;
        if let Some((call_id, _)) = call_identity(&item) {
            if self.slots.iter().any(|(i, s)| {
                *i != index
                    && s.item
                        .as_ref()
                        .and_then(call_identity)
                        .is_some_and(|(existing, _)| existing == call_id)
            }) {
                return Err(invalid("call_id reused by a different output item"));
            }
        }
        if let sdk::OutputItem::ToolSearchCall(v) = &item {
            if v.execution == sdk::ToolSearchExecutionType::Client
                && (v.call_id.as_deref().is_none_or(|id| id.trim().is_empty())
                    || done && !v.arguments.is_object())
            {
                return Err(invalid(
                    "client tool search requires call identity and object arguments",
                ));
            }
        }
        let next_index = self.tool_count;
        let slot = self.slot(index, id, Some(kind))?;
        if slot.done && slot.item.as_ref() != Some(&item) {
            // Opaque reasoning fields omitted from a later snapshot are retained.
            if !matches!(
                (&slot.item, &item),
                (
                    Some(sdk::OutputItem::Reasoning(_)),
                    sdk::OutputItem::Reasoning(_)
                )
            ) {
                match (slot.item.as_ref().and_then(args), args(&item)) {
                    (Some(_), Some(value))
                        if call_identity(slot.item.as_ref().unwrap()) == call_identity(&item) =>
                    {
                        complete_arguments(slot, value)?
                    }
                    _ => return Err(invalid("completed output item changed")),
                }
            }
        }
        match (&slot.item, &item) {
            (Some(sdk::OutputItem::ToolSearchCall(old)), sdk::OutputItem::ToolSearchCall(new))
                if old.call_id != new.call_id || old.execution != new.execution =>
            {
                return Err(invalid(
                    "native discovery changed identity or execution owner",
                ))
            }
            (
                Some(sdk::OutputItem::ToolSearchOutput(old)),
                sdk::OutputItem::ToolSearchOutput(new),
            ) if old.call_id != new.call_id || old.execution != new.execution => {
                return Err(invalid(
                    "native discovery output changed identity or execution owner",
                ))
            }
            _ => {}
        }
        if let Some((call_id, name)) = call_identity(&item) {
            if let Some(previous) = slot.item.as_ref().and_then(call_identity) {
                if previous != (call_id, name) {
                    return Err(invalid("tool name or call_id changed"));
                }
            }
            if slot.tool_index.is_none() {
                slot.tool_index = Some(next_index);
                observer.on_event(ModelStreamEvent::ToolCallStarted {
                    index: next_index,
                    id: Some(call_id.into()),
                    name: name.into(),
                });
            }
            if !done && slot.arguments.is_empty() {
                slot.arguments = args(&item).unwrap_or_default().into();
            }
        }
        let item = match (slot.item.take(), item) {
            (Some(sdk::OutputItem::Reasoning(old)), sdk::OutputItem::Reasoning(mut next)) => {
                next.content = next.content.or(old.content);
                next.encrypted_content = next.encrypted_content.or(old.encrypted_content);
                sdk::OutputItem::Reasoning(next)
            }
            (_, item) => item,
        };
        let mut item = item;
        match &mut item {
            sdk::OutputItem::Message(v) if done => {
                let text: String = v
                    .content
                    .iter()
                    .map(|p| match p {
                        sdk::OutputMessageContent::OutputText(t) => t.text.as_str(),
                        sdk::OutputMessageContent::Refusal(t) => t.refusal.as_str(),
                    })
                    .collect();
                let streamed: String = slot.text.values().map(String::as_str).collect();
                if !text.starts_with(&streamed) {
                    return Err(invalid("message snapshot conflicts with streamed text"));
                }
            }
            sdk::OutputItem::Reasoning(v) => {
                if v.content.is_none() && !slot.reasoning.is_empty() {
                    v.content = Some(
                        slot.reasoning
                            .values()
                            .map(|text| {
                                sdk::ReasoningItemContent::ReasoningText(
                                    sdk::ReasoningTextContent { text: text.clone() },
                                )
                            })
                            .collect(),
                    );
                }
                if !done && v.summary.is_empty() && !slot.summary.is_empty() {
                    v.summary = slot
                        .summary
                        .values()
                        .map(|text| {
                            sdk::SummaryPart::SummaryText(sdk::SummaryTextContent {
                                text: text.clone(),
                            })
                        })
                        .collect();
                }
            }
            _ => {}
        }
        slot.item = Some(item);
        if done {
            if !slot.done {
                if let Some(sdk::OutputItem::WebSearchCall(v)) = &slot.item {
                    observer.on_event(ModelStreamEvent::WebSearchCall {
                        id: v.id.clone(),
                        status: label(&v.status)?,
                        action: v.action.as_ref().map(serde_json::to_value).transpose()?,
                    });
                }
            }
            if let Some(arguments) = slot.item.as_ref().and_then(args).map(str::to_owned) {
                complete_arguments(slot, &arguments)?;
            }
            if let Some(sdk::OutputItem::ToolSearchCall(v)) = &slot.item {
                if v.execution == sdk::ToolSearchExecutionType::Client
                    && v.status == sdk::FunctionCallStatus::Completed
                {
                    let arguments = serde_json::to_string(&v.arguments)?;
                    complete_arguments(slot, &arguments)?;
                }
            }
            slot.done = true;
        }
        self.tool_count = self
            .slots
            .values()
            .filter(|s| s.tool_index.is_some())
            .count();
        Ok(())
    }

    pub fn arguments(
        &mut self,
        index: u32,
        id: &str,
        value: &str,
        custom: bool,
        done: bool,
        observer: &mut dyn DeltaObserver,
    ) -> Result<()> {
        let slot = self.slot(
            index,
            Some(id),
            Some(if custom {
                "custom_tool_call"
            } else {
                "function_call"
            }),
        )?;
        if slot.item.is_none() {
            return Err(invalid("tool arguments arrived before tool identity"));
        }
        if done {
            complete_arguments(slot, value)?;
        } else {
            if slot.completed_arguments.is_some() {
                return Err(invalid("arguments delta after completion"));
            }
            slot.arguments.push_str(value);
            observer.on_event(ModelStreamEvent::ToolArgumentsDelta {
                index: slot
                    .tool_index
                    .ok_or_else(|| invalid("missing tool index"))?,
                delta: value.into(),
            });
        }
        Ok(())
    }

    pub fn terminal(
        &mut self,
        output: Vec<sdk::OutputItem>,
        incomplete: bool,
        observer: &mut dyn DeltaObserver,
    ) -> Result<()> {
        let output_len = output.len();
        let mut retired = HashSet::new();
        for (index, item) in output.into_iter().enumerate() {
            let index = u32::try_from(index).map_err(|_| invalid("output index overflow"))?;
            if !incomplete {
                self.slots
                    .entry(index)
                    .or_default()
                    .reconcile_id(&item, &mut retired)?;
            }
            let executable = !incomplete
                || call_identity(&item).is_none()
                || self
                    .slots
                    .get(&index)
                    .is_some_and(|s| s.completed_arguments.is_some());
            self.item(index, item, executable, observer)?;
        }
        if self.slots.iter().any(|(i, s)| {
            s.tool_index.is_some()
                && (*i as usize) >= output_len
                && (!incomplete || s.completed_arguments.is_some())
        }) {
            return Err(invalid("terminal output omitted an observed item"));
        }
        // Every retained item must have a valid host representation before tool
        // publication or Finished. A later projection error cannot undo those events.
        for slot in self.slots.values() {
            if incomplete && slot.tool_index.is_some() && slot.completed_arguments.is_none() {
                continue;
            }
            if let Some(item) = &slot.item {
                project_item(item.clone())?;
            }
        }
        for slot in self.slots.values_mut() {
            emit_tool(slot, observer)?;
        }
        Ok(())
    }

    pub fn finish(self, incomplete: bool) -> Result<Vec<Item>> {
        let mut result = Vec::new();
        for slot in self.slots.into_values() {
            if slot.tool_index.is_some() && incomplete && slot.completed_arguments.is_none() {
                continue;
            }
            match slot.item {
                Some(mut item) => {
                    if let sdk::OutputItem::Message(v) = &item {
                        if v.content.is_empty() && !slot.text.is_empty() {
                            result.push(Item::Message {
                                role: "assistant".into(),
                                content: slot.text.into_values().collect(),
                            });
                            continue;
                        }
                    }
                    if let Some(arguments) = slot.completed_arguments {
                        match &mut item {
                            sdk::OutputItem::FunctionCall(v) => v.arguments = arguments,
                            sdk::OutputItem::CustomToolCall(v) => v.input = arguments,
                            _ => {}
                        }
                    }
                    result.push(project_item(item)?);
                }
                None if !slot.text.is_empty() => result.push(Item::Message {
                    role: "assistant".into(),
                    content: slot.text.into_values().collect(),
                }),
                None if !slot.reasoning.is_empty() => result.push(Item::Reasoning {
                    id: slot.id,
                    content: slot.reasoning.into_values().collect(),
                    signature: None,
                    responses_replay: None,
                }),
                None => {}
            }
        }
        Ok(result)
    }
}

fn complete_arguments(slot: &mut Slot, value: &str) -> Result<()> {
    if let Some(old) = &slot.completed_arguments {
        let same = if slot.kind == Some("custom_tool_call") {
            old == value
        } else {
            match (
                serde_json::from_str::<serde_json::Value>(old),
                serde_json::from_str::<serde_json::Value>(value),
            ) {
                (Ok(a), Ok(b)) => a == b,
                _ => old == value,
            }
        };
        if !same {
            return Err(invalid("completed tool arguments changed"));
        }
    }
    slot.arguments = value.into();
    slot.completed_arguments = Some(value.into());
    Ok(())
}
fn emit_tool(slot: &mut Slot, observer: &mut dyn DeltaObserver) -> Result<()> {
    if slot.emitted || slot.completed_arguments.is_none() {
        return Ok(());
    }
    let Some((id, name)) = slot.item.as_ref().and_then(call_identity) else {
        return Ok(());
    };
    let arguments = if slot.kind == Some("custom_tool_call") {
        serde_json::json!({"patch":slot.arguments})
    } else {
        crate::chat::parse_function_arguments(&slot.arguments)
    };
    observer.on_event(ModelStreamEvent::ToolCallCompleted {
        index: slot
            .tool_index
            .ok_or_else(|| invalid("tool index missing"))?,
        id: id.into(),
        name: name.into(),
        arguments,
    });
    slot.emitted = true;
    Ok(())
}
fn label<T: serde::Serialize>(value: &T) -> Result<String> {
    serde_json::to_value(value)?
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| invalid("SDK status is not a string"))
}
fn execution(value: sdk::ToolSearchExecutionType) -> ToolSearchExecution {
    match value {
        sdk::ToolSearchExecutionType::Client => ToolSearchExecution::Client,
        sdk::ToolSearchExecutionType::Server => ToolSearchExecution::Server,
    }
}

fn project_item(item: sdk::OutputItem) -> Result<Item> {
    Ok(match item {
        sdk::OutputItem::Message(v) => Item::Message {
            role: "assistant".into(),
            content: v
                .content
                .into_iter()
                .map(|p| match p {
                    sdk::OutputMessageContent::OutputText(t) => t.text,
                    sdk::OutputMessageContent::Refusal(t) => t.refusal,
                })
                .collect(),
        },
        sdk::OutputItem::Reasoning(v) => {
            let content = v
                .content
                .as_ref()
                .map(|parts| {
                    parts
                        .iter()
                        .map(|p| match p {
                            sdk::ReasoningItemContent::ReasoningText(t) => t.text.as_str(),
                        })
                        .collect()
                })
                .unwrap_or_default();
            Item::Reasoning {
                id: v.id,
                content,
                signature: None,
                responses_replay: Some(ResponsesReasoningReplay {
                    summary: Some(
                        v.summary
                            .iter()
                            .map(serde_json::to_value)
                            .collect::<std::result::Result<_, _>>()?,
                    ),
                    content: v
                        .content
                        .map(|parts| {
                            parts
                                .into_iter()
                                .map(serde_json::to_value)
                                .collect::<std::result::Result<_, _>>()
                        })
                        .transpose()?,
                    encrypted_content: v.encrypted_content,
                    status: v.status.as_ref().map(label).transpose()?,
                }),
            }
        }
        sdk::OutputItem::FunctionCall(v) => Item::FunctionCall {
            call_id: v.call_id,
            name: v.name,
            arguments: v.arguments,
        },
        sdk::OutputItem::CustomToolCall(v) => Item::CustomToolCall {
            call_id: v.call_id,
            name: v.name,
            input: v.input,
        },
        sdk::OutputItem::WebSearchCall(v) => Item::WebSearchCall {
            id: v.id,
            status: label(&v.status)?,
            action: v.action.map(serde_json::to_value).transpose()?,
        },
        sdk::OutputItem::ToolSearchCall(v) => Item::ToolSearchCall {
            id: Some(v.id),
            call_id: v.call_id,
            status: Some(label(&v.status)?),
            execution: execution(v.execution),
            arguments: v.arguments,
        },
        sdk::OutputItem::ToolSearchOutput(v) => Item::ToolSearchOutput {
            id: Some(v.id),
            call_id: v.call_id,
            status: label(&v.status)?,
            execution: execution(v.execution),
            tools: v
                .tools
                .into_iter()
                .map(serde_json::to_value)
                .collect::<std::result::Result<_, _>>()?,
        },
        sdk::OutputItem::FunctionCallOutput(v) => Item::FunctionCallOutput {
            call_id: v
                .call_id
                .ok_or_else(|| invalid("tool result missing call_id"))?,
            output: output(v.output)?,
        },
        sdk::OutputItem::CustomToolCallOutput(v) => Item::CustomToolCallOutput {
            call_id: v.call_id,
            output: match v.output {
                sdk::CustomToolCallOutputOutput::Text(t) => ToolResultBody::Text(t),
                sdk::CustomToolCallOutputOutput::List(p) => {
                    output(sdk::FunctionCallOutput::Content(p))?
                }
            },
        },
        _ => {
            return Err(CoreError::invalid(
                "SDK output item requires a host projection before use",
            ))
        }
    })
}
fn output(value: sdk::FunctionCallOutput) -> Result<ToolResultBody> {
    match value {
        sdk::FunctionCallOutput::Text(t) => Ok(ToolResultBody::Text(t)),
        sdk::FunctionCallOutput::Content(_) => Err(CoreError::invalid(
            "provider tool-result image has no local attachment owner; refusing to discard it",
        )),
    }
}
