//! A run borrows an existing terminal; it never owns or closes its process.
//! Completion uses the existing OSC 777 shell integration, not echoed input.
use crate::{
    TerminalError, TerminalInputHolder, TerminalInputLease, TerminalResult, TerminalSession,
    TerminalSessionBackend,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

const OUTPUT_LIMIT: usize = 256 * 1024;

pub struct BorrowedTerminalOutput {
    pub exit_code: Option<i32>,
    pub output: String,
}

pub struct BorrowedTerminal {
    backend: Arc<dyn TerminalSessionBackend>,
    session: TerminalSession,
    lease: TerminalInputLease,
    nonce: String,
    bracketed_paste: bool,
    serial: tokio::sync::Mutex<()>,
    restored: AtomicBool,
    uncertain: AtomicBool,
    on_lease: Arc<dyn Fn(TerminalInputLease) + Send + Sync>,
}

impl BorrowedTerminal {
    /// Consume the offered runtime generation exactly once. The terminal keeps
    /// its original UI owner/run; this object is only the current run's handle.
    pub async fn claim(
        backend: Arc<dyn TerminalSessionBackend>,
        session: TerminalSession,
        offered: TerminalInputLease,
        nonce: String,
        bracketed_paste: bool,
        on_lease: impl Fn(TerminalInputLease) + Send + Sync + 'static,
    ) -> TerminalResult<Self> {
        if offered.holder != TerminalInputHolder::Runtime
            || offered.session_id != session.session_id
            || offered.run_id != session.run_id
            || nonce.len() < 8
            || nonce.len() > 128
            || !nonce
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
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
            nonce,
            bracketed_paste,
            serial: Default::default(),
            restored: AtomicBool::new(false),
            uncertain: AtomicBool::new(false),
            on_lease: Arc::new(on_lease),
        })
    }

    pub async fn execute(
        &self,
        command: &str,
        cancel: Arc<AtomicBool>,
        timeout: Duration,
    ) -> TerminalResult<BorrowedTerminalOutput> {
        let _serial = self.serial.lock().await;
        if self.restored.load(Ordering::SeqCst) {
            return Err(TerminalError::InvalidLease);
        }
        if self.uncertain.load(Ordering::SeqCst) {
            return Err(TerminalError::Backend(
                "previous command completion is unknown; return control to the user".into(),
            ));
        }
        self.backend.renew(&self.session, &self.lease).await?;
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
        let deadline = tokio::time::Instant::now() + timeout;
        let mut subscription = self.backend.subscribe_output(&self.session).await?;
        let mut cursor = 0;
        // Cursor reads are independent: draining here does not consume UI data.
        let mut drained = 0;
        loop {
            let chunk = self.backend.read(&self.session, cursor).await?;
            cursor = chunk.cursor;
            if chunk.eof {
                return Err(TerminalError::Backend("terminal has exited".into()));
            }
            if chunk.data.is_empty() {
                break;
            }
            drained += chunk.data.len();
            if drained > OUTPUT_LIMIT
                || tokio::time::Instant::now() >= deadline
                || cancel.load(Ordering::SeqCst)
            {
                return Err(TerminalError::Backend(
                    "terminal is not ready for command input".into(),
                ));
            }
        }
        self.backend.renew(&self.session, &self.lease).await?;
        if cancel.load(Ordering::SeqCst) || tokio::time::Instant::now() >= deadline {
            return Err(TerminalError::Backend(
                "cancelled before terminal input".into(),
            ));
        }
        let input = if self.bracketed_paste {
            format!("\x1b[200~{command}\x1b[201~\r")
        } else {
            format!("{command}\r")
        };
        // Any failure after dispatch leaves command completion unknown. Only a
        // complete integration frame permits another command on this binding.
        self.uncertain.store(true, Ordering::SeqCst);
        self.backend
            .write(&self.session, &self.lease, input.as_bytes())
            .await?;
        let mut frame = CommandFrame::new(&self.nonce, command);
        let mut revision = 0;
        let mut next_renew = tokio::time::Instant::now() + Duration::from_secs(1);
        loop {
            let chunk = self.backend.read(&self.session, cursor).await?;
            cursor = chunk.cursor;
            frame.bytes.extend_from_slice(&chunk.data);
            if !chunk.truncated {
                if let Some(result) = frame.completed() {
                    self.uncertain.store(false, Ordering::SeqCst);
                    return Ok(result);
                }
            }
            let reason = if chunk.truncated {
                Some("terminal output history was truncated")
            } else if chunk.eof {
                Some("terminal closed without command completion")
            } else if frame.bytes.len() > OUTPUT_LIMIT {
                Some("terminal output limit reached")
            } else if cancel.load(Ordering::SeqCst) {
                Some("command cancelled; user shell preserved")
            } else if tokio::time::Instant::now() >= deadline {
                Some("command timed out; user shell preserved")
            } else {
                None
            };
            if let Some(reason) = reason {
                return Ok(frame.incomplete(reason));
            }
            if tokio::time::Instant::now() >= next_renew {
                if self
                    .backend
                    .renew(&self.session, &self.lease)
                    .await
                    .is_err()
                {
                    return Ok(
                        frame.incomplete("terminal control changed; AI stopped sending input")
                    );
                }
                next_renew = tokio::time::Instant::now() + Duration::from_secs(1);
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

struct CommandFrame {
    bytes: Vec<u8>,
    prefix: Vec<u8>,
    command: Vec<u8>,
    scan: usize,
    started: Option<usize>,
    ended: Option<(usize, Option<i32>)>,
}

impl CommandFrame {
    fn new(nonce: &str, command: &str) -> Self {
        Self {
            bytes: Vec::new(),
            prefix: format!("\x1b]777;deepagent;{nonce};").into_bytes(),
            command: command.as_bytes().to_vec(),
            scan: 0,
            started: None,
            ended: None,
        }
    }
    fn completed(&mut self) -> Option<BorrowedTerminalOutput> {
        while self.scan < self.bytes.len() {
            let Some(relative) = self.bytes[self.scan..]
                .windows(self.prefix.len())
                .position(|part| part == self.prefix)
            else {
                self.scan = self.bytes.len().saturating_sub(self.prefix.len());
                return None;
            };
            let at = self.scan + relative;
            let payload = at + self.prefix.len();
            let end = payload + self.bytes[payload..].iter().position(|b| *b == 7)?;
            let fields = std::str::from_utf8(&self.bytes[payload..end]).ok()?;
            if let Some(encoded) = fields.strip_prefix("begin;") {
                if self.started.is_none()
                    && STANDARD.decode(encoded).ok().as_deref() == Some(self.command.as_slice())
                {
                    self.started = Some(end + 1);
                }
            } else if let Some(fields) = fields
                .strip_prefix("end;")
                .filter(|_| self.started.is_some())
            {
                let status = fields.split_once(';')?.0;
                let exit_code = status
                    .parse::<i32>()
                    .ok()
                    .filter(|status| (0..=255).contains(status));
                self.ended = Some((at, exit_code));
            } else if let Some(fields) = fields.strip_prefix("prompt;") {
                let prompt_status = fields
                    .split_once(';')?
                    .0
                    .parse::<i32>()
                    .ok()
                    .filter(|status| (0..=255).contains(status));
                let (end, exit_code) = self.ended.unwrap_or((at, prompt_status));
                // A prompt also completes commands omitted by history privacy
                // rules (e.g. repeated commands under HISTCONTROL=ignoredups).
                return Some(BorrowedTerminalOutput {
                    exit_code,
                    output: String::from_utf8_lossy(&self.bytes[self.started.unwrap_or(0)..end])
                        .into_owned(),
                });
            }
            self.scan = end + 1;
        }
        None
    }
    fn incomplete(&self, reason: &str) -> BorrowedTerminalOutput {
        let output = self
            .started
            .map(|start| String::from_utf8_lossy(&self.bytes[start..]).into_owned())
            .unwrap_or_default();
        BorrowedTerminalOutput {
            exit_code: None,
            output: format!("{output}\n[{reason}]"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integration_frames_survive_every_byte_split_and_ignore_input_echo() {
        let nonce = "fixture-nonce";
        let prefix = format!("\x1b]777;deepagent;{nonce};");
        let bytes =
            format!("up\r\n{prefix}begin;dXA=\x07中文\r\n{prefix}end;7;L3RtcA==\x07{prefix}prompt;7;L3RtcA==\x07").into_bytes();
        for split in 0..bytes.len() {
            let mut frame = CommandFrame::new(nonce, "up");
            frame.bytes.extend_from_slice(&bytes[..split]);
            assert!(frame.completed().is_none(), "split {split}");
            frame.bytes.extend_from_slice(&bytes[split..]);
            let result = frame.completed().expect("complete frame");
            assert_eq!(result.exit_code, Some(7));
            assert_eq!(result.output, "中文\r\n");
        }
    }

    #[test]
    fn prompt_completion_preserves_failure_when_history_did_not_emit_a_begin_event() {
        let mut frame = CommandFrame::new("fixture-nonce", "false");
        frame
            .bytes
            .extend_from_slice(b"false\r\n\x1b]777;deepagent;foreign;prompt;0;Lw==\x07");
        assert!(frame.completed().is_none());
        frame
            .bytes
            .extend_from_slice(b"\x1b]777;deepagent;fixture-nonce;prompt;1;Lw==\x07");
        assert_eq!(frame.completed().unwrap().exit_code, Some(1));
    }

    #[test]
    fn end_event_alone_does_not_leave_a_stale_prompt_for_the_next_command() {
        let mut frame = CommandFrame::new("fixture-nonce", "up");
        frame.bytes.extend_from_slice(b"\x1b]777;deepagent;fixture-nonce;begin;dXA=\x07result\x1b]777;deepagent;fixture-nonce;end;7;Lw==\x07");
        assert!(frame.completed().is_none());
        frame.bytes.extend_from_slice(
            b"existing-prompt-hook\x1b]777;deepagent;fixture-nonce;prompt;7;Lw==\x07",
        );
        let result = frame.completed().unwrap();
        assert_eq!(result.exit_code, Some(7));
        assert_eq!(result.output, "result");
    }
}
