//! Reuse the parent run's existing verifier with a candidate-bound tool face.
use super::*;
use deepagent_runtime::CancellationTree;

impl ChatSubagentRunner {
    pub(crate) async fn deliver_integration(
        &self,
        queue: Arc<crate::git_integration::GitIntegrationQueue>,
        entry: &crate::git_integration::IntegrationEntry,
        outputs: Vec<deepagent_subagents::WorktreeOutput>,
    ) -> Result<String> {
        if self.access == deepagent_builtins::FsAccess::ReadOnly {
            return Err(CoreError::invalid("只读任务不能合入成果"));
        }
        // Match SandboxBackendCommandExecutor::native_git: an approval does
        // not turn a confined executor into authority for host SDK writes.
        if self.access != deepagent_builtins::FsAccess::Full
            || self.local_execution_mode != crate::settings::LocalExecutionMode::Direct
        {
            return Err(CoreError::invalid(
                "当前运行策略不允许宿主 SDK 自动合入，成果已保留，请在 Git 面板审阅",
            ));
        }
        let parent = self
            .parent_verification
            .get()
            .and_then(std::sync::Weak::upgrade)
            .ok_or_else(|| CoreError::invalid("parent delivery authority is unavailable"))?;
        let revision = entry
            .candidate
            .as_ref()
            .ok_or_else(|| CoreError::invalid("candidate missing"))?
            .revision
            .clone();
        let tool = Arc::new(IntegrationDelivery {
            runner: self.clone(),
            queue,
            id: entry.id.clone(),
            revision: revision.clone(),
            outputs,
        });
        let result = parent
            .execute_internal(tool, serde_json::json!({"id":entry.id,"revision":revision}))
            .await?;
        if !result.output.ok {
            return Err(CoreError::other(result.output.value.to_string()));
        }
        Ok(result.output.value.to_string())
    }
    pub(crate) fn integration_verifier(
        &self,
        root: &Path,
    ) -> Result<(
        Arc<dyn deepagent_verification::CommandRunner>,
        CancellationTree,
    )> {
        let parent = self
            .parent_verification
            .get()
            .and_then(std::sync::Weak::upgrade)
            .ok_or_else(|| CoreError::invalid("parent verification context is unavailable"))?;
        let (registry, _) = self.host.build_registry(
            root,
            self.access,
            None,
            None,
            Some(self.local_execution_mode),
            self.bash_full_access,
        )?;
        let (commands, cancellation) = parent.for_workspace(root, Arc::new(registry))?;
        Ok((Arc::new(commands), cancellation))
    }
}

/// Host-generated delivery shares the parent pipeline. The model cannot
/// substitute a repository/path/revision or self-approve an integration.
struct IntegrationDelivery {
    runner: ChatSubagentRunner,
    queue: Arc<crate::git_integration::GitIntegrationQueue>,
    id: String,
    revision: String,
    outputs: Vec<deepagent_subagents::WorktreeOutput>,
}

#[async_trait::async_trait]
impl deepagent_tools::Tool for IntegrationDelivery {
    fn descriptor(&self) -> deepagent_tools::ToolDescriptor {
        deepagent_tools::ToolDescriptor {
            name: "git_integrate".into(),
            description: "Merge this verified task result into its frozen target branch and clean its unmodified temporary workspaces".into(),
            parameters: serde_json::json!({"type":"object","properties":{"id":{"type":"string","const":self.id},"revision":{"type":"string","const":self.revision}},"required":["id","revision"],"additionalProperties":false}),
            risk: deepagent_tools::RiskLevel::High,
            required_permissions: PermissionSet::from_iter_perms([Permission::WorkspaceWrite]),
        }
    }
    async fn invoke(&self, _: serde_json::Value) -> Result<deepagent_tools::ToolOutput> {
        Err(CoreError::invalid(
            "delivery requires the parent execution context",
        ))
    }
    async fn invoke_with_context(
        &self,
        arguments: serde_json::Value,
        context: deepagent_tools::ToolExecutionContext,
    ) -> Result<deepagent_tools::ToolOutput> {
        if context.is_cancelled() {
            return Err(CoreError::invalid("delivery cancelled"));
        }
        if arguments["id"].as_str() != Some(self.id.as_str())
            || arguments["revision"].as_str() != Some(self.revision.as_str())
        {
            return Err(CoreError::invalid("delivery candidate changed"));
        }
        let queue = self.queue.clone();
        let id = self.id.clone();
        let revision = self.revision.clone();
        tokio::task::spawn_blocking(move || queue.accept(&id, &revision))
            .await
            .map_err(|e| CoreError::other(format!("delivery worker: {e}")))??;
        let mut retained = Vec::new();
        for output in &self.outputs {
            if context.is_cancelled() {
                retained.push(
                    serde_json::json!({"name":output.worktree.name,"reason":"cleanup cancelled"}),
                );
                continue;
            }
            match deepagent_builtins::SubagentRunner::cleanup(&self.runner, &output.worktree.name)
                .await
            {
                Ok(_) => {
                    if let Some(revision) = output.revision.clone() {
                        let root = self.runner.root.clone();
                        let base = self.runner.worktree_base();
                        let name = output.worktree.name.clone();
                        let collected = tokio::task::spawn_blocking(move || {
                            deepagent_workspace::git_sdk::ManagedWorktrees::new(root, base)
                                .collect_output(&name, &revision)
                        })
                        .await;
                        match collected {
                            Ok(Ok(())) => {},
                            Ok(Err(error)) => retained.push(serde_json::json!({"name":output.worktree.name,"reason":error.to_string()})),
                            Err(error) => retained.push(serde_json::json!({"name":output.worktree.name,"reason":format!("cleanup worker: {error}")})),
                        }
                    }
                }
                Err(error) => retained.push(
                    serde_json::json!({"name":output.worktree.name,"reason":error.to_string()}),
                ),
            }
        }
        if !context.is_cancelled() {
            let queue = self.queue.clone();
            let id = self.id.clone();
            let cleanup = tokio::task::spawn_blocking(move || {
                queue.cleanup_candidate(&id)?;
                queue.archive(&id)
            })
            .await;
            match cleanup {
                Ok(Ok(())) => {},
                Ok(Err(error)) => retained.push(serde_json::json!({"name":"integration candidate","reason":error.to_string()})),
                Err(error) => retained.push(serde_json::json!({"name":"integration candidate","reason":format!("cleanup worker: {error}")})),
            }
        } else {
            retained.push(
                serde_json::json!({"name":"integration candidate","reason":"cleanup cancelled"}),
            );
        }
        Ok(deepagent_tools::ToolOutput::success(
            serde_json::json!({"merged":true,"revision":self.revision,"retained_for_recovery":retained}),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verification_commands::{VerificationCommandContext, VerificationCommands};
    use deepagent_verification::{Command, CommandRunner};

    struct Passed;
    #[async_trait::async_trait]
    impl CommandRunner for Passed {
        async fn run(&self, _: &Command) -> Result<deepagent_verification::CommandOutput> {
            Ok(deepagent_verification::CommandOutput {
                exit_code: Some(0),
                stdout: String::new(),
                stderr: String::new(),
            })
        }
    }
    struct DeliveryApproval(std::sync::atomic::AtomicBool);
    #[async_trait::async_trait]
    impl deepagent_runtime::ApprovalGate for DeliveryApproval {
        async fn request(
            &self,
            request: deepagent_runtime::ApprovalRequest,
        ) -> deepagent_runtime::ApprovalDecision {
            assert_eq!(request.tool, "git_integrate");
            if self.0.load(std::sync::atomic::Ordering::SeqCst) {
                deepagent_runtime::ApprovalDecision::Allow
            } else {
                deepagent_runtime::ApprovalDecision::Deny
            }
        }
    }

    #[tokio::test]
    async fn git_delivery_uses_parent_approval_then_merges_and_cleans_owned_outputs() {
        use deepagent_persistence::subagent_store::{SubagentRunRecord, SubagentRunStore};
        use deepagent_workspace::git_sdk::ManagedWorktrees;
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("repo");
        let repo = git2::Repository::init(&root).unwrap();
        let mut config = repo.config().unwrap();
        config
            .set_str("core.hooksPath", "disabled-fixture-hooks")
            .unwrap();
        config.set_bool("commit.gpgsign", false).unwrap();
        config.set_bool("core.autocrlf", false).unwrap();
        std::fs::write(root.join("file.txt"), "base\n").unwrap();
        let mut index = repo.index().unwrap();
        index.add_path(Path::new("file.txt")).unwrap();
        index.write().unwrap();
        let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
        let signature = git2::Signature::now("Fixture", "fixture@example.invalid").unwrap();
        let baseline = repo
            .commit(Some("HEAD"), &signature, &signature, "baseline", &tree, &[])
            .unwrap();
        let manager = ManagedWorktrees::new(&root, ManagedWorktrees::dag_base(&root));
        let source = manager.create("child", &baseline.to_string(), &[]).unwrap();
        std::fs::write(source.join("file.txt"), "delivered\n").unwrap();
        let revision = manager.snapshot("child", &source).unwrap();
        let mut runner = crate::subagent_runner::tests::audit_child_runner(
            &root,
            Arc::new(deepagent_models::MockTransport::new(Vec::<String>::new())),
        );
        SubagentRunStore::new(&runner.db)
            .create(&SubagentRunRecord {
                id: "child".into(),
                parent_run_id: runner.parent_run_id.clone(),
                origin_parent_run_id: runner.parent_run_id.clone(),
                state: "completed".into(),
                agent_type: "fixture".into(),
                transcript_path: None,
                worktree_path: Some(source.to_string_lossy().into()),
                summary: Some("done".into()),
                created_at: 1,
                updated_at: 2,
                finished_at: Some(2),
                resume_count: 0,
            })
            .unwrap();
        let queue = Arc::new(
            crate::git_integration::GitIntegrationQueue::for_project(runner.db.clone(), &root)
                .unwrap(),
        );
        let row = queue
            .enqueue(&runner.parent_run_id, std::slice::from_ref(&revision))
            .unwrap();
        queue.prepare(&row.id).unwrap();
        let row = queue
            .clone()
            .validate(
                row.id,
                vec![deepagent_verification::VerificationStep::test(
                    Command::parse("fixture"),
                )],
                Arc::new(Passed),
                tokio_util::sync::CancellationToken::new(),
            )
            .await
            .unwrap();
        for access in [
            deepagent_builtins::FsAccess::ReadOnly,
            deepagent_builtins::FsAccess::Workspace,
            deepagent_builtins::FsAccess::ReadAnywhere,
        ] {
            runner.access = access;
            assert!(runner
                .deliver_integration(queue.clone(), &row, Vec::new())
                .await
                .is_err());
            assert_eq!(repo.head().unwrap().target(), Some(baseline));
        }
        runner.access = deepagent_builtins::FsAccess::Full;
        runner.local_execution_mode = crate::settings::LocalExecutionMode::SandboxiePreferred;
        assert!(runner
            .deliver_integration(queue.clone(), &row, Vec::new())
            .await
            .unwrap_err()
            .to_string()
            .contains("当前运行策略"));
        assert_eq!(repo.head().unwrap().target(), Some(baseline));
        runner.local_execution_mode = crate::settings::LocalExecutionMode::Direct;
        let gate = Arc::new(DeliveryApproval(std::sync::atomic::AtomicBool::new(false)));
        let parent = Arc::new(VerificationCommands::new(
            VerificationCommandContext {
                registry: runner.registry.clone(),
                session_id: runner.parent_session_id().unwrap(),
                hooks: Arc::new(HookRegistry::new()),
                approvals: gate.clone(),
                cancellation: CancellationTree::new(),
            },
            &root,
            &deepagent_runtime::RuntimeConfig::default(),
        ));
        parent
            .bind_events(Arc::new(deepagent_runtime::NullEventSink))
            .unwrap();
        runner
            .parent_verification
            .set(Arc::downgrade(&parent))
            .ok()
            .unwrap();
        let outputs = vec![deepagent_subagents::WorktreeOutput {
            worktree: deepagent_subagents::Worktree {
                name: "child".into(),
                path: source.to_string_lossy().into(),
            },
            revision: Some(revision),
        }];
        assert!(runner
            .deliver_integration(queue.clone(), &row, outputs.clone())
            .await
            .is_err());
        assert_eq!(repo.head().unwrap().target(), Some(baseline));
        assert!(source.is_dir());
        gate.0.store(true, std::sync::atomic::Ordering::SeqCst);
        let result = runner
            .deliver_integration(queue.clone(), &row, outputs)
            .await
            .unwrap();
        assert!(result.contains("\"merged\":true"));
        assert_eq!(
            std::fs::read_to_string(root.join("file.txt")).unwrap(),
            "delivered\n"
        );
        assert!(!source.exists());
        assert_eq!(repo.worktrees().unwrap().len(), 0);
        assert!(queue.list().unwrap().is_empty());
        assert!(SubagentRunStore::new(&runner.db)
            .get("child")
            .unwrap()
            .unwrap()
            .worktree_path
            .is_none());
    }

    struct Denied;
    #[async_trait::async_trait]
    impl deepagent_hooks::Hook for Denied {
        fn name(&self) -> &str {
            "p4-parent-denial"
        }
        async fn run(
            &self,
            _: &deepagent_hooks::HookContext,
        ) -> Result<deepagent_hooks::HookOutcome> {
            Ok(deepagent_hooks::HookOutcome::deny("fixture parent denial"))
        }
    }

    #[tokio::test]
    async fn git_p4_production_runner_requires_and_inherits_the_parent_verifier() {
        let temp = tempfile::tempdir().unwrap();
        let candidate = temp.path().join("candidate");
        std::fs::create_dir(&candidate).unwrap();
        let runner = crate::subagent_runner::tests::audit_child_runner(
            temp.path(),
            Arc::new(deepagent_models::MockTransport::new(Vec::<String>::new())),
        );
        assert!(runner.integration_verifier(&candidate).is_err());
        let mut hooks = deepagent_hooks::HookRegistry::new();
        hooks.register(deepagent_hooks::HookPoint::BeforeToolUse, Arc::new(Denied));
        let controls = CancellationTree::new();
        let parent = Arc::new(VerificationCommands::new(
            VerificationCommandContext {
                registry: runner.registry.clone(),
                session_id: deepagent_core::id::SessionId::new(),
                hooks: Arc::new(hooks),
                approvals: Arc::new(deepagent_runtime::AutoDenyGate),
                cancellation: controls.clone(),
            },
            temp.path(),
            &deepagent_runtime::RuntimeConfig::default(),
        ));
        parent
            .bind_events(Arc::new(deepagent_runtime::NullEventSink))
            .unwrap();
        assert!(runner
            .parent_verification
            .set(Arc::downgrade(&parent))
            .is_ok());
        let (child, child_controls) = runner.integration_verifier(&candidate).unwrap();
        let output = CommandRunner::run(child.as_ref(), &Command::parse("echo p4-fixture"))
            .await
            .unwrap();
        assert!(!output.success());
        controls.cancel();
        assert!(child_controls.token().is_cancelled());
        drop(parent);
        assert!(runner.integration_verifier(&candidate).is_err());
    }
}
