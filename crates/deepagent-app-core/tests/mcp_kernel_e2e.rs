//! MCP cross-layer regressions have their own binary so focused verification
//! does not compile every unrelated kernel integration test. Existing modules
//! retain their assertions and each test is registered in only one binary.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use deepagent_app_core::{ChatService, MemorySecretStore, PermissionPreset, SettingsService};
use deepagent_core::error::{CoreError, Result};
use deepagent_models::transport::{EventSink, HttpTransport, MockTransport, TransportRequest};
use deepagent_persistence::Database;

#[path = "support/model_registry.rs"]
mod registry_fixture;
#[path = "support/canonical_schema_hash.rs"]
mod schema_hash_fixture;
use schema_hash_fixture::canonical_schema_hash;
#[path = "../../deepagent-models/tests/support/sdk_capture.rs"]
mod sdk_fixture;
#[path = "../../deepagent-models/tests/support/sequence.rs"]
pub mod sequence_fixture;

// This shared fixture module also serves non-MCP kernel tests.
#[allow(dead_code)]
#[path = "support/responses_samples.rs"]
mod responses_events;
use responses_events::{response_function_call, response_text};

#[path = "kernel_v2_e2e/responses_fixture.rs"]
mod responses_fixture;

#[path = "kernel_v2_e2e/mcp_cancellation.rs"]
mod mcp_cancellation;
#[path = "kernel_v2_e2e/mcp_catalog_change.rs"]
mod mcp_catalog_change;
#[path = "kernel_v2_e2e/mcp_discovery_restore.rs"]
mod mcp_discovery_restore;
#[path = "kernel_v2_e2e/mcp_hook_cancellation.rs"]
mod mcp_hook_cancellation;
#[path = "kernel_v2_e2e/mcp_hook_decision_size.rs"]
mod mcp_hook_decision_size;
#[path = "kernel_v2_e2e/mcp_image_output.rs"]
mod mcp_image_output;
#[path = "kernel_v2_e2e/mcp_initialize_contract.rs"]
mod mcp_initialize_contract;
#[path = "kernel_v2_e2e/mcp_tool_names.rs"]
mod mcp_tool_names;
#[path = "kernel_v2_e2e/mcp_unknown_outcome.rs"]
mod mcp_unknown_outcome;
