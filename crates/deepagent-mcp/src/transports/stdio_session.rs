//! The compatibility API delegates lifecycle and response correlation to rmcp.
use super::*;
use rmcp::model::{
    ClientNotification, ClientRequest, CustomNotification, CustomRequest, ServerJsonRpcMessage,
};
use rmcp::service::{Peer, PeerRequestOptions, RoleClient, RunningService, ServiceError};

pub(super) struct Session {
    incoming: Option<tokio::sync::mpsc::Receiver<ServerJsonRpcMessage>>,
    service: Option<RunningService<RoleClient, Notifications>>,
    initialized: bool,
}

impl Session {
    pub fn new(incoming: tokio::sync::mpsc::Receiver<ServerJsonRpcMessage>) -> Self {
        Self {
            incoming: Some(incoming),
            service: None,
            initialized: false,
        }
    }
}

impl StdioTransport {
    fn handler(&self, client_name: &str) -> Notifications {
        Notifications::new(client_name, self.tool_changes.clone())
    }

    fn wire(&self, session: &mut Session) -> Result<crate::sdk::LegacyVersionGuard<WireTransport>> {
        let incoming = session
            .incoming
            .take()
            .ok_or_else(|| CoreError::other("MCP server closed the connection"))?;
        Ok(crate::sdk::LegacyVersionGuard::new(WireTransport {
            io: self.io.clone(),
            incoming,
        }))
    }

    async fn initialize_sdk(&self, client_name: &str) -> Result<serde_json::Value> {
        self.io.ledger.check_open()?;
        let mut session = self.session.lock().await;
        if !session.initialized {
            if session.service.is_some() {
                return Err(CoreError::invalid(
                    "cannot initialize after raw transport requests",
                ));
            }
            let wire = self.wire(&mut session)?;
            match rmcp::service::serve_client(self.handler(client_name), wire).await {
                Ok(service) => {
                    session.service = Some(service);
                    session.initialized = true;
                }
                Err(_) => {
                    drop(session);
                    if let Err(error @ CoreError::McpResponseTooLarge { .. }) =
                        self.io.ledger.check_open()
                    {
                        return Err(self.io.retire_response_limit(error).await);
                    }
                    // SDK error Debug may include an untrusted response body.
                    return Err(self
                        .io
                        .disconnect_error(
                            "MCP server closed the connection during SDK initialize",
                            None,
                        )
                        .await);
                }
            }
        }
        if let Some(cache) = self
            .io
            .npx_cache
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .as_mut()
        {
            cache.mark_ready()?;
        }
        self.io
            .ledger
            .initialize_result
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| CoreError::other("MCP SDK did not retain its initialize result"))
    }

    async fn peer(&self) -> Result<Peer<RoleClient>> {
        self.io.ledger.check_open()?;
        let mut session = self.session.lock().await;
        if session.service.is_none() {
            // Public raw transport callers can exercise IO without a handshake.
            // App/registry connections always use initialize_session first.
            let wire = self.wire(&mut session)?;
            session.service = Some(rmcp::service::serve_directly(
                self.handler("deepagent-raw-transport"),
                wire,
                None,
            ));
        }
        Ok(session.service.as_ref().unwrap().peer().clone())
    }

    async fn send_request(
        &self,
        request: &JsonRpcRequest,
        context: ToolExecutionContext,
    ) -> Result<JsonRpcResponse> {
        if context.is_cancelled() {
            return Err(CoreError::other(MCP_CANCELLED_BEFORE_DISPATCH));
        }
        if request.method == "initialize" {
            let name = request
                .params
                .as_ref()
                .and_then(|p| p["clientInfo"]["name"].as_str())
                .unwrap_or("deepagent-studio");
            return Ok(JsonRpcResponse {
                jsonrpc: crate::protocol::JSONRPC_VERSION.into(),
                id: request.id,
                result: Some(self.initialize_sdk(name).await?),
                error: None,
            });
        }
        let permit = self
            .io
            .ledger
            .permits
            .clone()
            .try_acquire_owned()
            .map_err(|_| CoreError::invalid("MCP pending request limit exceeded"))?;
        let control = Arc::new(CallControl::new(context));
        let peer = self.peer().await?;
        let mut sdk_request = CustomRequest::new(request.method.clone(), request.params.clone());
        sdk_request.extensions.insert(control.clone());
        let handle = peer
            .send_cancellable_request(
                ClientRequest::CustomRequest(sdk_request),
                PeerRequestOptions::default(),
            )
            .await
            .map_err(|_| CoreError::other("MCP server closed the connection"))?;
        let mut lease = CallLease::new(handle, control.clone(), self.io.ledger.clone(), permit);
        let result = tokio::select! {
            biased;
            _ = control.cancelled() => {
                let reason = lease.cancel().await;
                return Err(CoreError::other(reason));
            }
            result = &mut lease.handle.as_mut().unwrap().rx => result,
        };
        // A peer may reply before Tokio's Windows pipe flush completes. Keep
        // the exact writer alive until its frame settles, as with the old IO
        // boundary; receiving a reply must not leave a partially owned write.
        let settle = async {
            loop {
                let notified = control.settled.notified();
                tokio::pin!(notified);
                notified.as_mut().enable();
                if control.phase.load(Ordering::Acquire) == FLUSHED
                    || self.io.ledger.check_open().is_err()
                {
                    break;
                }
                notified.await;
            }
        };
        tokio::select! {
            biased;
            _ = control.cancelled() => {
                let reason = lease.cancel().await;
                return Err(CoreError::other(reason));
            }
            _ = settle => {},
        }
        lease.complete();
        match result.unwrap_or(Err(ServiceError::TransportClosed)) {
            Ok(result) => crate::sdk::project_response(request.id, Ok(result)),
            Err(ServiceError::McpError(error)) => {
                crate::sdk::project_response(request.id, Err(error))
            }
            Err(_) => match self.io.ledger.check_open() {
                Err(error @ CoreError::McpResponseTooLarge { .. }) => {
                    Err(self.io.retire_response_limit(error).await)
                }
                other => {
                    let reason = other
                        .err()
                        .map(|e| e.to_string())
                        .unwrap_or_else(|| "MCP server closed the connection".into());
                    Err(self.io.disconnect_error(&reason, Some(&control)).await)
                }
            },
        }
    }
}

impl Drop for StdioTransport {
    fn drop(&mut self) {
        self.io.terminate();
    }
}

#[async_trait]
impl McpTransport for StdioTransport {
    fn startup_phase(&self) -> &'static str {
        if self.io.ledger.initialize_result.lock().unwrap().is_some() || !self.io.installing {
            "handshaking"
        } else {
            "installing"
        }
    }

    fn connection_status(&self) -> crate::McpConnectionStatus {
        if self.io.ledger.finished.is_cancelled() {
            crate::McpConnectionStatus::Closed
        } else {
            crate::McpConnectionStatus::Ready
        }
    }
    async fn initialize_session(&self, name: &str) -> Result<Option<serde_json::Value>> {
        self.initialize_sdk(name).await.map(Some)
    }
    fn tool_list_changes(&self) -> Option<tokio::sync::watch::Receiver<u64>> {
        Some(self.tool_changes.subscribe())
    }
    async fn send(&self, request: &JsonRpcRequest) -> Result<JsonRpcResponse> {
        self.send_request(request, ToolExecutionContext::default())
            .await
    }
    async fn send_with_context(
        &self,
        request: &JsonRpcRequest,
        context: ToolExecutionContext,
    ) -> Result<JsonRpcResponse> {
        self.send_request(request, context).await
    }
    async fn notify(&self, method: &str, params: Option<serde_json::Value>) -> Result<()> {
        self.io.ledger.check_open()?;
        if method == "notifications/initialized" && self.session.lock().await.initialized {
            return Ok(());
        }
        self.peer()
            .await?
            .send_notification(ClientNotification::CustomNotification(
                CustomNotification::new(method, params),
            ))
            .await
            .map_err(|_| CoreError::other("MCP server closed the connection"))
    }
    async fn close(&self) -> Result<()> {
        self.io.close().await?;
        let mut session = self.session.lock().await;
        if let Some(mut service) = session.service.take() {
            service
                .close()
                .await
                .map_err(|_| CoreError::other("MCP SDK cleanup task failed"))?;
        }
        Ok(())
    }
}
