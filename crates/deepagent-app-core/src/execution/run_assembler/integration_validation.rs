//! A deterministic agent over the original kernel and authorized verifier.
use super::*;
use crate::git_integration::{GitIntegrationQueue, IntegrationEntry};
use crate::hook_assembly::{assemble_command_policy_hooks, CommandPolicyRequest};
use crate::verification_commands::{VerificationCommandContext, VerificationCommands};
use deepagent_hooks::{HookAction, HookActionExecutor, HookOutcome};
use deepagent_runtime::{AgentDecision, CancellationTree, Observation, RuntimeConfig};
use deepagent_tools::{ToolExecutionContext, ToolRegistry};
use deepagent_verification::VerificationStep;

pub(crate) struct GitValidationRun {
    pub queue: Arc<GitIntegrationQueue>,
    pub id: String,
    pub candidate: deepagent_workspace::git_sdk::IntegrationCandidate,
    pub project: PathBuf,
    pub steps: Vec<VerificationStep>,
    pub run_id: String,
    pub session_id: String,
}

struct ValidationAgent {
    run: GitValidationRun,
    commands: Arc<VerificationCommands>,
    control: CancellationTree,
}
#[async_trait::async_trait]
impl Agent for ValidationAgent {
    async fn think(&mut self, _: usize, _: &[Observation]) -> Result<AgentDecision> {
        // Await the original validation owner through process cleanup. Manual
        // cancellation signals its runner rather than dropping this future.
        let row: IntegrationEntry = self
            .run
            .queue
            .clone()
            .validate_for_run(
                self.run.id.clone(),
                self.run.steps.clone(),
                self.commands.clone(),
                self.control.token(),
                (self.run.run_id.clone(), self.run.candidate.revision.clone()),
            )
            .await?;
        if row
            .verification
            .as_ref()
            .is_some_and(|v| v.status == "passed")
        {
            Ok(AgentDecision::Complete(
                "组合检查通过；请审阅后确认合入。".into(),
            ))
        } else {
            Err(CoreError::other("组合检查未通过，候选和源成果已保留"))
        }
    }
}

/// Optional model-backed guard keeps the same opt-in hook and classifier.
/// A missing model escalates to human approval instead of weakening policy.
struct LazyClassifier {
    settings: Arc<SettingsService>,
    transport: Arc<dyn HttpTransport>,
}
#[async_trait::async_trait]
impl crate::command_guard_llm::CommandClassifier for LazyClassifier {
    async fn classify(&self, command: &str) -> crate::command_guard_llm::CommandVerdict {
        match crate::model_runtime::build_model_client(&self.settings, self.transport.clone()) {
            Ok((client, model, _)) => {
                crate::command_guard_llm::CommandClassifier::classify(
                    &crate::command_guard_llm::ModelCommandClassifier::new(client, model),
                    command,
                )
                .await
            }
            Err(_) => crate::command_guard_llm::CommandVerdict::Injection(
                "命令分类器不可用，请人工核对".into(),
            ),
        }
    }
}

/// Configured prompt/agent hooks resolve credentials only if actually invoked.
/// Their tool face and policy are the same candidate-bound snapshots.
struct ValidationHookHost {
    settings: Arc<SettingsService>,
    transport: Arc<dyn HttpTransport>,
    registry: Arc<ToolRegistry>,
    policy: Arc<HookRegistry>,
    usage: crate::call_usage::RunCallUsageOwner,
    events: std::sync::Weak<dyn RuntimeEventSink>,
}
#[async_trait::async_trait]
impl HookActionExecutor for ValidationHookHost {
    async fn execute(
        &self,
        action: &HookAction,
        payload: serde_json::Value,
    ) -> Result<HookOutcome> {
        self.execute_with_context(action, payload, ToolExecutionContext::default())
            .await
    }
    async fn execute_with_context(
        &self,
        action: &HookAction,
        payload: serde_json::Value,
        execution: ToolExecutionContext,
    ) -> Result<HookOutcome> {
        let (client, model, reasoning_effort) =
            crate::model_runtime::build_model_client(&self.settings, self.transport.clone())?;
        crate::hook_runtime::AppHookActionExecutor {
            client,
            model,
            reasoning_effort,
            mcp: None,
            plugin_mcp_owners: Default::default(),
            plugins: None,
            agent_registry: self.registry.clone(),
            agent_policy: self.policy.clone(),
            agent_permissions: PermissionSet::developer(),
            events: self.events.clone(),
            usage_owner: Some(self.usage.clone()),
        }
        .execute_with_context(action, payload, execution)
        .await
    }
}

impl RunAssembler<'_> {
    pub(crate) async fn execute_git_validation<F, A>(
        self,
        run: GitValidationRun,
        registration: &crate::run_coordinator::ActiveRunRegistration,
        on_event: F,
        on_approval: A,
    ) -> Result<String>
    where
        F: Fn(RuntimeEvent) + Send + 'static,
        A: Fn(ApprovalRequestDto) + Send + Sync + 'static,
    {
        // Resolve policy from the user's project, not candidate-controlled
        // configuration or whichever project happens to be active in chat.
        let resolved = self.resolve_execution_config(
            &run.project,
            &HarnessRunOverrides::default(),
            None,
            None,
            Some(&run.run_id),
        )?;
        let environment = &resolved.environment;
        let candidate_root = run.candidate.path.clone();
        let root = &candidate_root;
        let full = environment.policy == crate::settings::ApprovalPolicy::FullAccess;
        let executor = self.local_executor_for_run(
            root,
            environment.sandbox_mode,
            environment.sandbox_backend,
        )?;
        let request = self.base_registry_request(BaseRegistryInputs {
            root,
            access: environment.access,
            env_mode: None,
            connection_id: None,
            local_exec_mode: Some(environment.local_execution_mode),
            force_sandbox_backend: environment.sandbox_backend.is_some(),
            local_command_executor: executor,
            bash_external_safety_gate: full,
            session_id: &run.session_id,
        });
        let (registry, _) = build_base_tool_registry(request)?;
        // Only existing bash is required by the host-generated plan. Do not
        // expose new validation commands as model-callable capabilities.
        let mut commands_registry = ToolRegistry::new();
        commands_registry.register(
            registry
                .get("bash")
                .ok_or_else(|| CoreError::invalid("bash unavailable"))?
                .tool
                .clone(),
        )?;
        let registry = Arc::new(commands_registry);
        let policy = Arc::new(assemble_command_policy_hooks(CommandPolicyRequest {
            settings: self.settings,
            root,
            access: environment.access,
            bash_allow: self.bash_allow.to_vec(),
            bash_full_access: full,
            is_trusted: resolved.project_trusted,
            plan: Default::default(),
            rules: resolved.permission_rules.clone(),
            classifier: Arc::new(LazyClassifier {
                settings: self.settings.clone(),
                transport: self.transport.clone(),
            }),
        }));
        let approvals: Arc<dyn deepagent_runtime::ApprovalGate> = Arc::new(
            PolicyGate::new(
                environment.policy,
                Arc::new(ChannelApprovalGate::new(
                    self.coordinator.pending(),
                    Arc::new(on_approval),
                )),
            )
            .with_classifier(deepagent_builtins::SafetyClassifier::with_defaults()),
        );
        let control = registration.cancellation();
        let config = RuntimeConfig {
            max_steps: Some(1),
            // Per-command timeout remains controlled. No outer deadline may
            // finalize this run before its command process has been reaped.
            action_persistence: Some(
                deepagent_runtime::tool_pipeline::ToolActionPersistence::new(
                    self.db.clone(),
                    &run.run_id,
                    &run.run_id,
                )?,
            ),
            artifact_persistence: Some(
                deepagent_runtime::tool_pipeline::ToolArtifactPersistence::new(
                    self.db.clone(),
                    &run.run_id,
                ),
            ),
            tool_result_budget: deepagent_runtime::ToolResultBudgetConfig {
                output_dir: self.tool_results_dir.to_path_buf(),
                ..Default::default()
            },
            permissions: PermissionSet::developer(),
            fire_session_start: false,
            ..Default::default()
        };
        let (channel, receiver) = ChannelSink::new();
        let sink: Arc<dyn RuntimeEventSink> = Arc::new(channel);
        let pump = spawn_runtime_event_pump(
            receiver,
            self.runtime_logs.clone(),
            run.run_id.clone(),
            run.session_id.clone(),
            on_event,
        );
        let kernel = AgentKernel::<SystemClock>::new(
            self.db.clone(),
            &registry,
            Default::default(),
            config.clone(),
            &run.run_id,
        )
        .with_events(sink.clone())
        .with_cancellation(control.clone());
        let events = kernel.event_sink();
        let result = async {
            let trust = Arc::new(ProjectHookTrust::new(
                self.projects.clone(),
                run.project.clone(),
            ));
            let projection = self
                .plugins
                .as_ref()
                .map(|plugins| plugins.ready_snapshot().0);
            let host: Arc<dyn HookActionExecutor> = Arc::new(ValidationHookHost {
                settings: self.settings.clone(),
                transport: self.transport.clone(),
                registry: registry.clone(),
                policy: policy.clone(),
                usage: crate::call_usage::RunCallUsageOwner {
                    db: self.db.clone(),
                    cost: self.cost.clone(),
                    session_id: run.session_id.clone(),
                    run_id: run.run_id.clone(),
                    events: Arc::downgrade(&events),
                },
                events: Arc::downgrade(&events),
            });
            let mut hooks = policy.as_ref().clone();
            crate::hook_assembly::register_extension_hooks(
                &mut hooks,
                crate::hook_assembly::ExtensionHookRequest {
                    input_scope: Some(crate::hook_input::HookInputScope::new(
                        self.db.clone(),
                        root.clone(),
                    )),
                    settings: self.settings,
                    run_config: &environment.config,
                    project_hooks: self.project_hook_definitions(&run.project, &trust)?,
                    plugin_projection: projection.as_ref(),
                    root,
                    sink: events.clone(),
                    project_hook_trust: trust,
                    runtime_environment: self
                        .runtime_broker
                        .as_ref()
                        .map(|broker| broker.build_process_environment(Some(root)))
                        .unwrap_or_default(),
                },
                &host,
            )?;
            let hooks = Arc::new(hooks.with_execution_context(
                ToolExecutionContext::from_token_and_flag(control.token(), control.legacy_flag()),
            ));
            let validation_control = control.child();
            let commands = Arc::new(VerificationCommands::new(
                VerificationCommandContext {
                    registry: registry.clone(),
                    session_id: run.session_id.parse()?,
                    hooks: hooks.clone(),
                    approvals: approvals.clone(),
                    cancellation: validation_control.clone(),
                },
                root,
                &config,
            ));
            commands.bind_events(events.clone())?;
            let mut session = deepagent_session::Session::recover(
                self.db,
                &SystemClock,
                run.session_id.parse()?,
            )?;
            let task = session.create_task("Git 组合验证")?;
            let session_id = run.session_id.clone();
            let mut agent = ValidationAgent {
                run,
                commands,
                control: validation_control,
            };
            kernel
                .with_hooks(&hooks)
                .with_approvals(approvals)
                .start(RunRequest::new(&mut session, task, &mut agent))
                .await
                .and_then(|terminal| terminal.into_completion_result())?;
            Ok(session_id)
        }
        .await;
        drop(events);
        drop(sink);
        let _ = pump.await;
        result
    }
}
