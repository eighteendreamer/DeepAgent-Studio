//! # deepagent-mcp
//!
//! Model Context Protocol support (开发计划.md Phase 12; modeled on Claude
//! Code's MCP integration).
//!
//! MCP lets the runtime integrate external services as tools. This crate
//! provides the full client side:
//! - [`config`] — the `.mcp.json` schema (stdio / SSE / HTTP / ws server types)
//!   with `${VAR}` environment-variable expansion.
//! - [`protocol`] — JSON-RPC 2.0 envelopes + the MCP method set
//!   (`initialize` / `tools/list` / `tools/call`).
//! - [`transport`] — the [`transport::McpTransport`] abstraction + a
//!   [`transport::MockTransport`] for offline tests.
//! - [`stdio`] — the [`stdio::StdioTransport`] that spawns a local server
//!   process and speaks newline-delimited JSON-RPC.
//! - [`http`] — the [`http::HttpTransport`] (behind the `http` feature) that
//!   speaks MCP's Streamable HTTP transport (JSON or SSE replies) to hosted
//!   `http`/`sse` servers, applying configured auth headers.
//! - [`client`] — the [`client::McpClient`] driving the JSON-RPC lifecycle.
//! - [`registry`] — the [`registry::McpRegistry`] that connects servers and
//!   exposes their tools under the `mcp__<server>__<tool>` namespace, routing
//!   invocations to the owning server.
//! - [`adapter`] — bridges MCP [`registry::RemoteTool`]s into the runtime's
//!   [`deepagent_tools::Tool`] system so they flow through the same capability
//!   registry, permission gating, and runtime loop as built-in tools.
//! - [`liveness`] — the [`liveness::LivenessProbe`] background pinger (MCP
//!   spec `ping` utility) that detects dead servers proactively and lets the
//!   self-healing [`reconnect::ReconnectingTransport`] recover them between
//!   tool calls.
//!
//! Transports are unified behind the [`transport::McpTransport`] trait: stdio
//! (local processes) and HTTP/SSE (hosted servers, `--features http`) are both
//! implemented; WebSocket slots in behind the same trait. A
//! [`transport::MockTransport`] enables full offline testing.



pub mod transports;
pub mod lifecycle;
pub mod adapters;
pub mod client;
pub mod config;

pub mod protocol;
pub mod sdk;


mod response_budget;



#[cfg(feature = "http")]
pub use transports::http;
pub use transports::stdio;
pub use transports::transport;
pub use lifecycle::connect;
pub use lifecycle::reconnect;
pub use lifecycle::liveness;
pub use adapters::adapter;
pub use adapters::adapter::{adapters_for, McpToolAdapter};
pub use adapters::registry;
pub use client::McpClient;
pub use config::{McpConfig, McpServerConfig, TransportType};
pub use connect::connect_transport;
pub use liveness::{
    LivenessConfig, LivenessProbe, DEFAULT_PING_FAILURE_LIMIT, DEFAULT_PING_INTERVAL,
    DEFAULT_PING_TIMEOUT,
};
pub use protocol::{McpToolDef, SseFrames, ToolCallResult, ToolsListResult};
pub use reconnect::{
    is_transport_closed_error, ConfigReconnectFactory, ReconnectFactory, ReconnectingTransport,
    DEFAULT_RECONNECT_BACKOFF,
};
pub use registry::{namespaced_name, split_namespaced, McpRegistry, RemoteTool};
pub use response_budget::{DEFAULT_MCP_RESPONSE_LIMIT_BYTES, MAX_MCP_RESPONSE_LIMIT_BYTES};
pub use stdio::StdioTransport;
pub use transport::{McpConnectionStatus, McpTransport, MockTransport};

#[cfg(feature = "http")]
pub use http::HttpTransport;
