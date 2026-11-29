//! Scripted contract fixture: no transport, ownership or runtime implementation.
use super::super::*;
use deepagent_terminal::{
    TerminalError, TerminalOutputSignal, TerminalOutputSubscription, TerminalResult, TerminalSignal,
};
use std::sync::Mutex;
pub struct Scripted {
    pub renewals: AtomicUsize,
    pub closed: AtomicUsize,
    pub reads: Mutex<Vec<u64>>,
    pub subscribed: std::sync::atomic::AtomicBool,
    chunks: Mutex<std::collections::VecDeque<TerminalReadChunk>>,
    signal: TerminalOutputSignal,
}
impl Scripted {
    pub fn new(chunks: Vec<TerminalReadChunk>) -> Self {
        Self {
            renewals: AtomicUsize::new(0),
            closed: AtomicUsize::new(0),
            reads: Mutex::new(Vec::new()),
            subscribed: std::sync::atomic::AtomicBool::new(false),
            chunks: Mutex::new(chunks.into()),
            signal: Default::default(),
        }
    }
}
fn unused<T>() -> TerminalResult<T> {
    Err(TerminalError::Backend(
        "fixture operation not scripted".into(),
    ))
}
#[async_trait::async_trait]
impl TerminalSessionBackend for Scripted {
    fn backend_kind(&self) -> &'static str {
        "scripted"
    }
    async fn subscribe_output(
        &self,
        _: &TerminalSession,
    ) -> TerminalResult<TerminalOutputSubscription> {
        self.subscribed.store(true, Ordering::Release);
        Ok(self.signal.subscribe())
    }
    async fn read(&self, _: &TerminalSession, after: u64) -> TerminalResult<TerminalReadChunk> {
        assert!(self.subscribed.load(Ordering::Acquire));
        self.reads.lock().unwrap().push(after);
        let chunk = self.chunks.lock().unwrap().pop_front();
        if let Some(chunk) = chunk {
            Ok(chunk)
        } else {
            std::future::pending().await
        }
    }
    async fn open(
        &self,
        _: TerminalOpenRequest,
    ) -> TerminalResult<(TerminalSession, TerminalInputLease)> {
        unused()
    }
    async fn write(
        &self,
        _: &TerminalSession,
        _: &TerminalInputLease,
        _: &[u8],
    ) -> TerminalResult<()> {
        unused()
    }
    async fn resize(
        &self,
        _: &TerminalSession,
        _: &TerminalInputLease,
        _: u16,
        _: u16,
    ) -> TerminalResult<()> {
        unused()
    }
    async fn signal(
        &self,
        _: &TerminalSession,
        _: &TerminalInputLease,
        _: TerminalSignal,
    ) -> TerminalResult<()> {
        unused()
    }
    async fn takeover(
        &self,
        _: &TerminalSession,
        _: TerminalInputHolder,
    ) -> TerminalResult<TerminalInputLease> {
        unused()
    }
    async fn release(
        &self,
        _: &TerminalSession,
        _: &TerminalInputLease,
        _: TerminalInputHolder,
    ) -> TerminalResult<TerminalInputLease> {
        unused()
    }
    async fn close(&self, _: &TerminalSession, _: &TerminalInputLease) -> TerminalResult<()> {
        self.closed.fetch_add(1, Ordering::AcqRel);
        Ok(())
    }
    async fn renew(&self, _: &TerminalSession, _: &TerminalInputLease) -> TerminalResult<()> {
        self.renewals.fetch_add(1, Ordering::AcqRel);
        Err(TerminalError::InvalidLease)
    }
}
pub fn session() -> TerminalSession {
    TerminalSession {
        session_id: "scripted".into(),
        run_id: "fixture".into(),
        backend: "scripted".into(),
        cols: 80,
        rows: 24,
        connection_generation: Some(1),
    }
}
