//! Native lifecycle adapter over the original SSH terminal backend and durable leases.
//! It owns UI workers, never a PTY implementation, byte store or ownership registry.
mod controls;
mod output;
#[cfg(test)]
mod tests;

use async_channel::{Receiver, Sender};
use deepagent_ssh::{SshService, SshTerminalSessionBackend};
use deepagent_terminal::{
    TerminalInputHolder, TerminalInputLease, TerminalOpenRequest, TerminalReadChunk,
    TerminalSession, TerminalSessionBackend, TerminalTarget,
};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
use std::time::Duration;
use tokio_util::{sync::CancellationToken, task::TaskTracker};

pub const INPUT_BATCH: usize = 64 * 1024;
pub const INPUT_QUEUE: usize = 256 * 1024;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Starting,
    Running,
    Locked,
    ControlLost,
    Exited,
    Failed,
    Closed,
}
pub enum Event {
    Started(TerminalSession),
    State(State, Option<String>),
    Output(TerminalReadChunk, Sender<Result<(), String>>),
}
pub enum Command {
    Write(Input),
    Resize(u16, u16),
    Lock(String),
    Unlock(String),
    Takeover,
}
pub struct Input {
    bytes: Vec<u8>,
    budget: Arc<AtomicUsize>,
}
impl Drop for Input {
    fn drop(&mut self) {
        self.budget.fetch_sub(self.bytes.len(), Ordering::AcqRel);
    }
}
fn reserve(bytes: Vec<u8>, budget: &Arc<AtomicUsize>, limit: usize) -> Result<Input, String> {
    if bytes.len() > limit {
        return Err("终端输入超过当前批次上限".into());
    }
    budget
        .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
            n.checked_add(bytes.len()).filter(|n| *n <= INPUT_QUEUE)
        })
        .map_err(|_| "终端输入队列超过 256 KiB，请稍后重试".to_string())?;
    Ok(Input {
        bytes,
        budget: budget.clone(),
    })
}
pub struct Client {
    commands: Sender<Command>,
    budget: Arc<AtomicUsize>,
    stop: CancellationToken,
}
impl Client {
    pub fn write(&self, bytes: Vec<u8>) -> Result<(), String> {
        self.command(Command::Write(reserve(bytes, &self.budget, INPUT_BATCH)?))
    }
    pub fn paste(&self, bytes: Vec<u8>) -> Result<(), String> {
        self.command(Command::Write(reserve(bytes, &self.budget, INPUT_QUEUE)?))
    }
    pub fn command(&self, command: Command) -> Result<(), String> {
        if matches!(&command,Command::Lock(p)|Command::Unlock(p) if p.len()>1024) {
            return Err("终端锁密码最多 1024 字节".into());
        }
        if self.stop.is_cancelled() {
            return Err("终端已关闭".into());
        }
        self.commands
            .try_send(command)
            .map_err(|_| "终端操作队列忙或会话已结束".into())
    }
    pub fn close(&self) {
        self.stop.cancel();
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        self.close();
    }
}

pub struct NativeTerminals {
    pub backend: Arc<SshTerminalSessionBackend>,
    ssh: Arc<SshService>,
    stop: CancellationToken,
    tasks: TaskTracker,
}
impl NativeTerminals {
    pub fn new(
        ssh: Arc<SshService>,
        db: Arc<deepagent_persistence::Database>,
    ) -> Result<Self, String> {
        let store = deepagent_app_core::SqliteTerminalLeaseStore::new(
            db,
            deepagent_app_core::terminal_service::DEFAULT_TERMINAL_LEASE_TTL_MS,
        )
        .map_err(|e| e.to_string())?;
        Ok(Self {
            backend: Arc::new(SshTerminalSessionBackend::for_service(
                ssh.clone(),
                Some(Arc::new(store)),
            )),
            ssh,
            stop: CancellationToken::new(),
            tasks: TaskTracker::new(),
        })
    }
    pub fn start(
        &self,
        runtime: &tokio::runtime::Runtime,
        id: String,
        generation: u64,
        cols: u16,
        rows: u16,
    ) -> (Client, Receiver<Event>) {
        self.start_at(runtime, id, generation, String::new(), (cols, rows))
    }
    pub fn start_at(
        &self,
        runtime: &tokio::runtime::Runtime,
        id: String,
        generation: u64,
        cwd: String,
        size: (u16, u16),
    ) -> (Client, Receiver<Event>) {
        let (send, events) = async_channel::bounded(2);
        let (commands, receive) = async_channel::bounded(64);
        let budget = Arc::new(AtomicUsize::new(0));
        let stop = self.stop.child_token();
        let backend = self.backend.clone();
        let ssh = self.ssh.clone();
        let token = stop.clone();
        let _enter = runtime.enter();
        self.tasks.spawn(async move {
            if token.is_cancelled() {
                return;
            }
            let result = open(&ssh, &*backend, id, generation, cwd, size).await;
            match result {
                Ok((session, lease)) => {
                    controls::run(
                        controls::Owner {
                            backend,
                            session,
                            lease,
                        },
                        receive,
                        send,
                        token,
                        Duration::from_secs(60),
                    )
                    .await
                }
                Err(error) => {
                    let _ = send.try_send(Event::State(State::Failed, Some(error)));
                }
            }
        });
        (
            Client {
                commands,
                budget,
                stop,
            },
            events,
        )
    }
    pub async fn shutdown(&self) {
        self.stop.cancel();
        self.tasks.close();
        self.tasks.wait().await;
    }
}
async fn open(
    ssh: &SshService,
    backend: &dyn TerminalSessionBackend,
    id: String,
    generation: u64,
    cwd: String,
    (cols, rows): (u16, u16),
) -> Result<(TerminalSession, TerminalInputLease), String> {
    let details = ssh
        .connection_details(&id)
        .await
        .map_err(|e| e.to_string())?;
    if details.transport_generation != generation {
        return Err("SSH 连接已更换，请重新打开终端".into());
    }
    let result = backend
        .open(TerminalOpenRequest {
            target: TerminalTarget::Ssh { connection_id: id },
            run_id: format!("native-remote-{}", uuid_run()),
            cwd,
            cols,
            rows,
            initial_holder: TerminalInputHolder::User,
        })
        .await
        .map_err(|e| e.to_string())?;
    if result.0.connection_generation != Some(generation) {
        backend
            .close(&result.0, &result.1)
            .await
            .map_err(|e| format!("连接已更换；清理终端失败：{e}"))?;
        return Err("SSH 连接已更换，请重新打开终端".into());
    }
    Ok(result)
}
fn uuid_run() -> String {
    // Process-local UI identity only; the original backend issues session/lease UUIDs.
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    format!(
        "{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}
async fn status(
    send: &Sender<Event>,
    state: State,
    error: Option<String>,
    stop: &CancellationToken,
) {
    tokio::select! {_=stop.cancelled()=>{},_=send.send(Event::State(state,error))=>{}}
}
