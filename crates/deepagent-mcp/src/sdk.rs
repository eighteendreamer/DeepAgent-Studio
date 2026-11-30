//! Host admission around the official SDK. The SDK owns handshake sequencing
//! and correlation; the host limits which protocol eras this integration uses.

use std::future::Future;

use rmcp::model::{ClientJsonRpcMessage, ClientRequest, ProtocolVersion, RequestId, ServerResult};
use rmcp::service::{RoleClient, RxJsonRpcMessage, TxJsonRpcMessage};
use rmcp::transport::Transport;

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
    ) -> impl Future<Output = Result<(), Self::Error>> + Send + 'static {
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

    async fn close(&mut self) -> Result<(), Self::Error> {
        self.inner.close().await
    }
}
