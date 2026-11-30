//! Host admission around the official SDK. The SDK owns handshake sequencing
//! and correlation; the host limits which protocol eras this integration uses.

use std::future::Future;

use deepagent_core::{CoreError, Result};
use rmcp::model::{ClientJsonRpcMessage, ClientRequest, ProtocolVersion, RequestId, ServerResult};
use rmcp::service::{RoleClient, RxJsonRpcMessage, TxJsonRpcMessage};
use rmcp::transport::Transport;
use serde_json::Value;

/// One notification/configuration boundary for both SDK-backed transports.
pub(crate) struct ClientNotifications {
    config: rmcp::model::ClientConfig,
    changes: tokio::sync::watch::Sender<u64>,
}
impl ClientNotifications {
    pub(crate) fn new(name: &str, changes: tokio::sync::watch::Sender<u64>) -> Self {
        Self {
            config: rmcp::model::ClientConfig::new(
                Default::default(),
                rmcp::model::Implementation::new(name, env!("CARGO_PKG_VERSION")),
            )
            .with_protocol_version(ProtocolVersion::LATEST_WITH_INITIALIZE),
            changes,
        }
    }
}

/// Typed initialization, lossless operational results: one SDK result seam.
pub(crate) fn server_result(raw: Value, initialize: bool) -> ServerResult {
    if initialize {
        serde_json::from_value::<rmcp::model::InitializeResult>(raw.clone())
            .map(ServerResult::InitializeResult)
            .unwrap_or_else(|_| ServerResult::CustomResult(rmcp::model::CustomResult(raw)))
    } else {
        ServerResult::CustomResult(rmcp::model::CustomResult(raw))
    }
}

/// Preserve the existing tool API's local id and JSON-RPC error envelope.
pub(crate) fn project_response(
    id: u64,
    result: std::result::Result<ServerResult, rmcp::model::ErrorData>,
) -> Result<crate::protocol::JsonRpcResponse> {
    let (result, error) = match result {
        Ok(result) => (Some(serde_json::to_value(result)?), None),
        Err(error) => (
            None,
            Some(serde_json::from_value(serde_json::to_value(error)?)?),
        ),
    };
    Ok(crate::protocol::JsonRpcResponse {
        jsonrpc: crate::protocol::JSONRPC_VERSION.into(),
        id,
        result,
        error,
    })
}

#[path = "sdk_compat.rs"]
mod compat;
pub(crate) use compat::initialize_compat;

impl rmcp::ClientHandler for ClientNotifications {
    fn get_info(&self) -> rmcp::model::ClientConfig {
        self.config.clone()
    }

    async fn on_tool_list_changed(&self, _: rmcp::service::NotificationContext<RoleClient>) {
        self.changes
            .send_modify(|revision| *revision = revision.wrapping_add(1));
    }
}

/// Admit only SDK-known legacy versions before the SDK emits `initialized`.
/// Modern discovery must be enabled deliberately in a later integration step.
/// rmcp 3.12's legacy startup accepts a server-selected unknown version, so
/// relying on startup success alone would widen this host's admission policy.
pub struct LegacyVersionGuard<T> {
    inner: T,
    initialize_id: Option<RequestId>,
}

impl<T> LegacyVersionGuard<T> {
    pub fn new(inner: T) -> Self {
        Self {
            inner,
            initialize_id: None,
        }
    }
}

impl<T: Transport<RoleClient>> Transport<RoleClient> for LegacyVersionGuard<T> {
    type Error = T::Error;

    fn send(
        &mut self,
        message: TxJsonRpcMessage<RoleClient>,
    ) -> impl Future<Output = std::result::Result<(), Self::Error>> + Send + 'static {
        if let ClientJsonRpcMessage::Request(request) = &message {
            if matches!(request.request, ClientRequest::InitializeRequest(_)) {
                self.initialize_id = Some(request.id.clone());
            }
        }
        self.inner.send(message)
    }

    async fn receive(&mut self) -> Option<RxJsonRpcMessage<RoleClient>> {
        let message = self.inner.receive().await?;
        if let rmcp::model::ServerJsonRpcMessage::Response(response) = &message {
            if self.initialize_id.as_ref() == Some(&response.id) {
                if let ServerResult::InitializeResult(result) = &response.result {
                    let version = &result.protocol_version;
                    if !ProtocolVersion::KNOWN_VERSIONS.contains(version)
                        || !version.has_initialize()
                    {
                        if self.inner.close().await.is_err() {
                            tracing::warn!("SDK transport cleanup failed after protocol refusal");
                        }
                        return None;
                    }
                }
            }
        }
        Some(message)
    }

    async fn close(&mut self) -> std::result::Result<(), Self::Error> {
        self.inner.close().await
    }
}
