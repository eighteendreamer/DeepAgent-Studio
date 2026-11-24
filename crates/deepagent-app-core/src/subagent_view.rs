//! Read-only view over the existing child lifecycle, live Surface and transcript.
use std::collections::HashMap;
use std::io::Read;
use std::path::Path;
use std::sync::{Arc, Mutex};

use deepagent_core::error::{CoreError, Result};
use deepagent_core::id::SessionId;
use deepagent_core::redaction::{scrub_secret_literals, scrub_secrets_value};
use deepagent_core::response_item::ResponseItem;
use deepagent_persistence::event_store::EventStore;
use deepagent_persistence::run_store::{RunStore, StoredRunEvent};
use deepagent_persistence::subagent_store::SubagentRunStore;
use deepagent_persistence::Database;
use deepagent_runtime::RuntimeEvent;
use serde_json::Value;

use crate::dto::{ConversationPartDto, SubagentConversationDto, SubagentSummaryDto};

const MAX_TRANSCRIPT_BYTES: u64 = 32 * 1024 * 1024;
const MAX_VISIBLE_ITEMS: usize = 160;
const MAX_TEXT_CHARS: usize = 16_000;

#[derive(Clone, Default)]
pub(crate) struct ActiveSubagentViews(Arc<Mutex<HashMap<String, Arc<ActiveSubagentView>>>>);

struct ActiveSubagentView {
    parent_run_id: String,
    prompt: String,
    db: Arc<Database>,
    session_id: SessionId,
    view_start: usize,
}

pub(crate) struct ActiveSubagentLease {
    registry: ActiveSubagentViews,
    id: String,
    view: Arc<ActiveSubagentView>,
}

impl ActiveSubagentLease {
    pub(crate) fn view_start(&self) -> usize {
        self.view.view_start
    }
}

impl Drop for ActiveSubagentLease {
    fn drop(&mut self) {
        let mut views = self.registry.0.lock().unwrap_or_else(|p| p.into_inner());
        if views
            .get(&self.id)
            .is_some_and(|v| Arc::ptr_eq(v, &self.view))
        {
            views.remove(&self.id);
        }
    }
}

impl ActiveSubagentViews {
    pub(crate) fn insert(
        &self,
        id: &str,
        parent_run_id: &str,
        prompt: &str,
        db: Arc<Database>,
        session_id: SessionId,
        view_start: usize,
    ) -> ActiveSubagentLease {
        let view = Arc::new(ActiveSubagentView {
            parent_run_id: parent_run_id.to_owned(),
            prompt: prompt.to_owned(),
            db,
            session_id,
            view_start,
        });
        self.0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .insert(id.to_owned(), view.clone());
        ActiveSubagentLease {
            registry: self.clone(),
            id: id.to_owned(),
            view,
        }
    }

    fn get(&self, id: &str, parent: &str) -> Option<Arc<ActiveSubagentView>> {
        self.0
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(id)
            .filter(|v| v.parent_run_id == parent)
            .cloned()
    }
}

pub(crate) fn project_subagents(
    events: Vec<StoredRunEvent>,
) -> HashMap<String, Vec<SubagentSummaryDto>> {
    let mut groups: HashMap<String, Vec<SubagentSummaryDto>> = HashMap::new();
    let mut index = HashMap::new();
    for row in events {
        let Ok(event) = serde_json::from_value::<RuntimeEvent>(row.data) else {
            continue;
        };
        match event {
            RuntimeEvent::SubagentStarted {
                id,
                parent_run_id,
                description,
                agent_type,
                ..
            } if parent_run_id == row.run_id => {
                let group = groups.entry(parent_run_id.clone()).or_default();
                let entry = index
                    .entry((parent_run_id.clone(), id.clone()))
                    .or_insert(group.len());
                let child = SubagentSummaryDto {
                    id,
                    parent_run_id,
                    description,
                    agent_type,
                    state: "running".into(),
                    summary: None,
                    duration_ms: None,
                };
                if *entry == group.len() {
                    group.push(child);
                } else {
                    group[*entry] = child;
                }
            }
            RuntimeEvent::SubagentCompleted {
                id,
                parent_run_id,
                state,
                summary,
                duration_ms,
                ..
            } if parent_run_id == row.run_id => {
                if let Some(i) = index.get(&(parent_run_id, id)) {
                    let child = &mut groups.get_mut(&row.run_id).expect("indexed group")[*i];
                    child.state = state;
                    child.summary = Some(summary);
                    child.duration_ms = Some(duration_ms);
                }
            }
            RuntimeEvent::SubagentCancelled {
                id,
                parent_run_id,
                duration_ms,
                ..
            } if parent_run_id == row.run_id => {
                if let Some(i) = index.get(&(parent_run_id, id)) {
                    let child = &mut groups.get_mut(&row.run_id).expect("indexed group")[*i];
                    child.state = "cancelled".into();
                    child.summary = None;
                    child.duration_ms = Some(duration_ms);
                }
            }
            // A notification can be delivered after the durable terminal event. It
            // is not a state transition and must not overwrite a resumed attempt.
            _ => {}
        }
    }
    groups
}

pub(crate) fn read_subagent(
    db: &Database,
    root: &Path,
    active: &ActiveSubagentViews,
    session: &str,
    parent: &str,
    id: &str,
) -> Result<SubagentConversationDto> {
    let runs = RunStore::new(db);
    let missing = || CoreError::not_found("subagent not found in this session and parent run");
    if !runs
        .get(parent)?
        .is_some_and(|run| run.session_id == session)
    {
        return Err(missing());
    }
    let agent = project_subagents(runs.subagent_events(parent)?)
        .remove(parent)
        .and_then(|group| group.into_iter().find(|agent| agent.id == id))
        .ok_or_else(missing)?;
    let mut view = SubagentConversationDto {
        version: 1,
        agent,
        assignment: None,
        parts: Vec::new(),
    };
    let Some(record) = SubagentRunStore::new(db).get(id)? else {
        return Ok(view);
    };
    // An older parent can show the lifecycle it actually owned. The current
    // Surface/transcript may belong to a resumed attempt in a later turn.
    if record.parent_run_id != parent {
        return Ok(view);
    }
    if record.finished_at.is_some() && view.agent.state == "running" {
        view.agent.state = record.state.clone();
        view.agent.summary = record.summary.as_deref().map(clean_text);
    }
    if view.agent.state == "running" {
        if let Some(source) = active.get(id, parent) {
            let events = EventStore::new(&source.db).load_session(source.session_id)?;
            let items = crate::input_runtime::response_items_from_events(&events);
            view.assignment = Some(clean_text(&source.prompt));
            view.parts = project_parts(items.into_iter().skip(source.view_start), false);
        }
    } else if let Some(path) = record.transcript_path.as_deref() {
        match read_transcript(root, Path::new(path), parent, id) {
            Ok(Some(transcript)) => apply_transcript(&mut view, transcript, record.resume_count),
            Ok(None) => {}
            Err(error) => {
                tracing::warn!(%error, subagent_id = id, "Cannot read child conversation; showing lifecycle summary")
            }
        }
    }
    Ok(view)
}

fn read_transcript(root: &Path, path: &Path, parent: &str, id: &str) -> Result<Option<Value>> {
    // The path comes only from the authorized durable row and must resolve
    // inside the managed transcript directory, including junction/symlink checks.
    let io_error = |error: std::io::Error| {
        CoreError::Persistence(format!("read subagent transcript: {error}"))
    };
    let root = root.canonicalize().map_err(io_error)?;
    let path = path.canonicalize().map_err(io_error)?;
    if path.parent() != Some(root.as_path())
        || path.file_name().and_then(|n| n.to_str()) != Some(format!("{id}.json").as_str())
        || !path.is_file()
    {
        return Err(CoreError::invalid(
            "subagent transcript is outside the managed directory",
        ));
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(io_error)?
        .take(MAX_TRANSCRIPT_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(io_error)?;
    if bytes.len() as u64 > MAX_TRANSCRIPT_BYTES {
        return Err(CoreError::invalid(
            "subagent transcript exceeds the display budget",
        ));
    }
    let value: Value = serde_json::from_slice(&bytes)?;
    Ok((value["subagent_id"].as_str() == Some(id)
        && value["parent_run_id"].as_str() == Some(parent))
    .then_some(value))
}

fn apply_transcript(view: &mut SubagentConversationDto, mut transcript: Value, attempt: u32) {
    view.assignment = transcript
        .pointer("/request/prompt")
        .and_then(Value::as_str)
        .map(clean_text);
    if view.agent.state != "cancelled" {
        if let Some(text) = transcript["summary"].as_str() {
            view.agent.summary = Some(clean_text(text));
        }
    }
    let context = &mut transcript["context"];
    if context["version"].as_u64() != Some(1)
        || context["attempt"].as_u64() != Some(u64::from(attempt))
    {
        return;
    }
    let start = context["view_start"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok());
    // Old records did not store the start boundary. Trust only a fresh,
    // non-forked child: a resumed/imported Surface can contain parent input.
    let legacy =
        attempt == 0 && transcript.pointer("/request/fork").and_then(Value::as_bool) == Some(false);
    if let Some(start) = start.or(legacy.then_some(0)) {
        if let Some(items) = transcript
            .pointer_mut("/context/items")
            .and_then(Value::as_array_mut)
        {
            let start = start.max(items.len().saturating_sub(MAX_VISIBLE_ITEMS));
            view.parts = project_parts(
                items
                    .drain(start.min(items.len())..)
                    .filter_map(|item| serde_json::from_value(item).ok()),
                true,
            );
        }
    }
}

fn clean_text(text: &str) -> String {
    let mut redacted = scrub_secret_literals(text);
    if let Some((offset, _)) = redacted.char_indices().nth(MAX_TEXT_CHARS) {
        redacted.truncate(offset);
        redacted.push_str("…");
    }
    redacted
}

fn clean_arguments(arguments: &str) -> String {
    match serde_json::from_str(arguments) {
        Ok(value) => clean_text(&scrub_secrets_value(value).to_string()),
        Err(_) => clean_text(arguments),
    }
}

fn project_parts(
    items: impl Iterator<Item = ResponseItem>,
    settled: bool,
) -> Vec<ConversationPartDto> {
    use ConversationPartDto as Part;
    let items: Vec<_> = items.collect();
    let mut parts = Vec::new();
    let mut calls = HashMap::new();
    for item in items
        .into_iter()
        .rev()
        .take(MAX_VISIBLE_ITEMS)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
        match item {
            ResponseItem::Message { role, content, .. }
                if role == "assistant" && !content.trim().is_empty() =>
            {
                parts.push(Part::Text {
                    text: clean_text(&content),
                });
            }
            ResponseItem::Reasoning { content, .. } if !content.trim().is_empty() => {
                parts.push(Part::Reasoning {
                    text: clean_text(&content),
                });
            }
            ResponseItem::FunctionCall {
                call_id,
                name,
                arguments,
            }
            | ResponseItem::CustomToolCall {
                call_id,
                name,
                input: arguments,
            } => {
                calls.insert(call_id.clone(), parts.len());
                parts.push(Part::Tool {
                    call_id,
                    name,
                    args: clean_arguments(&arguments),
                    status: if settled {
                        "blocked".into()
                    } else {
                        "running".into()
                    },
                    duration_ms: None,
                    detail: None,
                    output: None,
                    images: Vec::new(),
                    tool_kind: None,
                    file_path: None,
                    summary: None,
                    meta: None,
                });
            }
            ResponseItem::FunctionCallOutput { call_id, output }
            | ResponseItem::CustomToolCallOutput { call_id, output } => {
                if let Some(index) = calls.get(&call_id) {
                    if let Part::Tool {
                        status,
                        detail,
                        output: result,
                        ..
                    } = &mut parts[*index]
                    {
                        let text = output.text();
                        let value: Value = serde_json::from_str(&text).unwrap_or(Value::Null);
                        let status_text = value["status"].as_str();
                        *status = if matches!(status_text, Some("error" | "failed")) {
                            "error".into()
                        } else {
                            "ok".into()
                        };
                        match value {
                            Value::Null => *detail = Some(clean_text(&text)),
                            value if text.len() <= MAX_TEXT_CHARS => {
                                let visible = value.get("result").unwrap_or(&value).clone();
                                *result = Some(scrub_secrets_value(visible));
                            }
                            _ => *detail = Some(clean_text(&text)),
                        }
                    }
                }
            }
            _ => {}
        }
    }
    parts
}
