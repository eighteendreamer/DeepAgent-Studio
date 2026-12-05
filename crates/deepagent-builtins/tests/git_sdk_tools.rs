use async_trait::async_trait;
use deepagent_builtins::bash_tool::{CommandExecutor, CommandOutcome, SystemExecutor};
use deepagent_builtins::git_tools::{GitCommitTool, GitDiffTool, GitLogTool, GitStatusTool};
use deepagent_tools::Tool;
use serde_json::json;
use std::{
    path::Path,
    process::Command,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
};

fn fixture() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    for args in [
        vec!["init", "-q", "-b", "main"],
        vec![
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "--allow-empty",
            "-q",
            "-m",
            "baseline",
        ],
    ] {
        let out = Command::new("git")
            .current_dir(d.path())
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success());
    }
    std::fs::write(d.path().join("local.txt"), "local only\n").unwrap();
    d
}

#[tokio::test]
async fn git_sdk_system_executor_reads_without_spawning_git() {
    if let Ok(root) = std::env::var("DEEPAGENT_GIT_SDK_TOOL_FIXTURE") {
        let tool = GitStatusTool::new(SystemExecutor, &root);
        let out = tool.invoke(json!({})).await.unwrap();
        assert!(out.ok, "{out:?}");
        assert!(out.value["stdout"].as_str().unwrap().contains("local.txt"));
        let log = GitLogTool::new(SystemExecutor, &root)
            .invoke(json!({}))
            .await
            .unwrap();
        assert!(log.ok);
        assert!(log.value["stdout"].as_str().unwrap().contains("baseline"));
        let diff = GitDiffTool::new(SystemExecutor, &root)
            .invoke(json!({"path":"../escape"}))
            .await
            .unwrap();
        assert!(!diff.ok);
        return;
    }
    let d = fixture();
    let out = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "git_sdk_system_executor_reads_without_spawning_git",
            "--nocapture",
        ])
        .env("DEEPAGENT_GIT_SDK_TOOL_FIXTURE", d.path())
        .env("PATH", "")
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

struct ConfinedExecutor {
    calls: Arc<AtomicUsize>,
}
#[async_trait]
impl CommandExecutor for ConfinedExecutor {
    fn is_remote(&self) -> bool {
        true
    }
    async fn run(&self, command: &str, _cwd: &str) -> deepagent_core::Result<CommandOutcome> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(CommandOutcome {
            exit_code: Some(0),
            stdout: format!("remote view: {command}"),
            stderr: String::new(),
        })
    }
}

#[tokio::test]
async fn git_sdk_custom_executors_do_not_read_host_paths() {
    let d = fixture();
    let calls = Arc::new(AtomicUsize::new(0));
    let executor: Arc<dyn CommandExecutor> = Arc::new(ConfinedExecutor {
        calls: calls.clone(),
    });
    let boxed: Box<dyn CommandExecutor> = Box::new(executor);
    let out = GitStatusTool::new(boxed, d.path().display().to_string())
        .invoke(json!({}))
        .await
        .unwrap();
    assert!(out.ok);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(out.value["stdout"], "remote view: git status");
    assert!(!out.value["stdout"].as_str().unwrap().contains("local.txt"));
}

#[test]
fn git_sdk_compatibility_rejects_shell_interpolation() {
    use deepagent_workspace::git_sdk::ReadRequest;
    for path in ["$(whoami)", "a`nb", "%SECRET%", "../outside"] {
        assert!(ReadRequest::Diff {
            staged: false,
            path: Some(path.into())
        }
        .command()
        .is_err());
    }
    assert!(Path::new("safe.txt").is_relative());
}

#[tokio::test]
async fn git_sdk_p2_commit_tool_needs_no_git_and_keeps_secret_guard() {
    if let Ok(root) = std::env::var("DEEPAGENT_GIT_P2_TOOL_FIXTURE") {
        assert!(Command::new("git").arg("--version").output().is_err());
        let executor: Arc<dyn CommandExecutor> = Arc::new(SystemExecutor);
        let tool = GitCommitTool::new(Box::new(executor) as Box<dyn CommandExecutor>, &root);
        let result = tool
            .invoke(json!({"message":"native \"quoted\" 中文"}))
            .await
            .unwrap();
        assert!(result.ok, "{result:?}");
        std::fs::write(
            Path::new(&root).join("secret.txt"),
            "token=AKIAIOSFODNN7EXAMPLE\n",
        )
        .unwrap();
        let result = tool.invoke(json!({"message":"must refuse"})).await.unwrap();
        assert!(!result.ok);
        assert!(!result.value.to_string().contains("AKIAIOSFODNN7EXAMPLE"));
        let log = GitLogTool::new(SystemExecutor, &root)
            .invoke(json!({"limit":1}))
            .await
            .unwrap();
        assert!(log.value["stdout"].as_str().unwrap().contains("native"));
        return;
    }
    let root = fixture();
    for (key, value) in [
        ("user.name", "Tool Fixture"),
        ("user.email", "fixture@example.invalid"),
        ("commit.gpgsign", "false"),
        ("core.hooksPath", "disabled-fixture-hooks"),
    ] {
        assert!(Command::new("git")
            .arg("-C")
            .arg(root.path())
            .args(["config", key, value])
            .status()
            .unwrap()
            .success());
    }
    let output = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "git_sdk_p2_commit_tool_needs_no_git_and_keeps_secret_guard",
            "--nocapture",
        ])
        .env("DEEPAGENT_GIT_P2_TOOL_FIXTURE", root.path())
        .env("PATH", "")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
