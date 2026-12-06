//! # deepagent-models
//!
//! Configured protocol adapters preserve the existing history, usage, observation and
//! cancellation contracts. Responses constructs SDK requests and consumes SDK-decoded
//! events; the SDK owns its HTTP/SSE path. Chat and Messages retain their legacy codec
//! until their separately tested P3/P4 migrations. Mock Responses use SDK HTTP fixtures.

#[cfg(test)]
#[path = "../tests/support/metadata.rs"]
mod metadata_fixture;

#[cfg(test)]
extern crate self as deepagent_models;

#[cfg(test)]
#[path = "../tests/support/sequence.rs"]
pub mod test_sequence;

#[cfg(test)]
#[path = "../tests/support/sse_protocol_fixture.rs"]
pub(crate) mod test_wire;

#[cfg(test)]
#[path = "../tests/support/sdk_capture.rs"]
pub(crate) mod test_sdk;

pub mod balance;
pub mod capability;
pub mod chat;
pub mod chat_completions;
pub mod client;
pub mod discovery;
pub mod failure;
pub mod file_references;
pub mod image_input;
pub mod messages;
mod protocol;
mod provider_error;
pub mod responses;
pub mod sampling;
pub mod sse;
pub mod stream;
pub mod thinking;
pub mod tokenizer;
mod tool_choice;
pub mod transport;
pub mod usage;

pub mod sdk;

#[cfg(feature = "http")]
pub mod reqwest_transport;

pub use balance::{
    fetch_balance, fetch_balance_by_kind, BalanceAmount, BalanceInfo, BalanceKind, BalanceResponse,
    BalanceSnapshot, BALANCE_PATH,
};
pub use capability::{CapabilitySource, ModelCapability, ModelCapabilityResolver};
pub use chat::{
    FinishReason, FunctionSchema, ReasoningEffort, Response, ResponseRequest, ThinkingToggle,
    ToolSchema, Usage,
};
pub use chat_completions::{ChatCompletionAccumulator, ChatCompletionRequest};
pub use client::{ModelClient, ModelConfig, ProviderToolSchemas, ResponseDefaults, WireMode};
pub use discovery::{ModelDiscovery, ModelInfo, DEEPSEEK_BASE_URL};
pub use failure::{classify_model_error, ModelFailureKind};
pub use responses::{
    messages_from_response_items, response_items_from_legacy_messages,
    response_items_from_messages, response_items_from_messages_with_native_calls,
    ResponseInputItem, ResponseItem, ResponseOutputItem,
};
pub use sampling::{resolve_responses_sampling, EffectiveSamplingConfig, SamplingReason};
pub use stream::{DeltaObserver, ModelStreamEvent, NoopObserver, ResponseAccumulator};
pub use tool_choice::validate_responses_tool_choice;
pub use transport::{
    FileUploadRequest, HttpTransport, MockTransport, TransportAuth, TransportRequest, UploadedFile,
};

#[cfg(feature = "http")]
pub use reqwest_transport::ReqwestTransport;
pub use transport::TransportTimeouts;
