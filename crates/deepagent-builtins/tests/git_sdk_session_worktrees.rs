//! Ordinary worktree tools must work without an external Git client.
use async_trait::async_trait;
use deepagent_builtins::{
    bash_tool::{CommandExecutor, CommandOutcome, SystemExecutor},
    worktree_session_state, EnterWorktreeTool, ExitWorktreeTool,
};
use deepagent_core::Result;
use deepagent_tools::Tool;
use serde_json::json;
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
};

fn fixture_child(name: &str) -> Option<PathBuf> {
    if let Some(root) = std::env::var_os("DEEPAGENT_SESSION_WT_FIXTURE") {
        assert!(Command::new("git").arg("--version").output().is_err());
        return Some(root.into());
    }
    let temp = tempfile::tempdir().unwrap();
    for args in [
        vec!["init", "-q"],
        vec!["config", "core.hooksPath", "disabled-hooks"],
        vec!["config", "commit.gpgsign", "false"],
        vec![
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "commit",
            "--allow-empty",
            "-qm",
            "initial",
        ],
    ] {
        let output = Command::new("git")
            .arg("-C")
            .arg(temp.path())
            .args(args)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--nocapture"])
        .env("PATH", "")
        .env("DEEPAGENT_SESSION_WT_FIXTURE", temp.path())
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    None
}

#[tokio::test]
async fn git_sdk_session_tools_need_no_git_and_preserve_ignore_file_and_dirty_data() {
    let Some(root) =
        fixture_child("git_sdk_session_tools_need_no_git_and_preserve_ignore_file_and_dirty_data")
    else {
        return;
    };
    fs::write(root.join(".gitignore"), "# user rules\n").unwrap();
    let state = worktree_session_state();
    // Exercise executor wrappers too: they must preserve the SDK route.
    let boxed: Box<dyn CommandExecutor> = Box::new(SystemExecutor);
    let executor: Arc<dyn CommandExecutor> = Arc::new(boxed);
    let enter = EnterWorktreeTool::new(executor.clone(), root.to_str().unwrap(), state.clone());
    let exit = ExitWorktreeTool::new(executor, root.to_str().unwrap(), state);
    let output = enter.invoke(json!({"name":"feature-1_x.2"})).await.unwrap();
    assert!(output.ok, "{}", output.value);
    assert_eq!(output.value["branch"], "wt/feature-1_x.2");
    let path = PathBuf::from(output.value["worktree_path"].as_str().unwrap());
    assert_eq!(
        fs::read_to_string(root.join(".gitignore")).unwrap(),
        "# user rules\n"
    );
    fs::write(path.join("draft.txt"), "keep draft").unwrap();
    let refused = exit.invoke(json!({"action":"remove"})).await.unwrap();
    assert!(!refused.ok);
    assert_eq!(refused.value["uncommitted_count"], 1);
    assert!(path.join("draft.txt").exists());
    assert!(
        exit.invoke(json!({"action":"remove","discard_changes":true}))
            .await
            .unwrap()
            .ok
    );
    assert!(!path.exists());
}

#[tokio::test]
async fn git_sdk_session_concurrent_enters_create_only_one_active_workspace() {
    let Some(root) =
        fixture_child("git_sdk_session_concurrent_enters_create_only_one_active_workspace")
    else {
        return;
    };
    let state = worktree_session_state();
    let enter = EnterWorktreeTool::new(SystemExecutor, root.to_str().unwrap(), state.clone());
    let exit = ExitWorktreeTool::new(SystemExecutor, root.to_str().unwrap(), state);
    let (a, b) = tokio::join!(
        enter.invoke(json!({"name":"a"})),
        enter.invoke(json!({"name":"b"}))
    );
    assert_eq!(usize::from(a.unwrap().ok) + usize::from(b.unwrap().ok), 1);
    assert_eq!(
        fs::read_dir(root.join(".deepagent/worktrees"))
            .unwrap()
            .count(),
        1
    );
    assert!(exit.invoke(json!({"action":"remove"})).await.unwrap().ok);
}

struct Remote {
    calls: Arc<AtomicUsize>,
    fail_on: &'static str,
}
#[async_trait]
impl CommandExecutor for Remote {
    fn is_remote(&self) -> bool {
        true
    }
    async fn run(&self, command: &str, _: &str) -> Result<CommandOutcome> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let (code, text) = if command == "git rev-parse HEAD" {
            (0, "1111111111111111111111111111111111111111")
        } else if command.starts_with(self.fail_on) {
            (1, "")
        } else if command.starts_with("git rev-list") {
            (
                0,
                if self.fail_on == "git branch" {
                    "1"
                } else {
                    "0"
                },
            )
        } else {
            (0, "true")
        };
        Ok(CommandOutcome {
            exit_code: Some(code),
            stdout: text.into(),
            stderr: if code == 0 {
                String::new()
            } else {
                "synthetic target index failure".into()
            },
        })
    }
}

#[tokio::test]
async fn git_sdk_session_remote_inspection_failure_never_becomes_zero_changes() {
    let root = tempfile::tempdir().unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let state = worktree_session_state();
    let enter = EnterWorktreeTool::new(
        Remote {
            calls: calls.clone(),
            fail_on: "git status",
        },
        root.path().to_str().unwrap(),
        state.clone(),
    );
    let exit = ExitWorktreeTool::new(
        Remote {
            calls: calls.clone(),
            fail_on: "git status",
        },
        root.path().to_str().unwrap(),
        state,
    );
    assert!(enter.invoke(json!({"name":"remote"})).await.unwrap().ok);
    let before = calls.load(Ordering::SeqCst);
    let result = exit.invoke(json!({"action":"remove"})).await.unwrap();
    assert!(
        !result.ok,
        "target inspection error must refuse removal: {}",
        result.value
    );
    assert_eq!(calls.load(Ordering::SeqCst), before + 1);
    assert!(!Path::new(root.path()).join(".gitignore").exists());
}

#[tokio::test]
async fn git_sdk_session_remote_history_and_ignore_failures_preserve_host_and_stop_cleanup() {
    for failure in ["git rev-list", "git branch", "git check-ignore"] {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join(".gitignore"), "# host-owned rules\n").unwrap();
        let calls = Arc::new(AtomicUsize::new(0));
        let state = worktree_session_state();
        let enter = EnterWorktreeTool::new(
            Remote {
                calls: calls.clone(),
                fail_on: failure,
            },
            root.path().to_str().unwrap(),
            state.clone(),
        );
        let exit = ExitWorktreeTool::new(
            Remote {
                calls: calls.clone(),
                fail_on: failure,
            },
            root.path().to_str().unwrap(),
            state,
        );
        let result = enter.invoke(json!({"name":"target"})).await.unwrap();
        if failure == "git check-ignore" {
            assert!(!result.ok);
        } else {
            assert!(result.ok);
            let before = calls.load(Ordering::SeqCst);
            let result = exit
                .invoke(json!({"action":"remove","discard_changes":true}))
                .await
                .unwrap();
            assert!(
                !result.ok,
                "unknown target state must not authorize removal"
            );
            assert_eq!(
                calls.load(Ordering::SeqCst) - before,
                if failure == "git branch" { 3 } else { 2 }
            );
        }
        assert_eq!(
            fs::read_to_string(root.path().join(".gitignore")).unwrap(),
            "# host-owned rules\n"
        );
        assert!(!root.path().join(".deepagent").exists());
    }
}
