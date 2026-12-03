#![cfg(windows)]
use async_trait::async_trait;
use deepagent_app_core::agent_cli::{
    AgentCliBackend, AgentCliCallbacks, AgentCliExecution, LocalAgentCliBackend,
};
use deepagent_app_core::{RuntimeBroker, RuntimeService, UnavailableDownloader};
use deepagent_tools::ToolExecutionContext;
use serde_json::Value;
use std::sync::Arc;

struct Callbacks;
#[async_trait]
impl AgentCliCallbacks for Callbacks {
    async fn approve(&self, _: &str, _: &str, _: Value) -> bool {
        false
    }
    fn progress(&self, _: &str, _: &str) {}
}

fn fixture() -> (Arc<LocalAgentCliBackend>, tempfile::TempDir) {
    let root = tempfile::tempdir().unwrap();
    let runtime = Arc::new(RuntimeBroker::new(Arc::new(RuntimeService::new(
        &[],
        Arc::new(UnavailableDownloader),
    ))));
    let python = runtime
        .resolve_command("python", Some(root.path()))
        .expect("synthetic protocol tests need Python; use the existing host/runtime broker");
    let script =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/agent_cli.py");
    // Host-authored launch shim. Prompts travel over stdin, never this command.
    let wrapper = format!(
        "@echo off\r\n\"{}\" \"{}\" %*\r\n",
        python.display(),
        script.display()
    );
    std::fs::write(root.path().join("fixture.cmd"), wrapper).unwrap();
    (Arc::new(LocalAgentCliBackend::new(runtime)), root)
}
fn request(root: &std::path::Path, id: &str, prompt: &str) -> AgentCliExecution {
    AgentCliExecution {
        cli_id: id.into(),
        program: root.join("fixture.cmd"),
        cwd: root.into(),
        prompt: prompt.into(),
        model: None,
    }
}

#[tokio::test]
#[ignore = "requires host Python for synthetic CLI stdio; no real agent calls"]
async fn actual_stdio_processes_roundtrip_and_reject_disconnect_or_excessive_output() {
    let (backend, root) = fixture();
    for id in [
        "codex",
        "claude-code",
        "gemini",
        "grok-build",
        "qwen-code",
        "kimi-code",
        "mimo-code",
    ] {
        let result = backend
            .execute(
                request(root.path(), id, "run"),
                Arc::new(Callbacks),
                ToolExecutionContext::default(),
            )
            .await
            .unwrap();
        assert_eq!(result.result, "fixture result");
        let args = std::fs::read_to_string(root.path().join("argv.json")).unwrap();
        assert!(!args.contains("skip-permissions"));
        for prompt in ["disconnect", "oversized"] {
            let error = backend
                .execute(
                    request(root.path(), id, prompt),
                    Arc::new(Callbacks),
                    ToolExecutionContext::default(),
                )
                .await
                .unwrap_err()
                .to_string();
            assert!(
                error.contains("fixture diagnostic"),
                "lost stderr context: {error}"
            );
            assert!(!error.contains("fixture-secret"), "leaked stderr secret");
        }
    }
}

#[tokio::test]
#[ignore = "requires host Python for synthetic process-tree acceptance"]
async fn cancel_timeout_and_dropped_future_reap_the_entire_synthetic_process_tree() {
    let (backend, root) = fixture();
    for (id, mode) in [
        ("codex", "cancel"),
        ("codex", "timeout"),
        ("codex", "drop"),
        ("gemini", "cancel"),
        ("grok-build", "timeout"),
        ("mimo-code", "drop"),
    ] {
        let pidfile = root.path().join("child.pid");
        let _ = std::fs::remove_file(&pidfile);
        let context = ToolExecutionContext::default().with_timeout(std::time::Duration::from_secs(
            if mode == "timeout" { 10 } else { 30 },
        ));
        let task = {
            let backend = backend.clone();
            let request = request(root.path(), id, "hang");
            let context = context.clone();
            tokio::spawn(
                async move { backend.execute(request, Arc::new(Callbacks), context).await },
            )
        };
        let readiness = std::time::Instant::now();
        let pid_result = tokio::time::timeout(std::time::Duration::from_secs(15), async {
            loop {
                if let Ok(pid) = std::fs::read_to_string(&pidfile) {
                    if let Ok(pid) = pid.parse::<u32>() {
                        break pid;
                    }
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await;
        let pid = match pid_result {
            Ok(pid) => pid,
            Err(_) => {
                if task.is_finished() {
                    panic!(
                        "synthetic {mode} exited before child readiness: {:?}",
                        task.await
                    );
                }
                task.abort();
                let _ = task.await;
                panic!("synthetic {mode} did not become ready; execution aborted and owned process tree dropped");
            }
        };
        eprintln!("synthetic {mode} child ready in {:?}", readiness.elapsed());
        use windows_sys::Win32::System::Threading::{
            OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
        };
        let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, pid) };
        assert!(!handle.is_null());
        if mode == "drop" {
            task.abort();
            let _ = task.await;
        } else {
            if mode == "cancel" {
                context.cancellation_token().cancel();
            }
            assert!(
                tokio::time::timeout(std::time::Duration::from_secs(15), task)
                    .await
                    .unwrap()
                    .unwrap()
                    .is_err()
            );
        }
        let status = unsafe { WaitForSingleObject(handle, 2000) };
        unsafe { windows_sys::Win32::Foundation::CloseHandle(handle) };
        assert_eq!(
            status,
            windows_sys::Win32::Foundation::WAIT_OBJECT_0,
            "left child {pid} alive after {mode}"
        );
    }
}
