//! Opt-in production SSH backend + real Bash acceptance, entirely on loopback.
//! The fixture acknowledges a PTY and emulates CR line discipline over pipes;
//! real remote PTY / desktop / model acceptance is a separate check.

use deepagent_ssh::{CreateSshConnectionRequest, SshService, SshTerminalSessionBackend};
use deepagent_terminal::{
    BorrowedTerminal, TerminalInputHolder, TerminalInputLease, TerminalOpenRequest,
    TerminalSession, TerminalSessionBackend, TerminalTarget,
};
use russh::server::{self, Auth, Msg, Session};
use russh::{Channel, ChannelId};
use std::collections::HashMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::task::JoinSet;

struct ShellServer {
    channels: HashMap<ChannelId, Channel<Msg>>,
    tasks: JoinSet<()>,
    bash: String,
    home: String,
}

impl server::Handler for ShellServer {
    type Error = russh::Error;
    async fn auth_password(&mut self, _: &str, _: &str) -> Result<Auth, Self::Error> {
        Ok(Auth::Accept)
    }
    async fn channel_open_session(
        &mut self,
        channel: Channel<Msg>,
        reply: server::ChannelOpenHandle,
        _: &mut Session,
    ) -> Result<(), Self::Error> {
        self.channels.insert(channel.id(), channel);
        reply.accept().await;
        Ok(())
    }
    async fn pty_request(
        &mut self,
        channel: ChannelId,
        _: &str,
        _: u32,
        _: u32,
        _: u32,
        _: u32,
        _: &[(russh::Pty, u32)],
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.channel_success(channel)?;
        Ok(())
    }
    async fn shell_request(
        &mut self,
        id: ChannelId,
        session: &mut Session,
    ) -> Result<(), Self::Error> {
        session.channel_success(id)?;
        let channel = self.channels.remove(&id).unwrap();
        let bash = self.bash.clone();
        let home = self.home.clone();
        self.tasks.spawn(async move {
            let (mut reader, writer) = channel.split();
            let mut command = tokio::process::Command::new(&bash);
            command.args(["--noprofile", "--norc", "-c", "exec \"$0\" --noprofile --norc -i 2>&1", &bash])
                .env("HOME", home).env("HISTFILE", "/dev/null").env("TERM", "dumb")
                .env_remove("BASH_ENV").env_remove("ENV")
                .stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).kill_on_drop(true);
            #[cfg(windows)] command.creation_flags(0x08000000);
            let mut child = command.spawn().expect("fixture Bash");
            let mut input = child.stdin.take().unwrap(); let mut output = child.stdout.take().unwrap();
            let mut buffer = [0; 4096];
            loop {
                tokio::select! {
                    read = output.read(&mut buffer) => match read {
                        Ok(0) | Err(_) => break,
                        Ok(count) => if writer.data(&buffer[..count]).await.is_err() { break; },
                    },
                    message = reader.wait() => match message {
                        Some(russh::ChannelMsg::Data { data }) => {
                            let normalized = data.iter().map(|byte| if *byte == b'\r' { b'\n' } else { *byte }).collect::<Vec<_>>();
                            if input.write_all(&normalized).await.is_err() { break; }
                        }
                        Some(russh::ChannelMsg::Close) | None => break,
                        _ => {},
                    }
                }
            }
            let _ = child.kill().await; let _ = writer.close().await;
        });
        Ok(())
    }
}

async fn wait_output(
    backend: &SshTerminalSessionBackend,
    session: &TerminalSession,
    cursor: &mut u64,
    needle: &str,
) {
    tokio::time::timeout(Duration::from_secs(10), async {
        let mut bytes = Vec::new();
        loop {
            let chunk = backend.read(session, *cursor).await.unwrap();
            *cursor = chunk.cursor;
            bytes.extend(chunk.data);
            if bytes
                .windows(needle.len())
                .any(|part| part == needle.as_bytes())
            {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("real Bash must reach a prompt");
}

#[tokio::test]
#[ignore = "set DA_TEST_BASH to an installed Bash; loopback only, no shell integration"]
async fn real_bash_shares_persistent_input_output_without_shell_integration() {
    tokio::time::timeout(Duration::from_secs(30), async {
        let bash = std::env::var("DA_TEST_BASH").unwrap();
        let data = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap(); let address = listener.local_addr().unwrap();
        let key = russh::keys::PrivateKey::random(&mut rand::rng(), russh::keys::Algorithm::Ed25519).unwrap();
        let trust = data.path().join("known_hosts");
        std::fs::write(&trust, format!("[127.0.0.1]:{} {}\n", address.port(), key.public_key().to_openssh().unwrap())).unwrap();
        let config = Arc::new(server::Config { keys: vec![key], auth_rejection_time_initial: Some(Duration::ZERO), ..Default::default() });
        let home = data.path().to_string_lossy().into_owned();
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let handler = ShellServer { channels: HashMap::new(), tasks: JoinSet::new(), bash, home };
            if let Ok(session) = server::run_stream(config, stream, handler).await { let _ = session.await; }
        });
        let service = Arc::new(SshService::new(data.path().into()));
        let request: CreateSshConnectionRequest = serde_json::from_value(serde_json::json!({
            "name":"loopback-bash-only", "host":"127.0.0.1", "port":address.port(), "username":"fixture",
            "auth_type":"password", "password":"fixture-only", "known_hosts_path":trust,
        })).unwrap();
        let connection = service.create_connection(request).await.unwrap();
        service.connect(&connection.id).await.unwrap();
        let backend = Arc::new(SshTerminalSessionBackend::for_service(service.clone(), None));
        let (session, user) = backend.open(TerminalOpenRequest { target: TerminalTarget::Ssh { connection_id: connection.id.clone() }, run_id: "ui-terminal:fixture".into(), cwd: String::new(), cols: 100, rows: 30, initial_holder: TerminalInputHolder::User }).await.unwrap();
        let mut cursor = 0;
        backend.write(&session, &user, b"cd /tmp; export DA_FIXTURE_ACTIVE=activated; alias up='printf \"fixture-up:%s:%s\\n\" \"$PWD\" \"$DA_FIXTURE_ACTIVE\"'; printf fixture-user-ready\r").await.unwrap();
        wait_output(&backend, &session, &mut cursor, "fixture-user-ready").await;
        let offered = backend.release(&session, &user, TerminalInputHolder::Runtime).await.unwrap();
        let leases = Arc::new(Mutex::new(Vec::<TerminalInputLease>::new())); let changes = leases.clone();
        let borrowed = BorrowedTerminal::claim(backend.clone(), session.clone(), offered, false, move |lease| { changes.lock().unwrap().push(lease); }).await.unwrap();
        let result = borrowed.execute("up", Arc::new(AtomicBool::new(false)), Duration::from_secs(5)).await.unwrap();
        assert_eq!(result.exit_code, None);
        assert!(result.output.contains("fixture-up:/tmp:activated"), "{}", result.output);
        let failure = borrowed.execute("printf stdout; printf stderr >&2; (exit 7)", Arc::new(AtomicBool::new(false)), Duration::from_secs(5)).await.unwrap();
        assert_eq!(failure.exit_code, None); assert!(failure.output.contains("stdoutstderr"));
        let pending = borrowed.execute("sleep 1.4; printf 'late-%s' server-output", Arc::new(AtomicBool::new(false)), Duration::from_secs(5)).await.unwrap();
        assert!(!pending.output.contains("late-server-output"));
        let later = borrowed.read(Arc::new(AtomicBool::new(false)), Duration::from_secs(5)).await.unwrap();
        let mut late_output = later.output;
        tokio::time::timeout(Duration::from_secs(5), async {
            while !late_output.contains("late-server-output") {
                late_output.push_str(&borrowed.read(Arc::new(AtomicBool::new(false)), Duration::from_secs(1)).await.unwrap().output);
            }
        }).await.expect("later output remains readable without resubmission");
        borrowed.execute("read -r reply; printf 'answer:%s' \"$reply\"", Arc::new(AtomicBool::new(false)), Duration::from_millis(100)).await.unwrap();
        let answer = borrowed.input(b"hello\r", Arc::new(AtomicBool::new(false)), Duration::from_secs(2)).await.unwrap();
        assert!(answer.output.contains("answer:hello"));
        borrowed.restore().await.unwrap();
        let restored = leases.lock().unwrap().last().unwrap().clone();
        assert_eq!(restored.holder, TerminalInputHolder::User);
        let mut visible = Vec::new(); let mut read_cursor = 0;
        loop { let chunk = backend.read(&session, read_cursor).await.unwrap(); read_cursor = chunk.cursor; if chunk.data.is_empty() { break; } visible.extend(chunk.data); }
        let visible = String::from_utf8_lossy(&visible);
        assert_eq!(visible.matches("fixture-up:/tmp:activated").count(), 1);
        assert!(!visible.contains("base64 -d"));
        assert!(!visible.contains("777;deepagent"));
        assert!(backend.recovery_status(&session).await.unwrap().available);
        backend.close(&session, &restored).await.unwrap(); service.disconnect(&connection.id).await.unwrap(); server.abort();
    }).await.expect("loopback acceptance must be bounded");
}
