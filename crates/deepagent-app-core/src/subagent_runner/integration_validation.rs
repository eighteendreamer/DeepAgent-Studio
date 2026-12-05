//! Reuse the parent run's existing verifier with a candidate-bound tool face.
use super::*;
use deepagent_runtime::CancellationTree;

impl ChatSubagentRunner {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verification_commands::{VerificationCommandContext, VerificationCommands};
    use deepagent_verification::{Command, CommandRunner};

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
