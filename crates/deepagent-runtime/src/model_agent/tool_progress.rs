//! Throttled progress and bounded file drafts; never executable arguments.
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use super::file_draft::FileDraft;
use crate::RuntimeEvent;

#[derive(Default)]
pub(super) struct ToolProgress {
    calls: BTreeMap<usize, Progress>,
}

struct Progress {
    call_id: Option<String>,
    name: String,
    chars: usize,
    last_emit: Instant,
    draft: Option<FileDraft>,
}

impl ToolProgress {
    pub(super) fn start(
        &mut self,
        step: usize,
        index: usize,
        call_id: Option<String>,
        name: String,
    ) -> RuntimeEvent {
        self.calls.insert(
            index,
            Progress {
                call_id: call_id.clone(),
                name: name.clone(),
                chars: 0,
                last_emit: Instant::now(),
                draft: FileDraft::new(&name),
            },
        );
        RuntimeEvent::ModelToolProgress {
            step,
            index,
            call_id,
            file_draft: FileDraft::new(&name).map(|draft| draft.snapshot()),
            name,
            argument_chars: 0,
            complete: false,
        }
    }

    pub(super) fn delta(&mut self, step: usize, index: usize, delta: &str) -> Option<RuntimeEvent> {
        let call = self.calls.get_mut(&index)?;
        call.chars += delta.chars().count();
        if let Some(draft) = &mut call.draft {
            draft.push(delta);
        }
        if call.last_emit.elapsed() < Duration::from_millis(150) {
            return None;
        }
        call.last_emit = Instant::now();
        Some(RuntimeEvent::ModelToolProgress {
            step,
            index,
            call_id: call.call_id.clone(),
            name: call.name.clone(),
            argument_chars: call.chars,
            complete: false,
            file_draft: call.draft.as_ref().map(FileDraft::snapshot),
        })
    }

    pub(super) fn complete(
        &mut self,
        step: usize,
        index: usize,
        call_id: String,
        name: String,
    ) -> RuntimeEvent {
        let call = self.calls.remove(&index);
        let argument_chars = call.as_ref().map_or(0, |call| call.chars);
        RuntimeEvent::ModelToolProgress {
            step,
            index,
            call_id: Some(call_id),
            name,
            argument_chars,
            complete: true,
            file_draft: call
                .and_then(|call| call.draft)
                .map(|draft| draft.snapshot()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_file_code_publishes_before_the_arguments_are_complete() {
        let mut progress = ToolProgress::default();
        progress.start(1, 0, Some("write".into()), "write_file".into());
        progress.start(1, 1, Some("edit".into()), "edit_file".into());
        assert!(
            progress
                .delta(1, 0, r#"{"path":"a.html","content":"first"#)
                .is_none()
        );
        progress.calls.get_mut(&0).unwrap().last_emit -= Duration::from_millis(151);
        let event = progress.delta(1, 0, r#"\nsecond"#).unwrap();
        assert!(matches!(event, RuntimeEvent::ModelToolProgress {
            complete: false, file_draft: Some(ref draft), ..
        } if draft.path.as_deref() == Some("a.html") && draft.after == "first\nsecond"));
        progress.calls.get_mut(&1).unwrap().last_emit -= Duration::from_millis(151);
        let event = progress
            .delta(1, 1, r#"{"path":"b.rs","old":"old","new":"partial"#)
            .unwrap();
        assert!(matches!(event, RuntimeEvent::ModelToolProgress {
            complete: false, file_draft: Some(ref draft), ..
        } if draft.before == "old" && draft.after == "partial"));
        let event = progress.complete(1, 0, "write".into(), "write_file".into());
        assert!(matches!(
            event,
            RuntimeEvent::ModelToolProgress { complete: true, .. }
        ));
        assert_eq!(
            progress.calls.len(),
            1,
            "concurrent drafts have independent owners"
        );
    }

    #[test]
    fn progress_is_throttled_content_free_and_complete_without_executing() {
        let mut progress = ToolProgress::default();
        assert!(matches!(
            progress.start(4, 0, Some("call".into()), "write_file".into()),
            RuntimeEvent::ModelToolProgress {
                argument_chars: 0,
                complete: false,
                ..
            }
        ));
        for _ in 0..1000 {
            assert!(progress.delta(4, 0, "secret🙂").is_none());
        }
        progress.calls.get_mut(&0).unwrap().last_emit -= Duration::from_millis(151);
        let event = progress.delta(4, 0, "中").unwrap();
        assert!(matches!(
            event,
            RuntimeEvent::ModelToolProgress {
                argument_chars: 7001,
                complete: false,
                ..
            }
        ));
        let serialized = serde_json::to_string(&event).unwrap();
        assert!(!serialized.contains("secret"));
        assert!(matches!(
            progress.complete(4, 0, "call".into(), "write_file".into()),
            RuntimeEvent::ModelToolProgress {
                argument_chars: 7001,
                complete: true,
                ..
            }
        ));
        assert!(progress.calls.is_empty());
    }
}
