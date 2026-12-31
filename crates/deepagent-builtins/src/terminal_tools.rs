//! Model adapters over the existing PTY backend and input leases. Inspired by
//! Codex unified_exec: bounded reads return an opaque handle while work runs.
//! This owns only run-scoped handles, never another process or output store.
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use deepagent_core::{CoreError, Result};
use deepagent_terminal::{
    TerminalInputHolder, TerminalInputLease, TerminalOpenRequest, TerminalSession,
    TerminalSessionBackend, TerminalTarget,
};
use deepagent_tools::{
    PermissionSet, RiskLevel, Tool, ToolDescriptor, ToolExecutionContext, ToolOutput,
};
use serde_json::{json, Value};

use crate::WorkspaceRoot;

const MAX_SESSIONS: usize = 16;
const MAX_OUTPUT: usize = 64 * 1024;
// Renew well before the 30-minute durable lease expires, even when no
// model call is polling the command. Never take over a lost lease.
const LEASE_RENEW_INTERVAL: Duration = Duration::from_secs(10 * 60);

/// A pending open may outlive its caller (native spawn is not abortable).
/// The handoff owns cleanup even if a oneshot payload is never received.
struct Opened {
    backend: Arc<dyn TerminalSessionBackend>,
    resource: Option<(TerminalSession, TerminalInputLease)>,
    slot: Option<tokio::sync::OwnedSemaphorePermit>,
    mutation: Option<deepagent_workspace::GitContextMutation>,
}
impl Drop for Opened {
    fn drop(&mut self) {
        if let Some((session, lease)) = self.resource.take() {
            let backend = self.backend.clone();
            let slot = self.slot.take();
            let mutation = self.mutation.take();
            tokio::spawn(async move {
                let _slot = slot;
                let _mutation = mutation;
                if let Err(error) = backend.close(&session, &lease).await {
                    tracing::warn!(%error,"unpublished terminal cleanup failed");
                }
            });
        }
    }
}

struct Owned {
    session: TerminalSession,
    lease: TerminalInputLease,
    cwd: String,
    cursor: u64,
    closed: bool,
    done: tokio_util::sync::CancellationToken,
    slot: Option<tokio::sync::OwnedSemaphorePermit>,
    mutation: Option<deepagent_workspace::GitContextMutation>,
}

struct Handles {
    backend: Arc<dyn TerminalSessionBackend>,
    root: WorkspaceRoot,
    run: String,
    entries: Mutex<HashMap<String, Arc<tokio::sync::Mutex<Owned>>>>,
    slots: Arc<tokio::sync::Semaphore>,
}

impl Drop for Handles {
    fn drop(&mut self) {
        let entries = std::mem::take(self.entries.get_mut().unwrap_or_else(|e| e.into_inner()));
        if entries.is_empty() {
            return;
        }
        let backend = self.backend.clone();
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                for entry in entries.into_values() {
                    let mut owned = entry.lock().await;
                    if let Err(error) = close(&backend, &mut owned).await {
                        tracing::warn!(%error, "terminal tool teardown failed");
                    }
                }
            });
        } else {
            tracing::warn!("terminal tool teardown requires its host runtime; backend retains final process ownership");
        }
    }
}

async fn close(backend: &Arc<dyn TerminalSessionBackend>, owned: &mut Owned) -> Result<()> {
    if !owned.closed {
        backend
            .close(&owned.session, &owned.lease)
            .await
            .map_err(|e| CoreError::other(format!("terminal close failed: {e}")))?;
        owned.closed = true;
        owned.slot.take();
        owned.mutation.take();
        owned.done.cancel();
    }
    Ok(())
}

#[derive(Clone, Copy)]
enum Operation {
    Execute,
    Read,
    Input,
    Stop,
}

struct TerminalTool {
    handles: Arc<Handles>,
    operation: Operation,
}

/// Register these adapters only when the selected execution backend supports
/// command sessions. All adapters share one run scope and keep lease tokens private.
pub fn terminal_tools(
    backend: Arc<dyn TerminalSessionBackend>,
    root: WorkspaceRoot,
    run: impl Into<String>,
) -> Vec<Arc<dyn Tool>> {
    let handles = Arc::new(Handles {
        backend,
        root,
        run: run.into(),
        entries: Mutex::new(HashMap::new()),
        slots: Arc::new(tokio::sync::Semaphore::new(MAX_SESSIONS)),
    });
    [
        Operation::Execute,
        Operation::Read,
        Operation::Input,
        Operation::Stop,
    ]
    .into_iter()
    .map(|operation| {
        Arc::new(TerminalTool {
            handles: handles.clone(),
            operation,
        }) as Arc<dyn Tool>
    })
    .collect()
}

fn number(args: &Value, key: &str, default: u64, min: u64, max: u64) -> Result<u64> {
    match args.get(key) {
        None => Ok(default),
        Some(value) => value
            .as_u64()
            .filter(|value| (min..=max).contains(value))
            .ok_or_else(|| {
                CoreError::invalid(format!("{key} must be an integer between {min} and {max}"))
            }),
    }
}

#[async_trait]
impl Tool for TerminalTool {
    fn descriptor(&self) -> ToolDescriptor {
        let (name, description, properties, required, risk) = match self.operation {
            Operation::Execute => ("exec_command", "Use for long builds, tests and interactive commands. Run one approved command in a leased PTY under the selected backend. yield_time_ms limits this read only. If session_id is returned, continue with read_process or write_stdin instead of restarting the command. Use stop_process to close.",
                json!({"command":{"type":"string","minLength":1},"workdir":{"type":"string"},"yield_time_ms":{"type":"integer","minimum":0,"maximum":30000},"max_output_bytes":{"type":"integer","minimum":128,"maximum":65536}}), vec!["command"], RiskLevel::Medium),
            Operation::Input => ("write_stdin", "Poll a run-local command session or send characters to its stdin. Empty chars only reads; input is arbitrary execution and requires the existing approval policy. Never use this for a different run's handle.",
                json!({"session_id":{"type":"string"},"chars":{"type":"string","maxLength":65536},"yield_time_ms":{"type":"integer","minimum":0,"maximum":30000},"max_output_bytes":{"type":"integer","minimum":128,"maximum":65536}}), vec!["session_id"], RiskLevel::High),
            Operation::Read => ("read_process", "Read bounded output from this run's command session, without sending input. Reports cursor, truncation, EOF and the final exit code. Use write_stdin only when input is needed.",
                json!({"session_id":{"type":"string"},"yield_time_ms":{"type":"integer","minimum":0,"maximum":30000},"max_output_bytes":{"type":"integer","minimum":128,"maximum":65536}}), vec!["session_id"], RiskLevel::Safe),
            Operation::Stop => ("stop_process", "Close a command session owned by this run and release its PTY/input lease. Cannot stop a user terminal or another run.",
                json!({"session_id":{"type":"string"}}), vec!["session_id"], RiskLevel::Medium),
        };
        ToolDescriptor {
            name: name.into(),
            description: description.into(),
            parameters: json!({"type":"object","properties":properties,"required":required,"additionalProperties":false}),
            risk,
            required_permissions: PermissionSet::from_iter_perms([
                deepagent_tools::Permission::ShellSafe,
            ]),
        }
    }

    fn is_concurrency_safe(&self, _: &Value) -> bool {
        false
    }

    async fn invoke(&self, args: Value) -> Result<ToolOutput> {
        self.invoke_with_context(args, ToolExecutionContext::default())
            .await
    }

    async fn invoke_with_context(
        &self,
        args: Value,
        context: ToolExecutionContext,
    ) -> Result<ToolOutput> {
        if context.is_cancelled() {
            return Err(CoreError::other("terminal operation cancelled"));
        }
        if args.get("chars").is_some()
            && (!matches!(self.operation, Operation::Input) || !args["chars"].is_string())
        {
            return Err(CoreError::invalid(
                "chars is a string accepted only by write_stdin",
            ));
        }
        let wait = Duration::from_millis(number(&args, "yield_time_ms", 1000, 0, 30000)?)
            .min(context.timeout());
        let budget = number(&args, "max_output_bytes", 8192, 128, MAX_OUTPUT as u64)? as usize;
        let (id, entry) = match self.operation {
            Operation::Execute => self.handles.open(&args, &context).await?,
            _ => {
                let id = args
                    .get("session_id")
                    .and_then(Value::as_str)
                    .ok_or_else(|| CoreError::invalid("session_id required"))?;
                let entry = self
                    .handles
                    .entries
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get(id)
                    .cloned()
                    .ok_or_else(|| CoreError::invalid("unknown or foreign terminal session"))?;
                (id.to_string(), entry)
            }
        };
        let mut owned = entry.lock().await;
        if owned.closed {
            return Err(CoreError::invalid("terminal session already closed"));
        }
        if matches!(self.operation, Operation::Stop) {
            close(&self.handles.backend, &mut owned).await?;
            self.handles
                .entries
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id);
            return Ok(ToolOutput::success(json!({"stopped":true})));
        }
        if let Some(chars) = args
            .get("chars")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
        {
            if chars.len() > MAX_OUTPUT {
                return Err(CoreError::invalid("terminal input exceeds limit"));
            }
            self.handles
                .backend
                .write(&owned.session, &owned.lease, chars.as_bytes())
                .await
                .map_err(|e| CoreError::other(e.to_string()))?;
        }
        let chunk = self
            .handles
            .read_output(&id, &mut owned, &context, wait)
            .await?;
        let start = chunk
            .cursor
            .checked_sub(chunk.data.len() as u64)
            .ok_or_else(|| CoreError::invalid("invalid backend cursor"))?;
        let mut length = chunk.data.len().min(budget);
        while length < chunk.data.len() && length > 0 && chunk.data[length] & 0xc0 == 0x80 {
            length -= 1;
        }
        if !chunk.eof || length < chunk.data.len() {
            if let Err(error) = std::str::from_utf8(&chunk.data[..length]) {
                if error.error_len().is_none() {
                    // ConPTY reads may end midway through a UTF-8 codepoint.
                    // Leave that suffix in backend history for the next read.
                    length = error.valid_up_to();
                }
            }
        }
        owned.cursor = start + length as u64;
        let eof = chunk.eof && length == chunk.data.len();
        let exit_code = if eof {
            let status = self.handles.backend.exit_code(&owned.session).await;
            close(&self.handles.backend, &mut owned).await?;
            self.handles
                .entries
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .remove(&id);
            status.map_err(|e| CoreError::other(format!("terminal exit status failed: {e}")))?
        } else {
            None
        };
        let mut result = ToolOutput::success(json!({
            "session_id": if eof { None } else { Some(&id) },
            "output": String::from_utf8_lossy(&chunk.data[..length]),
            "cursor": owned.cursor,
            "truncated": chunk.truncated || length < chunk.data.len(),
            "eof": eof,
            "exit_code": exit_code,
            "execution": {
                "backend": owned.session.backend.clone(),
                "cwd": owned.cwd.clone(),
                "session_id": if eof { None } else { Some(&id) },
                "environment_policy": "terminal_overlay",
            },
        }));
        result.ok = !matches!(exit_code, Some(code) if code != 0);
        Ok(result)
    }
}

impl Handles {
    async fn open(
        self: &Arc<Self>,
        args: &Value,
        context: &ToolExecutionContext,
    ) -> Result<(String, Arc<tokio::sync::Mutex<Owned>>)> {
        let command = args
            .get("command")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| CoreError::invalid("command is required"))?;
        let cwd = self
            .root
            .resolve_read(args.get("workdir").and_then(Value::as_str).unwrap_or("."))?;
        if !cwd.is_dir() {
            return Err(CoreError::invalid("workdir is not a directory"));
        }
        let id = deepagent_core::id::EventId::new().to_string();
        let slot = self.slots.clone().try_acquire_owned().map_err(|_| {
            CoreError::invalid("terminal session limit reached; stop an existing session")
        })?;
        let request = TerminalOpenRequest {
            target: TerminalTarget::Local,
            run_id: self.run.clone(),
            cwd: cwd.to_string_lossy().into(),
            cols: 120,
            rows: 30,
            initial_holder: TerminalInputHolder::Runtime,
        };
        let command = command.to_owned();
        let backend = self.backend.clone();
        let (send, receive) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            // Same cache invalidation boundary as bash; arbitrary commands can
            // change another workspace. Keep the guard until process cleanup.
            let mutation = deepagent_workspace::GitContextMutation::all_workspaces();
            let result = backend
                .open_command(request, &command)
                .await
                .map(|resource| Opened {
                    backend: backend.clone(),
                    resource: Some(resource),
                    slot: Some(slot),
                    mutation: Some(mutation),
                });
            let _ = send.send(result);
        });
        let mut opened = tokio::select! {
            result=receive=>result.map_err(|e|CoreError::other(format!("terminal open worker failed: {e}")))?
                .map_err(|e|CoreError::other(format!("terminal command open failed: {e}")))?,
            _=context.cancelled()=>return Err(CoreError::other("terminal open cancelled")),
            _=tokio::time::sleep(context.timeout())=>return Err(CoreError::other("terminal open timed out")),
        };
        let (session, lease) = opened.resource.take().expect("open handoff owns resource");
        let slot = opened.slot.take();
        let done = tokio_util::sync::CancellationToken::new();
        let entry = Arc::new(tokio::sync::Mutex::new(Owned {
            session,
            lease,
            cwd: cwd.to_string_lossy().into_owned(),
            cursor: 0,
            closed: false,
            done: done.clone(),
            slot,
            mutation: opened.mutation.take(),
        }));
        self.entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id.clone(), entry.clone());
        self.watch(&id, &entry, context, done);
        Ok((id, entry))
    }
}

impl Handles {
    fn watch(
        self: &Arc<Self>,
        id: &str,
        entry: &Arc<tokio::sync::Mutex<Owned>>,
        context: &ToolExecutionContext,
        done: tokio_util::sync::CancellationToken,
    ) {
        let weak = Arc::downgrade(entry);
        let backend = self.backend.clone();
        let handles = Arc::downgrade(self);
        let cleanup_id = id.to_owned();
        let cancellation = context.clone();
        tokio::spawn(async move {
            loop {
                let renew = tokio::select! {
                    biased;
                    _ = done.cancelled() => return,
                    _ = cancellation.cancelled() => false,
                    _ = tokio::time::sleep(LEASE_RENEW_INTERVAL) => true,
                };
                let Some(entry) = weak.upgrade() else { return };
                let mut owned = entry.lock().await;
                if owned.closed {
                    return;
                }
                if renew && !cancellation.is_cancelled() {
                    match backend.renew(&owned.session, &owned.lease).await {
                        Ok(()) => continue,
                        Err(error) => tracing::warn!(%error, "terminal input lease renewal failed"),
                    }
                }
                if let Err(error) = close(&backend, &mut owned).await {
                    tracing::warn!(%error,"terminal cancellation cleanup failed");
                }
                if let Some(handles) = handles.upgrade() {
                    handles
                        .entries
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .remove(&cleanup_id);
                }
                return;
            }
        });
    }

    async fn read_output(
        &self,
        id: &str,
        owned: &mut Owned,
        context: &ToolExecutionContext,
        wait: Duration,
    ) -> Result<deepagent_terminal::TerminalReadChunk> {
        // The native backend already owns output notifications. Older backends
        // can use the bounded polling fallback without creating another queue.
        let mut notices = match self.backend.subscribe_output(&owned.session).await {
            Ok(subscription) => Some(subscription),
            Err(deepagent_terminal::TerminalError::UnsupportedCapability { .. }) => None,
            Err(error) => {
                return Err(CoreError::other(format!(
                    "terminal output subscription failed: {error}"
                )))
            }
        };
        let mut revision = 0;
        let deadline = tokio::time::Instant::now() + wait;
        loop {
            if context.is_cancelled() {
                close(&self.backend, owned).await?;
                self.entries
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .remove(id);
                return Err(CoreError::other(
                    "terminal operation cancelled; session closed",
                ));
            }
            let chunk = self
                .backend
                .read(&owned.session, owned.cursor)
                .await
                .map_err(|e| CoreError::other(e.to_string()))?;
            if !chunk.data.is_empty() || chunk.eof || tokio::time::Instant::now() >= deadline {
                return Ok(chunk);
            }
            if let Some(subscription) = notices.as_mut() {
                let notice = tokio::select! {
                    _=context.cancelled()=>continue,
                    notice=subscription.wait_after(revision,deadline.saturating_duration_since(tokio::time::Instant::now()))=>notice,
                };
                revision = notice.revision;
                if notice.closed {
                    notices = None;
                }
            } else {
                let pause = Duration::from_millis(20)
                    .min(deadline.saturating_duration_since(tokio::time::Instant::now()));
                tokio::select! { _=context.cancelled()=>{}, _=tokio::time::sleep(pause)=>{} }
            }
        }
    }
}
