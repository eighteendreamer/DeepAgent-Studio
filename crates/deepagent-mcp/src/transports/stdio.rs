//! The stdio MCP transport: spawn a local server process and speak
//! newline-delimited JSON-RPC 2.0 over its stdin/stdout.
//!
//! This is the most common MCP transport (npx-packaged servers, custom local
//! servers). A single reader dispatches stdout responses to pending requests by
//! id. Request waiters never own the reader. The child is terminated on
//! [`McpTransport::close`].

use std::collections::{HashMap, VecDeque};
use std::process::Stdio;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use async_trait::async_trait;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout};
use tokio::sync::{oneshot, Mutex};

use deepagent_core::error::{CoreError, Result};
use deepagent_core::redaction::{is_secret_key, scrub_secret_literals};
use deepagent_tools::ToolExecutionContext;

use crate::config::McpServerConfig;
use crate::protocol::{JsonRpcNotification, JsonRpcRequest, JsonRpcResponse};
use crate::transports::transport::{
    McpTransport, MCP_CANCELLED_BEFORE_DISPATCH, MCP_CANCELLED_UNKNOWN_OUTCOME,
};

#[cfg(windows)]
#[path = "stdio_windows_job.rs"]
mod windows_job;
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

type ResponseSender = oneshot::Sender<std::result::Result<JsonRpcResponse, DispatchFailure>>;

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

#[derive(Default)]
struct ResponseDispatcher {
    state: StdMutex<DispatchState>,
}

#[derive(Default)]
struct DispatchState {
    pending: HashMap<u64, PendingResponse>,
    terminal_error: Option<DispatchFailure>,
}

struct PendingResponse {
    sender: ResponseSender,
    identity: Arc<()>,
}

impl ResponseDispatcher {
    fn register(&self, id: u64, sender: ResponseSender) -> Result<PendingRequest<'_>> {
        let mut state = self.state.lock().expect("MCP dispatcher poisoned");
        if let Some(reason) = &state.terminal_error {
            return Err(reason.clone().into_error());
        }
        if state.pending.contains_key(&id) {
            return Err(CoreError::invalid("duplicate pending MCP request id"));
        }
        if state.pending.len() >= MAX_PENDING_REQUESTS {
            return Err(CoreError::invalid("MCP pending request limit exceeded"));
        }
        let identity = Arc::new(());
        state.pending.insert(
            id,
            PendingResponse {
                sender,
                identity: identity.clone(),
            },
        );
        Ok(PendingRequest {
            dispatcher: self,
            id,
            identity,
        })
    }

    fn check_open(&self) -> Result<()> {
        let state = self.state.lock().expect("MCP dispatcher poisoned");
        match &state.terminal_error {
            Some(reason) => Err(reason.clone().into_error()),
            None => Ok(()),
        }
    }

    fn deliver(&self, response: JsonRpcResponse) {
        let sender = self
            .state
            .lock()
            .expect("MCP dispatcher poisoned")
            .pending
            .remove(&response.id);
        if let Some(pending) = sender {
            let _ = pending.sender.send(Ok(response));
        }
        // Unknown and late ids are discarded, never buffered for a future request.
    }

    fn finish(&self, reason: &str) {
        self.finish_with_failure(DispatchFailure::Connection(reason.to_owned()));
    }

    fn finish_with_failure(&self, failure: DispatchFailure) {
        let pending = {
            let mut state = self.state.lock().expect("MCP dispatcher poisoned");
            if state.terminal_error.is_some() {
                return;
            }
            state.terminal_error = Some(failure.clone());
            std::mem::take(&mut state.pending)
        };
        for (_, pending) in pending {
            let _ = pending.sender.send(Err(failure.clone()));
        }
    }
}

/// Removing a waiter must also happen when its future is dropped by a caller's
/// timeout/abort, without spawning cleanup or cancelling other requests.
struct PendingRequest<'a> {
    dispatcher: &'a ResponseDispatcher,
    id: u64,
    identity: Arc<()>,
}

impl Drop for PendingRequest<'_> {
    fn drop(&mut self) {
        let mut state = self
            .dispatcher
            .state
            .lock()
            .expect("MCP dispatcher poisoned");
        if state
            .pending
            .get(&self.id)
            .is_some_and(|pending| Arc::ptr_eq(&pending.identity, &self.identity))
        {
            state.pending.remove(&self.id);
        }
    }
}

/// A partially written JSON line cannot be resumed by another request. Retire
/// this connection if a write future is dropped before write+flush completes.
struct MessageWrite<'a> {
    dispatcher: &'a ResponseDispatcher,
    flushed: bool,
}

impl Drop for MessageWrite<'_> {
    fn drop(&mut self) {
        if !self.flushed {
            self.dispatcher
                .finish("MCP connection lost during message write");
        }
    }
}

async fn dispatch_responses(
    stdout: ChildStdout,
    dispatcher: Arc<ResponseDispatcher>,
    limit: usize,
    tool_changes: tokio::sync::watch::Sender<u64>,
) {
    let mut reader = BufReader::new(stdout);
    loop {
        let mut line = Vec::new();
        let read = async {
            loop {
                let available = reader.fill_buf().await.map_err(|error| {
                    CoreError::other(format!("read from MCP server failed: {error}"))
                })?;
                if available.is_empty() {
                    return Ok(!line.is_empty());
                }
                let end = available.iter().position(|byte| *byte == b'\n');
                let count = end.map_or(available.len(), |end| end + 1);
                crate::response_budget::append(&mut line, &available[..count], limit)?;
                reader.consume(count);
                if end.is_some() {
                    return Ok(true);
                }
            }
        }
        .await;
        match read {
            Ok(false) => {
                dispatcher.finish("MCP server closed the connection");
                return;
            }
            Err(CoreError::McpResponseTooLarge {
                limit_bytes,
                observed_bytes,
            }) => {
                tracing::warn!(
                    limit_bytes,
                    observed_bytes,
                    "MCP stdout frame exceeds budget; connection isolated"
                );
                dispatcher.finish_with_failure(DispatchFailure::ResponseTooLarge {
                    limit_bytes,
                    observed_bytes,
                });
                return; // Never drain or resynchronize an untrusted partial frame.
            }
            Err(error) => {
                dispatcher.finish(&error.to_string());
                return;
            }
            Ok(true) => {
                let Ok(line) = String::from_utf8(line) else {
                    dispatcher.finish("read from MCP server failed: invalid UTF-8");
                    return;
                };
                // Preserve typed response decoding, including duplicate-field
                // rejection. Parsing responses through Value first would widen
                // the existing admission contract by collapsing duplicate keys.
                if let Ok(response) = serde_json::from_str::<JsonRpcResponse>(line.trim()) {
                    dispatcher.deliver(response);
                    continue;
                }
                let Ok(notification) = serde_json::from_str::<JsonRpcNotification>(line.trim())
                else {
                    continue;
                };
                let Ok(message) = serde_json::from_str::<serde_json::Value>(line.trim()) else {
                    continue;
                };
                if message.get("id").is_none()
                    && notification.jsonrpc == crate::protocol::JSONRPC_VERSION
                    && notification.method == "notifications/tools/list_changed"
                    && message.get("result").is_none()
                    && message.get("error").is_none()
                    && message
                        .get("params")
                        .is_none_or(serde_json::Value::is_object)
                {
                    // Reader never performs discovery or waits for a consumer.
                    // The signal conveys no server-provided payload/authority.
                    tool_changes.send_modify(|revision| *revision = revision.wrapping_add(1));
                }
            }
        }
    }
}

/// A stdio transport backed by a spawned child process.
pub struct StdioTransport {
    tool_changes: tokio::sync::watch::Sender<u64>,
    child: Mutex<Child>,
    #[cfg(windows)]
    process_job: windows_job::ProcessJob,
    stdin: Mutex<ChildStdin>,
    dispatcher: Arc<ResponseDispatcher>,
    reader_task: tokio::task::JoinHandle<()>,
    next_wire_id: AtomicU64,
    stderr: Arc<StdMutex<VecDeque<u8>>>,
    stderr_task: Mutex<tokio::task::JoinHandle<()>>,
    secrets: Vec<String>,
}

impl StdioTransport {
    /// Spawn the server described by `config` (must be a stdio config).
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

        let dispatcher = Arc::new(ResponseDispatcher::default());
        let (tool_changes, _) = tokio::sync::watch::channel(0);
        let reader_task = tokio::spawn(dispatch_responses(
            stdout,
            dispatcher.clone(),
            response_limit,
            tool_changes.clone(),
        ));
        Ok(Self {
            tool_changes,
            child: Mutex::new(child),
            #[cfg(windows)]
            process_job,
            stdin: Mutex::new(stdin),
            dispatcher,
            reader_task,
            next_wire_id: AtomicU64::new(1),
            stderr,
            stderr_task: Mutex::new(stderr_task),
            secrets,
        })
    }

    async fn disconnect_error(
        &self,
        reason: &str,
        context: Option<&ToolExecutionContext>,
    ) -> CoreError {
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

    async fn send_cancelled_notification(&self, request_id: u64, reason: &str) -> Result<()> {
        self.write_notification(
            "notifications/cancelled",
            Some(serde_json::json!({ "requestId": request_id, "reason": reason })),
        )
        .await
    }

    async fn notify_cancelled_bounded(&self, request_id: u64, deadline: tokio::time::Instant) {
        match tokio::time::timeout_at(
            deadline,
            self.send_cancelled_notification(request_id, "user requested cancellation"),
        )
        .await
        {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                tracing::debug!(%error, request_id, "could not send MCP cancellation notification")
            }
            Err(_) => tracing::debug!(request_id, "MCP cancellation notification write timed out"),
        }
    }

    /// Return a cleanup deadline only when cancellation interrupted the flush.
    /// The same budget must then cover both completing this frame and notifying
    /// its peer. Never finish an incomplete write_all after cancellation.
    async fn write_message<T: serde::Serialize + Sync>(
        &self,
        message: &T,
        context: Option<&ToolExecutionContext>,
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
        self.dispatcher.check_open()?;
        if context.is_some_and(ToolExecutionContext::is_cancelled) {
            return Err(CoreError::other(MCP_CANCELLED_BEFORE_DISPATCH));
        }
        let mut write = MessageWrite {
            dispatcher: &self.dispatcher,
            flushed: false,
        };
        let result = tokio::select! {
            biased;
            _ = &mut cancelled => return Err(CoreError::other(MCP_CANCELLED_UNKNOWN_OUTCOME)),
            result = stdin.write_all(line.as_bytes()) => result,
        };
        if let Err(error) = result {
            self.dispatcher
                .finish("write to MCP server failed; connection lost");
            return Err(self
                .disconnect_error(&format!("write to MCP server failed: {error}"), context)
                .await);
        }
        let (result, deadline) = {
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
            self.dispatcher
                .finish("flush to MCP server failed; connection lost");
            return Err(self
                .disconnect_error(&format!("flush to MCP server failed: {error}"), context)
                .await);
        }
        write.flushed = true;
        Ok(deadline)
    }

    async fn write_notification(
        &self,
        method: &str,
        params: Option<serde_json::Value>,
    ) -> Result<()> {
        self.write_message(&JsonRpcNotification::new(method, params), None)
            .await
            .map(|_| ())
    }

    async fn send_request(
        &self,
        request: &JsonRpcRequest,
        context: ToolExecutionContext,
    ) -> Result<JsonRpcResponse> {
        if context.is_cancelled() {
            return Err(CoreError::other(MCP_CANCELLED_BEFORE_DISPATCH));
        }
        // Different clients (including reconnect initialization) can share a
        // transport. Allocate ids per connection so a late response cannot
        // satisfy a new caller that reused a client-local id.
        // Keep checked allocation compatible with Rust 1.88 while avoiding
        // fetch_update, which is deprecated on newer toolchains.
        let mut wire_id = self.next_wire_id.load(Ordering::Relaxed);
        loop {
            let next = wire_id
                .checked_add(1)
                .ok_or_else(|| CoreError::other("MCP request id space exhausted"))?;
            match self.next_wire_id.compare_exchange_weak(
                wire_id,
                next,
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => break,
                Err(current) => wire_id = current,
            }
        }
        let mut wire_request = request.clone();
        wire_request.id = wire_id;
        tracing::trace!(
            request_id = request.id,
            wire_id,
            "MCP stdio request correlation"
        );
        let (sender, receiver) = oneshot::channel();
        let pending = match self.dispatcher.register(wire_id, sender) {
            Ok(pending) => pending,
            Err(CoreError::Other(reason)) => {
                return Err(self.disconnect_error(&reason, None).await)
            }
            Err(error @ CoreError::McpResponseTooLarge { .. }) => {
                return Err(self.retire_response_limit(error).await)
            }
            Err(error) => return Err(error),
        };
        let cleanup_deadline = match self.write_message(&wire_request, Some(&context)).await {
            Err(error @ CoreError::McpResponseTooLarge { .. }) => {
                return Err(self.retire_response_limit(error).await)
            }
            result => result?,
        };
        let deadline = match cleanup_deadline {
            Some(deadline) => deadline,
            None => tokio::select! {
                biased;
                _ = context.cancelled() => tokio::time::Instant::now() + CANCELLATION_CLEANUP_TIMEOUT,
                response = receiver => {
                    return match response {
                        Ok(Ok(mut response)) => {
                            response.id = request.id;
                            Ok(response)
                        }
                        Ok(Err(DispatchFailure::Connection(reason))) => Err(self.disconnect_error(&reason, Some(&context)).await),
                        Ok(Err(failure)) => Err(self.retire_response_limit(failure.into_error()).await),
                        Err(_) => Err(CoreError::other(
                            "MCP response dispatcher closed the connection",
                        )),
                    };
                },
            },
        };
        drop(pending);
        // Only a fully flushed frame reaches this boundary. A queued request
        // was never issued; a partial/stalled/aborted frame retires the stream.
        self.notify_cancelled_bounded(wire_id, deadline).await;
        Err(CoreError::other(MCP_CANCELLED_UNKNOWN_OUTCOME))
    }
}

impl Drop for StdioTransport {
    fn drop(&mut self) {
        self.dispatcher
            .finish("MCP transport closed the connection");
        self.reader_task.abort();
        self.stderr_task.get_mut().abort();
        #[cfg(windows)]
        if let Err(error) = self.process_job.terminate() {
            tracing::error!(%error, "failed to terminate owned MCP job on drop");
        }
        // Dropping the last client during cancellation or config replacement
        // must not orphan its child process.
        let _ = self.child.get_mut().start_kill();
    }
}

#[async_trait]
impl McpTransport for StdioTransport {
    fn tool_list_changes(&self) -> Option<tokio::sync::watch::Receiver<u64>> {
        Some(self.tool_changes.subscribe())
    }

    async fn send(&self, request: &JsonRpcRequest) -> Result<JsonRpcResponse> {
        self.send_request(request, ToolExecutionContext::default())
            .await
    }

    async fn send_with_context(
        &self,
        request: &JsonRpcRequest,
        context: ToolExecutionContext,
    ) -> Result<JsonRpcResponse> {
        self.send_request(request, context).await
    }

    async fn notify(&self, method: &str, params: Option<serde_json::Value>) -> Result<()> {
        self.write_notification(method, params).await
    }

    async fn close(&self) -> Result<()> {
        self.dispatcher
            .finish("MCP transport closed the connection");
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
        Ok(())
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
                if !transport
                    .dispatcher
                    .state
                    .lock()
                    .unwrap()
                    .pending
                    .is_empty()
                {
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
