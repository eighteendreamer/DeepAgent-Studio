//! Bounded accounting target: reuse the existing real-chat regression modules
//! without compiling every unrelated kernel scenario into one test executable.
#[path = "../../deepagent-models/tests/support/metadata.rs"]
mod metadata_fixture;
#[path = "support/model_registry.rs"]
mod registry_fixture;
#[path = "support/responses_events.rs"]
mod responses_events;
#[path = "../../deepagent-models/tests/support/sdk_capture.rs"]
mod sdk_fixture;
#[path = "../../deepagent-models/tests/support/sequence.rs"]
pub mod sequence_fixture;
#[path = "support/usd_pricing.rs"]
mod usd_pricing_fixture;
use responses_events::{
    answer_with_usage, emit_responses_events, request_contains_user_input, response_function_call,
    response_text,
};

use async_trait::async_trait;
use deepagent_app_core::{ChatService, CostService, MemorySecretStore, SettingsService};
use deepagent_core::error::{CoreError, Result};
use deepagent_models::transport::{EventSink, HttpTransport, MockTransport, TransportRequest};
use deepagent_persistence::Database;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

#[path = "kernel_v2_e2e/budget_lifecycle.rs"]
mod budget_lifecycle;
#[path = "kernel_v2_e2e/completion_check_usage.rs"]
mod completion_check_usage;
#[path = "kernel_v2_e2e/cost_calendar.rs"]
mod cost_calendar;
#[path = "kernel_v2_e2e/failed_response_usage.rs"]
mod failed_response_usage;
#[path = "kernel_v2_e2e/fallback_cost.rs"]
mod fallback_cost;
#[path = "kernel_v2_e2e/hook_usage.rs"]
mod hook_usage;
#[path = "kernel_v2_e2e/inflight_budget.rs"]
mod inflight_budget;
#[path = "kernel_v2_e2e/pricing_activation.rs"]
mod pricing_activation;
#[path = "kernel_v2_e2e/responses_fixture.rs"]
mod responses_fixture;
#[path = "kernel_v2_e2e/session_title_usage.rs"]
mod session_title_usage;
#[path = "kernel_v2_e2e/usage_contract.rs"]
mod usage_contract;
