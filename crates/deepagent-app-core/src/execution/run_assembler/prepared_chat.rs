//! Single-use preparation for the normal chat executor. Admission persists the
//! snapshot from these exact tools; the worker consumes rather than rebuilds it.
use super::*;
use crate::run_capabilities::PreparedCapabilitySnapshot;
use deepagent_tools::ToolRegistry;
use prepared_tools::PreparedMainRunTools;
use std::collections::{BTreeMap, HashSet};

pub(super) struct PreparedChatEnvironment {
    pub(super) configuration: super::execution_config::ResolvedExecutionConfig,
    pub(super) project_trusted: bool,
    pub(super) plugin_projection: Option<Arc<crate::plugin_runtime::PluginRuntimeProjection>>,
    pub(super) plugin_registry: Option<Arc<deepagent_mcp::McpRegistry>>,
}

pub(super) struct PreparedChatTools {
    pub(super) tools: PreparedMainRunTools,
    pub(super) plan: deepagent_builtins::PlanMode,
    pub(super) goal: Option<Arc<crate::goal_mode::GoalRun>>,
    pub(super) discovered_before_run: HashSet<String>,
    pub(super) discovered: ActiveTools,
    pub(super) search_mode: deepagent_builtins::ToolSearchMode,
    pub(super) search_threshold: usize,
    pub(super) capabilities: PreparedCapabilitySnapshot,
}

/// Opaque, non-cloneable ownership of the actual main-run registry. Constructed
/// and admitted by ChatService; only the existing run pipeline may consume it.
pub struct PreparedChatRun {
    pub(crate) scheduled: bool,
    pub(super) run_id: String,
    pub(super) session_id: String,
    pub(super) root: PathBuf,
    pub(super) session_project: Option<String>,
    // Transient normalized input, never part of durable capability metadata.
    pub(super) input: Option<String>,
    pub(super) contents: PreparedChatContents,
    pub(super) overrides: HarnessRunOverrides,
    pub(super) knowledge: Option<Arc<KnowledgeService>>,
}

pub(super) struct PreparedChatModel {
    pub(super) environment: PreparedChatEnvironment,
    pub(super) tools: PreparedChatTools,
}

pub(super) enum PreparedChatContents {
    Model(Box<PreparedChatModel>),
    Control {
        result: deepagent_intent::CommandResult,
        compaction_model: Option<Box<crate::model_runtime::RunModelPlan>>,
        capabilities: PreparedCapabilitySnapshot,
    },
}

impl PreparedChatRun {
    pub(crate) fn require_model_ready(&self) -> Result<()> {
        if let PreparedChatContents::Model(model) = &self.contents {
            model
                .environment
                .configuration
                .model_plan
                .as_ref()
                .map_err(|error| CoreError::invalid(error.to_string()))?
                .as_ref()
                .ok_or_else(|| CoreError::invalid("引导所需的模型配置不可用，原任务保持运行"))?;
        }
        Ok(())
    }
    pub(super) fn validate_input(&self, input: &str) -> Result<()> {
        if self.input.as_deref().is_some_and(|bound| bound != input) {
            return Err(CoreError::invalid(
                "prepared input does not match admission",
            ));
        }
        // The model-only preparation API deliberately leaves text to its
        // caller, but cannot be used to dispatch a different execution domain.
        if self.input.is_none()
            && crate::slash_runtime::parse_builtin_slash_command(input, Some(&self.session_id))?
                .is_some()
        {
            return Err(CoreError::invalid(
                "prepared model cannot switch to control; use admit_prepared_input",
            ));
        }
        Ok(())
    }

    /// Routing metadata and hashes only; not an execution permission grant.
    pub fn capability_snapshot(&self) -> &serde_json::Value {
        match &self.contents {
            PreparedChatContents::Model(model) => &model.tools.capabilities.snapshot,
            PreparedChatContents::Control { capabilities, .. } => &capabilities.snapshot,
        }
    }
}

impl RunAssembler<'_> {
    pub(super) fn compaction_model_plan(
        &self,
        root: &Path,
        overrides: &HarnessRunOverrides,
    ) -> Result<crate::model_runtime::RunModelPlan> {
        self.resolve_execution_config(root, overrides, None, None, None)?
            .model_plan?
            .ok_or_else(|| {
                CoreError::invalid(
                    "manual compaction requires a configured model; history unchanged",
                )
            })
    }

    pub(crate) fn prepare_chat_input(
        self,
        run_id: &str,
        session_id: &str,
        input: Option<&str>,
        overrides: HarnessRunOverrides,
        env_mode: Option<&str>,
        connection_id: Option<&str>,
    ) -> Result<PreparedChatRun> {
        let Some(input) = input else {
            return self.prepare_chat_run(run_id, session_id, overrides, env_mode, connection_id);
        };
        let session_id = SessionId::from_str(session_id)?.to_string();
        let (root, session_project) = self.run_location(Some(&session_id))?;
        let normalized = deepagent_runtime::InputIngress::normalize(
            Some(session_id.clone()),
            root.clone(),
            input,
            InputMode::Prompt,
            self.attachments.clone(),
        )?;
        let Some(result) = crate::slash_runtime::parse_builtin_slash_command(
            &normalized.effective_text,
            Some(&session_id),
        )?
        else {
            let mut prepared =
                self.prepare_chat_run(run_id, &session_id, overrides, env_mode, connection_id)?;
            prepared.input = Some(normalized.effective_text);
            return Ok(prepared);
        };
        if let deepagent_intent::SlashAction::Resume { session_id: target } = &result.action {
            if SessionId::from_str(target)?.to_string() != session_id {
                return Err(CoreError::invalid(
                    "a prepared control cannot change its thread; use thread/resume",
                ));
            }
        }
        let compaction_model = if matches!(result.action, deepagent_intent::SlashAction::Compact) {
            Some(Box::new(self.compaction_model_plan(&root, &overrides)?))
        } else {
            None
        };
        let registry = ToolRegistry::new();
        let capabilities = ResolvedRunCapabilities::resolve(serde_json::json!({
            "executionDomain":"builtin_control", "workspace":std::fs::canonicalize(&root)
                .map_err(|error| CoreError::other(format!("canonicalize control workspace: {error}")))?
        }), &registry, &[], crate::settings::ApprovalPolicy::AlwaysAsk)?.prepare(run_id, &session_id)?;
        Ok(PreparedChatRun {
            scheduled: false,
            run_id: run_id.to_owned(),
            session_id,
            root,
            session_project,
            input: Some(normalized.effective_text),
            contents: PreparedChatContents::Control {
                result,
                compaction_model,
                capabilities,
            },
            overrides,
            knowledge: self.knowledge,
        })
    }

    pub(crate) async fn run_prepared<F, A>(
        mut self,
        prepared: PreparedChatRun,
        prompt: &str,
        on_event: F,
        on_approval: A,
    ) -> Result<String>
    where
        F: Fn(RuntimeEvent) + Send + 'static,
        A: Fn(ApprovalRequestDto) + Send + Sync + 'static,
    {
        let run_id = prepared.run_id.clone();
        let session_id = prepared.session_id.clone();
        let overrides = prepared.overrides.clone();
        self.prepared_run = Some(prepared);
        self.run(
            prompt,
            Some(&session_id),
            None,
            None,
            Vec::new(),
            None,
            false,
            Some(&run_id),
            overrides,
            on_event,
            on_approval,
        )
        .await
    }

    pub(crate) fn prepare_chat_run(
        mut self,
        run_id: &str,
        session_id: &str,
        overrides: HarnessRunOverrides,
        env_mode: Option<&str>,
        connection_id: Option<&str>,
    ) -> Result<PreparedChatRun> {
        let session_id = SessionId::from_str(session_id)?.to_string();
        let (root, session_project) = self.run_location(Some(&session_id))?;
        self.knowledge = self
            .knowledge
            .as_ref()
            .map(|knowledge| knowledge.for_project(&root))
            .transpose()?;
        let mut environment = self.prepare_chat_environment(&root, run_id, &overrides)?;
        let session = EventStore::new(self.db)
            .get_session(session_id.parse()?)?
            .ok_or_else(|| CoreError::not_found("prepared chat session"))?;
        let effective_env_mode = env_mode
            .or_else(|| (session.mode == deepagent_core::SessionMode::Remote).then_some("remote"));
        let (_, prior_events) =
            crate::input_runtime::recover_turn(self.db, &SystemClock, session_id.parse()?)?;
        let tools = self.prepare_chat_tools(
            &root,
            session_project.clone(),
            run_id,
            &session_id,
            effective_env_mode,
            connection_id,
            &prior_events,
            &mut environment,
            None,
        )?;
        Ok(PreparedChatRun {
            scheduled: false,
            run_id: run_id.to_owned(),
            session_id,
            root,
            session_project,
            input: None,
            contents: PreparedChatContents::Model(Box::new(PreparedChatModel {
                environment,
                tools,
            })),
            overrides,
            knowledge: self.knowledge,
        })
    }

    pub(super) fn prepare_chat_environment(
        &self,
        root: &Path,
        run_id: &str,
        overrides: &HarnessRunOverrides,
    ) -> Result<PreparedChatEnvironment> {
        let plugin_snapshot = self
            .plugins
            .as_ref()
            .map(|plugins| plugins.ready_snapshot());
        let plugin_projection = plugin_snapshot
            .as_ref()
            .map(|(projection, _)| Arc::new(projection.clone()));
        self.sync_plugin_skill_snapshot(plugin_projection.as_deref())?;
        let configuration = self.resolve_execution_config(
            root,
            overrides,
            plugin_projection.as_deref(),
            plugin_snapshot
                .as_ref()
                .map(|(_, registry)| registry.clone()),
            Some(run_id),
        )?;
        Ok(PreparedChatEnvironment {
            project_trusted: configuration.project_trusted,
            configuration,
            plugin_projection,
            plugin_registry: plugin_snapshot.map(|(_, registry)| registry),
        })
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn prepare_chat_tools(
        &self,
        root: &Path,
        session_project: Option<String>,
        run_id: &str,
        session_id: &str,
        effective_env_mode: Option<&str>,
        connection_id: Option<&str>,
        prior_events: &[deepagent_core::event::Event],
        prepared: &mut PreparedChatEnvironment,
        pet_tool: Option<Arc<dyn deepagent_tools::Tool>>,
    ) -> Result<PreparedChatTools> {
        if let Some(mcp) = &self.mcp {
            mcp.ensure_preparation();
        }
        if let Some(knowledge) = &self.knowledge {
            knowledge.ensure_loaded()?;
        }
        let mut preparation_timings_us = BTreeMap::new();
        let mut phase_started = std::time::Instant::now();
        let mut observe_phase = |phase| {
            let now = std::time::Instant::now();
            let elapsed_us =
                u64::try_from(now.duration_since(phase_started).as_micros()).unwrap_or(u64::MAX);
            preparation_timings_us.insert(phase, elapsed_us);
            phase_started = now;
        };
        let environment = &prepared.configuration.environment;
        let plan = self.plan_mode_for_session(session_id)?;
        plan.is_active()?;
        let (discovered_before_run, discovered) =
            self.service.discovered_tools_for_run(prior_events);
        let search_mode = prepared.configuration.search_mode;
        let search_threshold = prepared.configuration.search_threshold;
        let executor = self.local_executor_for_run(
            root,
            environment.sandbox_mode,
            environment.sandbox_backend,
        )?;
        let mut sub_base = self.base_registry_request(BaseRegistryInputs {
            root,
            access: environment.access,
            env_mode: None,
            connection_id: None,
            local_exec_mode: Some(environment.local_execution_mode),
            sandbox_backend: environment.sandbox_backend,
            local_command_executor: executor.clone(),
            bash_external_safety_gate: matches!(
                environment.policy,
                crate::settings::ApprovalPolicy::FullAccess
            ),
            session_id,
        });
        sub_base.project = session_project.clone();
        sub_base.question_responder = Arc::new(deepagent_builtins::RecommendedResponder);
        let mut base = self.base_registry_request(BaseRegistryInputs {
            root,
            access: environment.access,
            env_mode: effective_env_mode,
            connection_id,
            local_exec_mode: Some(environment.local_execution_mode),
            sandbox_backend: environment.sandbox_backend,
            local_command_executor: executor.clone(),
            bash_external_safety_gate: true,
            session_id,
        });
        base.project = session_project;
        base.worktree_session_id = Some(session_id.parse()?);
        observe_phase("execution_requests");
        let model_plan = prepared
            .configuration
            .model_plan
            .as_ref()
            .ok()
            .and_then(Option::as_ref);
        let accepts_tool_images =
            model_plan.is_some_and(crate::model_runtime::RunModelPlan::accepts_tool_images);
        let browser_tool = (model_plan
            .is_some_and(crate::model_runtime::RunModelPlan::supports_tools)
            && effective_env_mode != Some("remote")
            && environment.sandbox_backend != Some(SandboxBackendKind::WindowsMxc))
        .then(|| {
            self.service
                .desktop_browser_tool(session_id, accepts_tool_images)
        })
        .flatten();
        let goal = crate::goal_mode::GoalRun::from_events(
            self.db.clone(),
            session_id.parse()?,
            run_id,
            prior_events,
        )?;
        let goal_tool = goal.as_ref().map(|run| {
            Arc::new(crate::goal_mode::GoalUpdateTool(run.clone()))
                as Arc<dyn deepagent_tools::Tool>
        });
        // A sandbox PTY does not grant host process or language server access.
        let host_process_tools = crate::terminal_service::host_process_tools_available(
            effective_env_mode == Some("remote"),
            environment.sandbox_backend,
            environment.local_execution_mode,
        );
        let lsp_tool = if host_process_tools {
            let configuration = environment.config.lsp_configuration()?;
            if configuration.servers.is_empty()
                && (self.runtime_broker.is_none() || configuration.auto.is_empty())
            {
                None
            } else {
                let backend = crate::lsp_service::LspService::new(
                    root,
                    configuration.servers,
                    self.runtime_broker.clone(),
                )?
                .with_auto_detection(configuration.auto);
                Some(Arc::new(deepagent_builtins::lsp_tools::LspTool::new(
                    deepagent_builtins::WorkspaceRoot::new(root).with_access(environment.access),
                    Arc::new(backend),
                )) as Arc<dyn deepagent_tools::Tool>)
            }
        } else {
            None
        };
        let terminal_sandbox = match environment.sandbox_backend {
            Some(kind)
                if kind != SandboxBackendKind::Direct && effective_env_mode != Some("remote") =>
            {
                let (_, backend) = self
                    .sandbox_backend_registry
                    .as_ref()
                    .ok_or_else(|| CoreError::invalid("missing sandbox backend registry"))?
                    .resolve(Some(kind))?;
                backend
                    .capabilities()
                    .supports_interactive_pty
                    .then_some(backend)
            }
            _ => None,
        };
        let terminal_tools = if host_process_tools || terminal_sandbox.is_some() {
            let projects = self
                .projects
                .clone()
                .unwrap_or_else(|| Arc::new(ProjectService::new(self.db.clone())));
            let service = match self.runtime_broker.as_ref() {
                Some(runtime) => {
                    crate::TerminalService::new(projects, root.to_string_lossy(), runtime.clone())
                }
                None => crate::TerminalService::with_executor(
                    projects,
                    root.to_string_lossy(),
                    Arc::new(deepagent_builtins::SystemExecutor),
                ),
            };
            let backend = crate::DirectTerminalSessionBackend::with_sqlite_lease_store(
                Arc::new(service),
                self.settings.terminal_shell()?,
                self.db.clone(),
            )?;
            let backend = match terminal_sandbox {
                Some(sandbox) => {
                    backend.with_command_sandbox(sandbox, root, environment.profile)?
                }
                None => backend,
            };
            deepagent_builtins::terminal_tools(
                Arc::new(backend),
                deepagent_builtins::WorkspaceRoot::new(root).with_access(environment.access),
                run_id,
            )
        } else {
            Vec::new()
        };
        let mut main_only_tools = self.service.plugin_tools_for_run(
            prepared
                .plugin_projection
                .as_ref()
                .map(|projection| projection.contributions.as_slice())
                .unwrap_or_default(),
            session_id,
            run_id,
            environment.policy,
            effective_env_mode != Some("remote")
                && !matches!(
                    environment.sandbox_backend,
                    Some(SandboxBackendKind::WindowsMxc)
                ),
            accepts_tool_images,
        );
        if effective_env_mode != Some("remote") {
            // Use the exact run backend. Only an explicit direct profile can
            // construct a host executor when no backend was selected.
            let process_executor = executor.or_else(|| {
                (host_process_tools
                    && environment.sandbox_mode == crate::settings::SandboxMode::FullAccess)
                    .then(|| {
                        Arc::new(deepagent_builtins::SystemExecutor)
                            as Arc<dyn deepagent_builtins::CommandExecutor>
                    })
            });
            if let (Some(broker), Some(executor)) = (self.runtime_broker.as_ref(), process_executor)
            {
                main_only_tools.extend(crate::tool_runtime::process::tools(
                    deepagent_builtins::WorkspaceRoot::new(root).with_access(environment.access),
                    broker.clone(),
                    executor,
                    self.plugins.as_ref(),
                    prepared.plugin_projection.as_deref(),
                ));
            }
        }
        let inspection = self_management::Inspection::for_local_run(
            effective_env_mode,
            environment.sandbox_backend,
        );
        let manage = inspection.is_some() && environment.allows_mcp_management(false);
        let project_mcp = self
            .mcp
            .as_ref()
            .filter(|_| manage && prepared.project_trusted)
            .map(|mcp| mcp.project_service(root))
            .transpose()?;
        if let Some(project) = &project_mcp {
            project.ensure_preparation();
        }
        if let Some(inspection) = &inspection {
            main_only_tools.extend(inspection.tools());
        }
        if let Some(mcp) = self.mcp.as_ref().filter(|_| manage) {
            main_only_tools.extend(maintenance::tools(self, mcp.clone(), project_mcp.clone()));
            main_only_tools.extend(self_mcp::tools(
                mcp.clone(),
                project_mcp.clone(),
                prepared.plugin_projection.clone(),
                base.question_responder.clone(),
                self.workflow_http.clone(),
            ));
        }
        let tools = self.prepare_main_run_tools(MainRunPreparationRequest {
            project_mcp: project_mcp.as_deref(),
            lsp_tool,
            terminal_tools,
            policy: environment.policy,
            main_only_tools,
            browser_tool,
            pet_tool,
            goal_tool,
            agent_cli_tool: self
                .service
                .agent_cli_tool(effective_env_mode != Some("remote")),
            agent_cli_management_tool: self.service.agent_cli_management_tool(
                effective_env_mode != Some("remote")
                    && environment.sandbox_backend.is_none()
                    && environment.local_execution_mode
                        == crate::settings::LocalExecutionMode::Direct
                    && environment.policy == crate::settings::ApprovalPolicy::FullAccess
                    && prepared.configuration.permission_rules.is_empty(),
            ),
            base,
            sub_base,
            plugin_projection: prepared.plugin_projection.as_deref(),
            plugin_registry: prepared.plugin_registry.clone(),
            discovered: discovered.clone(),
            search_mode,
            search_threshold,
            #[cfg(all(
                feature = "desktop-screen",
                any(windows, target_os = "macos", target_os = "linux")
            ))]
            screen_capture: effective_env_mode != Some("remote")
                && environment.policy == crate::settings::ApprovalPolicy::AlwaysAsk
                && environment.sandbox_backend != Some(SandboxBackendKind::WindowsMxc)
                && accepts_tool_images,
        })?;
        observe_phase("main_toolset");
        let mut context = capability_context(CapabilityContextRequest {
            root,
            profile: environment.profile,
            permission_rules: &prepared.configuration.permission_rules,
            sandbox_backend: environment.sandbox_backend,
            backends: self.sandbox_backend_registry.as_deref(),
            tool_search_mode: search_mode,
            tool_search_threshold: search_threshold,
            mcp_lifecycle: &tools.toolset.lifecycle,
        })?;
        observe_phase("capability_context");
        // Hash the exact frozen inputs, never a second live service lookup.
        // Skill schemas are constant even when their bodies/enablement change.
        context["skillCatalogHash"] = tools.toolset.skill_catalog_hash.clone().into();
        context["pluginProjectionHash"] = prepared
            .plugin_projection
            .as_deref()
            .map(crate::run_capabilities::capability_hash)
            .transpose()?
            .into();
        context["runConfigHash"] =
            crate::run_capabilities::capability_hash(&environment.config.value)?.into();
        context["mcpGeneration"] = tools.toolset.mcp_generation.clone().into();
        let policy = environment.policy;
        prepared
            .configuration
            .bind_mcp_generation(tools.toolset.mcp_generation.as_deref())?;
        context["executionConfig"] = prepared.configuration.snapshot.clone();
        observe_phase("capability_metadata");
        let capabilities = ResolvedRunCapabilities::resolve(
            context,
            &tools.toolset.registry,
            &tools.toolset.manifest.tools,
            policy,
        )?
        .prepare(run_id, session_id)?;
        if let Some(inspection) = inspection {
            inspection.bind(self, run_id, prepared, &tools.toolset, project_mcp)?;
        }
        observe_phase("capability_snapshot");
        // Keep diagnostic I/O outside the disjoint preparation spans, including
        // when this registry is prepared at admission rather than in the worker.
        append_runtime_log(
            self.runtime_logs,
            NewRuntimeLogEntry::info("performance", "run_tools_preparation_profile")
                .with_run_id(run_id)
                .with_session_id(session_id)
                .with_source("deepagent-app-core::run_assembler::prepared_chat")
                .with_data(serde_json::json!({ "phases_us": preparation_timings_us })),
        );
        Ok(PreparedChatTools {
            tools,
            plan,
            goal,
            discovered_before_run,
            discovered,
            search_mode,
            search_threshold,
            capabilities,
        })
    }
}
