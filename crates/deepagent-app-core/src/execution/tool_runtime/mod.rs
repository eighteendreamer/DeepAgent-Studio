use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use deepagent_core::error::{CoreError, Result};
use deepagent_persistence::event_store::{EventStore, SessionSearchControl, SessionSearchScope};
use deepagent_persistence::Database;
use deepagent_tools::{
    PermissionSet, PluginToolOwner, RiskLevel, Tool, ToolDescriptor, ToolExecutionContext,
    ToolOutput, ToolProvenance, ToolRegistry,
};

mod artifact_read;
mod capabilities;
pub(crate) mod process;
use crate::knowledge_service::KnowledgeService;
use crate::mcp_runtime::attach_scoped_mcp_tools;
use crate::mcp_service::McpService;
use crate::office_service::OfficeService;
use crate::plugin_runtime::PluginRuntimeProjection;
use crate::project_map_service::ProjectMapService;
use crate::settings::{LocalExecutionMode, SettingsService};
use crate::tool_manifest::{prepare_tool_manifest, ActiveTools, ToolManifest};
#[cfg(feature = "runtimes")]
mod office_access;
#[cfg(feature = "runtimes")]
use office_access::OfficeAccess;

pub(crate) type CommandExecutorFactory =
    Arc<dyn Fn(String) -> Arc<dyn deepagent_builtins::bash_tool::CommandExecutor> + Send + Sync>;

fn remote_command_executor(
    env_mode: Option<&str>,
    connection_id: Option<&str>,
    factory: Option<&CommandExecutorFactory>,
) -> Result<Option<Arc<dyn deepagent_builtins::bash_tool::CommandExecutor>>> {
    if env_mode != Some("remote") {
        return Ok(None);
    }
    let id = connection_id
        .filter(|id| !id.trim().is_empty())
        .ok_or_else(|| CoreError::other("Remote execution requires an SSH connection"))?;
    let factory = factory.ok_or_else(|| {
        CoreError::other("Remote execution has no SSH executor; local fallback is forbidden")
    })?;
    Ok(Some(factory(id.to_string())))
}

#[cfg(test)]
mod remote_executor_tests {
    use super::*;

    #[test]
    fn remote_execution_never_falls_back_to_a_local_executor() {
        assert!(remote_command_executor(Some("remote"), None, None).is_err());
        assert!(remote_command_executor(Some("remote"), Some("server"), None).is_err());
        assert!(remote_command_executor(None, None, None).unwrap().is_none());
    }
}

/// Main-run computer capabilities come only from the already gated tool face.
/// Network stays governed by the existing developer profile and runtime policy.
pub(crate) fn main_run_permissions(
    registry: &ToolRegistry,
    policy: crate::settings::ApprovalPolicy,
) -> PermissionSet {
    let mut granted = PermissionSet::developer();
    if policy.is_automatic() {
        for name in ["computer", "computer_browser"] {
            if let Some(tool) = registry.get(name) {
                for permission in [
                    deepagent_tools::Permission::ComputerObserve,
                    deepagent_tools::Permission::ComputerControl,
                ] {
                    if tool.descriptor.required_permissions.contains(permission) {
                        granted = granted.with(permission);
                    }
                }
            }
        }
    }
    granted
}

pub(crate) type RemoteOpsFactory =
    Arc<dyn Fn(String) -> Arc<dyn deepagent_builtins::RemoteOpsBackend> + Send + Sync>;

/// Adds the current project's resolved runtime environment to an existing
/// command executor. The wrapped executor still owns sandboxing, cancellation
/// and output capture; this type only supplies the process environment.
pub(crate) struct RuntimeCommandExecutor {
    inner: Arc<dyn deepagent_builtins::bash_tool::CommandExecutor>,
    broker: Arc<crate::RuntimeBroker>,
    project_root: PathBuf,
}

impl RuntimeCommandExecutor {
    pub(crate) fn new(
        inner: Arc<dyn deepagent_builtins::bash_tool::CommandExecutor>,
        broker: Arc<crate::RuntimeBroker>,
        project_root: &Path,
    ) -> Self {
        Self {
            inner,
            broker,
            project_root: project_root.to_path_buf(),
        }
    }

    fn environment(&self, extra: &[(String, String)]) -> Vec<(String, String)> {
        let mut environment = self
            .broker
            .build_process_environment(Some(&self.project_root))
            .into_iter()
            .collect::<Vec<_>>();
        for (key, value) in extra {
            if let Some(existing) = environment.iter_mut().find(|(name, _)| name == key) {
                existing.1 = value.clone();
            } else {
                environment.push((key.clone(), value.clone()));
            }
        }
        environment
    }
}

#[async_trait]
impl deepagent_builtins::bash_tool::CommandExecutor for RuntimeCommandExecutor {
    async fn run_captured(
        &self,
        command: &str,
        cwd: &str,
        shell: deepagent_builtins::bash_tool::CommandShell,
        context: ToolExecutionContext,
        environment: &[(String, String)],
    ) -> Result<deepagent_builtins::bash_tool::CapturedCommand> {
        let _git_context = deepagent_workspace::GitContextMutation::all_workspaces();
        self.inner
            .run_captured(command, cwd, shell, context, &self.environment(environment))
            .await
    }
    fn native_git(&self) -> bool {
        self.inner.native_git()
    }
    fn is_remote(&self) -> bool {
        self.inner.is_remote()
    }
    fn backend_kind(&self) -> &'static str {
        self.inner.backend_kind()
    }
    fn environment_policy(&self) -> &'static str {
        "runtime_overlay"
    }
    async fn write_git(
        &self,
        request: deepagent_workspace::git_sdk::WriteRequest,
        cwd: &str,
    ) -> Result<deepagent_builtins::bash_tool::CommandOutcome> {
        self.inner.write_git(request, cwd).await
    }
    async fn read_git(
        &self,
        request: deepagent_workspace::git_sdk::ReadRequest,
        cwd: &str,
    ) -> Result<deepagent_builtins::bash_tool::CommandOutcome> {
        // Repository reads need no language runtime environment, and must
        // preserve the inner executor's host/sandbox/remote decision.
        self.inner.read_git(request, cwd).await
    }
    async fn run(
        &self,
        command: &str,
        cwd: &str,
    ) -> Result<deepagent_builtins::bash_tool::CommandOutcome> {
        self.run_with_options(
            command,
            cwd,
            deepagent_builtins::bash_tool::CommandShell::Auto,
        )
        .await
    }

    async fn run_with_options(
        &self,
        command: &str,
        cwd: &str,
        shell: deepagent_builtins::bash_tool::CommandShell,
    ) -> Result<deepagent_builtins::bash_tool::CommandOutcome> {
        let _git_context = deepagent_workspace::GitContextMutation::all_workspaces();
        let environment = self.environment(&[]);
        self.inner
            .run_with_environment(command, cwd, shell, &environment)
            .await
    }

    async fn run_with_environment(
        &self,
        command: &str,
        cwd: &str,
        shell: deepagent_builtins::bash_tool::CommandShell,
        environment: &[(String, String)],
    ) -> Result<deepagent_builtins::bash_tool::CommandOutcome> {
        let _git_context = deepagent_workspace::GitContextMutation::all_workspaces();
        let environment = self.environment(environment);
        self.inner
            .run_with_environment(command, cwd, shell, &environment)
            .await
    }

    async fn run_controlled(
        &self,
        command: &str,
        cwd: &str,
        shell: deepagent_builtins::bash_tool::CommandShell,
        cancel: Arc<std::sync::atomic::AtomicBool>,
        timeout: std::time::Duration,
    ) -> Result<deepagent_builtins::bash_tool::CommandOutcome> {
        let _git_context = deepagent_workspace::GitContextMutation::all_workspaces();
        let environment = self.environment(&[]);
        self.inner
            .run_controlled_with_environment(command, cwd, shell, cancel, timeout, &environment)
            .await
    }

    async fn run_controlled_with_environment(
        &self,
        command: &str,
        cwd: &str,
        shell: deepagent_builtins::bash_tool::CommandShell,
        cancel: Arc<std::sync::atomic::AtomicBool>,
        timeout: std::time::Duration,
        environment: &[(String, String)],
    ) -> Result<deepagent_builtins::bash_tool::CommandOutcome> {
        let _git_context = deepagent_workspace::GitContextMutation::all_workspaces();
        let environment = self.environment(environment);
        self.inner
            .run_controlled_with_environment(command, cwd, shell, cancel, timeout, &environment)
            .await
    }
}

pub(crate) struct ToolRegistryBuildRequest<'a> {
    pub(crate) db: Arc<Database>,
    pub(crate) tool_results_dir: PathBuf,
    pub(crate) worktree_session_id: Option<deepagent_core::id::SessionId>,
    pub(crate) root: &'a Path,
    pub(crate) project: Option<String>,
    pub(crate) access: deepagent_builtins::FsAccess,
    pub(crate) env_mode: Option<&'a str>,
    pub(crate) connection_id: Option<&'a str>,
    pub(crate) local_exec_mode: Option<LocalExecutionMode>,
    /// A run-level backend was explicitly resolved.  This keeps a selected
    /// sandbox backend in the command path even for a FullAccess profile,
    /// where the legacy `local_exec_mode` would otherwise choose host direct
    /// execution and discard the backend selection.
    pub(crate) sandbox_backend: Option<crate::sandbox_backend::SandboxBackendKind>,
    pub(crate) bash_external_safety_gate: bool,
    pub(crate) bash_allow: Vec<String>,
    pub(crate) settings: Arc<SettingsService>,
    pub(crate) executor_factory: Option<CommandExecutorFactory>,
    pub(crate) local_command_executor:
        Option<Arc<dyn deepagent_builtins::bash_tool::CommandExecutor>>,
    /// The one host runtime resolver shared with structured process tools.
    /// Keeping it in the base registry makes capability discovery available to
    /// every local run, including read-only runs that cannot launch processes.
    pub(crate) runtime_broker: Option<Arc<crate::RuntimeBroker>>,
    pub(crate) knowledge: Option<Arc<KnowledgeService>>,
    pub(crate) cron: Option<Arc<crate::CronService>>,
    pub(crate) project_map: Option<Arc<ProjectMapService>>,
    pub(crate) office: Option<Arc<OfficeService>>,
    pub(crate) plugins: Option<Arc<crate::plugin_service::PluginService>>,
    pub(crate) remote_ops_factory: Option<RemoteOpsFactory>,
    /// How `ask_user_question` reaches a human: the desktop question dialog, the
    /// sub-agent's "take the recommended option" answer, or the headless default
    /// that declines. Owned by the caller so no run can silently invent one.
    pub(crate) question_responder: Arc<dyn deepagent_builtins::QuestionResponder>,
}

pub(crate) fn build_base_tool_registry(
    request: ToolRegistryBuildRequest<'_>,
) -> Result<(ToolRegistry, deepagent_builtins::TodoStore)> {
    let host = capabilities::HostCapabilitiesTool::local(&request);
    let (mut registry, todo_store) = build_builtin_registry(request)?;
    if let Some(host) = host {
        // A child can narrow this registry later. Do not publish the parent's tool list.
        registry.register(Arc::new(host))?;
    }
    Ok((registry, todo_store))
}

fn build_builtin_registry(
    request: ToolRegistryBuildRequest<'_>,
) -> Result<(ToolRegistry, deepagent_builtins::TodoStore)> {
    use deepagent_builtins::{
        register_builtins, AskUserQuestionTool, BuiltinConfig, WorkspaceRoot,
    };

    let mut registry = ToolRegistry::new();
    let mut config = BuiltinConfig::new(
        WorkspaceRoot::new(request.root.to_path_buf()).with_access(request.access),
        request.bash_allow,
    )
    .with_bash_external_safety_gate(request.bash_external_safety_gate);
    if let Some(session_id) = request.worktree_session_id {
        config = config.with_worktree_persistence(request.db.clone(), session_id);
    }

    if let Some(executor) = remote_command_executor(
        request.env_mode,
        request.connection_id,
        request.executor_factory.as_ref(),
    )? {
        for tool in executor.session_tools() {
            registry.register(tool)?;
        }
        config = config.with_command_executor(executor);
    } else if request.env_mode != Some("remote") {
        let use_sandbox = request.sandbox_backend.is_some()
            || !matches!(request.local_exec_mode, Some(LocalExecutionMode::Direct));
        if use_sandbox {
            if let Some(executor) = request.local_command_executor {
                config = config.with_command_executor(executor);
            }
        }
    }

    let todo_store = register_builtins(&mut registry, config)?;
    if request.env_mode == Some("remote") {
        // A local batch must never interpret remote paths on the host.
        registry.unregister("artifact_task");
    }
    if let Some(session) = request.worktree_session_id {
        registry.register(Arc::new(artifact_read::ArtifactRead {
            db: request.db.clone(),
            session,
            project: request.project.clone(),
            root: request.tool_results_dir,
        }))?;
    }
    register_web_tools(&mut registry, request.settings.clone())?;
    registry.register(Arc::new(SessionSearchTool::new(
        request.db,
        request.project,
    )))?;

    registry.register(Arc::new(AskUserQuestionTool::new(
        request.question_responder,
    )))?;
    register_knowledge_search(&mut registry, request.knowledge);
    register_cron_tools(&mut registry, request.cron);
    // Shared lazy code-index builder: the first code_map_*/codegraph_* call that
    // finds the index missing builds it once (grok-build code_nav.rs parity),
    // so the model isn't stuck being told to use a map it can't create.
    let code_index = CodeIndexAutoBuild::new(request.root.to_path_buf());
    register_project_map_tools(
        &mut registry,
        request.project_map,
        request.root,
        &code_index,
    )?;
    register_codegraph_tools(&mut registry, request.root, &code_index)?;
    register_office_tools(&mut registry, request.office, request.plugins)?;
    register_remote_ops_tools(
        &mut registry,
        request.env_mode,
        request.connection_id,
        request.remote_ops_factory,
    )?;

    crate::tool_manifest::defer_optional_builtins(&mut registry)?;
    Ok((registry, todo_store))
}

#[derive(Clone)]
struct SessionSearchTool {
    db: Arc<Database>,
    project: Option<String>,
}

impl SessionSearchTool {
    fn new(db: Arc<Database>, project: Option<String>) -> Self {
        Self { db, project }
    }
}

#[async_trait]
impl Tool for SessionSearchTool {
    fn descriptor(&self) -> ToolDescriptor {
        ToolDescriptor {
            name: "session_search".into(),
            description: "Search settled messages and tool activity in prior DeepAgent sessions. Results default to the current project and include nearby conversation context.".into(),
            parameters: serde_json::json!({
                "type": "object",
                "properties": {
                    "query": {
                        "type": "string",
                        "description": "Literal text, path, identifier, or Chinese phrase to find."
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": 20,
                        "default": 10
                    },
                    "cross_project": {
                        "type": "boolean",
                        "default": false,
                        "description": "Set true only when the user explicitly wants results from every project."
                    }
                },
                "required": ["query"],
                "additionalProperties": false
            }),
            risk: RiskLevel::Safe,
            required_permissions: PermissionSet::read_only(),
        }
    }

    async fn invoke(&self, arguments: serde_json::Value) -> Result<ToolOutput> {
        self.invoke_with_context(arguments, ToolExecutionContext::default())
            .await
    }

    async fn invoke_with_context(
        &self,
        arguments: serde_json::Value,
        context: ToolExecutionContext,
    ) -> Result<ToolOutput> {
        let worker = self.clone();
        run_session_search_worker(context, move |context| {
            let cancelled = || context.is_cancelled();
            let control = SessionSearchControl::new(context.timeout(), &cancelled);
            worker.search(arguments, &control)
        })
        .await
    }
}

impl SessionSearchTool {
    fn search(
        &self,
        arguments: serde_json::Value,
        control: &SessionSearchControl<'_>,
    ) -> Result<ToolOutput> {
        let query = arguments
            .get("query")
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|query| !query.is_empty())
            .ok_or_else(|| CoreError::invalid("session_search.query must not be empty"))?;
        let limit = arguments
            .get("limit")
            .and_then(serde_json::Value::as_u64)
            .unwrap_or(10)
            .clamp(1, 20) as usize;
        let cross_project = arguments
            .get("cross_project")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false);
        let scope = if cross_project {
            SessionSearchScope::All
        } else if let Some(project) = self.project.as_deref() {
            SessionSearchScope::Project(project)
        } else {
            SessionSearchScope::NoProject
        };
        let store = EventStore::new(&self.db);
        let report = store.search_with_control(query, scope, limit, control)?;
        let mut results = Vec::with_capacity(report.hits.len());
        for hit in report.hits {
            let context = hit
                .context
                .into_iter()
                .filter_map(tool_context_line)
                .collect::<Vec<_>>();
            results.push(serde_json::json!({
                "session_id": hit.session.id.to_string(),
                "title": hit.session.title,
                "project": hit.session.project,
                "sequence": hit.sequence,
                "role": hit.role.map(|role| role.as_str()),
                "timestamp": hit.timestamp.as_millis(),
                "snippet": hit.snippet,
                "context": context,
            }));
        }
        Ok(ToolOutput::success(serde_json::json!({
            "version": 1,
            "complete": report.unavailable.is_empty(),
            "unavailable": report.unavailable,
            "query": query,
            "project": if cross_project { None } else { self.project.as_deref() },
            "results": results,
        })))
    }
}

/// Blocking maintenance still belongs to the invocation's cancellation tree.
/// Dropping the awaiting future cancels its child, not the parent run. Merely
/// dropping spawn_blocking's JoinHandle would leave real file work running.
async fn run_session_search_worker<T: Send + 'static>(
    context: ToolExecutionContext,
    worker: impl FnOnce(ToolExecutionContext) -> Result<T> + Send + 'static,
) -> Result<T> {
    let token = context.cancellation_token().child_token();
    let worker_context =
        ToolExecutionContext::from_token_and_flag(token.clone(), context.cancel_flag())
            .with_timeout(context.timeout());
    let _cancel_on_drop = token.drop_guard();
    tokio::task::spawn_blocking(move || worker(worker_context))
        .await
        .map_err(|_| CoreError::other("session_search_failed: maintenance worker failed"))?
}

fn tool_context_line(event: deepagent_core::event::Event) -> Option<serde_json::Value> {
    use deepagent_core::event::EventPayload;
    match event.payload {
        EventPayload::MessageAppended { message }
            if matches!(
                message.role,
                deepagent_core::message::Role::User | deepagent_core::message::Role::Assistant
            ) =>
        {
            Some(serde_json::json!({
                "sequence": event.sequence,
                "role": message.role.as_str(),
                "content": truncate_tool_context(&message.content, 800),
            }))
        }
        EventPayload::ToolCallRequested { call } => Some(serde_json::json!({
            "sequence": event.sequence,
            "role": "tool",
            "content": format!("requested tool {}", call.name),
        })),
        EventPayload::ToolCallCompleted { call_id, ok, .. } => Some(serde_json::json!({
            "sequence": event.sequence,
            "role": "tool",
            "content": format!("tool call {call_id} {}", if ok { "completed" } else { "failed" }),
        })),
        _ => None,
    }
}

fn truncate_tool_context(content: &str, max_chars: usize) -> String {
    let mut chars = content.chars();
    let mut truncated: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        truncated.push('…');
    }
    truncated
}

pub(crate) fn register_skill_tool(
    registry: &mut ToolRegistry,
    skills: Option<&Arc<Mutex<crate::skills_service::SkillsService>>>,
    plugins: Option<Arc<crate::plugin_service::PluginService>>,
) -> Result<Option<crate::skills_service::SkillCatalogSnapshot>> {
    let Some(skills) = skills else {
        return Ok(None);
    };
    let registry_snapshot = {
        let mut svc = skills
            .lock()
            .map_err(|_| CoreError::invalid("skills service mutex poisoned"))?;
        svc.catalog_snapshot()?
    };
    let mut tool = deepagent_builtins::SkillTool::new(registry_snapshot.registry.clone());
    if let Some(plugins) = plugins {
        let mut plugin_skill_owners = BTreeMap::new();
        for meta in registry_snapshot.registry.catalog() {
            if meta.origin != deepagent_skills::SkillOrigin::Plugin {
                continue;
            }
            let Some(path) = registry_snapshot
                .registry
                .get(&meta.id)
                .and_then(|skill| skill.base_dir.as_deref())
            else {
                continue;
            };
            if let Some(owner) = plugins.plugin_id_for_skill_path(path)? {
                plugin_skill_owners.insert(meta.id.clone(), owner);
            }
        }
        tool = tool.with_access_check(move |skill| {
            if skill.meta.origin != deepagent_skills::SkillOrigin::Plugin {
                return true;
            }
            let Some(plugin_id) = plugin_skill_owners.get(&skill.meta.id) else {
                return false;
            };
            plugins
                .is_plugin_enabled(plugin_id)
                .unwrap_or_else(|error| {
                    tracing::warn!(
                        plugin_id,
                        error = %error,
                        "plugin skill access check failed closed"
                    );
                    false
                })
        });
    }
    let tool = Arc::new(tool);
    if let Some(resource) = tool.resource_tool() {
        registry.register(resource)?;
    }
    registry.register(Arc::new(tool.search_tool()))?;
    registry.register(tool)?;
    Ok(Some(registry_snapshot))
}

struct PluginAccess {
    service: Arc<crate::plugin_service::PluginService>,
    owner: PluginToolOwner,
    snapshot: Mutex<Option<(u64, bool)>>,
}

impl PluginAccess {
    fn allowed(&self) -> bool {
        let revision = *self.service.subscribe_access_changes().borrow();
        if let Ok(snapshot) = self.snapshot.lock() {
            if let Some((cached_revision, allowed)) = *snapshot {
                if cached_revision == revision {
                    return allowed;
                }
            }
        }

        let allowed = self
            .service
            .is_plugin_enabled(&self.owner.plugin_id)
            .unwrap_or_else(|error| {
                tracing::warn!(
                    plugin_id = %self.owner.plugin_id,
                    error = %error,
                    "plugin tool access check failed closed"
                );
                false
            });
        if *self.service.subscribe_access_changes().borrow() != revision {
            return false;
        }
        if let Ok(mut snapshot) = self.snapshot.lock() {
            *snapshot = Some((revision, allowed));
        }
        allowed
    }
}

struct PluginToolAccessGuard {
    inner: Arc<dyn Tool>,
    access: Arc<PluginAccess>,
}

impl PluginToolAccessGuard {
    fn ensure_enabled(&self) -> Result<()> {
        if self.access.allowed() {
            return Ok(());
        }
        Err(CoreError::invalid(format!(
            "plugin '{}' is disabled or unavailable",
            self.access.owner.plugin_id
        )))
    }
}

#[async_trait]
impl Tool for PluginToolAccessGuard {
    fn approval_constraint(
        &self,
        arguments: &serde_json::Value,
    ) -> Result<Option<deepagent_tools::ToolApprovalConstraint>> {
        self.ensure_enabled()?;
        self.inner.approval_constraint(arguments)
    }

    fn descriptor(&self) -> ToolDescriptor {
        self.inner.descriptor()
    }

    async fn invoke(&self, arguments: serde_json::Value) -> Result<ToolOutput> {
        self.ensure_enabled()?;
        self.inner.invoke(arguments).await
    }

    async fn invoke_with_context(
        &self,
        arguments: serde_json::Value,
        context: ToolExecutionContext,
    ) -> Result<ToolOutput> {
        self.ensure_enabled()?;
        self.inner.invoke_with_context(arguments, context).await
    }

    fn bounded_by_run_timeout(&self) -> bool {
        self.inner.bounded_by_run_timeout()
    }

    fn verify_output(&self, output: &deepagent_tools::ToolOutput) -> Result<()> {
        self.inner.verify_output(output)
    }

    fn validate_input(&self, arguments: serde_json::Value) -> Result<serde_json::Value> {
        self.ensure_enabled()?;
        self.inner.validate_input(arguments)
    }

    fn is_concurrency_safe(&self, arguments: &serde_json::Value) -> bool {
        self.inner.is_concurrency_safe(arguments)
    }

    fn read_only_projection(self: Arc<Self>) -> Option<Arc<dyn Tool>> {
        let projected = self.inner.clone().read_only_projection()?;
        Some(Arc::new(Self {
            inner: projected,
            access: self.access.clone(),
        }))
    }

    fn should_defer(&self) -> bool {
        self.inner.should_defer()
    }

    fn deferred_instructions(&self) -> Option<Arc<str>> {
        self.inner.deferred_instructions()
    }

    fn discovery_source(&self) -> Option<&str> {
        self.inner.discovery_source()
    }

    fn provenance(&self) -> ToolProvenance {
        self.inner.provenance()
    }

    fn always_load(&self) -> bool {
        self.inner.always_load()
    }
}

pub(crate) fn gate_plugin_tools(
    registry: &mut ToolRegistry,
    plugins: Option<&Arc<crate::plugin_service::PluginService>>,
) -> Result<()> {
    let Some(plugins) = plugins else {
        return Ok(());
    };
    let plugin_tools = registry
        .iter_specs()
        .filter_map(|spec| {
            let owner = match spec.tool.provenance() {
                ToolProvenance::PluginTool { plugin } => Some(plugin),
                ToolProvenance::Mcp {
                    plugin: Some(plugin),
                    ..
                } => Some(plugin),
                _ => None,
            }?;
            Some((spec.tool.clone(), owner))
        })
        .collect::<Vec<_>>();
    for (tool, owner) in plugin_tools {
        registry.try_replace(Arc::new(PluginToolAccessGuard {
            inner: tool,
            access: Arc::new(PluginAccess {
                service: plugins.clone(),
                owner,
                snapshot: Mutex::new(None),
            }),
        }))?;
    }
    Ok(())
}

/// Register the `task` sub-agent tool into the MAIN run's registry only.
///
/// Kept out of the base/sub-agent registry so a sub-agent cannot spawn further
/// sub-agents (Claude-Code parity, Req 4.6). The `runner` and `agent_types`
/// are assembled by [`ChatService`] because they depend on live run state
/// (session, event sink, checkpoints); this helper owns the registration so
/// the main-run tool set is wired through `tool_runtime` like the base tools.
pub(crate) fn register_task_tool<R>(
    registry: &mut ToolRegistry,
    runner: R,
    agent_types: Vec<deepagent_builtins::TaskAgentType>,
) -> Result<()>
where
    R: deepagent_builtins::SubagentRunner + 'static,
{
    registry.register(Arc::new(
        deepagent_builtins::TaskTool::new_with_agent_types(runner, agent_types),
    ))?;
    Ok(())
}

/// Register the `plan_execute` tool (multi-agent control plane) into the MAIN
/// run's registry only — sub-agents do not recursively plan. No-op when no
/// [`PlanExecutor`](deepagent_builtins::PlanExecutor) is wired (headless/tests).
pub(crate) fn register_plan_execute_tool(
    registry: &mut ToolRegistry,
    executor: Option<Arc<dyn deepagent_builtins::PlanExecutor>>,
) -> Result<()> {
    let Some(executor) = executor else {
        return Ok(());
    };
    registry.register(Arc::new(deepagent_builtins::PlanExecuteTool::new(executor)))?;
    Ok(())
}

/// Register the cross-session memory tools (`memory_write` / `memory_recall`)
/// into the MAIN run's registry only. No-op when no
/// [`MemoryBackend`](deepagent_builtins::MemoryBackend) is wired (headless/tests).
pub(crate) fn register_memory_tools(
    registry: &mut ToolRegistry,
    backend: Option<Arc<dyn deepagent_builtins::MemoryBackend>>,
) -> Result<()> {
    let Some(backend) = backend else {
        return Ok(());
    };
    registry.register(Arc::new(deepagent_builtins::MemoryWriteTool::new(
        backend.clone(),
    )))?;
    registry.register(Arc::new(deepagent_builtins::MemoryRecallTool::new(backend)))?;
    Ok(())
}

/// Register the `knowledge_write` tool into the MAIN run's registry only
/// (sub-agents get `knowledge_search` but not write). No-op when no
/// [`KnowledgeService`] is attached.
pub(crate) fn register_knowledge_write_tool(
    registry: &mut ToolRegistry,
    knowledge: Option<&Arc<KnowledgeService>>,
) -> Result<()> {
    let Some(knowledge) = knowledge else {
        return Ok(());
    };
    use deepagent_builtins::KnowledgeWriteTool;
    let backend = crate::knowledge_service::KnowledgeServiceBackend::new(knowledge.clone());
    registry.register(Arc::new(KnowledgeWriteTool::new(backend)))?;
    Ok(())
}

/// Everything the MAIN run needs on top of the base toolset (see
/// [`MainRunToolsetRequest`]). Assembled by [`build_main_run_toolset`], the
/// single entry point for main-run tool wiring.
pub(crate) struct MainRunToolset {
    pub(crate) registry: ToolRegistry,
    /// The same immutable skill generation consumed by SkillTool and context.
    pub(crate) skills: Option<Arc<deepagent_skills::SkillRegistry>>,
    pub(crate) skill_catalog_hash: Option<String>,
    pub(crate) mcp_generation: Option<String>,
    pub(crate) todo_store: deepagent_builtins::TodoStore,
    pub(crate) manifest: ToolManifest,
    /// MCP registry handle for MCP-typed hooks (None when MCP is disabled or
    /// no server connected).
    pub(crate) hook_mcp_registry: Option<Arc<deepagent_mcp::McpRegistry>>,
    pub(crate) lifecycle: Vec<crate::mcp_runtime::McpLifecycleRecord>,
    /// Aggregated MCP server `instructions` for the system context, or `None`.
    pub(crate) mcp_instructions_block: Option<String>,
    /// Unrendered `(server_name, instructions)` pairs, kept so `build_run_context`
    /// can render a per-session delta of not-yet-announced servers instead of
    /// re-sending the full `instructions_block` every turn.
    pub(crate) mcp_instructions_entries: Vec<(String, String)>,
}

/// Inputs for [`build_main_run_toolset`]. `base` describes the shared
/// built-in registry (same builder the sub-agent registries use); the rest
/// are the MAIN-run-only additions.
pub(crate) struct MainRunToolsetRequest<'a, R>
where
    R: deepagent_builtins::SubagentRunner + 'static,
{
    pub(crate) lsp_tool: Option<Arc<dyn Tool>>,
    pub(crate) terminal_tools: Vec<Arc<dyn Tool>>,
    pub(crate) policy: crate::settings::ApprovalPolicy,
    pub(crate) main_only_tools: Vec<Arc<dyn deepagent_tools::Tool>>,
    pub(crate) base: ToolRegistryBuildRequest<'a>,
    pub(crate) mcp: Option<&'a McpService>,
    pub(crate) project_mcp: Option<&'a McpService>,
    pub(crate) plugin_projection: Option<&'a PluginRuntimeProjection>,
    pub(crate) plugin_registry: Option<Arc<deepagent_mcp::McpRegistry>>,
    pub(crate) task_runner: R,
    pub(crate) task_agent_types: Vec<deepagent_builtins::TaskAgentType>,
    /// Multi-agent control plane: the `plan_execute` tool's executor. `None`
    /// leaves the tool unregistered (headless/tests).
    pub(crate) plan_executor: Option<Arc<dyn deepagent_builtins::PlanExecutor>>,
    /// Cross-session memory backend for `memory_write`/`memory_recall`. `None`
    /// leaves the tools unregistered (headless/tests).
    pub(crate) memory_backend: Option<Arc<dyn deepagent_builtins::MemoryBackend>>,
    #[cfg(all(
        feature = "desktop-screen",
        any(windows, target_os = "macos", target_os = "linux")
    ))]
    pub(crate) screen_capture: bool,
    pub(crate) browser_tool: Option<Arc<dyn deepagent_tools::Tool>>,
    pub(crate) pet_tool: Option<Arc<dyn deepagent_tools::Tool>>,
    pub(crate) goal_tool: Option<Arc<dyn deepagent_tools::Tool>>,
    pub(crate) agent_cli_tool: Option<Arc<dyn deepagent_tools::Tool>>,
    pub(crate) agent_cli_management_tool: Option<Arc<dyn deepagent_tools::Tool>>,
    pub(crate) skills: Option<&'a Arc<Mutex<crate::skills_service::SkillsService>>>,
    pub(crate) tool_search_mode: deepagent_builtins::ToolSearchMode,
    pub(crate) tool_search_discovered: ActiveTools,
    pub(crate) tool_search_threshold: usize,
}

/// Single entry point for the MAIN run's tool wiring (kernel-refactor Phase
/// A). Fixed order — base built-ins → MCP adapters → `task` →
/// `knowledge_write` → `skill` → tool-search manifest
/// snapshot — matching the pre-consolidation `run_in_session` sequence
/// byte-for-byte. The manifest MUST be prepared last so deferred-tool
/// snapshots cover every registered tool.
pub(crate) fn build_main_run_toolset<R>(
    request: MainRunToolsetRequest<'_, R>,
) -> Result<MainRunToolset>
where
    R: deepagent_builtins::SubagentRunner + 'static,
{
    let knowledge = request.base.knowledge.clone();
    let image_store = Arc::new(crate::mcp_image_store::McpAttachmentStore(
        crate::attachment_service::AttachmentService::new(
            crate::data_root::UserPaths::under(request.base.db.data_root()).attachments,
        ),
    ));
    #[cfg(all(
        feature = "desktop-screen",
        any(windows, target_os = "macos", target_os = "linux")
    ))]
    let screenshot_root = request
        .screen_capture
        .then(|| crate::data_root::UserPaths::under(request.base.db.data_root()).attachments);
    let cron = request.base.cron.clone();
    let plugins = request.base.plugins.clone();
    #[cfg(feature = "wasm")]
    let wasm_tools_root = request.base.root.to_path_buf();
    let host = capabilities::HostCapabilitiesTool::local(&request.base);
    let (mut registry, todo_store) = build_builtin_registry(request.base)?;
    for tool in request.terminal_tools {
        registry.register(tool)?;
    }
    // Untrusted WASM tools (D9): register any `.deepagent/wasm-tools/*.wasm`
    // modules as capability-sandboxed tools. Compiled only with `--features wasm`.
    #[cfg(feature = "wasm")]
    {
        crate::wasm_tools::register_wasm_tools(&mut registry, &wasm_tools_root)?;
    }
    let mcp_runtime = attach_scoped_mcp_tools(
        &mut registry,
        request.mcp,
        request.project_mcp,
        request.plugin_projection,
        request.plugin_registry,
        Some(image_store),
    )?;
    register_task_tool(&mut registry, request.task_runner, request.task_agent_types)?;
    register_plan_execute_tool(&mut registry, request.plan_executor)?;
    register_memory_tools(&mut registry, request.memory_backend)?;
    for tool in [
        request.browser_tool,
        request.pet_tool,
        request.goal_tool,
        request.agent_cli_tool,
        request.agent_cli_management_tool,
        request.lsp_tool,
    ]
    .into_iter()
    .flatten()
    {
        registry.register(tool)?;
    }
    for tool in request.main_only_tools {
        registry.register(tool)?;
    }
    #[cfg(all(
        feature = "desktop-screen",
        any(windows, target_os = "macos", target_os = "linux")
    ))]
    if let Some(root) = screenshot_root {
        registry.register(Arc::new(crate::screen_capture::ScreenCaptureTool::new(
            root,
        )))?;
    }
    register_knowledge_write_tool(&mut registry, knowledge.as_ref())?;
    register_cron_tools(&mut registry, cron.as_ref().cloned());
    let skills = register_skill_tool(&mut registry, request.skills, plugins.clone())?;
    gate_plugin_tools(&mut registry, plugins.as_ref())?;
    // History-snip tool (Claude Code HISTORY_SNIP): lets the model free
    // context by dropping clearly-finished earlier segments. Registered
    // unconditionally; the ModelAgent applies the removal to the live window.
    let _ = registry.register(Arc::new(deepagent_builtins::SnipHistoryTool::new()));
    let granted = main_run_permissions(&registry, request.policy);
    if let Some(host) = host {
        crate::tool_manifest::defer_optional_builtins(&mut registry)?;
        host.register(&mut registry, &granted)?;
    }
    let manifest = prepare_tool_manifest(
        &mut registry,
        request.tool_search_mode,
        request.tool_search_discovered,
        request.tool_search_threshold,
        &granted,
    )?;
    Ok(MainRunToolset {
        registry,
        skill_catalog_hash: skills.as_ref().map(|snapshot| snapshot.hash.clone()),
        skills: skills.map(|snapshot| snapshot.registry),
        mcp_generation: mcp_runtime.generation,
        todo_store,
        manifest,
        hook_mcp_registry: mcp_runtime.hook_registry,
        lifecycle: mcp_runtime.lifecycle,
        mcp_instructions_block: mcp_runtime.instructions_block,
        mcp_instructions_entries: mcp_runtime.instructions_entries,
    })
}

fn register_knowledge_search(
    registry: &mut ToolRegistry,
    knowledge: Option<Arc<KnowledgeService>>,
) {
    if let Some(knowledge) = knowledge {
        use deepagent_builtins::KnowledgeSearchTool;
        let backend = crate::knowledge_service::KnowledgeServiceBackend::new(knowledge);
        let _ = registry.register(Arc::new(KnowledgeSearchTool::new(backend)));
    }
}

fn register_cron_tools(registry: &mut ToolRegistry, cron: Option<Arc<crate::CronService>>) {
    if let Some(cron) = cron {
        use deepagent_builtins::{CronCreateTool, CronDeleteTool};
        let _ = registry.register(Arc::new(CronCreateTool::new(cron.clone())));
        let _ = registry.register(Arc::new(CronDeleteTool::new(cron)));
    }
}

fn register_project_map_tools(
    registry: &mut ToolRegistry,
    project_map: Option<Arc<ProjectMapService>>,
    root: &Path,
    auto: &CodeIndexAutoBuild,
) -> Result<()> {
    let Some(project_map) = project_map else {
        return Ok(());
    };
    use deepagent_builtins::{
        CodeMapImpactTool, CodeMapNeighborsTool, CodeMapOverviewTool, CodeMapRefreshTool,
        CodeMapSearchTool,
    };
    let backend = ProjectMapToolBackend {
        service: project_map,
        root: root.to_path_buf(),
        auto: auto.clone(),
    };
    registry.register(Arc::new(CodeMapOverviewTool::new(backend.clone())))?;
    registry.register(Arc::new(CodeMapSearchTool::new(backend.clone())))?;
    registry.register(Arc::new(CodeMapNeighborsTool::new(backend.clone())))?;
    registry.register(Arc::new(CodeMapImpactTool::new(backend.clone())))?;
    registry.register(Arc::new(CodeMapRefreshTool::new(backend)))?;
    Ok(())
}

fn register_codegraph_tools(
    registry: &mut ToolRegistry,
    root: &Path,
    auto: &CodeIndexAutoBuild,
) -> Result<()> {
    use deepagent_builtins::{
        CodeGraphCalleesTool, CodeGraphCallersTool, CodeGraphExploreTool, CodeGraphImpactTool,
        CodeGraphLocateTool, CodeGraphNodeTool, CodeGraphSearchTool,
    };
    let backend = CodeGraphToolBackend::new(root.to_path_buf(), auto.clone());
    registry.register(Arc::new(CodeGraphSearchTool::new(backend.clone())))?;
    registry.register(Arc::new(CodeGraphExploreTool::new(backend.clone())))?;
    registry.register(Arc::new(CodeGraphCallersTool::new(backend.clone())))?;
    registry.register(Arc::new(CodeGraphCalleesTool::new(backend.clone())))?;
    registry.register(Arc::new(CodeGraphImpactTool::new(backend.clone())))?;
    registry.register(Arc::new(CodeGraphNodeTool::new(backend.clone())))?;
    registry.register(Arc::new(CodeGraphLocateTool::new(backend)))?;
    Ok(())
}

#[cfg(feature = "runtimes")]
fn register_office_tools(
    registry: &mut ToolRegistry,
    office: Option<Arc<OfficeService>>,
    plugins: Option<Arc<crate::plugin_service::PluginService>>,
) -> Result<()> {
    let Some(office) = office else {
        return Ok(());
    };
    use deepagent_builtins::{OfficeDocxCreateTool, OfficeReadTool, OfficeXlsxCreateTool};
    let access = OfficeAccess::new(plugins);
    if !access.allowed()? {
        return Ok(());
    }
    let backend = OfficeToolBackend {
        service: office,
        access,
    };
    registry.register(Arc::new(OfficeReadTool::new(backend.clone())))?;
    registry.register(Arc::new(OfficeDocxCreateTool::new(backend.clone())))?;
    registry.register(Arc::new(OfficeXlsxCreateTool::new(backend)))?;
    Ok(())
}

#[cfg(not(feature = "runtimes"))]
fn register_office_tools(
    _registry: &mut ToolRegistry,
    _office: Option<Arc<OfficeService>>,
    _plugins: Option<Arc<crate::plugin_service::PluginService>>,
) -> Result<()> {
    Ok(())
}

fn register_remote_ops_tools(
    registry: &mut ToolRegistry,
    env_mode: Option<&str>,
    connection_id: Option<&str>,
    remote_ops_factory: Option<RemoteOpsFactory>,
) -> Result<()> {
    let (Some("remote"), Some(factory), Some(conn_id)) =
        (env_mode, remote_ops_factory.as_ref(), connection_id)
    else {
        return Ok(());
    };
    use deepagent_builtins::{
        RemoteInstallTool, RemoteProbeTool, RemotePushBundleTool, RemotePushFileTool,
        RemoteRequireTool,
    };
    let backend = factory(conn_id.to_string());
    registry.register(Arc::new(RemoteProbeTool::new(backend.clone())))?;
    registry.register(Arc::new(RemotePushFileTool::new(backend.clone())))?;
    registry.register(Arc::new(RemotePushBundleTool::new(backend.clone())))?;
    registry.register(Arc::new(RemoteRequireTool::new(backend.clone())))?;
    registry.register(Arc::new(RemoteInstallTool::new(backend)))?;
    Ok(())
}

#[cfg(feature = "web")]
fn register_web_tools(registry: &mut ToolRegistry, settings: Arc<SettingsService>) -> Result<()> {
    use deepagent_builtins::{ReqwestWebClient, WebFetchTool};

    registry.register(Arc::new(WebFetchTool::new(ReqwestWebClient::new())))?;
    // Registration is stable; the call-local snapshot decides whether search
    // is enabled and reports the exact disabled error without engine requests.
    registry.register(Arc::new(
        deepagent_builtins::web_search::WebSearchTool::new(SettingsSearchConfig {
            settings,
            test_engine: None,
        }),
    ))?;
    Ok(())
}

#[cfg(not(feature = "web"))]
fn register_web_tools(_registry: &mut ToolRegistry, _settings: Arc<SettingsService>) -> Result<()> {
    Ok(())
}

#[cfg(feature = "web")]
pub(crate) fn configure_web_search_test_engine(
    registry: &mut ToolRegistry,
    settings: Arc<SettingsService>,
    engine: deepagent_builtins::web_search::types::EngineId,
    config_fingerprint: Arc<std::sync::Mutex<Option<String>>>,
) -> Result<()> {
    let tool = deepagent_builtins::web_search::WebSearchTool::new(SettingsSearchConfig {
        settings,
        test_engine: Some((engine, config_fingerprint)),
    });
    registry.try_replace(Arc::new(tool))?;
    Ok(())
}

#[cfg(feature = "web")]
#[derive(Clone)]
struct SettingsSearchConfig {
    settings: Arc<SettingsService>,
    test_engine: Option<(
        deepagent_builtins::web_search::types::EngineId,
        Arc<std::sync::Mutex<Option<String>>>,
    )>,
}

#[cfg(feature = "web")]
#[async_trait]
impl deepagent_builtins::web_search::SearchConfigSource for SettingsSearchConfig {
    async fn snapshot(&self) -> Result<deepagent_builtins::web_search::types::SearchRuntimeConfig> {
        let mut config = self.settings.web_search_runtime_config()?;
        if let Some((test_engine, fingerprint)) = &self.test_engine {
            let selected = config
                .settings
                .engines
                .iter()
                .find(|engine| engine.id == *test_engine)
                .is_some_and(|engine| engine.enabled);
            if !selected {
                return Err(CoreError::invalid("web_search test engine is disabled"));
            }
            *fingerprint
                .lock()
                .unwrap_or_else(|poison| poison.into_inner()) = Some(
                SettingsService::web_search_test_fingerprint(&config, *test_engine)?,
            );
            for engine in &mut config.settings.engines {
                engine.enabled = engine.id == *test_engine;
            }
        }
        Ok(config)
    }
}

#[derive(Clone)]
struct ProjectMapToolBackend {
    service: Arc<ProjectMapService>,
    root: PathBuf,
    auto: CodeIndexAutoBuild,
}

#[async_trait]
impl deepagent_builtins::ProjectMapBackend for ProjectMapToolBackend {
    async fn overview(&self) -> Result<serde_json::Value> {
        self.auto.ensure_built().await;
        serde_json::to_value(self.service.overview(&self.root)).map_err(Into::into)
    }

    async fn search(&self, query: &str, limit: usize) -> Result<serde_json::Value> {
        self.auto.ensure_built().await;
        let hits = self.service.search(&self.root, query, limit)?;
        Ok(serde_json::json!({
            "count": hits.len(),
            "hits": hits,
        }))
    }

    async fn neighbors(&self, node_id: &str) -> Result<serde_json::Value> {
        self.auto.ensure_built().await;
        serde_json::to_value(self.service.neighbors(&self.root, node_id)?).map_err(Into::into)
    }

    async fn impact(&self, target: &str) -> Result<serde_json::Value> {
        self.auto.ensure_built().await;
        serde_json::to_value(self.service.impact(&self.root, target)?).map_err(Into::into)
    }

    async fn refresh(&self) -> Result<serde_json::Value> {
        // Explicit rebuild: run the same deep refresh the UI button uses, off the
        // async runtime (tree-sitter parse + SQLite writes are blocking work).
        let service = self.service.clone();
        let root = self.root.clone();
        let dto = tokio::task::spawn_blocking(move || service.refresh_deep(&root))
            .await
            .map_err(|e| CoreError::other(format!("code_map_refresh task join failed: {e}")))??;
        // A fresh build now exists; let lazy callers take the fast path.
        self.auto.mark_done();
        serde_json::to_value(dto).map_err(Into::into)
    }
}

#[cfg(feature = "runtimes")]
#[derive(Clone)]
struct OfficeToolBackend {
    service: Arc<OfficeService>,
    access: OfficeAccess,
}

#[cfg(feature = "runtimes")]
impl OfficeToolBackend {
    async fn run<T: Send + 'static>(
        &self,
        operation: impl FnOnce(&OfficeService) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let backend = self.clone();
        tokio::task::spawn_blocking(move || {
            backend.access.require()?;
            operation(&backend.service)
        })
        .await
        .map_err(|e| CoreError::other(format!("Office worker join: {e}")))?
    }
}

#[cfg(feature = "runtimes")]
#[async_trait]
impl deepagent_builtins::OfficeBackend for OfficeToolBackend {
    async fn read_text(&self, path: &str) -> Result<serde_json::Value> {
        self.read_text_page(path, None, 0, 200).await
    }

    async fn read_text_page(
        &self,
        path: &str,
        sheet: Option<&str>,
        offset: usize,
        limit: usize,
    ) -> Result<serde_json::Value> {
        let path = path.to_owned();
        let sheet = sheet.map(str::to_owned);
        self.run(move |service| {
            serde_json::to_value(service.read_document(&path, sheet.as_deref(), offset, limit)?)
                .map_err(Into::into)
        })
        .await
    }

    async fn create_docx_from_markdown(
        &self,
        markdown: &str,
        title: Option<String>,
        out_path: &str,
        overwrite: bool,
    ) -> Result<serde_json::Value> {
        let markdown = markdown.to_string();
        let target = out_path.to_string();
        self.run(move |service| {
            if !overwrite && Path::new(&target).exists() {
                return Err(CoreError::invalid(
                    "file already exists - pass overwrite=true to replace it",
                ));
            }
            service.create_docx_from_markdown(&markdown, title.as_deref(), &target)
        })
        .await?;
        Ok(serde_json::json!({ "path": out_path, "ok": true }))
    }

    async fn create_xlsx(
        &self,
        sheets: serde_json::Value,
        out_path: &str,
        overwrite: bool,
    ) -> Result<serde_json::Value> {
        let target = out_path.to_string();
        self.run(move |service| {
            if !overwrite && Path::new(&target).exists() {
                return Err(CoreError::invalid(
                    "file already exists - pass overwrite=true to replace it",
                ));
            }
            service.create_xlsx(&parse_office_sheets(&sheets)?, &target)
        })
        .await?;
        Ok(serde_json::json!({ "path": out_path, "ok": true }))
    }
}

#[cfg(feature = "runtimes")]
fn parse_office_sheets(value: &serde_json::Value) -> Result<Vec<(String, Vec<Vec<String>>)>> {
    let arr = value
        .as_array()
        .ok_or_else(|| CoreError::invalid("'sheets' must be an array"))?;
    let mut out = Vec::with_capacity(arr.len());
    for (i, sheet) in arr.iter().enumerate() {
        let name = sheet
            .get("name")
            .and_then(|n| n.as_str())
            .map(str::to_string)
            .unwrap_or_else(|| format!("Sheet{}", i + 1));
        let rows = sheet
            .get("rows")
            .and_then(|r| r.as_array())
            .map(|rows| {
                rows.iter()
                    .map(|row| {
                        row.as_array()
                            .map(|cells| {
                                cells
                                    .iter()
                                    .map(|c| {
                                        c.as_str()
                                            .map(str::to_string)
                                            .unwrap_or_else(|| c.to_string())
                                    })
                                    .collect()
                            })
                            .unwrap_or_default()
                    })
                    .collect()
            })
            .unwrap_or_default();
        out.push((name, rows));
    }
    Ok(out)
}

/// Lazily builds the code index (codegraph.db + the projected UA
/// knowledge-graph.json) the first time a `code_map_*` / `codegraph_*` tool is
/// used on a project whose index is missing.
///
/// The system prompt tells the model to prefer the project map, so the map must
/// build itself on first use instead of returning "not indexed" with no way for
/// the model to fix it. Mirrors grok-build's `code_nav.rs` "first lazy spawn of
/// codebase index". Best-effort and at most one attempt per run: a failure is
/// logged and the tool falls back to its normal missing payload.
#[derive(Clone)]
struct CodeIndexAutoBuild {
    root: PathBuf,
    /// Set once an index exists (built here or already present) so subsequent
    /// tool calls take a lock-free fast path.
    done: Arc<AtomicBool>,
    /// Serializes concurrent first-use tool calls so we build at most once.
    building: Arc<tokio::sync::Mutex<()>>,
}

impl CodeIndexAutoBuild {
    fn new(root: PathBuf) -> Self {
        Self {
            root,
            done: Arc::new(AtomicBool::new(false)),
            building: Arc::new(tokio::sync::Mutex::new(())),
        }
    }

    /// Mark the index as present without building (e.g. after an explicit
    /// `code_map_refresh`), so lazy callers skip straight to querying.
    fn mark_done(&self) {
        self.done.store(true, Ordering::Relaxed);
    }

    async fn ensure_built(&self) {
        if self.done.load(Ordering::Relaxed) {
            return;
        }
        let _guard = self.building.lock().await;
        if self.done.load(Ordering::Relaxed) {
            return;
        }
        let root = self.root.clone();
        let outcome = tokio::task::spawn_blocking(move || -> Result<bool> {
            let mut graph = deepagent_codegraph::CodeGraph::open(&root)?;
            if graph.has_existing_index() {
                return Ok(false);
            }
            let stats = graph.index_all()?;
            // Keep the human-facing panel graph consistent with the AI index so a
            // model-triggered build also lights up the Project Map panel.
            let ua = root.join(".understand-anything/knowledge-graph.json");
            let _ = graph.project_ua_json(&ua);
            Ok(stats.files_indexed > 0)
        })
        .await;
        // Attempt at most once per run regardless of outcome: on failure the
        // tool returns its normal missing payload rather than rebuilding each call.
        self.done.store(true, Ordering::Relaxed);
        match outcome {
            Ok(Ok(built)) => tracing::info!(
                target: "deepagent::codegraph",
                root = %self.root.display(),
                built,
                "lazy code-index ensure complete"
            ),
            Ok(Err(err)) => tracing::warn!(
                target: "deepagent::codegraph",
                root = %self.root.display(),
                error = %err,
                "lazy code-index build failed"
            ),
            Err(err) => tracing::warn!(
                target: "deepagent::codegraph",
                root = %self.root.display(),
                error = %err,
                "lazy code-index build task join failed"
            ),
        }
    }
}

#[derive(Clone)]
struct CodeGraphToolBackend {
    root: PathBuf,
    auto: CodeIndexAutoBuild,
    graph: Arc<Mutex<Option<deepagent_codegraph::CodeGraph>>>,
}

#[async_trait]
impl deepagent_builtins::CodeGraphBackend for CodeGraphToolBackend {
    async fn search(
        &self,
        query: &str,
        kind: Option<String>,
        limit: usize,
    ) -> Result<serde_json::Value> {
        self.auto.ensure_built().await;
        self.with_graph(|graph| {
            let kind = kind
                .as_deref()
                .and_then(deepagent_codegraph::types::NodeKind::try_parse);
            serde_json::to_value(graph.search(query, kind, limit)?).map_err(Into::into)
        })
    }

    async fn explore(
        &self,
        symbols: &[String],
        budget: serde_json::Value,
    ) -> Result<serde_json::Value> {
        self.auto.ensure_built().await;
        self.with_graph(|graph| {
            serde_json::to_value(graph.explore(symbols, parse_explore_budget(&budget))?)
                .map_err(Into::into)
        })
    }

    async fn callers(&self, symbol: &str, limit: usize) -> Result<serde_json::Value> {
        self.auto.ensure_built().await;
        self.with_graph(|graph| {
            serde_json::to_value(graph.callers(symbol, limit)?).map_err(Into::into)
        })
    }

    async fn callees(&self, symbol: &str, limit: usize) -> Result<serde_json::Value> {
        self.auto.ensure_built().await;
        self.with_graph(|graph| {
            serde_json::to_value(graph.callees(symbol, limit)?).map_err(Into::into)
        })
    }

    async fn impact(&self, symbol: &str, depth: usize) -> Result<serde_json::Value> {
        self.auto.ensure_built().await;
        self.with_graph(|graph| {
            serde_json::to_value(graph.impact(symbol, depth)?).map_err(Into::into)
        })
    }

    async fn node(&self, target: &str) -> Result<serde_json::Value> {
        self.auto.ensure_built().await;
        self.with_graph(|graph| serde_json::to_value(graph.node(target)?).map_err(Into::into))
    }

    async fn node_at_location(&self, file: &str, line: u32) -> Result<serde_json::Value> {
        self.auto.ensure_built().await;
        self.with_graph(|graph| {
            serde_json::to_value(graph.store().node_at_location(file, line)?).map_err(Into::into)
        })
    }

    async fn locate(&self, text: &str) -> Result<serde_json::Value> {
        self.auto.ensure_built().await;
        self.with_graph(|graph| {
            let files = graph
                .store()
                .all_file_nodes()?
                .into_iter()
                .map(|node| node.file_path)
                .collect();
            let parser =
                deepagent_codegraph::error_locator::ErrorParser::with_project(&self.root, files);
            let frames = parser.parse(text);
            let mut located = Vec::new();
            let mut external = Vec::new();
            for frame in frames {
                let frame_json = serde_json::json!({
                    "file": frame.file,
                    "line": frame.line,
                    "col": frame.col,
                    "symbol": frame.symbol,
                    "errorCode": frame.error_code,
                    "isProject": frame.is_project,
                });
                if !frame.is_project {
                    external.push(frame_json);
                    continue;
                }
                let node = graph.store().node_at_location(&frame.file, frame.line)?;
                let detail = match &node {
                    Some(node) => graph.node(&node.id)?,
                    None => None,
                };
                located.push(serde_json::json!({
                    "frame": frame_json,
                    "node": node,
                    "detail": detail,
                }));
            }
            Ok(serde_json::json!({
                "indexed": true,
                "located": located,
                "externalFrames": external,
            }))
        })
    }
}

impl CodeGraphToolBackend {
    fn new(root: PathBuf, auto: CodeIndexAutoBuild) -> Self {
        Self {
            root,
            auto,
            graph: Arc::new(Mutex::new(None)),
        }
    }

    fn with_graph<F>(&self, f: F) -> Result<serde_json::Value>
    where
        F: FnOnce(&deepagent_codegraph::CodeGraph) -> Result<serde_json::Value>,
    {
        let mut cached = self.graph.lock().map_err(|_| {
            CoreError::Persistence("code graph connection cache lock poisoned".to_string())
        })?;
        // (Re)open when there is no cached handle, or when the cached handle was
        // opened before an index existed — a lazy/explicit build may have just
        // populated codegraph.db through a separate connection, and a fresh open
        // picks up those committed rows.
        let needs_open = match cached.as_ref() {
            None => true,
            Some(graph) => !graph.has_existing_index(),
        };
        if needs_open {
            *cached = Some(deepagent_codegraph::CodeGraph::open(&self.root)?);
        }
        let graph = cached
            .as_ref()
            .ok_or_else(|| CoreError::other("code graph connection cache was not initialized"))?;
        if !graph.has_existing_index() {
            return Ok(codegraph_not_indexed());
        }
        f(graph)
    }
}

fn codegraph_not_indexed() -> serde_json::Value {
    serde_json::json!({
        "indexed": false,
        "message": "Code graph index is unavailable (auto-build may have failed or is still running). Call code_map_refresh to (re)build it, then retry, or open the Project Map panel and click Refresh.",
    })
}

fn parse_explore_budget(value: &serde_json::Value) -> deepagent_codegraph::query::ExploreBudget {
    let mut budget = deepagent_codegraph::query::ExploreBudget::default();
    set_usize(value, "maxHitsPerSymbol", &mut budget.max_hits_per_symbol);
    set_usize(value, "maxBridgeHops", &mut budget.max_bridge_hops);
    set_usize(value, "maxFiles", &mut budget.max_files);
    set_usize(value, "maxSymbolsPerFile", &mut budget.max_symbols_per_file);
    set_usize(value, "maxFlowHops", &mut budget.max_flow_hops);
    budget
}

fn set_usize(value: &serde_json::Value, key: &str, target: &mut usize) {
    if let Some(n) = value.get(key).and_then(|v| v.as_u64()) {
        *target = n as usize;
    }
}

/// Adapts [`ToolRegistry`] to the workflow's [`ToolExecutor`] trait so tool
/// nodes use the same schema and permission checks as model tool calls.
pub struct WorkflowToolExecutor {
    registry: Arc<ToolRegistry>,
    granted: PermissionSet,
}

impl WorkflowToolExecutor {
    /// Wrap a shared tool registry.
    pub fn new(registry: Arc<ToolRegistry>, granted: PermissionSet) -> Self {
        Self { registry, granted }
    }
}

#[async_trait]
impl deepagent_runtime::workflow::ToolExecutor for WorkflowToolExecutor {
    async fn execute(
        &self,
        tool_name: &str,
        arguments: serde_json::Value,
    ) -> Result<deepagent_runtime::workflow::ToolExecutionResult> {
        // Workflow tool nodes do not have an approval-response channel. Fail
        // closed for high-risk tools instead of silently bypassing approval.
        match self
            .registry
            .invoke(tool_name, arguments, &self.granted, false)
            .await
        {
            Ok(output) => {
                let error = (!output.ok)
                    .then(|| {
                        output
                            .value
                            .get("error")
                            .and_then(serde_json::Value::as_str)
                    })
                    .flatten()
                    .map(str::to_owned);
                Ok(deepagent_runtime::workflow::ToolExecutionResult {
                    success: output.ok,
                    output: output.value,
                    error,
                })
            }
            Err(e) => Ok(deepagent_runtime::workflow::ToolExecutionResult {
                success: false,
                output: serde_json::Value::Null,
                error: Some(e.to_string()),
            }),
        }
    }

    async fn list_tools(&self) -> Result<Vec<String>> {
        Ok(self
            .registry
            .visible_to(&self.granted)
            .into_iter()
            .filter(|descriptor| !descriptor.risk.requires_approval())
            .map(|descriptor| descriptor.name)
            .collect())
    }
}

#[cfg(test)]
mod session_search_tests {
    use super::*;
    use deepagent_core::clock::FixedClock;
    use deepagent_core::event::EventPayload;
    use deepagent_core::message::Message;
    use deepagent_runtime::workflow::ToolExecutor;
    use deepagent_session::Session;

    #[tokio::test]
    async fn h229_session_search_observes_token_legacy_cancellation_and_zero_budget() {
        use deepagent_tools::ToolExecutionContext;
        let db = Arc::new(Database::open_in_memory().unwrap());
        let clock = FixedClock::new(1_000);
        let mut session = Session::create_in_project(
            &db,
            &clock,
            Some("synthetic"),
            Default::default(),
            Some("A"),
        )
        .unwrap();
        session
            .append(EventPayload::MessageAppended {
                message: Message::user("repairneedle"),
            })
            .unwrap();
        let tool = SessionSearchTool::new(db, Some("A".into()));
        let token = tokio_util::sync::CancellationToken::new();
        token.cancel();
        for context in [
            ToolExecutionContext::from_token(token),
            ToolExecutionContext::new(Arc::new(AtomicBool::new(true))),
        ] {
            let result = tool
                .invoke_with_context(serde_json::json!({"query":"repairneedle"}), context)
                .await;
            assert!(result
                .unwrap_err()
                .to_string()
                .contains("session_search_cancelled"));
        }
        let result = tool
            .invoke_with_context(
                serde_json::json!({"query":"repairneedle"}),
                ToolExecutionContext::default().with_timeout(std::time::Duration::ZERO),
            )
            .await
            .unwrap();
        assert_eq!(result.value["complete"], false);
        assert_eq!(result.value["unavailable"][0]["kind"], "deferred");
        assert_eq!(result.value["results"], serde_json::json!([]));
        let retry = tool
            .invoke(serde_json::json!({"query":"repairneedle"}))
            .await
            .unwrap();
        assert_eq!(retry.value["complete"], true);
        assert_eq!(retry.value["results"].as_array().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn h229_dropping_the_async_owner_stops_the_actual_decoder_worker_without_cancelling_its_parent(
    ) {
        use std::sync::atomic::AtomicUsize;
        let db = Arc::new(Database::open_in_memory().unwrap());
        let clock = FixedClock::new(1_000);
        let mut session = Session::create_in_project(
            &db,
            &clock,
            Some("drop fixture"),
            Default::default(),
            Some("A"),
        )
        .unwrap();
        session
            .append(EventPayload::MessageAppended {
                message: Message::user("real search decoder ".repeat(128 * 1024)),
            })
            .unwrap();
        let path = std::fs::read_dir(db.session_transcript_dir(session.id()))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|p| p.to_string_lossy().ends_with(".v1.jsonl.zst"))
            .unwrap();
        let mut original = std::fs::read(&path).unwrap();
        original.extend_from_slice(&[0x28, 0xb5, 0x2f, 0xfd]);
        std::fs::write(&path, &original).unwrap();
        let parent = tokio_util::sync::CancellationToken::new();
        let context = ToolExecutionContext::from_token(parent.clone());
        let worker_db = db.clone();
        let (started_tx, started_rx) = tokio::sync::oneshot::channel();
        let (done_tx, done_rx) = tokio::sync::oneshot::channel();
        let (release_tx, release_rx) = std::sync::mpsc::sync_channel(1);
        let task = tokio::spawn(run_session_search_worker(context, move |context| {
            let calls = AtomicUsize::new(0);
            let started_tx = Mutex::new(Some(started_tx));
            let release_rx = Mutex::new(release_rx);
            let cancelled = || {
                // Pause a real source-read/decompression checkpoint, not a
                // fake worker loop. The storage regression separately asserts
                // positive compressed/decoded byte counters at this stage.
                if calls.fetch_add(1, Ordering::SeqCst) == 50 {
                    let _ = started_tx.lock().unwrap().take().unwrap().send(());
                    let _ = release_rx
                        .lock()
                        .unwrap()
                        .recv_timeout(std::time::Duration::from_secs(5));
                }
                context.is_cancelled()
            };
            let control = SessionSearchControl::new(context.timeout(), &cancelled);
            let result = EventStore::new(&worker_db).search_with_control(
                "decoder",
                SessionSearchScope::All,
                10,
                &control,
            );
            let _ = done_tx.send(result);
            Ok(())
        }));
        let started = tokio::time::timeout(std::time::Duration::from_secs(5), started_rx).await;
        task.abort();
        let dropped = task.await;
        let _ = release_tx.send(());
        assert!(
            matches!(started, Ok(Ok(()))),
            "real worker must reach the decode barrier"
        );
        assert!(dropped.unwrap_err().is_cancelled());
        let result = tokio::time::timeout(std::time::Duration::from_secs(3), done_rx)
            .await
            .unwrap()
            .unwrap();
        assert!(result
            .unwrap_err()
            .to_string()
            .contains("session_search_cancelled"));
        assert!(
            !parent.is_cancelled(),
            "dropping a tool may not cancel its parent run"
        );
        assert_eq!(
            std::fs::read(path).unwrap(),
            original,
            "abandoned maintenance must not commit torn-tail recovery"
        );
        let health: i64 = db
            .with_conn(|c| {
                c.query_row(
                    "SELECT COUNT(*) FROM documents WHERE collection='session_file_health_v1'",
                    [],
                    |r| r.get(0),
                )
                .map_err(|e| CoreError::Persistence(e.to_string()))
            })
            .unwrap();
        assert_eq!(health, 0, "cancellation is not authority corruption");
    }

    struct ApprovalOnlyTool;

    #[async_trait]
    impl Tool for ApprovalOnlyTool {
        fn descriptor(&self) -> ToolDescriptor {
            ToolDescriptor {
                name: "approval_only".into(),
                description: "Test tool requiring approval".into(),
                parameters: serde_json::json!({"type": "object"}),
                risk: RiskLevel::High,
                required_permissions: PermissionSet::read_only(),
            }
        }

        async fn invoke(&self, _: serde_json::Value) -> Result<ToolOutput> {
            Ok(ToolOutput::success(serde_json::json!({"invoked": true})))
        }
    }

    #[tokio::test]
    async fn session_search_uses_existing_tool_permissions_and_project_scope() {
        let db = Arc::new(Database::open_in_memory().unwrap());
        let clock = FixedClock::new(1_000);
        let mut current = Session::create_in_project(
            &db,
            &clock,
            Some("current"),
            Default::default(),
            Some("/work/current"),
        )
        .unwrap();
        current
            .append(EventPayload::MessageAppended {
                message: Message::user("needle in current project"),
            })
            .unwrap();
        let mut other = Session::create_in_project(
            &db,
            &clock,
            Some("other"),
            Default::default(),
            Some("/work/other"),
        )
        .unwrap();
        other
            .append(EventPayload::MessageAppended {
                message: Message::user("needle in other project"),
            })
            .unwrap();

        let tool = Arc::new(SessionSearchTool::new(db, Some("/work/current".into())));
        let descriptor = tool.descriptor();
        assert_eq!(descriptor.risk, RiskLevel::Safe);
        assert_eq!(descriptor.required_permissions, PermissionSet::read_only());
        let mut registry = ToolRegistry::new();
        registry.register(tool).unwrap();

        let denied = registry
            .invoke(
                "session_search",
                serde_json::json!({"query": "needle"}),
                &PermissionSet::empty(),
                false,
            )
            .await;
        assert!(denied.is_err());
        let malformed = registry
            .invoke(
                "session_search",
                serde_json::json!({"query": "needle", "limit": 0}),
                &PermissionSet::read_only(),
                false,
            )
            .await;
        assert!(malformed.is_err());

        let scoped = registry
            .invoke(
                "session_search",
                serde_json::json!({"query": "needle"}),
                &PermissionSet::read_only(),
                false,
            )
            .await
            .unwrap();
        assert_eq!(scoped.value["results"].as_array().unwrap().len(), 1);
        let global = registry
            .invoke(
                "session_search",
                serde_json::json!({"query": "needle", "cross_project": true}),
                &PermissionSet::read_only(),
                false,
            )
            .await
            .unwrap();
        assert_eq!(global.value["results"].as_array().unwrap().len(), 2);

        registry.register(Arc::new(ApprovalOnlyTool)).unwrap();
        let registry = Arc::new(registry);
        let denied_workflow = WorkflowToolExecutor::new(registry.clone(), PermissionSet::empty());
        let denied = denied_workflow
            .execute("session_search", serde_json::json!({"query": "needle"}))
            .await
            .unwrap();
        assert!(!denied.success);
        assert!(denied.error.unwrap().contains("permission"));
        assert!(denied_workflow.list_tools().await.unwrap().is_empty());

        let workflow = WorkflowToolExecutor::new(registry, PermissionSet::read_only());
        assert_eq!(workflow.list_tools().await.unwrap(), vec!["session_search"]);
        let malformed = workflow
            .execute(
                "session_search",
                serde_json::json!({"query": "needle", "limit": 0}),
            )
            .await
            .unwrap();
        assert!(!malformed.success);
        assert!(malformed.error.unwrap().contains("validation"));
        let high_risk = workflow
            .execute("approval_only", serde_json::json!({}))
            .await
            .unwrap();
        assert!(!high_risk.success);
        assert!(high_risk.error.unwrap().contains("approval"));
        let scoped_workflow = workflow
            .execute("session_search", serde_json::json!({"query": "needle"}))
            .await
            .unwrap();
        assert!(scoped_workflow.success);
        assert_eq!(
            scoped_workflow.output["results"].as_array().unwrap().len(),
            1
        );
    }

    #[tokio::test]
    async fn session_search_without_project_stays_unscoped_even_when_project_hit_is_newer() {
        let db = Arc::new(Database::open_in_memory().unwrap());
        let clock = FixedClock::new(1_000);
        let mut unscoped = Session::create(&db, &clock, Some("unscoped")).unwrap();
        unscoped
            .append(EventPayload::MessageAppended {
                message: Message::user("shared needle from unscoped conversation"),
            })
            .unwrap();
        let mut project = Session::create_in_project(
            &db,
            &clock,
            Some("project"),
            Default::default(),
            Some("/work/current"),
        )
        .unwrap();
        project
            .append(EventPayload::MessageAppended {
                message: Message::user("shared needle from project conversation"),
            })
            .unwrap();

        let mut registry = ToolRegistry::new();
        registry
            .register(Arc::new(SessionSearchTool::new(db.clone(), None)))
            .unwrap();
        let scoped = registry
            .invoke(
                "session_search",
                serde_json::json!({"query": "needle", "limit": 1}),
                &PermissionSet::read_only(),
                false,
            )
            .await
            .unwrap();
        let results = scoped.value["results"].as_array().unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0]["session_id"], unscoped.id().to_string());

        let global = registry
            .invoke(
                "session_search",
                serde_json::json!({"query": "needle", "cross_project": true}),
                &PermissionSet::read_only(),
                false,
            )
            .await
            .unwrap();
        assert_eq!(global.value["results"].as_array().unwrap().len(), 2);
    }
}

#[cfg(all(test, feature = "runtimes"))]
mod office_backend_tests {
    use super::*;
    use deepagent_builtins::OfficeBackend;

    #[tokio::test]
    async fn stale_office_handles_recheck_plugin_state_before_reading_or_writing() {
        let (service, dir) = crate::office_service::tests::office();
        let plugins = Arc::new(crate::PluginService::new(
            crate::PluginRoots {
                session: vec![],
                builtin: Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../apps/desktop/src-tauri/resources/plugins"),
                workspace: None,
                personal: dir.path().join("personal"),
            },
            dir.path().join("state"),
        ));
        plugins.set_enabled("office-agent@builtin", true).unwrap();
        let input = dir.path().join("input.txt");
        std::fs::write(&input, "visible before disable").unwrap();
        let backend = OfficeToolBackend {
            service: Arc::new(service),
            access: OfficeAccess::new(Some(plugins.clone())),
        };
        let mut registry = ToolRegistry::new();
        register_office_tools(
            &mut registry,
            Some(backend.service.clone()),
            Some(plugins.clone()),
        )
        .unwrap();
        let old = registry.get("office_read").unwrap().tool.clone();
        assert!(backend.read_text(input.to_str().unwrap()).await.is_ok());
        plugins.set_enabled("office-agent@builtin", false).unwrap();
        let docx = dir.path().join("denied.docx");
        let xlsx = dir.path().join("denied.xlsx");
        for result in [
            backend.read_text(input.to_str().unwrap()).await,
            backend
                .create_docx_from_markdown("denied", None, docx.to_str().unwrap(), false)
                .await,
            backend
                .create_xlsx(
                    serde_json::json!([{"name":"Data","rows":[["denied"]]}]),
                    xlsx.to_str().unwrap(),
                    false,
                )
                .await,
        ] {
            assert!(result.unwrap_err().to_string().contains("disabled"));
        }
        assert!(old
            .invoke(serde_json::json!({"path":input}))
            .await
            .unwrap_err()
            .to_string()
            .contains("disabled"));
        assert!(!docx.exists());
        assert!(!xlsx.exists());
        plugins.set_enabled("office-agent@builtin", true).unwrap();
        assert!(
            old.invoke(serde_json::json!({"path":input}))
                .await
                .unwrap()
                .ok
        );
    }

    /// The docx export now crosses into the blocking pool because both of its
    /// tiers wait on a child process. This is the round trip that must still
    /// hold after that hop: the tool call returns ok and the file is on disk.
    #[tokio::test]
    async fn docx_export_completes_through_the_blocking_pool() {
        let (service, dir) = crate::office_service::tests::office();
        let backend = OfficeToolBackend {
            service: Arc::new(service),
            access: OfficeAccess::new(None),
        };
        let out = dir.path().join("report.docx");
        let out_path = out.to_str().unwrap().to_string();

        let value = backend
            .create_docx_from_markdown("# Heading\n\nBody text", None, &out_path, false)
            .await
            .unwrap();

        assert_eq!(value["path"].as_str(), Some(out_path.as_str()));
        assert_eq!(value["ok"].as_bool(), Some(true));
        assert!(out.exists(), "the document was not written");
    }
}
