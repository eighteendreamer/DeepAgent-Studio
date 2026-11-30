//! Official SDK Streamable HTTP, with host-owned budgets and lossless results.
use crate::{
    config::McpServerConfig,
    protocol::{JsonRpcRequest, JsonRpcResponse},
    sdk::{ClientNotifications, LegacyVersionGuard},
    transports::transport::{
        McpTransport, MCP_CANCELLED_BEFORE_DISPATCH, MCP_CANCELLED_UNKNOWN_OUTCOME,
    },
};
use async_trait::async_trait;
use deepagent_core::{CoreError, Result};
use deepagent_tools::ToolExecutionContext;
use rmcp::{
    model::{
        ClientConfig, ClientNotification, ClientRequest, CustomNotification, CustomRequest,
        Implementation, ProtocolVersion,
    },
    service::{Peer, PeerRequestOptions, RoleClient, RunningService, ServiceError},
    transport::{
        streamable_http_client::{
            StreamableHttpClientTransport, StreamableHttpClientTransportConfig,
        },
        Transport,
    },
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex as StdMutex},
    time::Duration,
};
use tokio::sync::Mutex;
#[path = "http_backend.rs"]
mod backend;
#[path = "http_state.rs"]
mod state;
use backend::BoundedClient;
use state::{Evidence, HttpLease, HttpState, HttpWire, NoRetry};
// Caller cancellation returns immediately; cleanup gets enough time for a
// localhost IPv6/IPv4 connection fallback while remaining bounded.
const CLEANUP_TIMEOUT: Duration = Duration::from_secs(1);

/// Both existing `http` and `sse` settings select SDK Streamable HTTP.
pub struct HttpTransport {
    backend: BoundedClient,
    config: StreamableHttpClientTransportConfig,
    state: Arc<HttpState>,
    session: Mutex<Session>,
    changes: tokio::sync::watch::Sender<u64>,
}
#[derive(Default)]
struct Session {
    service: Option<RunningService<RoleClient, ClientNotifications>>,
    initialized: bool,
}
impl HttpTransport {
    pub fn connect(config: &McpServerConfig) -> Result<Self> {
        config.validate()?;
        Self::build(
            config
                .url
                .as_deref()
                .ok_or_else(|| CoreError::invalid("network MCP transport requires 'url'"))?,
            config.headers.iter().map(|(k, v)| (k.clone(), v.clone())),
            config.response_limit()?,
        )
    }
    pub fn with_url(url: impl Into<String>, headers: Vec<(String, String)>) -> Result<Self> {
        Self::build(
            &url.into(),
            headers,
            crate::DEFAULT_MCP_RESPONSE_LIMIT_BYTES,
        )
    }
    fn build(
        url: &str,
        headers: impl IntoIterator<Item = (String, String)>,
        limit: usize,
    ) -> Result<Self> {
        let mut custom = HashMap::new();
        for (key, value) in headers {
            let name = reqwest::header::HeaderName::from_bytes(key.as_bytes())
                .map_err(|_| CoreError::invalid("invalid MCP HTTP header name"))?;
            let mut value = reqwest::header::HeaderValue::from_str(&value)
                .map_err(|_| CoreError::invalid("invalid MCP HTTP header value"))?;
            value.set_sensitive(true);
            custom.insert(name, value);
        }
        let mut config = StreamableHttpClientTransportConfig::with_uri(url);
        config.custom_headers = custom;
        config.allow_stateless = true;
        config.reinit_on_expired_session = false;
        config.retry_config = Arc::new(NoRetry);
        config.control_request_timeout = CLEANUP_TIMEOUT;
        config.max_sse_event_size = limit;
        config.max_json_response_size = limit;
        config.max_error_response_size = limit;
        let state = Arc::new(HttpState::default());
        let backend = BoundedClient::new(state.clone(), limit)?;
        let (changes, _) = tokio::sync::watch::channel(0);
        Ok(Self {
            backend,
            config,
            state,
            session: Mutex::new(Session::default()),
            changes,
        })
    }
    fn handler(&self, name: &str) -> ClientNotifications {
        ClientNotifications {
            config: ClientConfig::new(
                Default::default(),
                Implementation::new(name, env!("CARGO_PKG_VERSION")),
            )
            .with_protocol_version(ProtocolVersion::LATEST_WITH_INITIALIZE),
            changes: self.changes.clone(),
        }
    }
    fn wire(&self) -> LegacyVersionGuard<HttpWire> {
        let lifetime = self.state.closed.child_token();
        LegacyVersionGuard::new(HttpWire {
            inner: Some(StreamableHttpClientTransport::with_client(
                self.backend.with_lifetime(lifetime.clone()),
                self.config.clone(),
            )),
            state: self.state.clone(),
            first: true,
            ready: false,
            lifetime: Some(lifetime.drop_guard()),
        })
    }
    async fn initialize(&self, name: &str) -> Result<serde_json::Value> {
        self.state.check_open()?;
        let mut session = self.session.lock().await;
        if !session.initialized {
            if session.service.is_some() {
                return Err(CoreError::invalid(
                    "cannot initialize after raw transport requests",
                ));
            }
            let service = rmcp::service::serve_client(self.handler(name), self.wire())
                .await
                .map_err(|_| {
                    self.state
                        .initialization
                        .error_or("MCP HTTP connection lost during SDK initialize")
                })?;
            session.service = Some(service);
            session.initialized = true;
        }
        self.state
            .initialization
            .raw
            .lock()
            .unwrap()
            .clone()
            .ok_or_else(|| CoreError::other("MCP SDK did not retain its initialize result"))
    }
    async fn peer(&self) -> Result<Peer<RoleClient>> {
        self.state.check_open()?;
        let mut session = self.session.lock().await;
        // Raw IO callers still use the SDK. A failed bootstrap may be replaced
        // for their next independent call; the failed call is never replayed.
        if !session.initialized
            && (self
                .state
                .bootstrap_failed
                .swap(false, std::sync::atomic::Ordering::AcqRel)
                || session.service.as_ref().is_some_and(|s| s.is_closed()))
        {
            session.service.take();
        }
        if session.service.is_none() {
            session.service = Some(rmcp::service::serve_directly(
                self.handler("deepagent-raw-transport"),
                self.wire(),
                None,
            ));
        }
        Ok(session.service.as_ref().unwrap().peer().clone())
    }
    async fn request(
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
                jsonrpc: "2.0".into(),
                id: request.id,
                result: Some(self.initialize(name).await?),
                error: None,
            });
        }
        let permit = self
            .state
            .permits
            .clone()
            .try_acquire_owned()
            .map_err(|_| CoreError::invalid("MCP pending request limit exceeded"))?;
        let evidence = Arc::new(Evidence::default());
        let peer = tokio::select! { biased;
            _ = context.cancelled() => return Err(CoreError::other(MCP_CANCELLED_BEFORE_DISPATCH)),
            peer = self.peer() => peer?,
        };
        let mut message = CustomRequest::new(request.method.clone(), request.params.clone());
        message.extensions.insert(evidence.clone());
        let handle = peer
            .send_cancellable_request(
                ClientRequest::CustomRequest(message),
                PeerRequestOptions::default(),
            )
            .await
            .map_err(|_| CoreError::other("MCP HTTP connection lost"))?;
        let mut lease = HttpLease::new(handle, evidence.clone(), self.state.clone(), permit);
        let result = tokio::select! { biased;
            _ = context.cancelled() => return Err(CoreError::other(lease.cancel())),
            result = &mut lease.handle.as_mut().unwrap().rx => result,
        };
        lease.handle.take();
        evidence.check()?;
        match result.unwrap_or(Err(ServiceError::TransportClosed)) {
            Ok(result) => Ok(JsonRpcResponse {
                jsonrpc: "2.0".into(),
                id: request.id,
                result: Some(serde_json::to_value(result)?),
                error: None,
            }),
            Err(ServiceError::McpError(error)) => Ok(JsonRpcResponse {
                jsonrpc: "2.0".into(),
                id: request.id,
                result: None,
                error: Some(serde_json::from_value(serde_json::to_value(error)?)?),
            }),
            Err(_) => Err(CoreError::other(
                "MCP HTTP request failed; connection lost; response body omitted",
            )),
        }
    }
}
#[async_trait]
impl McpTransport for HttpTransport {
    async fn initialize_session(&self, name: &str) -> Result<Option<serde_json::Value>> {
        self.initialize(name).await.map(Some)
    }
    fn tool_list_changes(&self) -> Option<tokio::sync::watch::Receiver<u64>> {
        Some(self.changes.subscribe())
    }
    async fn send(&self, request: &JsonRpcRequest) -> Result<JsonRpcResponse> {
        self.request(request, ToolExecutionContext::default()).await
    }
    async fn send_with_context(
        &self,
        request: &JsonRpcRequest,
        context: ToolExecutionContext,
    ) -> Result<JsonRpcResponse> {
        self.request(request, context).await
    }
    async fn notify(&self, method: &str, params: Option<serde_json::Value>) -> Result<()> {
        self.state.check_open()?;
        if method == "notifications/initialized" && self.session.lock().await.initialized {
            return Ok(());
        }
        let evidence = Arc::new(Evidence::default());
        let mut notification = CustomNotification::new(method, params);
        notification.extensions.insert(evidence.clone());
        self.peer()
            .await?
            .send_notification(ClientNotification::CustomNotification(notification))
            .await
            .map_err(|_| evidence.error_or("MCP HTTP notification failed; response body omitted"))
    }
    async fn close(&self) -> Result<()> {
        self.state.closed.cancel();
        if let Some(mut service) = self.session.lock().await.service.take() {
            service
                .close()
                .await
                .map_err(|_| CoreError::other("MCP SDK HTTP cleanup task failed"))?;
        }
        Ok(())
    }
}
impl Drop for HttpTransport {
    fn drop(&mut self) {
        self.state.closed.cancel();
    }
}
#[cfg(test)]
#[path = "http_tests.rs"]
mod tests;
