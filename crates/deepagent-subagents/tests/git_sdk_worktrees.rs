//! Provider acceptance in a child process with no Git executable on PATH.
use async_trait::async_trait;
use deepagent_core::error::Result;
use deepagent_planner::{PlanDag, PlanNode};
use deepagent_subagents::{
    DagScheduler, GitWorktrees, SubAgentContext, SubAgentExecutor, SubAgentResult, WorktreeProvider,
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::Mutex,
};

fn fixture_child(name: &str) -> Option<PathBuf> {
    if let Some(root) = std::env::var_os("DEEPAGENT_WORKTREE_FIXTURE") {
        assert!(Command::new("git").arg("--version").output().is_err());
        return Some(root.into());
    }
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("repo");
    fs::create_dir(&root).unwrap();
    for args in [
        vec!["init"],
        vec!["config", "core.hooksPath", "disabled-hooks"],
        vec!["config", "core.autocrlf", "false"],
        vec!["config", "commit.gpgsign", "false"],
    ] {
        git(&root, &args);
    }
    fs::write(root.join("base.txt"), "base\n").unwrap();
    git(&root, &["add", "."]);
    git(
        &root,
        &[
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=fixture@example.invalid",
            "commit",
            "-m",
            "fixture",
        ],
    );
    let output = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name, "--nocapture"])
        .env("DEEPAGENT_WORKTREE_FIXTURE", &root)
        .env("PATH", "")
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
fn git(root: &Path, args: &[&str]) {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[tokio::test]
async fn git_sdk_provider_without_git_publishes_inherits_and_removes_recoverable_workspaces() {
    let Some(root) = fixture_child(
        "git_sdk_provider_without_git_publishes_inherits_and_removes_recoverable_workspaces",
    ) else {
        return;
    };
    let base = root.parent().unwrap().join("worktrees");
    let provider = GitWorktrees::new(&root, &base);
    let a = provider.create("source").await.unwrap();
    fs::write(Path::new(&a.path).join("base.txt"), "changed\n").unwrap();
    let output = provider.snapshot(&a).await.unwrap();
    let b = provider.create_from("consumer", &[output]).await.unwrap();
    assert_eq!(
        fs::read_to_string(Path::new(&b.path).join("base.txt")).unwrap(),
        "changed\n"
    );
    provider.remove("source").await.unwrap();
    assert!(!Path::new(&a.path).exists());
    // Reopen uses persisted ownership, not a fresh in-memory allow-list.
    GitWorktrees::new(&root, &base)
        .remove("consumer")
        .await
        .unwrap();
    assert_eq!(fs::read_to_string(root.join("base.txt")).unwrap(), "base\n");
}

struct Waiting {
    entered: tokio::sync::Notify,
    path: Mutex<Option<String>>,
}
#[async_trait]
impl SubAgentExecutor for Waiting {
    async fn execute(&self, context: SubAgentContext) -> Result<SubAgentResult> {
        *self.path.lock().unwrap() = Some(context.worktree.path);
        self.entered.notify_one();
        std::future::pending().await
    }
}

#[tokio::test]
async fn git_sdk_scheduler_protects_live_and_cancelled_clean_workspaces() {
    let Some(root) =
        fixture_child("git_sdk_scheduler_protects_live_and_cancelled_clean_workspaces")
    else {
        return;
    };
    let provider = GitWorktrees::new(&root, root.parent().unwrap().join("worktrees"));
    let executor = Waiting {
        entered: Default::default(),
        path: Default::default(),
    };
    let dag = PlanDag::new([PlanNode::new("node", "wait")]).unwrap();
    let scheduler = DagScheduler::new(&executor, &provider);
    let mut run = Box::pin(scheduler.run(&dag));
    tokio::select! { _ = executor.entered.notified() => {}, _ = &mut run => panic!("run should wait") }
    let path = executor.path.lock().unwrap().clone().unwrap();
    let name = Path::new(&path).file_name().unwrap().to_str().unwrap();
    assert!(
        provider.remove(name).await.is_err(),
        "live node must retain even a clean worktree"
    );
    drop(run);
    assert!(
        provider.remove(name).await.is_err(),
        "cancelled node retains lock for explicit recovery"
    );
    assert!(Path::new(&path).is_dir());
}
