//! SDK-side evidence and admission only; rmcp owns all response waiters.
use super::*;
use rmcp::{
    model::{
        ClientJsonRpcMessage, CustomResult, GetExtensions, RequestId, ServerJsonRpcMessage,
        ServerResult,
    },
    service::{RequestHandle, RxJsonRpcMessage, TxJsonRpcMessage},
    transport::common::client_side_sse::SseRetryPolicy,
};
use std::sync::{
    atomic::{AtomicBool, AtomicU8, Ordering},
    Weak,
};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio_util::sync::CancellationToken;

#[derive(Clone)]
enum Failure {
    Limit { limit: usize, observed: usize },
    Other(String),
}
#[derive(Default)]
pub(super) struct Evidence {
    pub raw: StdMutex<Option<serde_json::Value>>,
    failure: StdMutex<Option<Failure>>,
    // 0 queued, 1 HTTP dispatch admitted, 2 cancelled before admission.
    phase: AtomicU8,
}
impl Evidence {
    pub fn fail(&self, error: CoreError) -> CoreError {
        let failure = match error {
            CoreError::McpResponseTooLarge {
                limit_bytes,
                observed_bytes,
            } => Failure::Limit {
                limit: limit_bytes,
                observed: observed_bytes,
            },
            error => Failure::Other(error.to_string()),
        };
        self.failure.lock().unwrap().get_or_insert(failure);
        self.error_or("MCP HTTP request failed")
    }
    pub fn error_or(&self, reason: &str) -> CoreError {
        match self.failure.lock().unwrap().as_ref() {
            Some(Failure::Limit { limit, observed }) => CoreError::McpResponseTooLarge {
                limit_bytes: *limit,
                observed_bytes: *observed,
            },
            Some(Failure::Other(reason)) => CoreError::other(reason),
            None => CoreError::other(reason),
        }
    }
    pub fn check(&self) -> Result<()> {
        if self.failure.lock().unwrap().is_some() {
            Err(self.error_or("MCP HTTP request failed"))
        } else {
            Ok(())
        }
    }
    pub fn admit(&self) -> Result<()> {
        self.phase
            .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| ())
            .map_err(|_| CoreError::other(MCP_CANCELLED_BEFORE_DISPATCH))
    }
    pub fn cancelled_before_dispatch(&self) -> bool {
        self.phase.load(Ordering::Acquire) == 2
    }
    fn cancel(&self) -> &'static str {
        if self
            .phase
            .compare_exchange(0, 2, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            MCP_CANCELLED_BEFORE_DISPATCH
        } else {
            MCP_CANCELLED_UNKNOWN_OUTCOME
        }
    }
}
pub(super) struct HttpState {
    pub initialization: Arc<Evidence>,
    pub pending: StdMutex<HashMap<RequestId, Weak<Evidence>>>,
    pub permits: Arc<Semaphore>,
    pub closed: CancellationToken,
    pub bootstrap_failed: AtomicBool,
}
impl Default for HttpState {
    fn default() -> Self {
        Self {
            initialization: Arc::new(Evidence::default()),
            pending: Default::default(),
            permits: Arc::new(Semaphore::new(1024)),
            closed: CancellationToken::new(),
            bootstrap_failed: AtomicBool::new(false),
        }
    }
}
impl HttpState {
    pub fn check_open(&self) -> Result<()> {
        if self.closed.is_cancelled() {
            Err(CoreError::other("MCP HTTP transport closed the connection"))
        } else {
            Ok(())
        }
    }
    pub fn evidence(&self, id: &RequestId) -> Option<Arc<Evidence>> {
        self.pending.lock().unwrap().get(id).and_then(Weak::upgrade)
    }
}
#[derive(Debug)]
pub(super) struct NoRetry;
impl SseRetryPolicy for NoRetry {
    fn retry(&self, _: usize) -> Option<Duration> {
        None
    }
}

pub(super) struct HttpWire {
    pub inner: Option<StreamableHttpClientTransport<BoundedClient>>,
    pub state: Arc<HttpState>,
    pub first: bool,
    pub ready: bool,
    pub lifetime: Option<tokio_util::sync::DropGuard>,
}
impl Transport<RoleClient> for HttpWire {
    type Error = CoreError;
    fn send(
        &mut self,
        mut message: TxJsonRpcMessage<RoleClient>,
    ) -> impl std::future::Future<Output = Result<()>> + Send + 'static {
        if matches!(&message,ClientJsonRpcMessage::Notification(n) if matches!(n.notification,ClientNotification::InitializedNotification(_)))
        {
            self.ready = true;
        }
        let evidence = match &mut message {
            ClientJsonRpcMessage::Request(request) => {
                let evidence = request
                    .request
                    .extensions()
                    .get::<Arc<Evidence>>()
                    .cloned()
                    .unwrap_or_else(|| self.state.initialization.clone());
                request.request.extensions_mut().insert(evidence.clone());
                self.state
                    .pending
                    .lock()
                    .unwrap()
                    .insert(request.id.clone(), Arc::downgrade(&evidence));
                evidence
            }
            ClientJsonRpcMessage::Notification(notification) => {
                let target = match &notification.notification {
                    ClientNotification::CancelledNotification(cancelled) => cancelled
                        .params
                        .request_id
                        .as_ref()
                        .and_then(|id| self.state.evidence(id)),
                    _ => None,
                };
                let evidence = target
                    .or_else(|| {
                        notification
                            .notification
                            .extensions()
                            .get::<Arc<Evidence>>()
                            .cloned()
                    })
                    .unwrap_or_else(|| self.state.initialization.clone());
                notification
                    .notification
                    .extensions_mut()
                    .insert(evidence.clone());
                evidence
            }
            _ => Arc::new(Evidence::default()),
        };
        let first = std::mem::replace(&mut self.first, false);
        let state = self.state.clone();
        let send = self
            .inner
            .as_mut()
            .expect("SDK HTTP transport is open")
            .send(message);
        async move {
            send.await.map_err(|_| {
                if first {
                    state.bootstrap_failed.store(true, Ordering::Release);
                }
                evidence.error_or("MCP HTTP request failed; connection lost; response body omitted")
            })
        }
    }
    async fn receive(&mut self) -> Option<RxJsonRpcMessage<RoleClient>> {
        let mut message = tokio::select! { biased;
            _=self.state.closed.cancelled()=>return None,
            message=self.inner.as_mut()?.receive()=>message?,
        };
        if let ServerJsonRpcMessage::Response(response) = &mut message {
            if !matches!(response.result, ServerResult::InitializeResult(_)) {
                if let Some(evidence) = self.state.evidence(&response.id) {
                    if let Some(raw) = evidence.raw.lock().unwrap().take() {
                        response.result = ServerResult::CustomResult(CustomResult(raw));
                    }
                }
            }
        }
        Some(message)
    }
    async fn close(&mut self) -> Result<()> {
        self.lifetime.take();
        let Some(mut inner) = self.inner.take() else {
            return Ok(());
        };
        if !self.ready {
            // In rmcp 3.12 the startup worker waits for initialized on its
            // message channel without selecting its cancellation token. Drop
            // the SDK senders to release that wait after protocol refusal.
            drop(inner);
            return Ok(());
        }
        tokio::time::timeout(CLEANUP_TIMEOUT + Duration::from_millis(250), inner.close())
            .await
            .map_err(|_| CoreError::other("MCP SDK HTTP cleanup timed out"))?
            .map_err(|_| CoreError::other("MCP SDK HTTP worker cleanup failed"))
    }
}
pub(super) struct HttpLease {
    pub handle: Option<RequestHandle<RoleClient>>,
    evidence: Arc<Evidence>,
    state: Arc<HttpState>,
    id: RequestId,
    permit: Option<OwnedSemaphorePermit>,
}
impl HttpLease {
    pub fn new(
        handle: RequestHandle<RoleClient>,
        evidence: Arc<Evidence>,
        state: Arc<HttpState>,
        permit: OwnedSemaphorePermit,
    ) -> Self {
        Self {
            id: handle.id.clone(),
            handle: Some(handle),
            evidence,
            state,
            permit: Some(permit),
        }
    }
    pub fn cancel(&mut self) -> &'static str {
        self.evidence.cancel()
    }
}
impl Drop for HttpLease {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.take() {
            self.evidence.cancel();
            let state = self.state.clone();
            let id = self.id.clone();
            let permit = self.permit.take();
            // Retain evidence until the SDK has routed cancellation, so a queued
            // call is removed locally without notifying an unissued remote id.
            let evidence = self.evidence.clone();
            if let Ok(runtime) = tokio::runtime::Handle::try_current() {
                runtime.spawn(async move {
                    let _permit = permit;
                    let _evidence = evidence;
                    if tokio::time::timeout(
                        CLEANUP_TIMEOUT,
                        handle.cancel(Some("caller stopped waiting".into())),
                    )
                    .await
                    .is_err()
                    {
                        state.closed.cancel();
                    }
                    state.pending.lock().unwrap().remove(&id);
                });
                return;
            }
        }
        self.state.pending.lock().unwrap().remove(&self.id);
    }
}
