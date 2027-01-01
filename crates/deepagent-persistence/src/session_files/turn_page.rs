//! A disposable seek index over the existing authority, never a transcript store.
//! One file cut is retained per Database, with bounded accounted metadata.
use super::*;
use crate::Database;
use deepagent_core::event::EventPayload;
use deepagent_core::id::TaskId;
use deepagent_core::message::Role;
use scan::RecordPosition;
use std::collections::HashSet;

const MAX_INDEX_BYTES: usize = 8 * 1024 * 1024;
const MAX_PAGE_BYTES: usize = 2 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TurnHistoryCursor {
    session: SessionId,
    generation: u64,
    through_bytes: u64,
    before: usize,
}

pub struct TurnHistoryPage {
    pub events: Vec<Event>,
    /// Accounting/explicit terminal receipts needed outside the selected window.
    pub receipts: Vec<Event>,
    pub initial_task: Option<TaskId>,
    pub legacy_usage_skip: usize,
    pub older_cursor: Option<TurnHistoryCursor>,
    pub generation: u64,
    pub through_bytes: u64,
    pub last_timestamp: Option<Timestamp>,
    pub last_mutation: Option<Timestamp>,
    pub model_view_from: Option<u64>,
}

struct TurnStart {
    position: RecordPosition,
    initial_task: Option<TaskId>,
    legacy_usage_skip: usize,
    bytes_before: usize,
}

pub(crate) struct TurnIndex {
    session: SessionId,
    generation: u64,
    through_bytes: u64,
    header: SessionFileHeader,
    turns: Vec<TurnStart>,
    receipts: Vec<Event>,
    total_bytes: usize,
    end_sequence: u64,
    last_timestamp: Option<Timestamp>,
    last_mutation: Option<Timestamp>,
    model_view_from: Option<u64>,
    pub(super) built_at: Instant,
}

pub(crate) fn read(
    db: &Database,
    root: &Path,
    session: SessionId,
    cursor: Option<TurnHistoryCursor>,
    max_turns: usize,
) -> Result<TurnHistoryPage> {
    if !(1..=50).contains(&max_turns) {
        return Err(CoreError::invalid("invalid turn history page size"));
    }
    let (generation, path) = current_generation(root, session)?
        .ok_or_else(|| CoreError::not_found(format!("session {session}")))?;
    let mut file = open_session_file(&path, false)?;
    lock_exclusive_with_timeout(&file)?;
    // The stable session lock owned by EventStore also guards generation publication.
    let file_bytes = file.metadata().map_err(io_error)?.len();
    let through = cursor.as_ref().map_or(file_bytes, |c| c.through_bytes);
    if cursor.as_ref().is_some_and(|c| {
        c.session != session || c.generation != generation || c.through_bytes > file_bytes
    }) {
        return Err(CoreError::invalid(
            "stale or foreign turn history cursor; reload session",
        ));
    }
    let mut cached = db
        .turn_history
        .lock()
        .map_err(|_| CoreError::Persistence("turn history index mutex poisoned".into()))?;
    if cached.as_ref().is_none_or(|index| {
        index.session != session
            || index.generation != generation
            || index.through_bytes != through
            || index.built_at.elapsed() > Duration::from_secs(300)
    }) {
        // Drop the old allocation before building; no unbounded session cache.
        *cached = None;
        *cached = Some(build(&mut file, session, generation, through)?);
    }
    let index = cached.as_ref().expect("index installed");
    let end = cursor.as_ref().map_or(index.turns.len(), |c| c.before);
    if end == 0 || end > index.turns.len() {
        return Err(CoreError::invalid("invalid turn history boundary"));
    }
    let end_bytes = index
        .turns
        .get(end)
        .map_or(index.total_bytes, |t| t.bytes_before);
    let mut start = end.saturating_sub(max_turns);
    while end_bytes.saturating_sub(index.turns[start].bytes_before) > MAX_PAGE_BYTES {
        start += 1;
        if start == end {
            return Err(CoreError::invalid(
                "history_turn_too_large: a complete turn exceeds 2 MiB; use full history export",
            ));
        }
    }
    let first = &index.turns[start];
    let end_sequence = index
        .turns
        .get(end)
        .map_or(index.end_sequence, |t| t.position.next_sequence);
    let mut events = Vec::new();
    let control = ReadControl::new(
        &|| false,
        Some(Instant::now() + Duration::from_secs(15)),
        32 * 1024 * 1024,
        8 * 1024 * 1024,
    );
    scan::read_with_positions(
        &mut file,
        generation,
        session,
        false,
        &control,
        &mut |group, _, _| {
            events.extend(group);
            Ok(())
        },
        Some((first.position, index.header.clone())),
        Some(end_sequence),
        Some(through),
    )
    .map_err(read_error)?;
    if events
        .first()
        .is_none_or(|e| e.sequence != first.position.next_sequence)
        || events.last().is_none_or(|e| e.sequence + 1 != end_sequence)
    {
        return Err(CoreError::EventLog("incomplete turn history window".into()));
    }
    Ok(TurnHistoryPage {
        events,
        receipts: index.receipts.clone(),
        initial_task: first.initial_task,
        legacy_usage_skip: first.legacy_usage_skip,
        older_cursor: (start > 0).then_some(TurnHistoryCursor {
            session,
            generation,
            through_bytes: through,
            before: start,
        }),
        generation,
        through_bytes: through,
        last_timestamp: index.last_timestamp,
        last_mutation: index.last_mutation,
        model_view_from: index.model_view_from,
    })
}

fn build(file: &mut File, session: SessionId, generation: u64, through: u64) -> Result<TurnIndex> {
    let mut turns: Vec<TurnStart> = Vec::new();
    let mut receipts = Vec::new();
    let mut usage = Vec::new();
    let mut task = None;
    let mut seen_user = false;
    let mut pending_user: Option<(RecordPosition, Option<TaskId>, usize, String)> = None;
    let mut previous_user_source: Option<String> = None;
    let mut total_bytes = 0usize;
    let mut metadata_bytes = 0usize;
    let mut last_timestamp = None;
    let mut last_mutation: Option<Timestamp> = None;
    let mut model_view_from: Option<u64> = None;
    let control = ReadControl::new(
        &|| false,
        Some(Instant::now() + Duration::from_secs(15)),
        32 * 1024 * 1024,
        8 * 1024 * 1024,
    );
    let scanned = scan::read_with_positions(
        file,
        generation,
        session,
        false,
        &control,
        &mut |group, _, position| {
            use deepagent_core::response_item::ResponseItem;
            let user = group.iter().find_map(|event| match &event.payload {
                EventPayload::MessageAppended { message }
                    if message.role == Role::User
                        && (!message.content.trim().is_empty() || message.has_attachments()) =>
                {
                    Some(message)
                }
                _ => None,
            });
            if let Some(Event {
                payload: EventPayload::ResponseItemAppended { item, .. },
                ..
            }) = group.first()
            {
                let native = match item {
                    ResponseItem::Message { role, content }
                    | ResponseItem::InputMessage { role, content, .. }
                        if role == "user" =>
                    {
                        Some(content)
                    }
                    _ => None,
                };
                if let Some(content) = native {
                    // Source-first legacy logs already assigned this native mirror
                    // to the preceding user. Equal consecutive prompts cannot make
                    // it the start of the next turn.
                    pending_user = (previous_user_source.as_ref() != Some(content))
                        .then(|| (position, task, total_bytes, content.clone()));
                } else {
                    pending_user = None;
                }
            } else if user.is_none() {
                pending_user = None;
            }
            if turns.is_empty() || (user.is_some() && seen_user) {
                let (position, initial_task, bytes_before) = pending_user
                    .as_ref()
                    .filter(|(_, _, _, text)| user.is_some_and(|message| message.content == *text))
                    .map_or((position, task, total_bytes), |(pos, task, bytes, _)| {
                        (*pos, *task, *bytes)
                    });
                turns.push(TurnStart {
                    position,
                    initial_task,
                    legacy_usage_skip: 0,
                    bytes_before,
                });
                metadata_bytes += std::mem::size_of::<TurnStart>();
            }
            if user.is_some() {
                seen_user = true;
                pending_user = None;
            }
            previous_user_source = match group.last().map(|event| &event.payload) {
                Some(EventPayload::MessageAppended { message }) if message.role == Role::User => {
                    Some(message.content.clone())
                }
                _ => None,
            };
            let group_bytes = crate::bounded_read::json_len(&group, MAX_INDEX_BYTES)?;
            for event in &group {
                last_timestamp = Some(event.timestamp);
                match &event.payload {
                    EventPayload::TaskCreated { task_id, .. } => task = Some(*task_id),
                    EventPayload::UsageRecorded { .. } => {
                        usage.push((event.sequence, task));
                        metadata_bytes += std::mem::size_of::<(u64, Option<TaskId>)>();
                    }
                    EventPayload::RunCostRecorded { .. } | EventPayload::RunTerminal { .. } => {
                        metadata_bytes += std::mem::size_of::<Event>()
                            + crate::bounded_read::json_len(event, MAX_INDEX_BYTES)?;
                        receipts.push(event.clone());
                    }
                    EventPayload::ContextSurfacePatched { .. }
                    | EventPayload::ContextSnipped { .. }
                    | EventPayload::ContextCompacted { .. } => {
                        last_mutation = Some(
                            last_mutation.map_or(event.timestamp, |last| last.max(event.timestamp)),
                        );
                        if let EventPayload::ContextCompacted {
                            summary: Some(_),
                            first_kept_sequence: Some(from),
                            ..
                        } = event.payload
                        {
                            model_view_from =
                                Some(model_view_from.map_or(from, |old| old.max(from)));
                        }
                    }
                    _ => {}
                }
            }
            if metadata_bytes > MAX_INDEX_BYTES {
                return Err(CoreError::invalid(
                    "history seek index metadata limit exceeded",
                ));
            }
            total_bytes = total_bytes.saturating_add(group_bytes);
            Ok(())
        },
        None,
        None,
        Some(through),
    )
    .map_err(read_error)?;
    // Never publish seek metadata from a torn or corrupt authority scan.
    if scanned.recovered_tail_bytes > 0 || scanned.byte_len != through {
        return Err(CoreError::EventLog(
            "incomplete session history file; repair required".into(),
        ));
    }
    let cost_tasks: HashSet<_> = receipts
        .iter()
        .filter_map(|event| match event.payload {
            EventPayload::RunCostRecorded { task_id, .. } => task_id,
            _ => None,
        })
        .collect();
    let mut fallback = usage
        .into_iter()
        .filter(|(_, task)| task.is_none_or(|t| !cost_tasks.contains(&t)))
        .peekable();
    let mut count = 0;
    for turn in &mut turns {
        while fallback
            .peek()
            .is_some_and(|(seq, _)| *seq < turn.position.next_sequence)
        {
            fallback.next();
            count += 1;
        }
        turn.legacy_usage_skip = count;
    }
    Ok(TurnIndex {
        session,
        generation,
        through_bytes: through,
        header: scanned.header,
        turns,
        receipts,
        total_bytes,
        end_sequence: scanned.last_sequence.map_or(0, |s| s + 1),
        last_timestamp,
        last_mutation,
        model_view_from,
        built_at: Instant::now(),
    })
}

pub(super) fn read_error(error: MaintenanceReadError) -> CoreError {
    match error {
        MaintenanceReadError::Source(e) | MaintenanceReadError::Projection(e) => e,
        MaintenanceReadError::Busy => CoreError::other("session history is busy"),
        MaintenanceReadError::Stopped(_) => {
            CoreError::other("session history read exceeded budget")
        }
    }
}
