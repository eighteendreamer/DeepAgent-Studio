//! Local MCP processes: rmcp owns lifecycle and response correlation.
//! The host supplies bounded native IO and operating-system process ownership.
use crate::config::McpServerConfig;
use crate::protocol::{JsonRpcNotification, JsonRpcRequest, JsonRpcResponse};
use crate::transports::transport::{
    McpTransport, MCP_CANCELLED_BEFORE_DISPATCH, MCP_CANCELLED_UNKNOWN_OUTCOME,
};
use async_trait::async_trait;
use deepagent_core::error::{CoreError, Result};
use deepagent_core::redaction::{is_secret_key, scrub_secret_literals};
use deepagent_tools::ToolExecutionContext;
use std::collections::{HashMap, VecDeque};
use std::process::Stdio;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout};
use tokio::sync::Mutex;
#[path = "stdio_npx_cache.rs"]
mod npx_cache;
#[path = "stdio_sdk.rs"]
mod sdk_io;
#[path = "stdio_session.rs"]
mod session;
#[path = "stdio_state.rs"]
mod state;
#[cfg(windows)]
#[path = "stdio_windows_job.rs"]
mod windows_job;
use sdk_io::{Notifications, WireTransport};
use session::Session;
use state::*;
// Shared native process ownership for other stdio protocol clients (e.g. LSP).
#[cfg(windows)]
pub use windows_job::ProcessJob;
const STDERR_LIMIT: usize = 8 * 1024;
const MAX_PENDING_REQUESTS: usize = 1024;
const CANCELLATION_CLEANUP_TIMEOUT: Duration = Duration::from_millis(50);
// Runtime base only, not a heuristic over secret-looking names. Other variables
// (including proxy/CA configuration) require an explicit config.env entry.
// Adapted to this host from Codex's local MCP base environment; this is not an
// OS sandbox and does not restrict access to files belonging to the same user.
#[cfg(windows)]
const STDIO_BASE_ENV: &[&str] = &[
    "PATH",
    "PATHEXT",
    "SHELL",
    "COMSPEC",
    "SYSTEMROOT",
    "WINDIR",
    "SYSTEMDRIVE",
    "USERNAME",
    "USERDOMAIN",
    "USERPROFILE",
    "HOMEDRIVE",
    "HOMEPATH",
    "PROGRAMFILES",
    "PROGRAMFILES(X86)",
    "PROGRAMW6432",
    "PROGRAMDATA",
    "LOCALAPPDATA",
    "APPDATA",
    "TEMP",
    "TMP",
    "TMPDIR",
    "HOME",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "TERM",
    "TZ",
];
#[cfg(not(windows))]
const STDIO_BASE_ENV: &[&str] = &[
    "HOME",
    "LOGNAME",
    "PATH",
    "SHELL",
    "USER",
    "__CF_USER_TEXT_ENCODING",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "TERM",
    "TMPDIR",
    "TEMP",
    "TMP",
    "TZ",
];

#[derive(Clone, Debug)]
enum DispatchFailure {
    Connection(String),
    ResponseTooLarge {
        limit_bytes: usize,
        observed_bytes: usize,
    },
}

impl DispatchFailure {
    fn into_error(self) -> CoreError {
        match self {
            Self::Connection(reason) => CoreError::other(reason),
            Self::ResponseTooLarge {
                limit_bytes,
                observed_bytes,
            } => CoreError::McpResponseTooLarge {
                limit_bytes,
                observed_bytes,
            },
        }
    }
}

struct MessageWrite<'a> {
    ledger: &'a CallLedger,
    flushed: bool,
}
impl Drop for MessageWrite<'_> {
    fn drop(&mut self) {
        if !self.flushed {
            self.ledger
                .finish("MCP connection lost during message write");
        }
    }
}
struct StdioIo {
    ledger: Arc<CallLedger>,
    child: Mutex<Child>,
    #[cfg(windows)]
    process_job: windows_job::ProcessJob,
    stdin: Mutex<ChildStdin>,
    reader_task: tokio::task::JoinHandle<()>,
    stderr: Arc<StdMutex<VecDeque<u8>>>,
    stderr_task: Mutex<tokio::task::JoinHandle<()>>,
    secrets: Vec<String>,
    npx_cache: StdMutex<Option<npx_cache::NpxCache>>,
    installing: bool,
}
/// A local process with one official SDK service per physical connection.
pub struct StdioTransport {
    io: Arc<StdioIo>,
    session: Mutex<Session>,
    tool_changes: tokio::sync::watch::Sender<u64>,
}
impl StdioTransport {
    pub fn spawn(config: &McpServerConfig) -> Result<Self> {
        let response_limit = config.response_limit()?;
        let command = config
            .command
            .as_deref()
            .ok_or_else(|| CoreError::invalid("stdio transport requires 'command'"))?;

        let mut cmd = tokio::process::Command::new(command);
        cmd.args(&config.args)
            .env_clear()
            .envs(
                STDIO_BASE_ENV
                    .iter()
                    .filter_map(|name| std::env::var_os(name).map(|value| (*name, value))),
            )
            .envs(&config.env)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        tracing::debug!(
            policy = "runtime_base_and_config",
            explicit_variables = config.env.len(),
            "MCP stdio environment policy applied"
        );
        if let Some(cwd) = &config.cwd {
            cmd.current_dir(cwd);
        }
        let npx_cache = npx_cache::NpxCache::acquire(config)?;
        if let Some(cache) = &npx_cache {
            cmd.env("NPM_CONFIG_CACHE", cache.npm_path()?);
        }
        let installing = config.launches_npx()
            && !npx_cache
                .as_ref()
                .is_some_and(|cache| cache.is_completed_install());
        #[cfg(windows)]
        let (mut child, process_job) = windows_job::ProcessJob::spawn(&mut cmd).map_err(|e| {
            CoreError::other(format!(
                "failed to spawn contained MCP server '{command}': {e}"
            ))
        })?;
        #[cfg(not(windows))]
        let mut child = cmd.spawn().map_err(|e| {
            CoreError::other(format!("failed to spawn MCP server '{command}': {e}"))
        })?;

        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| CoreError::other("child stdin unavailable"))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| CoreError::other("child stdout unavailable"))?;
        let mut stderr_reader = child
            .stderr
            .take()
            .ok_or_else(|| CoreError::other("child stderr unavailable"))?;
        let stderr = Arc::new(StdMutex::new(VecDeque::new()));
        let captured = stderr.clone();
        // Drain continuously: a verbose server must not block on a full pipe.
        let stderr_task = tokio::spawn(async move {
            let mut chunk = [0u8; 2048];
            loop {
                match stderr_reader.read(&mut chunk).await {
                    Ok(0) | Err(_) => break,
                    Ok(count) => {
                        if let Ok(mut tail) = captured.lock() {
                            tail.extend(&chunk[..count]);
                            let excess = tail.len().saturating_sub(STDERR_LIMIT);
                            tail.drain(..excess);
                        }
                    }
                }
            }
        });
        let mut secrets: Vec<String> = std::env::vars()
            .chain(config.env.clone())
            .filter(|(key, value)| is_secret_key(key) && !value.is_empty())
            .map(|(_, value)| value)
            .collect();
        secrets.sort_by_key(|value| std::cmp::Reverse(value.len()));
        secrets.dedup();

        let ledger = Arc::new(CallLedger::default());
        let (outgoing, incoming) = tokio::sync::mpsc::channel(64);
        let (tool_changes, _) = tokio::sync::watch::channel(0);
        let reader_task = tokio::spawn(sdk_io::read_messages(
            stdout,
            ledger.clone(),
            response_limit,
            outgoing,
        ));
        let io = Arc::new(StdioIo {
            ledger,
            child: Mutex::new(child),
            #[cfg(windows)]
            process_job,
            stdin: Mutex::new(stdin),
            reader_task,
            stderr,
            stderr_task: Mutex::new(stderr_task),
            secrets,
            npx_cache: StdMutex::new(npx_cache),
            installing,
        });
        Ok(Self {
            io,
            tool_changes,
            session: Mutex::new(Session::new(incoming)),
        })
    }
}
impl StdioIo {
    async fn disconnect_error(&self, reason: &str, context: Option<&CallControl>) -> CoreError {
        let diagnostic = self.collect_disconnect_error(reason);
        match context {
            Some(context) => tokio::select! {
                biased;
                _ = context.cancelled() => CoreError::other(MCP_CANCELLED_UNKNOWN_OUTCOME),
                error = diagnostic => error,
            },
            None => diagnostic.await,
        }
    }

    async fn retire_response_limit(&self, error: CoreError) -> CoreError {
        // Reuse the existing owner/job teardown, without appending peer stderr
        // to a policy error. No waiting request may keep the poisoned pipe alive.
        if let Err(cleanup) = self.close().await {
            tracing::error!(%cleanup, "failed to close oversized MCP connection");
        }
        error
    }

    async fn collect_disconnect_error(&self, reason: &str) -> CoreError {
        let mut child = self.child.lock().await;
        let status = match child.try_wait() {
            Ok(Some(status)) => Some(status),
            Ok(None) => tokio::time::timeout(Duration::from_millis(200), child.wait())
                .await
                .ok()
                .and_then(|r| r.ok()),
            Err(_) => None,
        };
        drop(child);
        // Give the draining task a bounded chance to consume the final error.
        let mut task = self.stderr_task.lock().await;
        if !task.is_finished() {
            let _ = tokio::time::timeout(Duration::from_millis(200), &mut *task).await;
        }
        let bytes = self
            .stderr
            .lock()
            .map(|tail| tail.iter().copied().collect::<Vec<_>>())
            .unwrap_or_default();
        // A truncated head could start halfway through a credential. Discard
        // that fragment before redaction rather than exposing a token suffix.
        let bytes = if bytes.len() == STDERR_LIMIT {
            bytes
                .iter()
                .position(|byte| *byte == b'\n')
                .map(|pos| &bytes[pos + 1..])
                .unwrap_or(&[])
        } else {
            &bytes
        };
        let mut diagnostic = String::from_utf8_lossy(bytes).into_owned();
        for secret in &self.secrets {
            diagnostic = diagnostic.replace(secret, "<redacted>");
        }
        let diagnostic = scrub_secret_literals(diagnostic.trim());
        let status = status.map(|s| format!(" ({s})")).unwrap_or_default();
        CoreError::other(if diagnostic.is_empty() {
            format!("{reason}{status}")
        } else {
            format!("{reason}{status}; stderr: {diagnostic}")
        })
    }

    /// Return a cleanup deadline only when cancellation interrupted the flush.
    /// The same budget must then cover both completing this frame and notifying
    /// its peer. Never finish an incomplete write_all after cancellation.
    async fn write_message<T: serde::Serialize + Sync>(
        &self,
        message: &T,
        context: Option<&CallControl>,
    ) -> Result<Option<tokio::time::Instant>> {
        let mut line = serde_json::to_string(message)?;
        line.push('\n');
        let cancelled = async {
            match context {
                Some(context) => context.cancelled().await,
                None => std::future::pending::<()>().await,
            }
        };
        tokio::pin!(cancelled);
        let mut stdin = tokio::select! {
            biased;
            _ = &mut cancelled => return Err(CoreError::other(MCP_CANCELLED_BEFORE_DISPATCH)),
            stdin = self.stdin.lock() => stdin,
        };
        self.ledger.check_open()?;
        if context.is_some_and(CallControl::is_cancelled) {
            return Err(CoreError::other(MCP_CANCELLED_BEFORE_DISPATCH));
        }
        if let Some(control) = context {
            control.admit_write()?;
        }
        let mut write = MessageWrite {
            ledger: &self.ledger,
            flushed: false,
        };
        let result = tokio::select! {
            biased;
            _ = &mut cancelled => return Err(CoreError::other(MCP_CANCELLED_UNKNOWN_OUTCOME)),
            result = stdin.write_all(line.as_bytes()) => result,
        };
        if let Err(error) = result {
            self.ledger
                .finish("write to MCP server failed; connection lost");
            return Err(self
                .disconnect_error(&format!("write to MCP server failed: {error}"), context)
                .await);
        }
        let (result, deadline) = {
            if let Some(control) = context {
                control.set_phase(FLUSHING);
            }
            let flush = stdin.flush();
            tokio::pin!(flush);
            tokio::select! {
                biased;
                _ = &mut cancelled => {
                    // Windows pipes may have delivered the full frame while
                    // their blocking flush completion still needs polling.
                    // Retain this exact future instead of retiring it merely
                    // because cancellation won the outer select.
                    let deadline = tokio::time::Instant::now() + CANCELLATION_CLEANUP_TIMEOUT;
                    match tokio::time::timeout_at(deadline, &mut flush).await {
                        Ok(result) => (result, Some(deadline)),
                        Err(_) => {
                            tracing::debug!("MCP cancellation cleanup timed out during message flush");
                            return Err(CoreError::other(MCP_CANCELLED_UNKNOWN_OUTCOME));
                        }
                    }
                }
                result = &mut flush => (result, None),
            }
        };
        if let Err(error) = result {
            self.ledger
                .finish("flush to MCP server failed; connection lost");
            return Err(self
                .disconnect_error(&format!("flush to MCP server failed: {error}"), context)
                .await);
        }
        write.flushed = true;
        if let Some(control) = context {
            control.set_phase(FLUSHED);
        }
        Ok(deadline)
    }

    async fn close(&self) -> Result<()> {
        self.ledger.finish("MCP transport closed the connection");
        self.reader_task.abort();
        #[cfg(windows)]
        {
            self.process_job.shutdown().await.map_err(|error| {
                CoreError::other(format!("wait for owned MCP job shutdown: {error}"))
            })?;
        }
        let mut child = self.child.lock().await;
        let _ = child.start_kill();
        child
            .wait()
            .await
            .map_err(|e| CoreError::other(format!("wait for MCP server shutdown: {e}")))?;
        self.stderr_task.lock().await.abort();
        // Release/publish-or-discard only after the owned process tree has exited.
        let cache = self
            .npx_cache
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take();
        if let Some(cache) = cache {
            tokio::task::spawn_blocking(move || cache.finish())
                .await
                .map_err(|e| CoreError::other(format!("MCP npx cleanup task failed: {e}")))??;
        }
        Ok(())
    }
    fn terminate(&self) {
        self.ledger.finish("MCP transport closed the connection");
        self.reader_task.abort();
        #[cfg(windows)]
        if let Err(error) = self.process_job.terminate() {
            tracing::error!(%error, "failed to terminate owned MCP job");
        }
        if let Ok(mut child) = self.child.try_lock() {
            let _ = child.start_kill();
        }
    }
}
impl Drop for StdioIo {
    fn drop(&mut self) {
        self.terminate();
        self.stderr_task.get_mut().abort();
        let _ = self.child.get_mut().start_kill();
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn audit_out_of_order_concurrent_replies_reach_both_callers() {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("reordered-replies.cjs");
        std::fs::write(
            &script,
            r#"
const readline = require('node:readline');
const pending = [];
readline.createInterface({ input: process.stdin }).on('line', line => {
  pending.push(JSON.parse(line));
  if (pending.length === 2) {
    for (const request of [...pending].reverse()) {
      process.stdout.write(JSON.stringify({ jsonrpc: '2.0', id: request.id,
        result: { echoed: request.id } }) + '\n');
    }
  }
});
"#,
        )
        .unwrap();
        let config = McpServerConfig {
            response_limit_bytes: None,
            transport: None,
            command: Some("node".into()),
            args: vec![script.to_string_lossy().into_owned()],
            env: Default::default(),
            cwd: None,
            url: None,
            headers: Default::default(),
        };
        let transport = Arc::new(StdioTransport::spawn(&config).unwrap());
        let first = tokio::spawn({
            let transport = transport.clone();
            async move {
                tokio::time::timeout(
                    Duration::from_secs(5),
                    transport.send(&JsonRpcRequest::new(10, "ping", None)),
                )
                .await
            }
        });
        // Observe the first registered waiter before issuing the second
        // request. Both responses still have to reach their original callers.
        tokio::time::timeout(Duration::from_secs(2), async {
            loop {
                if !transport.io.ledger.pending.lock().unwrap().is_empty() {
                    break;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("first request must register its waiter");

        let second = tokio::time::timeout(
            Duration::from_secs(1),
            transport.send(&JsonRpcRequest::new(11, "ping", None)),
        )
        .await;
        let first = first.await.unwrap();
        transport.close().await.unwrap();
        eprintln!("audit MCP concurrent responses: first={first:?}, second={second:?}");
        assert!(
            matches!(first, Ok(Ok(response)) if response.id == 10)
                && matches!(second, Ok(Ok(response)) if response.id == 11),
            "a response for another pending ID must be delivered, not discarded"
        );
    }

    #[test]
    fn spawn_requires_command() {
        let cfg = McpServerConfig {
            response_limit_bytes: None,
            transport: Some(crate::config::TransportType::Stdio),
            command: None,
            args: vec![],
            env: Default::default(),
            cwd: None,
            url: None,
            headers: Default::default(),
        };
        assert!(StdioTransport::spawn(&cfg).is_err());
    }
}

#[cfg(test)]
#[path = "stdio_dispatch_tests.rs"]
mod dispatch_tests;
