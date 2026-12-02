use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use deepagent_terminal::{
    BorrowedTerminal, TerminalError, TerminalInputHolder, TerminalInputLease,
    TerminalLeaseRegistry, TerminalOpenRequest, TerminalOutputSignal, TerminalOutputSubscription,
    TerminalReadChunk, TerminalResult, TerminalSession, TerminalSessionBackend, TerminalSignal,
};

struct Fixture {
    leases: TerminalLeaseRegistry,
    bytes: Mutex<Vec<u8>>,
    writes: AtomicUsize,
    closes: AtomicUsize,
    inputs: Mutex<Vec<Vec<u8>>>,
    output: TerminalOutputSignal,
    chunk_size: AtomicUsize,
    eof: AtomicBool,
}

impl Fixture {
    fn new() -> (Arc<Self>, TerminalSession, TerminalInputLease) {
        let fixture = Arc::new(Self {
            leases: TerminalLeaseRegistry::default(),
            bytes: Mutex::new(b"old user output\n".to_vec()),
            writes: AtomicUsize::new(0),
            closes: AtomicUsize::new(0),
            inputs: Mutex::new(Vec::new()),
            output: TerminalOutputSignal::default(),
            chunk_size: AtomicUsize::new(3),
            eof: AtomicBool::new(false),
        });
        let session = TerminalSession {
            session_id: "ssh:fixture:visible".into(),
            run_id: "ui-terminal:owner".into(),
            backend: "ssh".into(),
            cols: 80,
            rows: 24,
            connection_generation: Some(1),
        };
        let user = fixture
            .leases
            .register(
                &session.session_id,
                &session.run_id,
                TerminalInputHolder::User,
            )
            .unwrap();
        let lease = fixture
            .leases
            .release(&user, TerminalInputHolder::Runtime)
            .unwrap();
        (fixture, session, lease)
    }
}

#[async_trait]
impl TerminalSessionBackend for Fixture {
    fn backend_kind(&self) -> &'static str {
        "ssh"
    }
    async fn open(
        &self,
        _: TerminalOpenRequest,
    ) -> TerminalResult<(TerminalSession, TerminalInputLease)> {
        unreachable!("borrowing must never create a shell")
    }
    async fn write(
        &self,
        _: &TerminalSession,
        lease: &TerminalInputLease,
        data: &[u8],
    ) -> TerminalResult<()> {
        self.leases.validate_input(lease)?;
        self.writes.fetch_add(1, Ordering::SeqCst);
        self.inputs.lock().unwrap().push(data.to_vec());
        self.bytes
            .lock()
            .unwrap()
            .extend_from_slice("中文 stdout\r\nstderr\r\n".as_bytes());
        self.output.notify();
        Ok(())
    }
    async fn renew(&self, _: &TerminalSession, lease: &TerminalInputLease) -> TerminalResult<()> {
        self.leases.validate(lease)
    }
    async fn read(
        &self,
        session: &TerminalSession,
        after: u64,
    ) -> TerminalResult<TerminalReadChunk> {
        self.leases
            .validate_scope(&session.session_id, &session.run_id)?;
        let bytes = self.bytes.lock().unwrap();
        let start = (after as usize).min(bytes.len());
        let end = (start + self.chunk_size.load(Ordering::SeqCst)).min(bytes.len());
        Ok(TerminalReadChunk {
            cursor: end as u64,
            data: bytes[start..end].to_vec(),
            truncated: false,
            eof: self.eof.load(Ordering::SeqCst),
        })
    }
    async fn subscribe_output(
        &self,
        _: &TerminalSession,
    ) -> TerminalResult<TerminalOutputSubscription> {
        Ok(self.output.subscribe())
    }
    async fn resize(
        &self,
        _: &TerminalSession,
        _: &TerminalInputLease,
        _: u16,
        _: u16,
    ) -> TerminalResult<()> {
        Ok(())
    }
    async fn signal(
        &self,
        _: &TerminalSession,
        _: &TerminalInputLease,
        _: TerminalSignal,
    ) -> TerminalResult<()> {
        unreachable!("cancellation must not signal a user-owned shell")
    }
    async fn takeover(
        &self,
        session: &TerminalSession,
        holder: TerminalInputHolder,
    ) -> TerminalResult<TerminalInputLease> {
        self.leases.takeover(&session.session_id, holder)
    }
    async fn release(
        &self,
        _: &TerminalSession,
        lease: &TerminalInputLease,
        next: TerminalInputHolder,
    ) -> TerminalResult<TerminalInputLease> {
        self.leases.release(lease, next)
    }
    async fn close(&self, _: &TerminalSession, _: &TerminalInputLease) -> TerminalResult<()> {
        self.closes.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

#[tokio::test]
async fn discarded_screen_history_still_initializes_the_terminal_decoder() {
    let (backend, session, lease) = Fixture::new();
    *backend.bytes.lock().unwrap() = b"\x1b]0;hidden-title-".to_vec();
    let borrowed = BorrowedTerminal::claim(backend.clone(), session, lease, false, |_| {})
        .await
        .unwrap();
    let first = borrowed
        .execute(
            "up",
            Arc::new(AtomicBool::new(false)),
            Duration::from_millis(40),
        )
        .await
        .unwrap();
    assert!(
        first.output.is_empty(),
        "OSC began before the AI claimed the stream"
    );
    backend
        .bytes
        .lock()
        .unwrap()
        .extend_from_slice("\x07真正输出🙂".as_bytes());
    let next = borrowed
        .read(Arc::new(AtomicBool::new(false)), Duration::from_millis(40))
        .await
        .unwrap();
    assert_eq!(next.output, "真正输出🙂");
    borrowed.restore().await.unwrap();
}

#[tokio::test]
async fn tool_text_removes_terminal_protocol_bytes_but_preserves_raw_shared_history() {
    let (backend, session, lease) = Fixture::new();
    let borrowed = BorrowedTerminal::claim(backend.clone(), session.clone(), lease, false, |_| {})
        .await
        .unwrap();
    let _ = borrowed
        .execute(
            "up",
            Arc::new(AtomicBool::new(false)),
            Duration::from_millis(50),
        )
        .await
        .unwrap();
    let raw =
        "\x1b[7m命令\x1b[27m\x1b[A\x1b[C\x1b[?2004l\r\n\x1b]0;hidden-title\x07服务已停止🙂\r\n";
    backend
        .bytes
        .lock()
        .unwrap()
        .extend_from_slice(raw.as_bytes());
    let output = borrowed
        .read(Arc::new(AtomicBool::new(false)), Duration::from_millis(100))
        .await
        .unwrap();
    assert!(
        output.output.contains("命令\n服务已停止🙂\n"),
        "{:?}",
        output.output
    );
    assert!(!output.output.contains('\x1b'));
    assert!(!output.output.contains("hidden-title"));
    assert!(String::from_utf8_lossy(&backend.bytes.lock().unwrap()).contains(raw));
    borrowed.restore().await.unwrap();
}

#[tokio::test]
async fn capped_final_output_stays_readable_before_reporting_eof() {
    let (backend, session, lease) = Fixture::new();
    let expected = "x".repeat(256 * 1024) + "中文尾部";
    *backend.bytes.lock().unwrap() = expected.as_bytes().to_vec();
    backend.chunk_size.store(expected.len(), Ordering::SeqCst);
    backend.eof.store(true, Ordering::SeqCst);
    let borrowed = BorrowedTerminal::claim(backend.clone(), session, lease, false, |_| {})
        .await
        .unwrap();
    let first = borrowed
        .read(Arc::new(AtomicBool::new(false)), Duration::ZERO)
        .await
        .unwrap();
    assert!(first.truncated);
    assert!(!first.eof, "unread output remains in the shared backend");
    let last = borrowed
        .read(Arc::new(AtomicBool::new(false)), Duration::ZERO)
        .await
        .unwrap();
    assert!(last.eof);
    assert!(!last.truncated);
    assert_eq!(first.output + &last.output, expected);
    assert_eq!(backend.writes.load(Ordering::SeqCst), 0);
    borrowed.restore().await.unwrap();
}

#[tokio::test]
async fn raw_stream_writes_only_user_command_without_requiring_shell_integration() {
    let (backend, session, lease) = Fixture::new();
    let borrowed = BorrowedTerminal::claim(backend.clone(), session, lease, false, |_| {})
        .await
        .unwrap();
    let result = borrowed
        .execute(
            "up",
            Arc::new(AtomicBool::new(false)),
            Duration::from_millis(100),
        )
        .await
        .unwrap();
    assert_eq!(
        backend.inputs.lock().unwrap().as_slice(),
        &[b"up\r".to_vec()]
    );
    assert_eq!(
        result.exit_code, None,
        "raw PTY has no per-command SSH exit status"
    );
    let writes = backend.writes.load(Ordering::SeqCst);
    backend
        .bytes
        .lock()
        .unwrap()
        .extend_from_slice(b"late server output");
    backend.output.notify();
    let later = borrowed
        .read(Arc::new(AtomicBool::new(false)), Duration::from_millis(100))
        .await
        .unwrap();
    assert!(later.output.contains("late server output"));
    assert_eq!(
        backend.writes.load(Ordering::SeqCst),
        writes,
        "reading output must not submit another command"
    );
    borrowed.restore().await.unwrap();
}

#[tokio::test]
async fn borrowed_execution_is_once_and_both_readers_observe_the_same_output() {
    let (backend, session, lease) = Fixture::new();
    let borrowed = BorrowedTerminal::claim(backend.clone(), session.clone(), lease, false, |_| {})
        .await
        .unwrap();
    let result = borrowed
        .execute(
            "up",
            Arc::new(AtomicBool::new(false)),
            Duration::from_secs(2),
        )
        .await
        .unwrap();
    assert_eq!(result.exit_code, None);
    assert_eq!(result.output, "中文 stdout\nstderr\n");
    assert_eq!(backend.writes.load(Ordering::SeqCst), 1);
    let bytes = backend.bytes.lock().unwrap().clone();
    assert!(String::from_utf8(bytes)
        .unwrap()
        .replace("\r\n", "\n")
        .contains(&result.output));
    assert_eq!(backend.read(&session, 0).await.unwrap().data, b"old");
    borrowed.restore().await.unwrap();
    assert_eq!(backend.closes.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn claiming_rotates_the_runtime_token_and_rejects_replay_and_wrong_scope() {
    let (backend, session, lease) = Fixture::new();
    let mut wrong = session.clone();
    wrong.run_id = "another-owner".into();
    assert!(
        BorrowedTerminal::claim(backend.clone(), wrong, lease.clone(), false, |_| {})
            .await
            .is_err()
    );
    let borrowed = BorrowedTerminal::claim(
        backend.clone(),
        session.clone(),
        lease.clone(),
        false,
        |_| {},
    )
    .await
    .unwrap();
    assert!(
        BorrowedTerminal::claim(backend.clone(), session, lease, false, |_| {})
            .await
            .is_err()
    );
    borrowed.restore().await.unwrap();
}

#[tokio::test]
async fn cancellation_and_timeout_preserve_the_user_shell_and_return_partial_output() {
    for cancelled in [false, true] {
        let (backend, session, lease) = Fixture::new();
        let borrowed = BorrowedTerminal::claim(backend.clone(), session, lease, false, |_| {})
            .await
            .unwrap();
        let cancel = Arc::new(AtomicBool::new(false));
        if cancelled {
            let token = cancel.clone();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(10)).await;
                token.store(true, Ordering::SeqCst);
            });
        }
        let result = borrowed
            .execute("long-command", cancel, Duration::from_millis(40))
            .await
            .unwrap();
        assert_eq!(result.exit_code, None);
        assert!(result.output.contains("中文 stdout"));
        assert_eq!(result.cancelled, cancelled);
        let later = borrowed
            .read(Arc::new(AtomicBool::new(false)), Duration::ZERO)
            .await
            .unwrap();
        assert!(later.output.is_empty());
        assert_eq!(backend.writes.load(Ordering::SeqCst), 1);
        borrowed.restore().await.unwrap();
        assert_eq!(backend.closes.load(Ordering::SeqCst), 0);
    }
}

#[tokio::test]
async fn cancellation_before_dispatch_never_writes_input_and_drop_returns_control() {
    let (backend, session, lease) = Fixture::new();
    let returned = Arc::new(Mutex::new(Vec::new()));
    let changes = returned.clone();
    let borrowed = BorrowedTerminal::claim(backend.clone(), session, lease, false, move |lease| {
        changes.lock().unwrap().push(lease);
    })
    .await
    .unwrap();
    assert!(borrowed
        .execute(
            "must-not-run",
            Arc::new(AtomicBool::new(true)),
            Duration::from_secs(1)
        )
        .await
        .is_err());
    assert_eq!(backend.writes.load(Ordering::SeqCst), 0);
    drop(borrowed);
    tokio::task::yield_now().await;
    assert_eq!(
        returned.lock().unwrap().last().unwrap().holder,
        TerminalInputHolder::User
    );
    assert_eq!(backend.closes.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn user_takeover_fences_ai_and_restore_never_overwrites_the_new_owner() {
    let (backend, session, lease) = Fixture::new();
    let borrowed = BorrowedTerminal::claim(backend.clone(), session.clone(), lease, false, |_| {})
        .await
        .unwrap();
    let user = backend
        .takeover(&session, TerminalInputHolder::User)
        .await
        .unwrap();
    assert!(matches!(
        borrowed
            .execute(
                "must-not-run",
                Arc::new(AtomicBool::new(false)),
                Duration::from_secs(1)
            )
            .await,
        Err(TerminalError::InvalidLease)
    ));
    borrowed.restore().await.unwrap();
    backend.leases.validate(&user).unwrap();
    assert_eq!(backend.writes.load(Ordering::SeqCst), 0);
    assert_eq!(backend.closes.load(Ordering::SeqCst), 0);
}
