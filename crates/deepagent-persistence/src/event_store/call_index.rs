//! Disposable projection metadata for one active session. The existing session
//! I/O and cross-process file locks cover lookup, append and advance together.
use super::{
    session_files, CallKind, CoreError, Event, EventStore, Result, SessionFileCursor, SessionId,
};
use crate::event_projection::{native_call, native_kind};
use std::collections::HashMap;

pub(crate) struct CallIndex {
    session: SessionId,
    generation: u64,
    bytes: u64,
    // Ordinary calls need no entry. Never cache arguments, output, schema or grants.
    special: HashMap<String, CallKind>,
}

impl CallIndex {
    fn matches(&self, session: SessionId, cut: SessionFileCursor) -> bool {
        self.session == session && self.generation == cut.generation && self.bytes == cut.byte_len
    }

    fn observe(&mut self, event: &Event) -> bool {
        let Some((id, kind)) = native_call(event) else {
            return true;
        };
        if self.special.get(id) == Some(&CallKind::ClientSearch) {
            return true;
        }
        if kind == CallKind::Function {
            self.special.remove(id);
        } else {
            // An oversized id or catalog falls back to the original history lookup.
            if id.len() > 512 || self.special.len() >= 4096 {
                return false;
            }
            self.special.insert(id.to_owned(), kind);
        }
        true
    }

    fn kind(&self, id: &str) -> CallKind {
        self.special.get(id).copied().unwrap_or(CallKind::Function)
    }
}

impl EventStore<'_> {
    pub(super) fn completion_kind(&self, session: SessionId, id: &str) -> Result<CallKind> {
        let root = self.db.session_files_root();
        let mut cache = self.db.call_index.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(index) = cache.as_ref().filter(|idx| idx.session == session) {
            if session_files::current_cursor(&root, session)?
                .is_some_and(|cut| index.matches(session, cut))
            {
                return Ok(index.kind(id));
            }
        }
        let loaded = session_files::load(&root, session)?
            .ok_or_else(|| CoreError::not_found(format!("session {session}")))?;
        let mut index = CallIndex {
            session,
            generation: loaded.generation,
            bytes: loaded.byte_len,
            special: HashMap::new(),
        };
        if !loaded.events.iter().all(|event| index.observe(event)) {
            *cache = None;
            return Ok(native_kind(&loaded.events, id).unwrap_or(CallKind::Function));
        }
        let kind = index.kind(id);
        *cache = Some(index);
        Ok(kind)
    }

    // Only advance from the exact file cut used by append_projection. A stale
    // SQLite cursor forces file recovery there, so discard rather than guessing.
    pub(super) fn advance_call_index(
        &self,
        session: SessionId,
        prior: Option<SessionFileCursor>,
        committed: &session_files::AppendedSessionEvent,
    ) {
        let mut cache = self.db.call_index.lock().unwrap_or_else(|e| e.into_inner());
        let Some(index) = cache.as_mut().filter(|idx| idx.session == session) else {
            return;
        };
        if committed.rebuild_events.is_some()
            || !prior.is_some_and(|cut| index.matches(session, cut))
            || !index.observe(&committed.event)
            || !committed.items.iter().all(|event| index.observe(event))
        {
            *cache = None;
            return;
        }
        index.bytes = committed.byte_len;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Database;
    use deepagent_core::clock::Timestamp;
    use deepagent_core::event::EventPayload;
    use deepagent_core::response_item::{ResponseItem, ToolSearchExecution};
    use serde_json::json;

    const ID: &str = "same";
    fn append(store: &EventStore<'_>, sid: SessionId, item: ResponseItem) -> u64 {
        store
            .append(
                sid,
                EventPayload::ResponseItemAppended { item, origin: None },
                Timestamp::from_millis(1),
            )
            .unwrap()
            .sequence
    }

    fn complete(store: &EventStore<'_>, sid: SessionId, id: &str, allow: bool) -> ResponseItem {
        let events = store
            .append_with_tool_schema_projection(
                sid,
                EventPayload::ToolCallCompleted {
                    call_id: id.into(),
                    ok: true,
                    duration_ms: 0,
                    content: vec![],
                    output: json!({"matches":[{"name":"lookup"}]}),
                },
                true,
                Timestamp::from_millis(2),
                &|name| allow.then(|| json!({"name":name})),
            )
            .unwrap();
        assert_eq!(events.len(), 2);
        assert_eq!(events[1].sequence, events[0].sequence + 1);
        let EventPayload::ResponseItemAppended { item, .. } = &events[1].payload else {
            panic!("missing projection")
        };
        item.clone()
    }

    fn custom(id: &str) -> ResponseItem {
        ResponseItem::CustomToolCall {
            call_id: id.into(),
            name: "custom".into(),
            input: "fixture".into(),
        }
    }

    fn function() -> ResponseItem {
        ResponseItem::FunctionCall {
            call_id: ID.into(),
            name: "lookup".into(),
            arguments: "{}".into(),
        }
    }

    #[test]
    fn p41_kind_follows_external_append_rewind_and_reopen() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("test.sqlite");
        let db = Database::open(&path).unwrap();
        let store = EventStore::new(&db);
        let sid = SessionId::new();
        store
            .create_session(sid, None, Timestamp::from_millis(0))
            .unwrap();
        let first = append(&store, sid, function());
        assert!(matches!(
            complete(&store, sid, ID, false),
            ResponseItem::FunctionCallOutput { .. }
        ));
        let peer = Database::open(&path).unwrap();
        append(&EventStore::new(&peer), sid, custom(ID));
        assert!(matches!(
            complete(&store, sid, ID, false),
            ResponseItem::CustomToolCallOutput { .. }
        ));
        store.truncate_after(sid, first).unwrap();
        assert!(matches!(
            complete(&store, sid, ID, false),
            ResponseItem::FunctionCallOutput { .. }
        ));
        append(&store, sid, custom(ID));
        assert!(matches!(
            complete(&store, sid, ID, false),
            ResponseItem::CustomToolCallOutput { .. }
        ));
        append(&store, sid, function());
        assert!(matches!(
            complete(&store, sid, ID, false),
            ResponseItem::FunctionCallOutput { .. }
        ));
        let before = store.load_session_for_model(sid).unwrap();
        drop(peer);
        drop(db);
        let db = Database::open(&path).unwrap();
        assert_eq!(
            EventStore::new(&db).load_session_for_model(sid).unwrap(),
            before
        );
    }

    #[test]
    fn p41_search_rechecks_schema_and_oversized_id_falls_back() {
        let db = Database::open_in_memory().unwrap();
        let store = EventStore::new(&db);
        let sid = SessionId::new();
        store
            .create_session(sid, None, Timestamp::from_millis(0))
            .unwrap();
        append(
            &store,
            sid,
            ResponseItem::ToolSearchCall {
                id: None,
                call_id: Some(ID.into()),
                status: None,
                execution: ToolSearchExecution::Client,
                arguments: json!({}),
            },
        );
        for allow in [true, false] {
            append(&store, sid, function());
            let ResponseItem::ToolSearchOutput { tools, .. } = complete(&store, sid, ID, allow)
            else {
                panic!("lost search pairing")
            };
            assert_eq!(tools.len(), usize::from(allow));
        }
        let long = "a".repeat(513);
        append(&store, sid, custom(&long));
        assert!(matches!(
            complete(&store, sid, &long, false),
            ResponseItem::CustomToolCallOutput { .. }
        ));
        assert!(db.call_index.lock().unwrap().is_none());
    }
}
