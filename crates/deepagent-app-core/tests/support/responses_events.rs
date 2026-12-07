//! Delivery callbacks for the remaining legacy Kernel/MCP fixtures only.
//! SDK-only targets import the shared provider samples directly.
#[path = "responses_samples.rs"]
mod samples;
use crate::sequence_fixture;
use deepagent_core::error::Result;
use deepagent_models::transport::EventSink;
pub(crate) use samples::*;

pub(super) fn emit_responses_events(sink: &mut dyn EventSink, events: &[String]) -> Result<()> {
    emit_raw_responses_events(sink, &sequence_fixture::numbered(events.iter().cloned()))
}

// Sequence-negative tests deliberately bypass producer-side numbering.
pub(super) fn emit_raw_responses_events(sink: &mut dyn EventSink, events: &[String]) -> Result<()> {
    for event in events {
        if sink.on_event(event)? {
            break;
        }
    }
    Ok(())
}
