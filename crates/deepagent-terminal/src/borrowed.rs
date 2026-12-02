//! Borrow an existing interactive terminal as a raw input/output stream.
//! No shell startup scripts, hooks or per-command sentinels are installed.
use crate::{
    TerminalError, TerminalInputHolder, TerminalInputLease, TerminalResult, TerminalSession,
    TerminalSessionBackend,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

const OUTPUT_LIMIT: usize = 256 * 1024;
const QUIET_WINDOW: Duration = Duration::from_millis(200);
const OBSERVE_WINDOW: Duration = Duration::from_secs(1);

pub struct BorrowedTerminalOutput {
    pub exit_code: Option<i32>,
    pub output: String,
    pub eof: bool,
    pub truncated: bool,
    pub cancelled: bool,
}

pub struct BorrowedTerminal {
    backend: Arc<dyn TerminalSessionBackend>,
    session: TerminalSession,
    lease: TerminalInputLease,
    bracketed_paste: bool,
    cursor: tokio::sync::Mutex<ReadCursor>,
    restored: AtomicBool,
    on_lease: Arc<dyn Fn(TerminalInputLease) + Send + Sync>,
}

#[derive(Default)]
struct ReadCursor {
    position: u64,
    utf8_tail: Vec<u8>,
}

impl ReadCursor {
    fn decode(&mut self, mut bytes: Vec<u8>, eof: bool) -> String {
        if !self.utf8_tail.is_empty() {
            let mut combined = std::mem::take(&mut self.utf8_tail);
            combined.append(&mut bytes);
            bytes = combined;
        }
        if !eof {
            if let Some(start) = bytes.iter().rposition(|byte| byte & 0xc0 != 0x80) {
                if std::str::from_utf8(&bytes[start..])
                    .is_err_and(|error| error.error_len().is_none())
                {
                    self.utf8_tail = bytes.split_off(start);
                }
            }
        }
        String::from_utf8_lossy(&bytes).into_owned()
    }
}

impl BorrowedTerminal {
    pub async fn claim(
        backend: Arc<dyn TerminalSessionBackend>,
        session: TerminalSession,
        offered: TerminalInputLease,
        bracketed_paste: bool,
        on_lease: impl Fn(TerminalInputLease) + Send + Sync + 'static,
    ) -> TerminalResult<Self> {
        if offered.holder != TerminalInputHolder::Runtime
            || offered.session_id != session.session_id
            || offered.run_id != session.run_id
        {
            return Err(TerminalError::InvalidLease);
        }
        let lease = backend
            .release(&session, &offered, TerminalInputHolder::Runtime)
            .await?;
        on_lease(lease.clone());
        Ok(Self {
            backend,
            session,
            lease,
            bracketed_paste,
            cursor: Default::default(),
            restored: AtomicBool::new(false),
            on_lease: Arc::new(on_lease),
        })
    }

    pub async fn execute(
        &self,
        command: &str,
        cancel: Arc<AtomicBool>,
        timeout: Duration,
    ) -> TerminalResult<BorrowedTerminalOutput> {
        if command.trim().is_empty()
            || command.len() > 8192
            || command.contains(['\0', '\x1b', '\r'])
        {
            return Err(TerminalError::Backend("invalid terminal command".into()));
        }
        if command.contains('\n') && !self.bracketed_paste {
            return Err(TerminalError::Backend(
                "multiline input requires bracketed paste support".into(),
            ));
        }
        let input = if self.bracketed_paste {
            format!("\x1b[200~{command}\x1b[201~\r")
        } else {
            format!("{command}\r")
        };
        self.exchange(Some(input.as_bytes()), cancel, timeout).await
    }

    /// Raw input supports interactive programs and Ctrl+C under the same lease
    /// and permission path. Only caller-supplied bytes are sent.
    pub async fn input(
        &self,
        bytes: &[u8],
        cancel: Arc<AtomicBool>,
        timeout: Duration,
    ) -> TerminalResult<BorrowedTerminalOutput> {
        if bytes.len() > 64 * 1024 {
            return Err(TerminalError::Backend(
                "terminal input limit exceeded".into(),
            ));
        }
        self.exchange(Some(bytes), cancel, timeout).await
    }

    pub async fn read(
        &self,
        cancel: Arc<AtomicBool>,
        timeout: Duration,
    ) -> TerminalResult<BorrowedTerminalOutput> {
        self.exchange(None, cancel, timeout).await
    }

    async fn exchange(
        &self,
        input: Option<&[u8]>,
        cancel: Arc<AtomicBool>,
        timeout: Duration,
    ) -> TerminalResult<BorrowedTerminalOutput> {
        let mut cursor = self.cursor.lock().await;
        if self.restored.load(Ordering::SeqCst) {
            return Err(TerminalError::InvalidLease);
        }
        self.backend.renew(&self.session, &self.lease).await?;
        if cancel.load(Ordering::SeqCst) {
            return Err(TerminalError::Backend(
                "cancelled before terminal input".into(),
            ));
        }
        let deadline = tokio::time::Instant::now() + timeout.min(OBSERVE_WINDOW);
        let mut subscription = self.backend.subscribe_output(&self.session).await?;
        // Start at the current end on the first write; older output already
        // exists in the visible screen snapshot. Never drain away later output.
        if input.is_some() && cursor.position == 0 {
            let mut drained = 0;
            loop {
                let chunk = self.backend.read(&self.session, cursor.position).await?;
                cursor.position = chunk.cursor;
                if chunk.eof {
                    return Err(TerminalError::Backend("terminal has exited".into()));
                }
                drained += chunk.data.len();
                if chunk.data.is_empty() {
                    break;
                }
                if drained > OUTPUT_LIMIT || tokio::time::Instant::now() >= deadline {
                    return Err(TerminalError::Backend(
                        "terminal output is busy; read before sending input".into(),
                    ));
                }
            }
        }
        if let Some(input) = input {
            if cancel.load(Ordering::SeqCst) {
                return Err(TerminalError::Backend(
                    "cancelled before terminal input".into(),
                ));
            }
            self.backend
                .write(&self.session, &self.lease, input)
                .await?;
        }
        let mut bytes = Vec::new();
        let mut revision = 0;
        let mut last_output = tokio::time::Instant::now();
        let mut next_renew = tokio::time::Instant::now() + Duration::from_secs(1);
        loop {
            if tokio::time::Instant::now() >= next_renew {
                self.backend.renew(&self.session, &self.lease).await?;
                next_renew = tokio::time::Instant::now() + Duration::from_secs(1);
            }
            let chunk = self.backend.read(&self.session, cursor.position).await?;
            if !chunk.data.is_empty() {
                last_output = tokio::time::Instant::now();
            }
            let remaining = OUTPUT_LIMIT - bytes.len();
            let capped = chunk.data.len() > remaining;
            bytes.extend_from_slice(&chunk.data[..chunk.data.len().min(remaining)]);
            // Keep unread capped bytes in the existing backend history.
            cursor.position = chunk
                .cursor
                .saturating_sub(chunk.data.len().saturating_sub(remaining) as u64);
            if chunk.truncated {
                cursor.utf8_tail.clear();
            }
            let cancelled = cancel.load(Ordering::SeqCst);
            if chunk.truncated
                || capped
                || bytes.len() == OUTPUT_LIMIT
                || chunk.eof
                || cancelled
                || tokio::time::Instant::now() >= deadline
                || (!bytes.is_empty() && last_output.elapsed() >= QUIET_WINDOW)
            {
                let truncated = chunk.truncated || capped || bytes.len() == OUTPUT_LIMIT;
                let eof = chunk.eof && !capped;
                return Ok(BorrowedTerminalOutput {
                    exit_code: None,
                    output: cursor.decode(bytes, eof),
                    eof,
                    truncated,
                    cancelled,
                });
            }
            if chunk.data.is_empty() {
                let wait = Duration::from_millis(50)
                    .min(deadline.saturating_duration_since(tokio::time::Instant::now()));
                revision = subscription.wait_after(revision, wait).await.revision;
            } else {
                tokio::task::yield_now().await;
            }
        }
    }

    pub async fn restore(&self) -> TerminalResult<()> {
        if self.restored.swap(true, Ordering::SeqCst) {
            return Ok(());
        }
        match self
            .backend
            .release(&self.session, &self.lease, TerminalInputHolder::User)
            .await
        {
            Ok(lease) => {
                (self.on_lease)(lease);
                Ok(())
            }
            Err(TerminalError::InvalidLease | TerminalError::SessionNotFound(_)) => Ok(()),
            Err(error) => {
                self.restored.store(false, Ordering::SeqCst);
                Err(error)
            }
        }
    }
}

impl Drop for BorrowedTerminal {
    fn drop(&mut self) {
        if self.restored.load(Ordering::SeqCst) {
            return;
        }
        let backend = self.backend.clone();
        let session = self.session.clone();
        let lease = self.lease.clone();
        let on_lease = self.on_lease.clone();
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                match backend
                    .release(&session, &lease, TerminalInputHolder::User)
                    .await
                {
                    Ok(next) => on_lease(next),
                    Err(TerminalError::InvalidLease | TerminalError::SessionNotFound(_)) => {}
                    Err(error) => {
                        tracing::warn!(%error, "borrowed terminal control restoration failed")
                    }
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn output_observation_preserves_utf8_split_across_separate_reads() {
        let bytes = "中文🙂".as_bytes();
        for split in 0..bytes.len() {
            let mut cursor = ReadCursor::default();
            let first = cursor.decode(bytes[..split].to_vec(), false);
            let second = cursor.decode(bytes[split..].to_vec(), false);
            assert_eq!(format!("{first}{second}"), "中文🙂");
        }
    }
}
