//! Compile the production cost module as an independent contract target, as
//! recording_service_contract does for recording. This exercises the same
//! source and private transaction boundary without unrelated unit-test modules.
#[path = "../src/cost_service.rs"]
mod cost_service;
