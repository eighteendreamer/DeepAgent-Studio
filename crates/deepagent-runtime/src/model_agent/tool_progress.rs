//! Content-free, bounded UI progress; never an execution or argument buffer.
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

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
            },
        );
        RuntimeEvent::ModelToolProgress {
            step,
            index,
            call_id,
            name,
            argument_chars: 0,
            complete: false,
        }
    }

    pub(super) fn delta(&mut self, step: usize, index: usize, delta: &str) -> Option<RuntimeEvent> {
        let call = self.calls.get_mut(&index)?;
        call.chars += delta.chars().count();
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
        })
    }

    pub(super) fn complete(
        &mut self,
        step: usize,
        index: usize,
        call_id: String,
        name: String,
    ) -> RuntimeEvent {
        let argument_chars = self.calls.remove(&index).map_or(0, |call| call.chars);
        RuntimeEvent::ModelToolProgress {
            step,
            index,
            call_id: Some(call_id),
            name,
            argument_chars,
            complete: true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
