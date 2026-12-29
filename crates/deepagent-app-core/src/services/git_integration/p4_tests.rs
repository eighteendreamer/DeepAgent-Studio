use super::*;
use async_trait::async_trait;
use deepagent_builtins::bash_tool::CommandExecutor;
use deepagent_verification::{Command, CommandOutput, CommandRunner, VerificationStep};
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio_util::sync::CancellationToken;

struct Fixture {
    _temp: tempfile::TempDir,
    root: PathBuf,
    manager: ManagedWorktrees,
    queue: Arc<GitIntegrationQueue>,
    id: String,
}
fn fixture() -> Fixture {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("repo");
    let repo = git2::Repository::init(&root).unwrap();
    let mut config = repo.config().unwrap();
    config
        .set_str("core.hooksPath", "disabled-fixture-hooks")
        .unwrap();
    config.set_bool("commit.gpgsign", false).unwrap();
    config.set_bool("core.autocrlf", false).unwrap();
    fs::write(root.join("file"), "base\n").unwrap();
    commit(&repo);
    let manager = ManagedWorktrees::new(&root, temp.path().join("worktrees"));
    let source = manager
        .create("source", &manager.baseline().unwrap(), &[])
        .unwrap();
    fs::write(source.join("file"), "delivered\n").unwrap();
    let output = manager.snapshot("source", &source).unwrap();
    let queue = Arc::new(GitIntegrationQueue::new(
        Arc::new(Database::open(temp.path().join("queue.db")).unwrap()),
        &root,
        temp.path().join("worktrees"),
    ));
    let id = queue.enqueue("p4", &[output]).unwrap().id;
    queue.prepare(&id).unwrap();
    Fixture {
        _temp: temp,
        root,
        manager,
        queue,
        id,
    }
}
fn commit(repo: &git2::Repository) {
    let mut index = repo.index().unwrap();
    index
        .add_all(["*"], git2::IndexAddOption::DEFAULT, None)
        .unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let sig = git2::Signature::now("Fixture", "fixture@example.invalid").unwrap();
    let parent = repo.head().ok().and_then(|h| h.peel_to_commit().ok());
    repo.commit(
        Some("HEAD"),
        &sig,
        &sig,
        "fixture",
        &tree,
        &parent.iter().collect::<Vec<_>>(),
    )
    .unwrap();
}
fn steps() -> Vec<VerificationStep> {
    vec![VerificationStep::test(Command::parse("fixture-check"))]
}
struct Exit(i32);

#[tokio::test]
async fn git_p4_desktop_retry_uses_kernel_without_model_and_binds_reviewed_candidate() {
    let f = fixture();
    let manager = ManagedWorktrees::new(&f.root, ManagedWorktrees::dag_base(&f.root));
    let source = manager
        .create("desktop-source", &manager.baseline().unwrap(), &[])
        .unwrap();
    fs::write(
        source.join("Cargo.toml"),
        "[package]\nname='p4-retry'\nversion='0.0.0'\nedition='2021'\n[workspace]\n",
    )
    .unwrap();
    fs::create_dir(source.join("src")).unwrap();
    fs::write(source.join("src/lib.rs"), "pub fn answer() -> u8 { 42 }\n").unwrap();
    fs::write(source.join(".gitignore"), "/target/\n/Cargo.lock\n").unwrap();
    let output = manager.snapshot("desktop-source", &source).unwrap();
    let db = Arc::new(Database::open(f._temp.path().join("desktop.db")).unwrap());
    let queue = GitIntegrationQueue::for_project(db.clone(), &f.root).unwrap();
    let entry = queue.enqueue("desktop", &[output]).unwrap();
    let prepared = queue.prepare(&entry.id).unwrap();
    let revision = prepared.candidate.as_ref().unwrap().revision.clone();
    let transport = Arc::new(deepagent_models::MockTransport::new(Vec::<String>::new()));
    let settings = Arc::new(crate::SettingsService::new(
        db.clone(),
        transport.clone(),
        Arc::new(crate::secret_store::MemorySecretStore::new()),
    ));
    settings
        .set_active_permission_preset(crate::settings::PermissionPreset::FullAccess)
        .unwrap();
    settings
        .set_sandbox_mode(crate::settings::SandboxMode::FullAccess)
        .unwrap();
    let chat = crate::ChatService::new(db.clone(), settings.clone(), transport, &f.root)
        .with_tool_results_dir(f._temp.path().join("tool-results"));
    assert!(chat
        .validate_git_integration(
            &f.root,
            &entry.id,
            "wrong",
            "git-retry-stale",
            |_| {},
            |_| {}
        )
        .await
        .is_err());
    assert!(deepagent_persistence::run_store::RunStore::new(&db)
        .get("git-retry-stale")
        .unwrap()
        .is_none());
    let result = chat
        .validate_git_integration(
            &f.root,
            &entry.id,
            &revision,
            "git-retry-real",
            |_| {},
            |_| {},
        )
        .await
        .unwrap();
    assert_eq!(result.verification.as_ref().unwrap().status, "passed");
    assert_eq!(result.state, "prepared");
    let store = deepagent_persistence::run_store::RunStore::new(&db);
    assert_eq!(
        store
            .get("git-retry-real")
            .unwrap()
            .unwrap()
            .terminal_kind
            .as_deref(),
        Some("succeeded")
    );
    let events = store.events_after("git-retry-real", None).unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|e| e.event_type == "run_terminal")
            .count(),
        1
    );
    assert!(events.iter().any(|e| e.event_type == "tool_completed"));
    assert!(!events
        .iter()
        .any(|e| e.event_type == "model_request_started"));
    assert_eq!(fs::read_to_string(f.root.join("file")).unwrap(), "base\n");
    assert_eq!(
        result.verification.as_ref().unwrap().run_id.as_deref(),
        Some("git-retry-real")
    );
    // Explicit permission denial remains authoritative even under FullAccess.
    settings
        .set_permission_rules(deepagent_hooks::PermissionRules::new(
            [],
            [],
            ["Bash(cargo:*)".to_string()],
        ))
        .unwrap();
    let denied = chat
        .validate_git_integration(
            &f.root,
            &entry.id,
            &revision,
            "git-retry-denied",
            |_| {},
            |_| {},
        )
        .await
        .unwrap();
    assert_eq!(denied.state, "validation_failed");
    assert_eq!(denied.verification.as_ref().unwrap().status, "failed");
    assert!(queue.accept(&entry.id, &revision).is_err());
    settings
        .set_permission_rules(deepagent_hooks::PermissionRules::default())
        .unwrap();
    // Re-create the service to prove retry does not rely on a live parent run.
    let reopened = crate::ChatService::new(
        db.clone(),
        settings.clone(),
        Arc::new(deepagent_models::MockTransport::new(Vec::<String>::new())),
        &f.root,
    )
    .with_tool_results_dir(f._temp.path().join("tool-results"))
    .with_sandbox_backend_registry(Arc::new(crate::SandboxBackendRegistry::new(
        crate::SandboxBackendKind::LinuxBubblewrap,
        vec![
            Arc::new(GitValidationBackend(crate::DirectSandboxBackend::new()))
                as Arc<dyn crate::SandboxBackend>,
            Arc::new(crate::DirectSandboxBackend::new()) as Arc<dyn crate::SandboxBackend>,
        ],
    )));
    let retried = reopened
        .validate_git_integration(
            &f.root,
            &entry.id,
            &revision,
            "git-retry-reopened",
            |_| {},
            |_| {},
        )
        .await
        .unwrap();
    assert_eq!(retried.verification.unwrap().status, "passed");
    settings
        .set_approval_policy(crate::settings::ApprovalPolicy::AlwaysAsk)
        .unwrap();
    settings
        .set_permission_rules(deepagent_hooks::PermissionRules::new(
            [],
            ["Bash(cargo:*)".to_string()],
            [],
        ))
        .unwrap();
    let pending = reopened.pending_approvals();
    let rejected = reopened
        .validate_git_integration(
            &f.root,
            &entry.id,
            &revision,
            "git-retry-human-denied",
            |_| {},
            move |request| {
                assert!(pending.resolve_approved(&request.call_id, false));
            },
        )
        .await
        .unwrap();
    assert_eq!(rejected.verification.unwrap().status, "failed");
    let pending = reopened.pending_approvals();
    let accepted = reopened
        .validate_git_integration(
            &f.root,
            &entry.id,
            &revision,
            "git-retry-human-approved",
            |_| {},
            move |request| {
                assert!(pending.resolve_approved(&request.call_id, true));
            },
        )
        .await
        .unwrap();
    assert_eq!(accepted.verification.unwrap().status, "passed");
    settings
        .set_active_permission_preset(crate::settings::PermissionPreset::FullAccess)
        .unwrap();
    settings
        .set_permission_rules(deepagent_hooks::PermissionRules::default())
        .unwrap();
    // Direct FullAccess deliberately bypasses the legacy injected executor.
    // AutoReview exercises that existing controlled-executor seam without a
    // production override or weakening the runtime's backend selection.
    settings
        .set_approval_policy(crate::settings::ApprovalPolicy::AutoReview)
        .unwrap();
    settings
        .set_sandbox_mode(crate::settings::SandboxMode::WorkspaceWrite)
        .unwrap();
    let process = Arc::new(RetryControlled::default());
    let cancellable = reopened.clone().with_sandbox_backend_registry(Arc::new(
        crate::SandboxBackendRegistry::new(
            crate::SandboxBackendKind::LinuxBubblewrap,
            vec![Arc::new(RetryBackend(process.clone())) as Arc<dyn crate::SandboxBackend>],
        ),
    ));
    let run = cancellable.validate_git_integration(
        &f.root,
        &entry.id,
        &revision,
        "git-retry-cancel",
        |_| {},
        |_| {},
    );
    let observe = async {
        tokio::time::timeout(
            std::time::Duration::from_secs(10),
            process.started.notified(),
        )
        .await
        .unwrap();
        assert!(cancellable.cancel_session("git-retry-cancel"));
        tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        assert!(!process.reaped.load(Ordering::SeqCst));
        assert!(store
            .get("git-retry-cancel")
            .unwrap()
            .unwrap()
            .terminal_kind
            .is_none());
        assert!(queue.prepare(&entry.id).is_err());
    };
    let (cancelled, _) = tokio::join!(run, observe);
    assert_eq!(cancelled.unwrap().verification.unwrap().status, "cancelled");
    assert!(process.reaped.load(Ordering::SeqCst));
    assert_eq!(
        store
            .get("git-retry-cancel")
            .unwrap()
            .unwrap()
            .terminal_kind
            .as_deref(),
        Some("cancelled")
    );
}

#[derive(Default)]
struct RetryControlled {
    started: tokio::sync::Notify,
    reaped: std::sync::atomic::AtomicBool,
}
#[async_trait]
impl deepagent_builtins::CommandExecutor for RetryControlled {
    async fn run(&self, _: &str, _: &str) -> Result<deepagent_builtins::CommandOutcome> {
        panic!("retry must use controlled execution")
    }
    async fn run_controlled(
        &self,
        _: &str,
        _: &str,
        _: deepagent_builtins::CommandShell,
        cancel: Arc<std::sync::atomic::AtomicBool>,
        _: std::time::Duration,
    ) -> Result<deepagent_builtins::CommandOutcome> {
        self.started.notify_one();
        deepagent_runtime::cancellation::wait_for_legacy_flag(cancel).await;
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
        self.reaped.store(true, Ordering::SeqCst);
        Ok(deepagent_builtins::CommandOutcome {
            exit_code: Some(1),
            stdout: String::new(),
            stderr: "fixture cancelled".into(),
        })
    }
}
struct RetryBackend(Arc<RetryControlled>);

struct GitValidationBackend(crate::DirectSandboxBackend);

#[async_trait]
impl crate::SandboxBackend for GitValidationBackend {
    fn capabilities(&self) -> crate::SandboxCapabilities {
        crate::SandboxCapabilities {
            kind: crate::SandboxBackendKind::LinuxBubblewrap,
            available: true,
            supports_one_shot: true,
            supports_interactive_pty: false,
            supports_network_toggle: false,
            supports_readonly_mapping: true,
            message: "P4 validation command fixture".into(),
        }
    }

    async fn execute(
        &self,
        request: crate::SandboxExecutionRequest,
    ) -> Result<crate::SandboxExecutionResult> {
        self.0.execute(request).await
    }
}

#[async_trait]
impl crate::SandboxBackend for RetryBackend {
    fn capabilities(&self) -> crate::SandboxCapabilities {
        crate::SandboxCapabilities {
            kind: crate::SandboxBackendKind::LinuxBubblewrap,
            available: true,
            supports_one_shot: true,
            supports_interactive_pty: false,
            supports_network_toggle: false,
            supports_readonly_mapping: true,
            message: "P4 controlled sandbox fixture".into(),
        }
    }

    async fn execute(
        &self,
        request: crate::SandboxExecutionRequest,
    ) -> Result<crate::SandboxExecutionResult> {
        let outcome = self
            .0
            .run_controlled_with_environment(
                &request.command,
                &request.cwd.to_string_lossy(),
                request.shell,
                request.cancel,
                request.timeout,
                &request.environment,
            )
            .await?;
        Ok(crate::SandboxExecutionResult {
            outcome,
            backend: crate::SandboxBackendKind::LinuxBubblewrap,
            artifacts: Vec::new(),
        })
    }
}
#[async_trait]
impl CommandRunner for Exit {
    async fn run(&self, _: &Command) -> Result<CommandOutput> {
        Ok(CommandOutput {
            exit_code: Some(self.0),
            stdout: "do not persist raw test output".into(),
            stderr: String::new(),
        })
    }
}

#[tokio::test]
async fn git_p4_validation_binds_oid_and_failure_cannot_be_bypassed_by_reprepare() {
    let f = fixture();
    let failed = f
        .queue
        .clone()
        .validate(
            f.id.clone(),
            steps(),
            Arc::new(Exit(1)),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    let revision = failed.candidate.as_ref().unwrap().revision.clone();
    assert_eq!(failed.verification.as_ref().unwrap().status, "failed");
    assert!(f.queue.accept(&f.id, &revision).is_err());
    f.queue.prepare(&f.id).unwrap();
    assert!(f
        .queue
        .accept(
            &f.id,
            &f.queue.list().unwrap()[0]
                .candidate
                .as_ref()
                .unwrap()
                .revision
        )
        .is_err());
    let checked = f
        .queue
        .clone()
        .validate(
            f.id.clone(),
            steps(),
            Arc::new(Exit(0)),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    let evidence = checked.verification.as_ref().unwrap();
    assert_eq!(evidence.status, "passed");
    assert_eq!(
        evidence.revision,
        checked.candidate.as_ref().unwrap().revision
    );
    assert!(!serde_json::to_string(&checked)
        .unwrap()
        .contains("do not persist raw test output"));
    f.queue.accept(&f.id, &evidence.revision).unwrap();
    let row = &f.queue.list().unwrap()[0];
    assert_eq!(row.state, "merged");
    assert!(row
        .history
        .windows(2)
        .all(|pair| pair[0].sequence < pair[1].sequence));
    assert!(row
        .history
        .iter()
        .any(|event| event.phase == "validation_failed"));
    assert_eq!(
        fs::read_to_string(f.root.join("file")).unwrap(),
        "delivered\n"
    );
    let candidate = row.candidate.as_ref().unwrap();
    fs::write(candidate.path.join("user-file"), "keep\n").unwrap();
    assert!(f.queue.cleanup_candidate(&f.id).is_err());
    assert_eq!(
        fs::read_to_string(candidate.path.join("user-file")).unwrap(),
        "keep\n"
    );
    assert_eq!(f.queue.list().unwrap()[0].cleanup_state, "retained");
    fs::remove_file(candidate.path.join("user-file")).unwrap();
    f.queue.cleanup_candidate(&f.id).unwrap();
    f.queue.archive(&f.id).unwrap();
    f.queue.archive(&f.id).unwrap();
    assert!(f.queue.list().unwrap().is_empty());
}

struct MovingTarget {
    root: PathBuf,
}
#[async_trait]
impl CommandRunner for MovingTarget {
    async fn run(&self, _: &Command) -> Result<CommandOutput> {
        fs::write(self.root.join("user-main"), "keep\n").unwrap();
        commit(&git2::Repository::open(&self.root).unwrap());
        Exit(0).run(&Command::parse("fixture-check")).await
    }
}
#[tokio::test]
async fn git_p4_pass_cannot_validate_a_target_that_moved_during_the_check() {
    let f = fixture();
    let row = f
        .queue
        .clone()
        .validate(
            f.id.clone(),
            steps(),
            Arc::new(MovingTarget {
                root: f.root.clone(),
            }),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(row.state, "stale");
    assert_eq!(row.verification.as_ref().unwrap().status, "stale");
    assert_eq!(
        fs::read_to_string(f.root.join("user-main")).unwrap(),
        "keep\n"
    );
    assert_eq!(fs::read_to_string(f.root.join("file")).unwrap(), "base\n");
}

struct Held {
    started: Arc<tokio::sync::Notify>,
    release: Arc<tokio::sync::Notify>,
    calls: Arc<AtomicUsize>,
}
#[async_trait]
impl CommandRunner for Held {
    async fn run(&self, _: &Command) -> Result<CommandOutput> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        self.started.notify_one();
        self.release.notified().await;
        Exit(0).run(&Command::parse("fixture-check")).await
    }
}
#[tokio::test]
async fn git_p4_dropped_caller_retains_execution_lease_until_runner_finishes() {
    let f = fixture();
    let started = Arc::new(tokio::sync::Notify::new());
    let release = Arc::new(tokio::sync::Notify::new());
    let token = CancellationToken::new();
    let calls = Arc::new(AtomicUsize::new(0));
    let mut suite = steps();
    suite.extend(steps());
    let task = tokio::spawn(f.queue.clone().validate(
        f.id.clone(),
        suite,
        Arc::new(Held {
            started: started.clone(),
            release: release.clone(),
            calls: calls.clone(),
        }),
        token.clone(),
    ));
    tokio::time::timeout(std::time::Duration::from_secs(10), started.notified())
        .await
        .unwrap();
    let candidate = f.queue.list().unwrap()[0].candidate.clone().unwrap();
    task.abort();
    let _ = task.await;
    assert!(token.is_cancelled());
    assert!(f.manager.remove(&candidate.name).is_err());
    assert!(f.queue.prepare(&f.id).is_err());
    release.notify_one();
    for _ in 0..200 {
        if f.queue.list().unwrap()[0].state != "validating" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    assert_eq!(
        f.queue.list().unwrap()[0]
            .verification
            .as_ref()
            .unwrap()
            .status,
        "cancelled"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn git_p4_empty_and_escaping_suites_never_produce_verification_evidence() {
    let f = fixture();
    assert!(f
        .queue
        .clone()
        .validate(
            f.id.clone(),
            Vec::new(),
            Arc::new(Exit(0)),
            CancellationToken::new()
        )
        .await
        .is_err());
    let outside = VerificationStep::test(
        Command::parse("fixture-check").in_dir(f._temp.path().to_string_lossy()),
    );
    assert!(f
        .queue
        .clone()
        .validate(
            f.id.clone(),
            vec![outside],
            Arc::new(Exit(0)),
            CancellationToken::new()
        )
        .await
        .is_err());
    let row = &f.queue.list().unwrap()[0];
    assert!(row.verification.is_none());
    assert_eq!(row.state, "prepared");
}

#[tokio::test]
async fn git_p4_individually_compiling_outputs_can_fail_real_combination_verification() {
    let f = fixture();
    f.queue.abandon(&f.id).unwrap();
    f.queue.cleanup_candidate(&f.id).unwrap();
    f.queue.archive(&f.id).unwrap();
    let main = format!(
        "mod value;\n{}\nfn main() {{ println!(\"{{}}\", value::call()); }}\n",
        "// independent region\n".repeat(12)
    );
    fs::write(f.root.join("main.rs"), &main).unwrap();
    fs::write(f.root.join("value.rs"), "pub fn call() -> i32 { 1 }\n").unwrap();
    commit(&git2::Repository::open(&f.root).unwrap());
    let baseline = f.manager.baseline().unwrap();
    let a = f.manager.create("api-a", &baseline, &[]).unwrap();
    fs::write(
        a.join("value.rs"),
        "pub fn call(value: i32) -> i32 { value }\n",
    )
    .unwrap();
    fs::write(
        a.join("main.rs"),
        main.replace("value::call()", "value::call(1)"),
    )
    .unwrap();
    let b = f.manager.create("caller-b", &baseline, &[]).unwrap();
    fs::write(b.join("main.rs"), format!("mod extra;\n{main}")).unwrap();
    fs::write(
        b.join("extra.rs"),
        "fn extra() -> i32 { crate::value::call() }\n",
    )
    .unwrap();
    let runner = deepagent_verification::SystemCommandRunner;
    let command = Command::new(
        "rustc",
        [
            "--edition=2021".into(),
            "main.rs".into(),
            "-o".into(),
            f._temp.path().join("check.exe").to_string_lossy().into(),
        ],
    );
    for source in [&a, &b] {
        let result = runner
            .run(&command.clone().in_dir(source.to_string_lossy()))
            .await
            .unwrap();
        assert!(result.success(), "{}", result.stderr);
    }
    let inputs = [
        f.manager.snapshot("api-a", &a).unwrap(),
        f.manager.snapshot("caller-b", &b).unwrap(),
    ];
    let entry = f.queue.enqueue("combination", &inputs).unwrap();
    assert_eq!(f.queue.prepare(&entry.id).unwrap().state, "prepared");
    let checked = f
        .queue
        .clone()
        .validate(
            entry.id.clone(),
            vec![VerificationStep::test(command)],
            Arc::new(runner),
            CancellationToken::new(),
        )
        .await
        .unwrap();
    assert_eq!(checked.state, "validation_failed");
    assert!(!checked.verification.as_ref().unwrap().checks[0].passed);
    assert!(f
        .queue
        .accept(&entry.id, &checked.candidate.unwrap().revision)
        .is_err());
    assert_eq!(fs::read_to_string(f.root.join("main.rs")).unwrap(), main);
    assert!(a.join("main.rs").exists() && b.join("extra.rs").exists());
}

#[test]
fn git_p4_reopens_both_validation_crash_boundaries_without_resetting_user_edits() {
    if let Some(root) = std::env::var_os("DEEPAGENT_GIT_P4_CRASH_ROOT") {
        let root = PathBuf::from(root);
        let queue = GitIntegrationQueue::new(
            Arc::new(Database::open(root.parent().unwrap().join("queue.db")).unwrap()),
            &root,
            root.parent().unwrap().join("worktrees"),
        );
        let _queue_lock = queue.lock().unwrap();
        let (raw, mut rows) = queue.load().unwrap();
        let candidate = rows[0].candidate.clone().unwrap();
        let _lease = queue
            .manager()
            .begin_execution(&candidate.name, &candidate.path)
            .unwrap();
        rows[0].state = "validating".into();
        rows[0].verification_required = true;
        rows[0].verification = Some(IntegrationVerification {
            run_id: None,
            revision: candidate.revision,
            baseline: candidate.baseline,
            plan_digest: "fixture".into(),
            status: "running".into(),
            checks: Vec::new(),
        });
        rows[0].record("validating").unwrap();
        queue.save(raw.as_deref(), &rows).unwrap();
        if std::env::var("DEEPAGENT_GIT_P4_CRASH_STAGE").unwrap() == "unlocked" {
            queue
                .manager()
                .set_running(&candidate.name, &candidate.path, false)
                .unwrap();
        }
        std::process::exit(77);
    }
    for stage in ["locked", "unlocked"] {
        let f = fixture();
        let candidate = f.queue.list().unwrap()[0].candidate.clone().unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "git_integration::p4_tests::git_p4_reopens_both_validation_crash_boundaries_without_resetting_user_edits"])
            .env("DEEPAGENT_GIT_P4_CRASH_ROOT", &f.root)
            .env("DEEPAGENT_GIT_P4_CRASH_STAGE", stage).output().unwrap().status;
        assert_eq!(status.code(), Some(77));
        fs::write(candidate.path.join("file"), "user edits after crash\n").unwrap();
        fs::write(f.root.join("user-main"), "user main\n").unwrap();
        let recovered = f.queue.reconcile(&f.id).unwrap();
        assert_eq!(recovered.state, "validation_failed");
        assert_eq!(recovered.verification.unwrap().status, "interrupted");
        assert_eq!(
            fs::read_to_string(candidate.path.join("file")).unwrap(),
            "user edits after crash\n"
        );
        assert_eq!(
            fs::read_to_string(f.root.join("user-main")).unwrap(),
            "user main\n"
        );
        f.queue.abandon(&f.id).unwrap();
        assert!(f.queue.cleanup_candidate(&f.id).is_err());
        assert!(candidate.path.exists());
    }
}
