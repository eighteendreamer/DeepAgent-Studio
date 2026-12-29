use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use deepagent_builtins::{terminal_tools, WorkspaceRoot};
use deepagent_terminal::*;
use deepagent_tools::{Tool, ToolExecutionContext};
use serde_json::json;

#[derive(Default)]
struct Backend {
    open_gate: Option<Arc<tokio::sync::Notify>>,
    mutate_path: Option<std::path::PathBuf>,
    output_bytes: Option<Mutex<Vec<u8>>>,
    input: Mutex<Vec<Vec<u8>>>,
    renewals: Mutex<usize>,
    reject_renewal: bool,
    closed: Mutex<Vec<String>>,
    requests: Mutex<Vec<TerminalOpenRequest>>,
}

#[async_trait]
impl TerminalSessionBackend for Backend {
    fn backend_kind(&self) -> &'static str {
        "fixture"
    }
    async fn open(
        &self,
        _: TerminalOpenRequest,
    ) -> TerminalResult<(TerminalSession, TerminalInputLease)> {
        panic!("command tools must never start an unrestricted interactive shell")
    }
    async fn open_command(
        &self,
        request: TerminalOpenRequest,
        command: &str,
    ) -> TerminalResult<(TerminalSession, TerminalInputLease)> {
        assert_eq!(command, "fixture-command");
        assert_eq!(request.initial_holder, TerminalInputHolder::Runtime);
        self.requests.lock().unwrap().push(request.clone());
        if let Some(gate) = &self.open_gate {
            gate.notified().await;
        }
        let id = format!("owned-{}", self.requests.lock().unwrap().len());
        Ok((
            TerminalSession {
                session_id: id.clone(),
                run_id: request.run_id.clone(),
                backend: "fixture".into(),
                cols: 80,
                rows: 24,
                connection_generation: None,
            },
            TerminalInputLease {
                lease_id: "private-host-token".into(),
                session_id: id,
                run_id: request.run_id,
                holder: TerminalInputHolder::Runtime,
                epoch: 1,
            },
        ))
    }
    async fn write(
        &self,
        _: &TerminalSession,
        lease: &TerminalInputLease,
        data: &[u8],
    ) -> TerminalResult<()> {
        assert_eq!(lease.lease_id, "private-host-token");
        self.input.lock().unwrap().push(data.to_vec());
        if let Some(path) = &self.mutate_path {
            std::fs::write(path, "changed by leased command").unwrap();
        }
        Ok(())
    }
    async fn renew(
        &self,
        session: &TerminalSession,
        lease: &TerminalInputLease,
    ) -> TerminalResult<()> {
        assert_eq!(lease.session_id, session.session_id);
        assert_eq!(lease.epoch, 1);
        *self.renewals.lock().unwrap() += 1;
        if self.reject_renewal {
            return Err(TerminalError::InvalidLease);
        }
        Ok(())
    }
    async fn read(&self, _: &TerminalSession, after: u64) -> TerminalResult<TerminalReadChunk> {
        let bytes = self
            .output_bytes
            .as_ref()
            .map(|bytes| bytes.lock().unwrap().clone())
            .unwrap_or_else(|| vec![b'x'; 300]);
        let data = bytes.get(after as usize..).unwrap_or_default().to_vec();
        Ok(TerminalReadChunk {
            cursor: bytes.len() as u64,
            data,
            truncated: false,
            eof: !self.input.lock().unwrap().is_empty(),
        })
    }
    async fn resize(
        &self,
        _: &TerminalSession,
        _: &TerminalInputLease,
        _: u16,
        _: u16,
    ) -> TerminalResult<()> {
        unreachable!()
    }
    async fn signal(
        &self,
        _: &TerminalSession,
        _: &TerminalInputLease,
        _: TerminalSignal,
    ) -> TerminalResult<()> {
        unreachable!()
    }
    async fn takeover(
        &self,
        _: &TerminalSession,
        _: TerminalInputHolder,
    ) -> TerminalResult<TerminalInputLease> {
        unreachable!()
    }
    async fn release(
        &self,
        _: &TerminalSession,
        _: &TerminalInputLease,
        _: TerminalInputHolder,
    ) -> TerminalResult<TerminalInputLease> {
        unreachable!()
    }
    async fn close(&self, session: &TerminalSession, _: &TerminalInputLease) -> TerminalResult<()> {
        self.closed.lock().unwrap().push(session.session_id.clone());
        Ok(())
    }
}

#[tokio::test(start_paused = true)]
async fn long_command_renews_its_original_lease_until_cancelled() {
    let dir = tempfile::tempdir().unwrap();
    let backend = Arc::new(Backend::default());
    let tools = terminal_tools(backend.clone(), WorkspaceRoot::new(dir.path()), "long-run");
    let context = ToolExecutionContext::default();
    let result = tool(&tools, "exec_command")
        .invoke_with_context(
            json!({"command":"fixture-command","yield_time_ms":0}),
            context.clone(),
        )
        .await
        .unwrap();
    let id = &result.value["session_id"];
    tokio::task::yield_now().await;
    for _ in 0..7 {
        tokio::time::advance(std::time::Duration::from_secs(601)).await;
        tokio::task::yield_now().await;
    }
    assert!(*backend.renewals.lock().unwrap() >= 7);
    assert!(backend.closed.lock().unwrap().is_empty());
    tool(&tools, "read_process")
        .invoke(json!({"session_id":id,"yield_time_ms":0}))
        .await
        .unwrap();
    context.cancellation_token().cancel();
    tokio::task::yield_now().await;
    assert_eq!(backend.closed.lock().unwrap().len(), 1);
    assert!(tool(&tools, "read_process")
        .invoke(json!({"session_id":id}))
        .await
        .is_err());
}

#[tokio::test(start_paused = true)]
async fn renewal_failure_closes_the_command_without_reacquiring_input() {
    let dir = tempfile::tempdir().unwrap();
    let backend = Arc::new(Backend {
        reject_renewal: true,
        ..Default::default()
    });
    let tools = terminal_tools(
        backend.clone(),
        WorkspaceRoot::new(dir.path()),
        "lease-loss",
    );
    let result = tool(&tools, "exec_command")
        .invoke(json!({"command":"fixture-command","yield_time_ms":0}))
        .await
        .unwrap();
    tokio::task::yield_now().await;
    tokio::time::advance(std::time::Duration::from_secs(601)).await;
    tokio::task::yield_now().await;
    assert_eq!(backend.closed.lock().unwrap().len(), 1);
    assert!(tool(&tools, "write_stdin")
        .invoke(json!({"session_id":result.value["session_id"],"chars":"x"}))
        .await
        .is_err());
    assert!(backend.input.lock().unwrap().is_empty());
}

#[tokio::test]
async fn utf8_codepoints_split_between_backend_reads_are_delivered_once() {
    let dir = tempfile::tempdir().unwrap();
    let mut bytes = vec![b'a'; 128];
    bytes.push(0xe4);
    let backend = Arc::new(Backend {
        output_bytes: Some(Mutex::new(bytes)),
        ..Default::default()
    });
    let tools = terminal_tools(
        backend.clone(),
        WorkspaceRoot::new(dir.path()),
        "unicode-stream",
    );
    let opened = tool(&tools, "exec_command")
        .invoke(json!({"command":"fixture-command","yield_time_ms":0}))
        .await
        .unwrap();
    assert_eq!(opened.value["output"], "a".repeat(128));
    assert_eq!(
        opened.value["cursor"], 128,
        "incomplete codepoint must stay in retained history"
    );
    backend
        .output_bytes
        .as_ref()
        .unwrap()
        .lock()
        .unwrap()
        .extend_from_slice(&[0xb8, 0xad]);
    let next = tool(&tools, "write_stdin")
        .invoke(json!({"session_id":opened.value["session_id"],"chars":"finish","yield_time_ms":0}))
        .await
        .unwrap();
    assert_eq!(next.value["output"], "中");
    assert_eq!(next.value["eof"], true);
}

#[tokio::test]
async fn terminal_mutations_invalidate_the_existing_git_context_cache_on_completion() {
    let dir = tempfile::tempdir().unwrap();
    let init = std::process::Command::new("git")
        .args(["init", "-q", "-b", "main"])
        .current_dir(dir.path())
        .output()
        .unwrap();
    assert!(init.status.success());
    let backend = Arc::new(Backend {
        mutate_path: Some(dir.path().join("changed.txt")),
        ..Default::default()
    });
    let tools = terminal_tools(
        backend,
        WorkspaceRoot::new(dir.path()),
        "cache-invalidation",
    );
    let opened = tool(&tools, "exec_command")
        .invoke(json!({"command":"fixture-command","yield_time_ms":0}))
        .await
        .unwrap();
    assert!(
        !deepagent_workspace::cached_git_context(dir.path())
            .unwrap()
            .has_uncommitted
    );
    let output = tool(&tools, "write_stdin")
        .invoke(json!({"session_id":opened.value["session_id"],"chars":"mutate","yield_time_ms":0}))
        .await
        .unwrap();
    assert_eq!(output.value["eof"], true);
    assert!(
        deepagent_workspace::cached_git_context(dir.path())
            .unwrap()
            .has_uncommitted,
        "PTY completion must invalidate exactly like bash and native file tools"
    );
}

#[tokio::test]
async fn abandoning_an_inflight_open_still_closes_the_unpublished_session() {
    let dir = tempfile::tempdir().unwrap();
    let gate = Arc::new(tokio::sync::Notify::new());
    let backend = Arc::new(Backend {
        open_gate: Some(gate.clone()),
        ..Default::default()
    });
    let tools = terminal_tools(
        backend.clone(),
        WorkspaceRoot::new(dir.path()),
        "abandoned-open",
    );
    let exec = tool(&tools, "exec_command");
    let task = tokio::spawn(async move {
        exec.invoke(json!({"command":"fixture-command","yield_time_ms":0}))
            .await
    });
    tokio::time::timeout(std::time::Duration::from_secs(1), async {
        while backend.requests.lock().unwrap().is_empty() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    task.abort();
    let _ = task.await;
    gate.notify_one();
    tokio::time::timeout(std::time::Duration::from_secs(1), async {
        while backend.closed.lock().unwrap().is_empty() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("dropped call must not orphan a process created during open");
}

fn tool(tools: &[Arc<dyn Tool>], name: &str) -> Arc<dyn Tool> {
    tools
        .iter()
        .find(|tool| tool.descriptor().name == name)
        .unwrap()
        .clone()
}

#[test]
fn terminal_execution_uses_existing_command_approval_classifier() {
    assert!(deepagent_builtins::is_command_tool("exec_command"));
}

#[tokio::test]
async fn reading_output_is_a_separate_non_input_capability() {
    let dir = tempfile::tempdir().unwrap();
    let backend = Arc::new(Backend::default());
    let tools = terminal_tools(
        backend.clone(),
        WorkspaceRoot::new(dir.path()),
        "read-only-poll",
    );
    let output = tool(&tools, "exec_command")
        .invoke(json!({"command":"fixture-command","yield_time_ms":0,"max_output_bytes":128}))
        .await
        .unwrap();
    let reader = tool(&tools, "read_process");
    assert_eq!(reader.descriptor().risk, deepagent_tools::RiskLevel::Safe);
    assert_eq!(
        tool(&tools, "write_stdin").descriptor().risk,
        deepagent_tools::RiskLevel::High
    );
    let next=reader.invoke(json!({"session_id":output.value["session_id"],"chars":"must-not-write","yield_time_ms":0})).await;
    assert!(next.is_err() || !next.unwrap().ok);
    let next = reader
        .invoke(json!({"session_id":output.value["session_id"],"yield_time_ms":0}))
        .await
        .unwrap();
    assert_eq!(next.value["cursor"], 300);
    assert!(backend.input.lock().unwrap().is_empty());
}

#[tokio::test]
async fn background_session_outlives_the_completed_invocation_budget() {
    let dir = tempfile::tempdir().unwrap();
    let backend = Arc::new(Backend::default());
    let tools = terminal_tools(backend, WorkspaceRoot::new(dir.path()), "long-session");
    let output = tool(&tools, "exec_command")
        .invoke_with_context(
            json!({"command":"fixture-command","yield_time_ms":0}),
            ToolExecutionContext::default().with_timeout(std::time::Duration::from_millis(10)),
        )
        .await
        .unwrap();
    tokio::time::sleep(std::time::Duration::from_millis(30)).await;
    tool(&tools, "read_process")
        .invoke(json!({"session_id":output.value["session_id"],"yield_time_ms":0}))
        .await
        .expect("per-call budget must not become process lifetime");
}

#[tokio::test]
async fn session_budget_is_released_on_stop_and_run_teardown_closes_remaining_sessions() {
    let dir = tempfile::tempdir().unwrap();
    let backend = Arc::new(Backend::default());
    let tools = terminal_tools(
        backend.clone(),
        WorkspaceRoot::new(dir.path()),
        "bounded-run",
    );
    let mut ids = Vec::new();
    for _ in 0..16 {
        let output = tool(&tools, "exec_command")
            .invoke(json!({"command":"fixture-command","yield_time_ms":0}))
            .await
            .unwrap();
        ids.push(output.value["session_id"].clone());
    }
    assert!(tool(&tools, "exec_command")
        .invoke(json!({"command":"fixture-command","yield_time_ms":0}))
        .await
        .is_err());
    tool(&tools, "stop_process")
        .invoke(json!({"session_id":ids[0]}))
        .await
        .unwrap();
    tool(&tools, "exec_command")
        .invoke(json!({"command":"fixture-command","yield_time_ms":0}))
        .await
        .expect("stopping returns capacity before another invocation");
    drop(tools);
    tokio::time::timeout(std::time::Duration::from_secs(1), async {
        while backend.closed.lock().unwrap().len() < 17 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("run teardown closes every remaining leased session");
}

#[tokio::test]
async fn terminal_tools_bound_output_cursor_input_and_cleanup() {
    let dir = tempfile::tempdir().unwrap();
    let backend = Arc::new(Backend::default());
    let tools = terminal_tools(
        backend.clone(),
        WorkspaceRoot::new(dir.path()),
        "run-fixture",
    );
    let exec = tool(&tools, "exec_command");
    let output = exec
        .invoke(json!({"command":"fixture-command","yield_time_ms":0,"max_output_bytes":128}))
        .await
        .unwrap();
    assert!(output.ok, "{:?}", output.value);
    let id = output.value["session_id"].as_str().unwrap();
    assert_ne!(
        id, "owned-1",
        "expose only a tool-bound handle, not a backend identity"
    );
    assert!(!output.value.to_string().contains("private-host-token"));
    assert_eq!(output.value["output"].as_str().unwrap().len(), 128);
    assert_eq!(output.value["cursor"], 128);
    assert_eq!(output.value["truncated"], true);
    let second = tool(&tools, "write_stdin")
        .invoke(
            json!({"session_id":id,"chars":"answer\n","yield_time_ms":0,"max_output_bytes":128}),
        )
        .await
        .unwrap();
    assert_eq!(second.value["cursor"], 256);
    assert_eq!(
        second.value["eof"], false,
        "EOF cannot hide retained suffix"
    );
    let final_chunk = tool(&tools, "write_stdin")
        .invoke(json!({"session_id":id,"yield_time_ms":0}))
        .await
        .unwrap();
    assert_eq!(final_chunk.value["output"].as_str().unwrap().len(), 44);
    assert_eq!(final_chunk.value["eof"], true);
    assert!(final_chunk.value["session_id"].is_null());
    assert_eq!(
        backend.input.lock().unwrap().as_slice(),
        &[b"answer\n".to_vec()]
    );
    assert_eq!(backend.closed.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn terminal_tools_refuse_foreign_handles_and_outside_cwd_before_spawn() {
    let dir = tempfile::tempdir().unwrap();
    let backend = Arc::new(Backend::default());
    let tools = terminal_tools(backend.clone(), WorkspaceRoot::new(dir.path()), "run-a");
    let other = terminal_tools(backend.clone(), WorkspaceRoot::new(dir.path()), "run-b");
    let output = tool(&tools, "exec_command")
        .invoke(json!({"command":"fixture-command","yield_time_ms":0}))
        .await
        .unwrap();
    let foreign = tool(&other, "write_stdin")
        .invoke(json!({"session_id":output.value["session_id"],"chars":"unauthorized"}))
        .await;
    assert!(foreign.is_err() || !foreign.unwrap().ok);
    let outside = tool(&tools, "exec_command")
        .invoke(json!({"command":"fixture-command","workdir":"../","yield_time_ms":0}))
        .await;
    assert!(outside.is_err() || !outside.unwrap().ok);
    assert_eq!(backend.requests.lock().unwrap().len(), 1);
    assert!(backend.input.lock().unwrap().is_empty());
    tool(&tools, "stop_process")
        .invoke(json!({"session_id":output.value["session_id"]}))
        .await
        .unwrap();
    assert_eq!(backend.closed.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn terminal_tools_do_not_open_after_cancellation() {
    let dir = tempfile::tempdir().unwrap();
    let backend = Arc::new(Backend::default());
    let tools = terminal_tools(
        backend.clone(),
        WorkspaceRoot::new(dir.path()),
        "run-fixture",
    );
    let token = tokio_util::sync::CancellationToken::new();
    token.cancel();
    let output = tool(&tools, "exec_command")
        .invoke_with_context(
            json!({"command":"fixture-command"}),
            ToolExecutionContext::from_token(token),
        )
        .await;
    assert!(output.is_err() || !output.unwrap().ok);
    assert!(backend.requests.lock().unwrap().is_empty());
}

#[tokio::test]
async fn terminal_tools_cancel_live_session_without_a_followup_call() {
    let dir = tempfile::tempdir().unwrap();
    let backend = Arc::new(Backend::default());
    let tools = terminal_tools(
        backend.clone(),
        WorkspaceRoot::new(dir.path()),
        "run-fixture",
    );
    let token = tokio_util::sync::CancellationToken::new();
    tool(&tools, "exec_command")
        .invoke_with_context(
            json!({"command":"fixture-command","yield_time_ms":0}),
            ToolExecutionContext::from_token(token.clone()),
        )
        .await
        .unwrap();
    token.cancel();
    tokio::time::timeout(std::time::Duration::from_secs(1), async {
        while backend.closed.lock().unwrap().is_empty() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("Stop must close a background PTY without another model call");
}
