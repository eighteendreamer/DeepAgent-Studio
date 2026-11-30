//! Dispatch admission and partial-write ownership, not response correlation.
//! Response waiters and wire ids belong exclusively to rmcp.
use super::*;
use rmcp::model::{CancelledNotification, CancelledNotificationParam, RequestId};
use rmcp::service::{RequestHandle, RoleClient};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tokio_util::sync::CancellationToken;

pub(super) const QUEUED: u8 = 0;
pub(super) const WRITING: u8 = 1;
pub(super) const FLUSHING: u8 = 2;
pub(super) const FLUSHED: u8 = 3;
const CANCELLED_QUEUED: u8 = 4;

pub(super) struct CallControl {
    pub context: ToolExecutionContext,
    aborted: CancellationToken,
    pub phase: std::sync::atomic::AtomicU8,
    pub settled: tokio::sync::Notify,
}

impl CallControl {
    pub fn new(context: ToolExecutionContext) -> Self {
        Self {
            context,
            aborted: CancellationToken::new(),
            phase: std::sync::atomic::AtomicU8::new(QUEUED),
            settled: tokio::sync::Notify::new(),
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.context.is_cancelled() || self.aborted.is_cancelled()
    }

    pub async fn cancelled(&self) {
        tokio::select! {
            _ = self.context.cancelled() => {},
            _ = self.aborted.cancelled() => {},
        }
    }

    pub fn set_phase(&self, phase: u8) {
        self.phase.store(phase, Ordering::Release);
        self.settled.notify_waiters();
    }

    pub fn admit_write(&self) -> Result<()> {
        self.phase
            .compare_exchange(QUEUED, WRITING, Ordering::AcqRel, Ordering::Acquire)
            .map(|_| ())
            .map_err(|_| CoreError::other(MCP_CANCELLED_BEFORE_DISPATCH))
    }

    fn cancel_admission(&self) -> u8 {
        let previous = self
            .phase
            .compare_exchange(
                QUEUED,
                CANCELLED_QUEUED,
                Ordering::AcqRel,
                Ordering::Acquire,
            )
            .unwrap_or_else(|phase| phase);
        self.aborted.cancel();
        previous
    }
}

pub(super) struct CallLedger {
    pub pending: StdMutex<HashMap<RequestId, Arc<CallControl>>>,
    pub terminal_error: StdMutex<Option<DispatchFailure>>,
    pub initialize_id: StdMutex<Option<RequestId>>,
    pub initialize_result: StdMutex<Option<serde_json::Value>>,
    pub permits: Arc<Semaphore>,
    pub finished: CancellationToken,
}

impl Default for CallLedger {
    fn default() -> Self {
        Self {
            pending: Default::default(),
            terminal_error: Default::default(),
            initialize_id: Default::default(),
            initialize_result: Default::default(),
            permits: Arc::new(Semaphore::new(MAX_PENDING_REQUESTS)),
            finished: CancellationToken::new(),
        }
    }
}

impl CallLedger {
    pub fn check_open(&self) -> Result<()> {
        match &*self.terminal_error.lock().unwrap() {
            Some(error) => Err(error.clone().into_error()),
            None => Ok(()),
        }
    }

    pub fn finish(&self, reason: &str) {
        self.finish_with_failure(DispatchFailure::Connection(reason.into()));
    }

    pub fn finish_with_failure(&self, error: DispatchFailure) {
        self.terminal_error.lock().unwrap().get_or_insert(error);
        self.finished.cancel();
        for control in self.pending.lock().unwrap().values() {
            control.settled.notify_waiters();
        }
    }
}

/// Dropping a call cancels its SDK waiter and its writer, never the shared reader.
pub(super) struct CallLease {
    pub handle: Option<RequestHandle<RoleClient>>,
    pub control: Arc<CallControl>,
    ledger: Arc<CallLedger>,
    id: RequestId,
    permit: Option<OwnedSemaphorePermit>,
}

impl CallLease {
    pub fn new(
        handle: RequestHandle<RoleClient>,
        control: Arc<CallControl>,
        ledger: Arc<CallLedger>,
        permit: OwnedSemaphorePermit,
    ) -> Self {
        let id = handle.id.clone();
        ledger
            .pending
            .lock()
            .unwrap()
            .insert(id.clone(), control.clone());
        Self {
            handle: Some(handle),
            control,
            ledger,
            id,
            permit: Some(permit),
        }
    }

    pub fn complete(&mut self) {
        self.handle.take();
    }

    pub async fn cancel(&mut self) -> &'static str {
        let phase = self.control.cancel_admission();
        let deadline = tokio::time::Instant::now() + CANCELLATION_CLEANUP_TIMEOUT;
        if phase == FLUSHING {
            let settle = async {
                loop {
                    let notified = self.control.settled.notified();
                    tokio::pin!(notified);
                    notified.as_mut().enable();
                    if self.control.phase.load(Ordering::Acquire) == FLUSHED
                        || self.ledger.check_open().is_err()
                    {
                        break;
                    }
                    notified.await;
                }
            };
            if tokio::time::timeout_at(deadline, settle).await.is_err() {
                self.ledger
                    .finish("MCP connection lost during message write");
            }
        }
        if let Some(handle) = self.handle.take() {
            let cleanup = cleanup_request(
                handle,
                self.control.clone(),
                self.ledger.clone(),
                self.permit.take(),
                deadline,
            );
            if phase == QUEUED {
                // The writer has never admitted the frame. Cancel its context
                // immediately; SDK waiter cleanup must not hold up the caller.
                tokio::spawn(cleanup);
            } else {
                cleanup.await;
            }
        }
        if phase == QUEUED {
            MCP_CANCELLED_BEFORE_DISPATCH
        } else {
            MCP_CANCELLED_UNKNOWN_OUTCOME
        }
    }
}

impl Drop for CallLease {
    fn drop(&mut self) {
        self.control.cancel_admission();
        if matches!(
            self.control.phase.load(Ordering::Acquire),
            WRITING | FLUSHING
        ) {
            self.ledger
                .finish("MCP connection lost during message write");
        }
        self.ledger.pending.lock().unwrap().remove(&self.id);
        if let Some(handle) = self.handle.take() {
            if let Ok(runtime) = tokio::runtime::Handle::try_current() {
                runtime.spawn(cleanup_request(
                    handle,
                    self.control.clone(),
                    self.ledger.clone(),
                    self.permit.take(),
                    tokio::time::Instant::now() + CANCELLATION_CLEANUP_TIMEOUT,
                ));
            }
        }
    }
}

async fn cleanup_request(
    handle: RequestHandle<RoleClient>,
    control: Arc<CallControl>,
    ledger: Arc<CallLedger>,
    _permit: Option<OwnedSemaphorePermit>,
    deadline: tokio::time::Instant,
) {
    // Keep admission charged until the SDK has retired its response waiter.
    // A stuck cancellation cannot accumulate unreachable SDK waiters forever.
    if tokio::time::timeout_at(deadline, cancel_request(handle, control))
        .await
        .is_err()
    {
        ledger.finish("MCP connection lost during cancellation cleanup");
    }
}

async fn cancel_request(
    handle: RequestHandle<RoleClient>,
    control: Arc<CallControl>,
) -> std::result::Result<(), rmcp::service::ServiceError> {
    let mut notification = CancelledNotification::new(CancelledNotificationParam::new(
        Some(handle.id.clone()),
        Some("caller stopped waiting".into()),
    ));
    notification.extensions.insert(control);
    // Typed cancellation lets rmcp retire its own pending-response entry even
    // when host IO suppresses a notification for a never-dispatched request.
    handle.peer.send_notification(notification.into()).await
}
