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

fn persistent_tools(
    root: &Path,
    db: Arc<deepagent_persistence::Database>,
    session: deepagent_core::id::SessionId,
) -> Vec<Arc<dyn Tool>> {
    deepagent_builtins::builtin_tools(
        deepagent_builtins::BuiltinConfig::new(
            deepagent_builtins::WorkspaceRoot::new(root.to_owned()),
            Vec::<String>::new(),
        )
        .with_worktree_persistence(db, session),
    )
    .0
}
async fn invoke(
    tools: &[Arc<dyn Tool>],
    name: &str,
    args: serde_json::Value,
) -> deepagent_tools::ToolOutput {
    tools
        .iter()
        .find(|tool| tool.descriptor().name == name)
        .unwrap()
        .invoke(args)
        .await
        .unwrap()
}

#[tokio::test]
async fn git_sdk_session_binding_survives_database_and_registry_reopen() {
    let Some(root) = fixture_child("git_sdk_session_binding_survives_database_and_registry_reopen")
    else {
        return;
    };
    let session = deepagent_core::id::SessionId::new();
    let db_path = root.join("state.sqlite");
    let path = {
        let db = Arc::new(deepagent_persistence::Database::open(&db_path).unwrap());
        deepagent_persistence::event_store::EventStore::new(&db)
            .create_session(session, None, deepagent_core::clock::Timestamp::EPOCH)
            .unwrap();
        let tools = persistent_tools(&root, db, session);
        let out = invoke(&tools, "enter_worktree", json!({"name":"retained"})).await;
        assert!(out.ok, "{}", out.value);
        PathBuf::from(out.value["worktree_path"].as_str().unwrap())
    };
    let db = Arc::new(deepagent_persistence::Database::open(&db_path).unwrap());
    let other = deepagent_core::id::SessionId::new();
    let other_tools = persistent_tools(&root, db.clone(), other);
    assert!(
        !invoke(
            &other_tools,
            "exit_worktree",
            json!({"action":"remove","discard_changes":true})
        )
        .await
        .ok
    );
    assert!(path.is_dir());
    let tools = persistent_tools(&root, db.clone(), session);
    let kept = invoke(&tools, "exit_worktree", json!({"action":"keep"})).await;
    assert!(kept.ok, "{}", kept.value);
    assert!(path.is_dir());
    drop(tools);
    let tools = persistent_tools(&root, db.clone(), session);
    assert!(
        !invoke(
            &tools,
            "exit_worktree",
            json!({"action":"remove","discard_changes":true})
        )
        .await
        .ok
    );
    assert!(
        invoke(&tools, "enter_worktree", json!({"name":"removable"}))
            .await
            .ok
    );
    drop(tools);
    let tools = persistent_tools(&root, db, session);
    assert!(
        invoke(&tools, "exit_worktree", json!({"action":"remove"}))
            .await
            .ok
    );
    assert!(!root.join(".deepagent/worktrees/removable").exists());
}

struct LostReply {
    create: bool,
    remove: bool,
}
#[async_trait]
impl CommandExecutor for LostReply {
    fn native_git(&self) -> bool {
        true
    }
    async fn write_git(
        &self,
        request: deepagent_workspace::git_sdk::WriteRequest,
        cwd: &str,
    ) -> Result<CommandOutcome> {
        let fail = (self.create
            && matches!(
                request,
                deepagent_workspace::git_sdk::WriteRequest::EnterWorktree { .. }
            ))
            || (self.remove
                && matches!(
                    request,
                    deepagent_workspace::git_sdk::WriteRequest::RemoveWorktree { .. }
                ));
        let result = SystemExecutor.write_git(request, cwd).await?;
        if fail && result.exit_code == Some(0) {
            return Err(deepagent_core::CoreError::other(
                "injected lost reply after SDK mutation",
            ));
        }
        Ok(result)
    }
    async fn run(&self, _: &str, _: &str) -> Result<CommandOutcome> {
        panic!("persistent worktree must not spawn commands")
    }
}
fn fault_tools(
    root: &Path,
    db: Arc<deepagent_persistence::Database>,
    session: deepagent_core::id::SessionId,
    create: bool,
    remove: bool,
) -> Vec<Arc<dyn Tool>> {
    deepagent_builtins::builtin_tools(
        deepagent_builtins::BuiltinConfig::new(
            deepagent_builtins::WorkspaceRoot::new(root.to_owned()),
            Vec::<String>::new(),
        )
        .with_command_executor(Arc::new(LostReply { create, remove }))
        .with_worktree_persistence(db, session),
    )
    .0
}

#[tokio::test]
async fn git_sdk_session_binding_recovers_lost_create_and_remove_replies() {
    let Some(root) =
        fixture_child("git_sdk_session_binding_recovers_lost_create_and_remove_replies")
    else {
        return;
    };
    let session = deepagent_core::id::SessionId::new();
    let path = root.join("state.sqlite");
    {
        let db = Arc::new(deepagent_persistence::Database::open(&path).unwrap());
        deepagent_persistence::event_store::EventStore::new(&db)
            .create_session(session, None, deepagent_core::clock::Timestamp::EPOCH)
            .unwrap();
        let tools = fault_tools(&root, db, session, true, false);
        assert!(
            !invoke(&tools, "enter_worktree", json!({"name":"interrupted"}))
                .await
                .ok
        );
        assert!(root.join(".deepagent/worktrees/interrupted").exists());
    }
    {
        let db = Arc::new(deepagent_persistence::Database::open(&path).unwrap());
        let tools = fault_tools(&root, db, session, false, true);
        assert!(invoke(&tools, "enter_worktree", json!({})).await.ok);
        assert_eq!(
            fs::read_dir(root.join(".deepagent/worktrees"))
                .unwrap()
                .count(),
            1
        );
        assert!(
            !invoke(&tools, "exit_worktree", json!({"action":"remove"}))
                .await
                .ok
        );
        assert!(!root.join(".deepagent/worktrees/interrupted").exists());
    }
    let db = Arc::new(deepagent_persistence::Database::open(path).unwrap());
    let tools = persistent_tools(&root, db, session);
    assert!(
        !invoke(&tools, "exit_worktree", json!({"action":"keep"}))
            .await
            .ok
    );
    assert!(
        invoke(&tools, "exit_worktree", json!({"action":"remove"}))
            .await
            .ok
    );
    assert!(
        invoke(&tools, "enter_worktree", json!({"name":"next"}))
            .await
            .ok
    );
}

#[tokio::test]
async fn git_sdk_session_binding_refuses_changed_workspace_and_replaced_metadata() {
    let Some(root) =
        fixture_child("git_sdk_session_binding_refuses_changed_workspace_and_replaced_metadata")
    else {
        return;
    };
    let db = Arc::new(deepagent_persistence::Database::open(root.join("state.sqlite")).unwrap());
    let session = deepagent_core::id::SessionId::new();
    deepagent_persistence::event_store::EventStore::new(&db)
        .create_session(session, None, deepagent_core::clock::Timestamp::EPOCH)
        .unwrap();
    let tools = persistent_tools(&root, db.clone(), session);
    assert!(
        invoke(&tools, "enter_worktree", json!({"name":"guarded"}))
            .await
            .ok
    );
    drop(tools);
    let wrong_root = root.join("different");
    fs::create_dir(&wrong_root).unwrap();
    let tools = persistent_tools(&wrong_root, db.clone(), session);
    assert!(tools
        .iter()
        .find(|t| t.descriptor().name == "exit_worktree")
        .unwrap()
        .invoke(json!({"action":"keep"}))
        .await
        .is_err());
    let marker = root.join(".git/worktrees/guarded/deepagent-managed.json");
    let original = fs::read(&marker).unwrap();
    let mut changed: serde_json::Value = serde_json::from_slice(&original).unwrap();
    changed["owner"] = json!("another-operation");
    fs::write(&marker, changed.to_string()).unwrap();
    let tools = persistent_tools(&root, db.clone(), session);
    assert!(
        !invoke(&tools, "exit_worktree", json!({"action":"keep"}))
            .await
            .ok
    );
    assert!(root.join(".deepagent/worktrees/guarded").is_dir());
    fs::write(marker, original).unwrap();
    let tools = persistent_tools(&root, db, session);
    assert!(
        invoke(&tools, "exit_worktree", json!({"action":"remove"}))
            .await
            .ok
    );
}

#[tokio::test]
async fn git_sdk_session_binding_independent_registries_cannot_overwrite_each_other() {
    let Some(root) =
        fixture_child("git_sdk_session_binding_independent_registries_cannot_overwrite_each_other")
    else {
        return;
    };
    let db = Arc::new(deepagent_persistence::Database::open(root.join("state.sqlite")).unwrap());
    let session = deepagent_core::id::SessionId::new();
    deepagent_persistence::event_store::EventStore::new(&db)
        .create_session(session, None, deepagent_core::clock::Timestamp::EPOCH)
        .unwrap();
    let a = persistent_tools(&root, db.clone(), session);
    let b = persistent_tools(&root, db.clone(), session);
    let (a, b) = tokio::join!(
        invoke(&a, "enter_worktree", json!({"name":"one"})),
        invoke(&b, "enter_worktree", json!({"name":"two"}))
    );
    assert_eq!(usize::from(a.ok) + usize::from(b.ok), 1);
    assert_eq!(
        fs::read_dir(root.join(".deepagent/worktrees"))
            .unwrap()
            .count(),
        1
    );
    let tools = persistent_tools(&root, db, session);
    assert!(
        invoke(&tools, "exit_worktree", json!({"action":"remove"}))
            .await
            .ok
    );
}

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

#[tokio::test]
async fn git_sdk_session_binding_pending_creation_can_be_kept_without_deleting_files() {
    let Some(root) = fixture_child(
        "git_sdk_session_binding_pending_creation_can_be_kept_without_deleting_files",
    ) else {
        return;
    };
    let db = Arc::new(deepagent_persistence::Database::open(root.join("state.sqlite")).unwrap());
    let session = deepagent_core::id::SessionId::new();
    deepagent_persistence::event_store::EventStore::new(&db)
        .create_session(session, None, deepagent_core::clock::Timestamp::EPOCH)
        .unwrap();
    let tools = fault_tools(&root, db.clone(), session, true, false);
    assert!(
        !invoke(&tools, "enter_worktree", json!({"name":"kept-pending"}))
            .await
            .ok
    );
    drop(tools);
    let tools = persistent_tools(&root, db.clone(), session);
    assert!(
        invoke(&tools, "exit_worktree", json!({"action":"keep"}))
            .await
            .ok
    );
    assert!(root.join(".deepagent/worktrees/kept-pending").exists());
    assert!(
        invoke(&tools, "enter_worktree", json!({"name":"after-keep"}))
            .await
            .ok
    );
}
