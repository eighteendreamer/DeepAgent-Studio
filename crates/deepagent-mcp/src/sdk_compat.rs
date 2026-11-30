//! SDK handshake adapter for the existing custom McpTransport API.
use super::*;
use rmcp::model::{ClientJsonRpcMessage, ServerJsonRpcMessage};
use std::sync::{Arc, Mutex};

struct Handshake {
    transport: Arc<dyn crate::McpTransport>,
    outgoing: tokio::sync::mpsc::Sender<ServerJsonRpcMessage>,
    incoming: tokio::sync::mpsc::Receiver<ServerJsonRpcMessage>,
    raw: Arc<Mutex<Option<Value>>>,
    failure: Arc<Mutex<Option<CoreError>>>,
}
impl Transport<RoleClient> for Handshake {
    type Error = CoreError;
    fn send(
        &mut self,
        message: TxJsonRpcMessage<RoleClient>,
    ) -> impl Future<Output = Result<()>> + Send + 'static {
        let transport = self.transport.clone();
        let outgoing = self.outgoing.clone();
        let raw = self.raw.clone();
        let failure = self.failure.clone();
        async move {
            let result = async {
                match message {
                    ClientJsonRpcMessage::Request(request) => {
                        let request = serde_json::from_value::<crate::protocol::JsonRpcRequest>(
                            serde_json::to_value(request)?,
                        )?;
                        let response = transport.send(&request).await?;
                        let id =
                            rmcp::model::RequestId::Number(i64::try_from(response.id).map_err(
                                |_| CoreError::invalid("invalid MCP initialize response id"),
                            )?);
                        let message = if let Some(error) = response.error {
                            ServerJsonRpcMessage::error(
                                serde_json::from_value(serde_json::to_value(error)?)?,
                                Some(id),
                            )
                        } else {
                            let value = response.result.ok_or_else(|| {
                                CoreError::invalid("MCP initialize response has no result")
                            })?;
                            *raw.lock().unwrap() = Some(value.clone());
                            ServerJsonRpcMessage::response(server_result(value, true), id)
                        };
                        outgoing.send(message).await.map_err(|_| {
                            CoreError::other("MCP initialize adapter closed the connection")
                        })?;
                    }
                    ClientJsonRpcMessage::Notification(notification) => {
                        let notification =
                            serde_json::from_value::<crate::protocol::JsonRpcNotification>(
                                serde_json::to_value(notification)?,
                            )?;
                        transport
                            .notify(&notification.method, notification.params)
                            .await?;
                    }
                    _ => {
                        return Err(CoreError::invalid(
                            "unsupported MCP initialize adapter message",
                        ))
                    }
                }
                Ok(())
            }
            .await;
            result.map_err(|error| {
                *failure.lock().unwrap() = Some(error);
                CoreError::other("MCP initialize adapter failed; response body omitted")
            })
        }
    }
    async fn receive(&mut self) -> Option<RxJsonRpcMessage<RoleClient>> {
        self.incoming.recv().await
    }
    // The compatibility service owns only this handshake, not host IO.
    async fn close(&mut self) -> Result<()> {
        Ok(())
    }
}

/// Custom request/response transports retain their public trait contract, but
/// their initialization is now sequenced and validated by the same SDK.
pub(crate) async fn initialize_compat(
    transport: std::sync::Arc<dyn crate::McpTransport>,
    name: &str,
) -> Result<Value> {
    let (outgoing, incoming) = tokio::sync::mpsc::channel(1);
    let raw = Arc::new(Mutex::new(None));
    let failure = Arc::new(Mutex::new(None));
    let changes = tokio::sync::watch::channel(0).0;
    let handler = ClientNotifications::new(name, changes);
    let wire = LegacyVersionGuard::new(Handshake {
        transport,
        outgoing,
        incoming,
        raw: raw.clone(),
        failure: failure.clone(),
    });
    let mut service = rmcp::service::serve_client(handler, wire)
        .await
        .map_err(|_| {
            failure.lock().unwrap().take().unwrap_or_else(|| {
                CoreError::invalid("MCP initialize rejected by SDK; response body omitted")
            })
        })?;
    service
        .close()
        .await
        .map_err(|_| CoreError::other("MCP initialize adapter cleanup failed"))?;
    let raw = raw.lock().unwrap().take();
    raw.ok_or_else(|| CoreError::invalid("MCP initialize adapter has no result"))
}
