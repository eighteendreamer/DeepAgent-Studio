//! Bounded native IO supplied to rmcp. No response waiter or request-id allocator.
use super::*;
use rmcp::model::{
    ClientConfig, ClientJsonRpcMessage, ClientNotification, ClientRequest, CustomResult,
    GetExtensions, InitializeResult, RequestId, ServerJsonRpcMessage, ServerResult,
};
use rmcp::service::{NotificationContext, RoleClient, RxJsonRpcMessage, TxJsonRpcMessage};
use rmcp::transport::Transport;
use std::future::Future;

pub(super) struct Notifications {
    pub config: ClientConfig,
    pub changes: tokio::sync::watch::Sender<u64>,
}

impl rmcp::ClientHandler for Notifications {
    fn get_info(&self) -> ClientConfig {
        self.config.clone()
    }

    async fn on_tool_list_changed(&self, _: NotificationContext<RoleClient>) {
        self.changes
            .send_modify(|revision| *revision = revision.wrapping_add(1));
    }
}

pub(super) struct WireTransport {
    pub io: Arc<StdioIo>,
    pub incoming: tokio::sync::mpsc::Receiver<ServerJsonRpcMessage>,
}

impl Transport<RoleClient> for WireTransport {
    type Error = CoreError;

    fn send(
        &mut self,
        message: TxJsonRpcMessage<RoleClient>,
    ) -> impl Future<Output = Result<()>> + Send + 'static {
        let io = self.io.clone();
        let control = match &message {
            ClientJsonRpcMessage::Request(request) => {
                if matches!(request.request, ClientRequest::InitializeRequest(_)) {
                    *io.ledger.initialize_id.lock().unwrap() = Some(request.id.clone());
                }
                let control = request
                    .request
                    .extensions()
                    .get::<Arc<CallControl>>()
                    .cloned();
                if let Some(control) = &control {
                    let mut pending = io.ledger.pending.lock().unwrap();
                    if !control.is_cancelled() {
                        pending.insert(request.id.clone(), control.clone());
                    }
                }
                control
            }
            _ => None,
        };
        let cancellation = match &message {
            ClientJsonRpcMessage::Notification(notification) => match &notification.notification {
                ClientNotification::CancelledNotification(cancelled) => Some(
                    cancelled
                        .extensions
                        .get::<Arc<CallControl>>()
                        .is_some_and(|control| control.phase.load(Ordering::Acquire) == FLUSHED),
                ),
                _ => None,
            },
            _ => None,
        };
        async move {
            // rmcp must remove its waiter, but an unissued or partial frame must
            // never generate a cancellation for an action the peer did not see.
            if cancellation == Some(false) {
                return Ok(());
            }
            let write = io.write_message(&message, control.as_deref());
            if cancellation.is_some() {
                tokio::time::timeout(CANCELLATION_CLEANUP_TIMEOUT, write)
                    .await
                    .map_err(|_| {
                        CoreError::other("MCP cancellation notification write timed out")
                    })??;
            } else {
                write.await?;
            }
            Ok(())
        }
    }

    async fn receive(&mut self) -> Option<RxJsonRpcMessage<RoleClient>> {
        if let Ok(message) = self.incoming.try_recv() {
            return Some(message);
        }
        tokio::select! {
            biased;
            message = self.incoming.recv() => message,
            _ = self.io.ledger.finished.cancelled() => self.incoming.try_recv().ok(),
        }
    }

    async fn close(&mut self) -> Result<()> {
        // EOF ends SDK protocol work, not the host's process ownership. A root
        // may exit while its descendants still belong to borrowed snapshots.
        self.io.ledger.finish("MCP server closed the connection");
        self.io.reader_task.abort();
        Ok(())
    }
}

pub(super) async fn read_messages(
    stdout: ChildStdout,
    ledger: Arc<CallLedger>,
    limit: usize,
    outgoing: tokio::sync::mpsc::Sender<ServerJsonRpcMessage>,
) {
    let mut reader = BufReader::new(stdout);
    loop {
        let mut line = Vec::new();
        let read = async {
            loop {
                let available = reader.fill_buf().await.map_err(|error| {
                    CoreError::other(format!("read from MCP server failed: {error}"))
                })?;
                if available.is_empty() {
                    return Ok(!line.is_empty());
                }
                let end = available.iter().position(|byte| *byte == b'\n');
                let count = end.map_or(available.len(), |end| end + 1);
                crate::response_budget::append(&mut line, &available[..count], limit)?;
                reader.consume(count);
                if end.is_some() {
                    return Ok(true);
                }
            }
        }
        .await;
        match read {
            Ok(false) => {
                ledger.finish("MCP server closed the connection");
                return;
            }
            Err(CoreError::McpResponseTooLarge {
                limit_bytes,
                observed_bytes,
            }) => {
                ledger.finish_with_failure(DispatchFailure::ResponseTooLarge {
                    limit_bytes,
                    observed_bytes,
                });
                return;
            }
            Err(error) => {
                ledger.finish(&error.to_string());
                return;
            }
            Ok(true) => {}
        }
        // This lossless compatibility DTO also rejects duplicate envelope keys.
        // Operational results use the SDK extension seam so private metadata and
        // future content fields reach the existing host projection unchanged.
        if let Ok(response) = serde_json::from_slice::<JsonRpcResponse>(&line) {
            let Ok(id) = i64::try_from(response.id).map(RequestId::Number) else {
                continue;
            };
            let initialization = {
                let mut initialize_id = ledger.initialize_id.lock().unwrap();
                if initialize_id.as_ref() == Some(&id) {
                    initialize_id.take();
                    true
                } else {
                    false
                }
            };
            if !initialization && !ledger.pending.lock().unwrap().contains_key(&id) {
                continue; // Never buffer uncorrelated or abandoned response bodies.
            }
            let message = if let Some(error) = response.error {
                let Ok(error) = serde_json::from_value(serde_json::to_value(error).unwrap()) else {
                    continue;
                };
                ServerJsonRpcMessage::error(error, Some(id))
            } else if let Some(result) = response.result {
                let sdk_result = if initialization {
                    *ledger.initialize_result.lock().unwrap() = Some(result.clone());
                    match serde_json::from_value::<InitializeResult>(result.clone()) {
                        Ok(result) => ServerResult::InitializeResult(result),
                        Err(_) => ServerResult::CustomResult(CustomResult(result)),
                    }
                } else {
                    ServerResult::CustomResult(CustomResult(result))
                };
                ServerJsonRpcMessage::response(sdk_result, id)
            } else {
                continue;
            };
            if outgoing.send(message).await.is_err() {
                return;
            }
            continue;
        }
        let Ok(notification) = serde_json::from_slice::<JsonRpcNotification>(&line) else {
            continue;
        };
        let Ok(raw) = serde_json::from_slice::<serde_json::Value>(&line) else {
            continue;
        };
        if raw.get("id").is_some()
            || notification.jsonrpc != crate::protocol::JSONRPC_VERSION
            || raw.get("result").is_some()
            || raw.get("error").is_some()
            || !raw.get("params").is_none_or(serde_json::Value::is_object)
        {
            continue;
        }
        if let Ok(notification) = serde_json::from_value(raw) {
            if outgoing.send(notification).await.is_err() {
                return;
            }
        }
    }
}
