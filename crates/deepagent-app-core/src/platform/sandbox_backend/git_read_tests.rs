#![allow(dead_code)]
//! A real host repository must not bypass the selected confined executor.
use super::*;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

struct RecordedBackend {
    calls: Arc<AtomicUsize>,
    kind: SandboxBackendKind,
}

#[async_trait]
impl SandboxBackend for RecordedBackend {
    fn capabilities(&self) -> SandboxCapabilities {
        SandboxCapabilities {
            kind: self.kind,
            available: true,
            supports_one_shot: true,
            supports_interactive_pty: false,
            supports_network_toggle: true,
            supports_readonly_mapping: true,
            message: "recorded backend".into(),
        }
    }

    async fn execute(&self, _request: SandboxExecutionRequest) -> Result<SandboxExecutionResult> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(SandboxExecutionResult {
            backend: self.kind,
            artifacts: Vec::new(),
            outcome: CommandOutcome {
                exit_code: Some(0),
                stdout: "selected backend view".into(),
                stderr: String::new(),
            },
        })
    }
}

#[tokio::test]
async fn git_sdk_host_reads_require_direct_backend_and_full_access() {
    let dir = tempfile::tempdir().unwrap();
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(dir.path())
        .args(["init", "-q", "-b", "main"])
        .output()
        .unwrap();
    assert!(output.status.success());
    std::fs::write(dir.path().join("host-only.txt"), "host fixture\n").unwrap();
    for (kind, mode, native) in [
        (SandboxBackendKind::Direct, SandboxMode::FullAccess, true),
        (SandboxBackendKind::Direct, SandboxMode::ReadOnly, false),
        (
            SandboxBackendKind::Direct,
            SandboxMode::WorkspaceWrite,
            false,
        ),
        (
            SandboxBackendKind::Sandboxie,
            SandboxMode::FullAccess,
            false,
        ),
    ] {
        let calls = Arc::new(AtomicUsize::new(0));
        let executor = SandboxBackendCommandExecutor::new(
            Arc::new(RecordedBackend {
                calls: calls.clone(),
                kind,
            }),
            dir.path(),
            mode,
        );
        let result = executor
            .read_git(
                deepagent_workspace::git_sdk::ReadRequest::Status,
                dir.path().to_str().unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(calls.load(Ordering::SeqCst), usize::from(!native));
        assert_eq!(result.stdout.contains("host-only.txt"), native);
        if !native {
            assert_eq!(result.stdout, "selected backend view");
        }
    }
}

#[tokio::test]
async fn git_sdk_p2_writes_do_not_bypass_readonly_or_selected_backend() {
    let dir = tempfile::tempdir().unwrap();
    deepagent_workspace::git_sdk::ensure_repository(dir.path()).unwrap();
    std::fs::write(dir.path().join("file.txt"), "fixture\n").unwrap();
    for (kind, mode, native) in [
        (SandboxBackendKind::Direct, SandboxMode::FullAccess, true),
        (SandboxBackendKind::Direct, SandboxMode::ReadOnly, false),
        (
            SandboxBackendKind::Direct,
            SandboxMode::WorkspaceWrite,
            false,
        ),
        (
            SandboxBackendKind::Sandboxie,
            SandboxMode::FullAccess,
            false,
        ),
    ] {
        let calls = Arc::new(AtomicUsize::new(0));
        let executor = SandboxBackendCommandExecutor::new(
            Arc::new(RecordedBackend {
                calls: calls.clone(),
                kind,
            }),
            dir.path(),
            mode,
        );
        assert_eq!(executor.native_git(), native);
        let before = std::fs::read(dir.path().join(".git/index")).ok();
        let result = executor
            .write_git(
                deepagent_workspace::git_sdk::WriteRequest::Stage {
                    paths: Some(vec!["file.txt".into()]),
                },
                dir.path().to_str().unwrap(),
            )
            .await;
        if mode == SandboxMode::ReadOnly {
            assert!(result.is_err());
            assert_eq!(calls.load(Ordering::SeqCst), 0);
        } else {
            assert_eq!(calls.load(Ordering::SeqCst), usize::from(!native));
            assert_eq!(result.unwrap().exit_code, Some(0));
        }
        if !native {
            assert_eq!(std::fs::read(dir.path().join(".git/index")).ok(), before);
            let prior_calls = calls.load(Ordering::SeqCst);
            assert!(executor
                .write_git(
                    deepagent_workspace::git_sdk::WriteRequest::EnterWorktree {
                        name: "confined".into(),
                        owner: None
                    },
                    dir.path().to_str().unwrap(),
                )
                .await
                .is_err());
            assert_eq!(calls.load(Ordering::SeqCst), prior_calls);
            assert!(!dir.path().join(".deepagent/worktrees/confined").exists());
        }
    }
}
