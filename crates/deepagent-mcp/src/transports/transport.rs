//! MCP transports.
//!
//! A [`McpTransport`] sends a JSON-RPC request and returns the response. The
//! stdio transport spawns the server process and speaks newline-delimited
//! JSON-RPC over stdin/stdout (the standard MCP stdio framing). Network
//! transports (HTTP/SSE) use the official SDK behind the `http` feature;
//! the trait keeps client code transport-agnostic. A [`MockTransport`] enables offline
//! testing of the client + registry.

use std::collections::HashMap;
use std::sync::Mutex;

use async_trait::async_trait;

use deepagent_core::error::{CoreError, Result};
use deepagent_tools::ToolExecutionContext;

use crate::protocol::{JsonRpcRequest, JsonRpcResponse};

pub(crate) const MCP_CANCELLED_UNKNOWN_OUTCOME: &str =
    "MCP tool call cancelled; the remote outcome may be unknown";
pub(crate) const MCP_CANCELLED_BEFORE_DISPATCH: &str = "MCP tool call cancelled before dispatch";

/// Live connection identity state, shared by probes, invocations and discovery.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum McpConnectionStatus {
    Ready,
    Recovering,
    Unavailable {
        recovery_attempts: usize,
        reason: String,
    },
    Closed,
}

impl McpConnectionStatus {
    pub fn is_discoverable(&self) -> bool {
        matches!(self, Self::Ready | Self::Recovering)
    }
}

/// Sends JSON-RPC requests to an MCP server.
#[async_trait]
pub trait McpTransport: Send + Sync {
    /// SDK-backed connections own their complete handshake. Returning `None`
    /// selects the SDK handshake adapter for a custom request/response transport;
    /// it does not select a handwritten protocol implementation.
    async fn initialize_session(&self, _client_name: &str) -> Result<Option<serde_json::Value>> {
        Ok(None)
    }

    /// A bounded, coalescing invalidation signal, not a tool catalog or an RPC
    /// request. Static/request-only transports have no unsolicited feed.
    fn tool_list_changes(&self) -> Option<tokio::sync::watch::Receiver<u64>> {
        None
    }

    /// Opaque physical-connection generation. Paginated discovery must not
    /// publish a mixture of pages from different peers after recovery.
    fn connection_generation(&self) -> u64 {
        0
    }

    /// Simple transports have no recovery lifecycle; wrappers own that policy.
    fn connection_status(&self) -> McpConnectionStatus {
        McpConnectionStatus::Ready
    }

    /// Observed startup work, without inventing npm download percentages.
    fn startup_phase(&self) -> &'static str {
        "handshaking"
    }

    /// Park a lifecycle-managed local connection after repeated ping timeouts.
    /// Network and simple transports retain their existing recovery policy.
    async fn park_after_liveness_failure(&self, _reason: &str) {}

    /// Send `request` and await the correlated response.
    async fn send(&self, request: &JsonRpcRequest) -> Result<JsonRpcResponse>;

    /// Send a request with the current run's cancellation controls. Transports
    /// with native cancellation support should override this to cancel the
    /// request and notify the peer; the default still stops waiting locally.
    async fn send_with_context(
        &self,
        request: &JsonRpcRequest,
        context: ToolExecutionContext,
    ) -> Result<JsonRpcResponse> {
        if context.is_cancelled() {
            return Err(CoreError::other(MCP_CANCELLED_BEFORE_DISPATCH));
        }
        tokio::select! {
            biased;
            _ = context.cancelled() => Err(CoreError::other(MCP_CANCELLED_UNKNOWN_OUTCOME)),
            result = self.send(request) => result,
        }
    }

    /// Send a JSON-RPC notification. Notifications have no id and must not
    /// wait for a JSON-RPC response.
    async fn notify(&self, _method: &str, _params: Option<serde_json::Value>) -> Result<()> {
        Err(CoreError::other(
            "MCP transport does not support notifications",
        ))
    }

    /// Close the transport / terminate the server process.
    async fn close(&self) -> Result<()> {
        Ok(())
    }
}

/// A deterministic transport that replies to methods from a canned table.
/// Used for tests and offline development of the client/registry.
#[derive(Default)]
pub struct MockTransport {
    /// method name -> result JSON to return.
    results: HashMap<String, serde_json::Value>,
    /// Records of sent requests (for assertions).
    sent: Mutex<Vec<JsonRpcRequest>>,
    /// When set, every send AFTER the first `n` returns a connection error —
    /// simulates a server that dies mid-run (fault-injection matrix).
    fail_after: Option<(usize, String)>,
    notifications: Mutex<Vec<(String, Option<serde_json::Value>)>>,
}

impl MockTransport {
    /// New empty mock.
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a canned result for a method (builder).
    pub fn with_result(mut self, method: impl Into<String>, result: serde_json::Value) -> Self {
        self.results.insert(method.into(), result);
        self
    }

    /// Simulate a mid-run disconnect: the first `n` sends succeed normally,
    /// every later send fails with `message` (builder).
    pub fn with_failure_after(mut self, n: usize, message: impl Into<String>) -> Self {
        self.fail_after = Some((n, message.into()));
        self
    }

    /// The requests sent so far.
    pub fn sent_methods(&self) -> Vec<String> {
        self.sent
            .lock()
            .expect("mock poisoned")
            .iter()
            .map(|r| r.method.clone())
            .collect()
    }

    /// Notifications sent so far, including their optional parameters.
    pub fn notifications(&self) -> Vec<(String, Option<serde_json::Value>)> {
        self.notifications.lock().expect("mock poisoned").clone()
    }
}

#[async_trait]
impl McpTransport for MockTransport {
    async fn send(&self, request: &JsonRpcRequest) -> Result<JsonRpcResponse> {
        let sends_so_far = {
            let mut sent = self.sent.lock().expect("mock poisoned");
            sent.push(request.clone());
            sent.len()
        };
        if let Some((allowed, message)) = &self.fail_after {
            if sends_so_far > *allowed {
                return Err(CoreError::other(message.clone()));
            }
        }
        let result = self.results.get(&request.method).cloned();
        match result {
            Some(value) => Ok(JsonRpcResponse {
                jsonrpc: crate::protocol::JSONRPC_VERSION.to_string(),
                id: request.id,
                result: Some(value),
                error: None,
            }),
            None => Err(CoreError::other(format!(
                "mock has no result for method '{}'",
                request.method
            ))),
        }
    }

    async fn notify(&self, method: &str, params: Option<serde_json::Value>) -> Result<()> {
        self.notifications
            .lock()
            .expect("mock poisoned")
            .push((method.to_string(), params));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn mock_replies_to_known_method() {
        let t = MockTransport::new().with_result("ping", serde_json::json!({"ok": true}));
        let req = JsonRpcRequest::new(1, "ping", None);
        let res = t.send(&req).await.unwrap();
        assert_eq!(res.result.unwrap()["ok"], true);
        assert_eq!(t.sent_methods(), vec!["ping".to_string()]);
    }

    #[tokio::test]
    async fn mock_errors_on_unknown_method() {
        let t = MockTransport::new();
        let req = JsonRpcRequest::new(1, "unknown", None);
        assert!(t.send(&req).await.is_err());
    }
}
