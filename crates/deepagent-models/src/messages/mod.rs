//! Anthropic Messages projection behind the existing model/transport boundary.
//!
//! SDK types define the wire schema. Host-owned streaming state and usage
//! conversion retain the neutral result and physical-call accounting contracts.

mod request;
mod stream;
mod usage;

pub(crate) use request::{project_request_with_auto, project_tools};
pub use stream::MessagesAccumulator;

impl crate::ModelClient {
    pub(crate) fn messages_cacheable_system_prefix(
        &self,
        request: &crate::ResponseRequest,
    ) -> Option<usize> {
        let instructions = request.instructions.as_deref().filter(|_| {
            self.config().wire_mode == crate::WireMode::Messages
                && self.capability(&request.model).messages_cache_system
        })?;
        let end = instructions
            .find(deepagent_core::runtime_snapshot::DYNAMIC_INSTRUCTIONS_BOUNDARY)
            .unwrap_or(instructions.len());
        (!instructions[..end].trim().is_empty()).then_some(end)
    }
}

/// Messages API roots may include a provider prefix and an explicit `/v1`.
/// The user configures the root; inference and discovery append resources.
pub(crate) fn api_root(base_url: &str) -> String {
    let base = base_url.trim_end_matches('/');
    if base.ends_with("/v1") {
        base.to_owned()
    } else {
        format!("{base}/v1")
    }
}
