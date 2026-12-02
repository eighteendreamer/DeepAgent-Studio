use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use base64::{engine::general_purpose::STANDARD, Engine};
use deepagent_terminal::{
    BorrowedTerminal, TerminalError, TerminalInputHolder, TerminalInputLease,
    TerminalLeaseRegistry, TerminalOpenRequest, TerminalOutputSignal, TerminalOutputSubscription,
    TerminalReadChunk, TerminalResult, TerminalSession, TerminalSessionBackend, TerminalSignal,
};

const NONCE: &str = "12345678-1234-1234-1234-123456789abc";

struct Fixture {
    leases: TerminalLeaseRegistry,
    bytes: Mutex<Vec<u8>>,
    writes: AtomicUsize,
    closes: AtomicUsize,
    complete: AtomicBool,
    output: TerminalOutputSignal,
}

impl Fixture {
    fn new() -> (Arc<Self>, TerminalSession, TerminalInputLease) {
        let fixture = Arc::new(Self {
            leases: TerminalLeaseRegistry::default(),
            bytes: Mutex::new(b"old user output\n".to_vec()),
            writes: AtomicUsize::new(0),
            closes: AtomicUsize::new(0),
            complete: AtomicBool::new(true),
            output: TerminalOutputSignal::default(),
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
        let input = String::from_utf8_lossy(data);
        let command = input.trim_end_matches('\r');
        let mut bytes = self.bytes.lock().unwrap();
        bytes.extend_from_slice(
            format!(
                "{input}\r\n\x1b]777;deepagent;{NONCE};begin;{}\x07中文 stdout\r\nstderr\r\n",
                STANDARD.encode(command)
            )
            .as_bytes(),
        );
        if self.complete.load(Ordering::SeqCst) {
            bytes.extend_from_slice(
                format!("\x1b]777;deepagent;{NONCE};end;7;L3RtcA==\x07\x1b]777;deepagent;{NONCE};prompt;7;L3RtcA==\x07").as_bytes(),
            );
        }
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
        let end = (start + 3).min(bytes.len());
        Ok(TerminalReadChunk {
            cursor: end as u64,
            data: bytes[start..end].to_vec(),
            truncated: false,
            eof: false,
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
async fn borrowed_execution_is_once_and_both_readers_observe_the_same_output() {
    let (backend, session, lease) = Fixture::new();
    let borrowed = BorrowedTerminal::claim(
        backend.clone(),
        session.clone(),
        lease,
        NONCE.into(),
        false,
        |_| {},
    )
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
    assert_eq!(result.exit_code, Some(7));
    assert_eq!(result.output, "中文 stdout\r\nstderr\r\n");
    assert_eq!(backend.writes.load(Ordering::SeqCst), 1);
    let bytes = backend.bytes.lock().unwrap().clone();
    assert!(String::from_utf8(bytes).unwrap().contains(&result.output));
    assert_eq!(backend.read(&session, 0).await.unwrap().data, b"old");
    borrowed.restore().await.unwrap();
    assert_eq!(backend.closes.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn claiming_rotates_the_runtime_token_and_rejects_replay_and_wrong_scope() {
    let (backend, session, lease) = Fixture::new();
    let mut wrong = session.clone();
    wrong.run_id = "another-owner".into();
    assert!(BorrowedTerminal::claim(
        backend.clone(),
        wrong,
        lease.clone(),
        NONCE.into(),
        false,
        |_| {}
    )
    .await
    .is_err());
    let borrowed = BorrowedTerminal::claim(
        backend.clone(),
        session.clone(),
        lease.clone(),
        NONCE.into(),
        false,
        |_| {},
    )
    .await
    .unwrap();
    assert!(
        BorrowedTerminal::claim(backend.clone(), session, lease, NONCE.into(), false, |_| {})
            .await
            .is_err()
    );
    borrowed.restore().await.unwrap();
}

#[tokio::test]
async fn cancellation_and_timeout_preserve_the_user_shell_and_return_partial_output() {
    for cancelled in [false, true] {
        let (backend, session, lease) = Fixture::new();
        backend.complete.store(false, Ordering::SeqCst);
        let borrowed =
            BorrowedTerminal::claim(backend.clone(), session, lease, NONCE.into(), false, |_| {})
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
        assert!(result
            .output
            .contains(if cancelled { "cancelled" } else { "timed out" }));
        assert!(borrowed
            .execute(
                "must-not-retry",
                Arc::new(AtomicBool::new(false)),
                Duration::from_secs(1)
            )
            .await
            .is_err());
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
    let borrowed = BorrowedTerminal::claim(
        backend.clone(),
        session,
        lease,
        NONCE.into(),
        false,
        move |lease| {
            changes.lock().unwrap().push(lease);
        },
    )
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
    let borrowed = BorrowedTerminal::claim(
        backend.clone(),
        session.clone(),
        lease,
        NONCE.into(),
        false,
        |_| {},
    )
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
