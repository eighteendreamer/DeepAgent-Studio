#![allow(dead_code)]
//! Run-bound adapter over the existing MCP owner/slot and image projection seams.
use super::*;
use async_trait::async_trait;
use deepagent_mcp::{McpRegistry, McpServerConfig, McpToolAdapter};
use deepagent_tools::{
    Permission, PermissionSet, PluginToolOwner, RiskLevel, ToolDescriptor, ToolExecutionContext,
    ToolOutput, ToolProvenance,
};
use tokio::sync::{watch, Mutex as AsyncMutex};

mod arguments;
mod browser;
mod configuration;
#[cfg(test)]
mod tests;
use arguments::ComputerCall;
use browser::{BrowserCall, OwnedBrowser};
const OBSERVE: &[&str] = &["list_windows", "get_window_state"];
const INPUT: &[&str] = &["click", "type_text", "press_key", "scroll"];

struct Instance {
    application: Option<(PathBuf, String)>,
    registry: Option<Arc<McpRegistry>>,
    files: tempfile::TempDir,
}

impl Instance {
    async fn close(self) -> Result<()> {
        if let Some(registry) = self.registry {
            registry.close_all().await?;
        }
        // Disposable browser profiles can contain many files. Keep recursive
        // cleanup off the async worker, just like resource preparation.
        tokio::task::spawn_blocking(move || self.files.close())
            .await
            .map_err(|e| CoreError::other(format!("computer cleanup task: {e}")))?
            .map_err(|e| CoreError::other(format!("computer state cleanup: {e}")))
    }
}

enum ControlCall {
    Desktop(ComputerCall),
    Browser(BrowserCall),
}

impl ControlCall {
    fn ends(&self) -> bool {
        match self {
            Self::Desktop(call) => call.action == "end",
            Self::Browser(call) => call.ends(),
        }
    }
}

pub(super) struct RunLease {
    host: Weak<ComputerControlService>,
    mcp: Arc<McpService>,
    pub(super) run: String,
    server_name: String,
    session: String,
    grant: ResourceGrant,
    binary: PathBuf,
    images: bool,
    started: std::sync::atomic::AtomicBool,
    observed_window: Mutex<Option<(u32, u64)>>,
    browser: AsyncMutex<Option<OwnedBrowser>>,
    pub(super) cancel: deepagent_runtime::CancellationTree,
    settings: watch::Receiver<u64>,
    plugins: watch::Receiver<u64>,
    instance: AsyncMutex<Option<Instance>>,
    closing: AsyncMutex<()>,
    runtime: tokio::runtime::Handle,
}

impl RunLease {
    fn parse(&self, arguments: serde_json::Value) -> Result<ControlCall> {
        if let Some(grant) = self.grant.browser() {
            let call: BrowserCall = serde_json::from_value(arguments)?;
            call.validate(grant)?;
            Ok(ControlCall::Browser(call))
        } else {
            let call: ComputerCall = serde_json::from_value(arguments)?;
            call.validate(self.images)?;
            Ok(ControlCall::Desktop(call))
        }
    }

    pub(super) fn new(
        host: &Arc<ComputerControlService>,
        session: &str,
        run: &str,
        grant: ComputerGrant,
        binary: PathBuf,
        images: bool,
    ) -> Arc<Self> {
        Self::new_scoped(
            host,
            session,
            run,
            ResourceGrant::Desktop(grant),
            binary,
            images,
        )
    }

    pub(super) fn new_browser(
        host: &Arc<ComputerControlService>,
        session: &str,
        run: &str,
        grant: BrowserGrant,
        binary: PathBuf,
    ) -> Arc<Self> {
        Self::new_scoped(
            host,
            session,
            run,
            ResourceGrant::Browser(grant),
            binary,
            false,
        )
    }

    fn new_scoped(
        host: &Arc<ComputerControlService>,
        session: &str,
        run: &str,
        grant: ResourceGrant,
        binary: PathBuf,
        images: bool,
    ) -> Arc<Self> {
        let lease = Arc::new(Self {
            host: Arc::downgrade(host),
            mcp: host.mcp.clone(),
            run: run.into(),
            session: session.into(),
            grant,
            binary,
            images,
            started: std::sync::atomic::AtomicBool::new(false),
            observed_window: Mutex::new(None),
            browser: AsyncMutex::new(None),
            server_name: format!("managed_computer__{}", deepagent_core::id::EventId::new()),
            cancel: Default::default(),
            settings: host.settings.subscribe_access_changes(),
            plugins: host.plugins.subscribe_access_changes(),
            instance: AsyncMutex::new(None),
            closing: AsyncMutex::new(()),
            runtime: tokio::runtime::Handle::current(),
        });
        let weak = Arc::downgrade(&lease);
        let mut settings = lease.settings.clone();
        let mut plugins = lease.plugins.clone();
        let ttl = lease.grant.identity().expires_at.map(|expires_at| {
            Duration::from_millis(expires_at.saturating_sub(now_ms()).max(0) as u64)
        });
        let cancel = lease.cancel.clone();
        tokio::spawn(async move {
            let expiration = async {
                match ttl {
                    Some(ttl) => tokio::time::sleep(ttl).await,
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                _ = cancel.cancelled() => return,
                _ = settings.changed() => {},
                _ = plugins.changed() => {},
                _ = expiration => {},
            }
            if let Some(lease) = weak.upgrade() {
                lease.cancel.cancel();
                if let Err(error) = lease.close().await {
                    tracing::error!(%error,"computer provider revocation cleanup failed");
                }
            }
        });
        lease
    }

    fn name(&self) -> String {
        self.server_name.clone()
    }
    pub(super) fn started(&self) -> bool {
        self.started.load(std::sync::atomic::Ordering::Acquire)
    }

    fn current(&self) -> Result<Arc<ComputerControlService>> {
        if self.settings.has_changed().unwrap_or(true) || self.plugins.has_changed().unwrap_or(true)
        {
            return Err(CoreError::invalid(
                "computer access settings changed during this run",
            ));
        }
        if self
            .grant
            .identity()
            .expires_at
            .is_some_and(|expires_at| now_ms() >= expires_at)
        {
            return Err(CoreError::invalid(
                "computer authorization expired; authorize again",
            ));
        }
        if self.cancel.is_cancelled() {
            return Err(CoreError::invalid("computer control stopped for this run"));
        }
        let host = self
            .host
            .upgrade()
            .ok_or_else(|| CoreError::invalid("computer host closed"))?;
        {
            let state = host.state.lock().unwrap_or_else(|p| p.into_inner());
            if state.stopped || !state.plugin_enabled || !self.grant.current(&state) {
                return Err(CoreError::invalid("computer authorization revoked"));
            }
        }
        Ok(host)
    }

    async fn check_identity(
        &self,
        pid: Option<u32>,
        visual_window: Option<u64>,
    ) -> Result<Vec<u32>> {
        let host = self.current()?;
        let grant = self.grant.clone();
        let binary = self.binary.clone();
        tokio::task::spawn_blocking(move || {
            if !host.plugins.computer_provider_enabled()?
                || !host
                    .settings
                    .effective_permission_profile()?
                    .approval_policy
                    .is_automatic()
                || !grant.persisted(&host.settings)?
            {
                return Err(CoreError::invalid("computer permission changed"));
            }
            resource::verify(&binary)?;
            if grant.identity().all_applications {
                return match pid {
                    Some(pid) => {
                        native::process_image_path(pid)?;
                        if let Some(window) = visual_window {
                            native::validate_visual_window(pid, window)?;
                        }
                        Ok(vec![pid])
                    }
                    None => Ok(Vec::new()),
                };
            }
            let path = PathBuf::from(&grant.identity().executable);
            if file_hash(&path)? != grant.identity().sha256 {
                return Err(CoreError::invalid(
                    "application executable changed; authorize again",
                ));
            }
            match pid {
                Some(pid) if native::process_path(pid)? == path => {
                    if let Some(window) = visual_window {
                        native::validate_visual_window(pid, window)?;
                    }
                    Ok(vec![pid])
                }
                Some(_) => Err(CoreError::invalid(
                    "target process is outside the authorized application",
                )),
                None if grant.browser().is_some() => Ok(Vec::new()),
                None => native::matching_processes(&path),
            }
        })
        .await
        .map_err(|e| CoreError::other(format!("computer identity task: {e}")))?
    }

    async fn registry(&self) -> Result<Arc<McpRegistry>> {
        self.registry_for_application(None).await
    }

    async fn registry_for_application(&self, pid: Option<u32>) -> Result<Arc<McpRegistry>> {
        let application = if self.grant.identity().all_applications {
            let pid =
                pid.ok_or_else(|| CoreError::invalid("select an exact application window first"))?;
            Some(
                tokio::task::spawn_blocking(move || {
                    let path = native::process_image_path(pid)?;
                    let hash = file_hash(&path)?;
                    Ok::<_, CoreError>((path, hash))
                })
                .await
                .map_err(|e| CoreError::other(format!("application identity task: {e}")))??,
            )
        } else {
            None
        };
        let mut instance = self.instance.lock().await;
        if instance
            .as_ref()
            .is_some_and(|current| current.application != application)
        {
            self.mcp.close_managed_server(&self.name()).await?;
            if let Some(old) = instance.take() {
                old.close().await?;
            }
        }
        if let Some(registry) = instance
            .as_ref()
            .and_then(|instance| instance.registry.as_ref())
        {
            return Ok(registry.clone());
        }
        let host = self.current()?;
        let state_root = host.state_root.clone();
        let mut grant = self.grant.clone();
        if let (Some((path, hash)), ResourceGrant::Desktop(target)) = (&application, &mut grant) {
            target.all_applications = false;
            target.executable = path.display().to_string();
            target.sha256 = hash.clone();
        }
        let binary = self.binary.clone();
        let session = self.session.clone();
        let run = self.run.clone();
        let (files, config) = tokio::task::spawn_blocking(move || {
            configuration::prepare(&state_root, &grant, &binary, &session, &run)
        })
        .await
        .map_err(|e| CoreError::other(format!("computer instance preparation: {e}")))??;
        self.current()?;
        let name = self.name();
        self.mcp
            .reconcile_owner(&name, [name.clone()].into_iter().collect())
            .await?;
        *instance = Some(Instance {
            application,
            registry: None,
            files,
        });
        let registry = self
            .mcp
            .prepare_managed_server(&name, config, self.cancel.clone())
            .await?;
        instance
            .as_mut()
            .expect("instance files published before startup")
            .registry = Some(registry.clone());
        self.started
            .store(true, std::sync::atomic::Ordering::Release);
        host.changed();
        Ok(registry)
    }

    pub(super) async fn close(&self) -> Result<()> {
        self.cancel.cancel();
        let _closing = self.closing.lock().await;
        self.mcp.close_managed_server(&self.name()).await?;
        self.browser.lock().await.take();
        if let Some(instance) = self.instance.lock().await.take() {
            instance.close().await?;
        }
        self.mcp
            .reconcile_owner(&self.name(), Default::default())
            .await?;
        if let Some(host) = self.host.upgrade() {
            host.changed();
        }
        Ok(())
    }

    async fn execute(
        &self,
        call: ComputerCall,
        context: ToolExecutionContext,
    ) -> Result<ToolOutput> {
        let host = self.current()?;
        if !self.grant.identity().control && call.mutates() {
            return Err(CoreError::invalid(
                "application is authorized for observation only",
            ));
        }
        if call.mutates() {
            let observed = self
                .observed_window
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .take();
            if observed != call.pid.zip(call.window_id) {
                return Err(CoreError::invalid(
                    "observe this exact window before every input action",
                ));
            }
        }
        let visual_window = ((call.action == "observe" && call.screenshot == Some(true))
            || (call.action == "click" && call.element_token.is_none()))
        .then_some(call.window_id)
        .flatten();
        let pids = self.check_identity(call.pid, visual_window).await?;
        self.current()?;
        if call.action == "windows" && self.grant.identity().all_applications {
            let windows =
                tokio::task::spawn_blocking(move || native::authorized_windows(&[], None))
                    .await
                    .map_err(|e| CoreError::other(format!("computer window discovery: {e}")))??;
            self.current()?;
            return Ok(ToolOutput::success(json!({"windows":windows})));
        }
        let registry = self.registry_for_application(call.pid).await?;
        let name = call.remote_name()?;
        let remote = registry
            .all_tools()
            .into_iter()
            .find(|tool| tool.local_name == name)
            .ok_or_else(|| {
                CoreError::invalid("required computer tool unavailable in the bounded runtime")
            })?;
        if call.action == "windows" {
            // Discover handles through the host's qualified application identity
            // boundary. Driver's PID-only discovery loses UWP frames, while its
            // unscoped list requires a broader desktop observation capability.
            let executable = PathBuf::from(&self.grant.identity().executable);
            let windows = tokio::task::spawn_blocking(move || {
                native::authorized_windows(&pids, Some(&executable))
            })
            .await
            .map_err(|e| CoreError::other(format!("computer window identity task: {e}")))??;
            self.current()?;
            // Return only authorized structured records, never a frontmost-app warning.
            return Ok(ToolOutput::success(json!({"windows":windows})));
        }
        let args = call.arguments(&remote.input_schema, &self.session)?;
        let store = Arc::new(crate::mcp_image_store::McpAttachmentStore(
            crate::AttachmentService::new(
                crate::data_root::UserPaths::under(host.settings.computer_data_root()).attachments,
            ),
        ));
        let tool = McpToolAdapter::new(remote, registry).with_image_store(store);
        let output = tool.invoke_with_context(args, context).await?;
        if call.action == "observe" {
            *self
                .observed_window
                .lock()
                .unwrap_or_else(|p| p.into_inner()) =
                output.ok.then_some(call.pid.zip(call.window_id)).flatten();
        }
        Ok(output)
    }

    async fn execute_call(
        &self,
        call: ControlCall,
        context: ToolExecutionContext,
    ) -> Result<ToolOutput> {
        match call {
            ControlCall::Desktop(call) => self.execute(call, context).await,
            ControlCall::Browser(call) => self.execute_browser(call, context).await,
        }
    }
}

impl Drop for RunLease {
    fn drop(&mut self) {
        self.cancel.cancel();
        let instance = self.instance.get_mut().take();
        let mcp = self.mcp.clone();
        let name = self.name();
        self.runtime.spawn(async move {
            let result = async {
                mcp.close_managed_server(&name).await?;
                if let Some(instance) = instance {
                    instance.close().await?;
                }
                mcp.reconcile_owner(&name, Default::default()).await
            }
            .await;
            if let Err(error) = result {
                tracing::error!(%error,"computer run cleanup failed");
            }
        });
    }
}

pub(super) struct ComputerTool(pub(super) Arc<RunLease>);
#[async_trait]
impl Tool for ComputerTool {
    fn provenance(&self) -> ToolProvenance {
        ToolProvenance::PluginTool {
            plugin: PluginToolOwner {
                plugin_id: PLUGIN_ID.into(),
                origin: crate::plugin_loader::PluginOrigin::BuiltIn.as_str().into(),
            },
        }
    }

    // Own the deadline so hardware ownership is retained through process exit.
    fn bounded_by_run_timeout(&self) -> bool {
        false
    }
    fn descriptor(&self) -> ToolDescriptor {
        let mut permissions = PermissionSet::from_iter_perms([Permission::ComputerObserve]);
        if self.0.grant.identity().control {
            permissions = permissions.with(Permission::ComputerControl);
        }
        if let Some(grant) = self.0.grant.browser() {
            return ToolDescriptor {
                name: "computer_browser".into(),
                description: "Navigate and observe authorized main pages in this run's new isolated browser. Use tabs then select_tab with a fresh host tab_ref to change the tool's target without activating a native window. The host owns all process/profile/window/tab identities; existing profiles cannot be selected. Observe before each input, use only fresh refs, then observe to verify the effect. Click defaults to synthetic dom_event; explicitly request input_route=trusted for background trust-gated controls or links. Never replay an unknown click or fall back to foreground, shell, scripts or generic desktop tools. Text tree only; embedded frames and screenshots are unavailable. Use end to release the browser and profile.".into(),
                parameters: BrowserCall::schema(grant.application.control),
                risk: RiskLevel::Medium,
                required_permissions: permissions.with(Permission::Network),
            };
        }
        let target = if self.0.grant.identity().all_applications {
            "all local applications"
        } else {
            &self.0.grant.identity().executable
        };
        let observation = if self.0.images {
            "Screenshot coordinate actions require a fresh capture_id from that window; minimized or unavailable captures cannot authorize coordinates."
        } else {
            "Use text observation and accessibility element references. The selected protocol cannot return tool screenshots."
        };
        ToolDescriptor { name: "computer".into(), description: format!("Control {target} under the active permission policy. First list windows, then observe the exact window; use fresh references and verify after every action. {observation} Background input only; software/OS restrictions or background_unavailable require stopping, never a foreground retry. The user must open the application. Use end when finished."),
            parameters: ComputerCall::schema(self.0.grant.identity().control, self.0.images), risk: RiskLevel::Medium, required_permissions: permissions }
    }
    fn validate_input(&self, arguments: serde_json::Value) -> Result<serde_json::Value> {
        self.0.current()?;
        self.0.parse(arguments.clone())?;
        Ok(arguments)
    }
    async fn invoke(&self, arguments: serde_json::Value) -> Result<ToolOutput> {
        self.invoke_with_context(arguments, Default::default())
            .await
    }
    async fn invoke_with_context(
        &self,
        arguments: serde_json::Value,
        context: ToolExecutionContext,
    ) -> Result<ToolOutput> {
        if context.is_cancelled() {
            self.0.close().await?;
            return Err(CoreError::other(
                "computer action cancelled before dispatch",
            ));
        }
        let call = self.0.parse(arguments)?;
        let host = self.0.current()?;
        let deadline = tokio::time::sleep(context.timeout());
        tokio::pin!(deadline);
        // Keep the hardware lease through interrupted-process cleanup. Dropping
        // only the RPC future cannot prove native input has stopped.
        let serial = tokio::select! { biased;
            _ = context.cancelled() => Err(CoreError::other("computer action cancelled before dispatch")),
            _ = self.0.cancel.cancelled() => Err(CoreError::other("computer authorization revoked")),
            _ = &mut deadline => Err(CoreError::other("computer deadline exceeded before dispatch")),
            guard = host.serial.lock() => Ok(guard),
        };
        let _serial = match serial {
            Ok(guard) => guard,
            Err(error) => {
                self.0.close().await?;
                return Err(error);
            }
        };
        // Ending deliberately cancels this lease. Complete cleanup outside the
        // interruption race so our own stop signal cannot replace its result.
        if call.ends() {
            self.0.close().await?;
            return Ok(ToolOutput::success(json!({"stopped":true})));
        }
        let mut settings = self.0.settings.clone();
        let mut plugins = self.0.plugins.clone();
        let result = tokio::select! { biased;
            _ = context.cancelled() => None,
            _ = self.0.cancel.cancelled() => None,
            _ = settings.changed() => None,
            _ = plugins.changed() => None,
            _ = &mut deadline => Some(Err(CoreError::other("computer deadline exceeded; dispatched input outcome may be unknown; do not replay"))),
            result = self.0.execute_call(call, context.clone()) => Some(result),
        };
        match result {
            Some(Ok(output)) => Ok(output),
            other => {
                self.0.close().await?;
                match other { Some(Err(error)) => Err(error), _ => Ok(ToolOutput::failure("computer control interrupted; outcome unknown if input was dispatched. Re-observe after explicit authorization; never replay the action.")) }
            }
        }
    }
}
