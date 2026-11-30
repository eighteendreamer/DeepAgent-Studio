//! Run-bound adapter over the existing MCP owner/slot and image projection seams.
use super::*;
use async_trait::async_trait;
use deepagent_mcp::{McpRegistry, McpServerConfig, McpToolAdapter};
use deepagent_tools::{
    Permission, PermissionSet, RiskLevel, ToolDescriptor, ToolExecutionContext, ToolOutput,
};
use tokio::sync::{watch, Mutex as AsyncMutex};

mod arguments;
#[cfg(test)]
mod tests;
use arguments::ComputerCall;
const OBSERVE: &[&str] = &["list_windows", "get_window_state"];
const INPUT: &[&str] = &["click", "type_text", "press_key", "scroll"];

struct Instance {
    registry: Option<Arc<McpRegistry>>,
    files: tempfile::TempDir,
}

pub(super) struct RunLease {
    host: Weak<ComputerControlService>,
    mcp: Arc<McpService>,
    pub(super) run: String,
    server_name: String,
    session: String,
    grant: ComputerGrant,
    binary: PathBuf,
    images: bool,
    started: std::sync::atomic::AtomicBool,
    observed_window: Mutex<Option<(u32, u64)>>,
    pub(super) cancel: deepagent_runtime::CancellationTree,
    settings: watch::Receiver<u64>,
    plugins: watch::Receiver<u64>,
    instance: AsyncMutex<Option<Instance>>,
    closing: AsyncMutex<()>,
    runtime: tokio::runtime::Handle,
}

impl RunLease {
    pub(super) fn new(
        host: &Arc<ComputerControlService>,
        session: &str,
        run: &str,
        grant: ComputerGrant,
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
        let ttl = Duration::from_millis((lease.grant.expires_at - now_ms()).max(0) as u64);
        let cancel = lease.cancel.clone();
        tokio::spawn(async move {
            tokio::select! { _ = cancel.cancelled() => return, _ = settings.changed() => {}, _ = plugins.changed() => {}, _ = tokio::time::sleep(ttl) => {} }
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
        if self.cancel.is_cancelled()
            || self.settings.has_changed().unwrap_or(true)
            || self.plugins.has_changed().unwrap_or(true)
            || now_ms() >= self.grant.expires_at
        {
            return Err(CoreError::invalid(
                "computer authorization expired, stopped or changed; authorize again",
            ));
        }
        let host = self
            .host
            .upgrade()
            .ok_or_else(|| CoreError::invalid("computer host closed"))?;
        {
            let state = host.state.lock().unwrap_or_else(|p| p.into_inner());
            if state.stopped || !state.plugin_enabled || state.grant.as_ref() != Some(&self.grant) {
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
                || host.settings.computer_grant()?.as_ref() != Some(&grant)
            {
                return Err(CoreError::invalid("computer permission changed"));
            }
            resource::verify(&binary)?;
            let path = PathBuf::from(&grant.executable);
            if file_hash(&path)? != grant.sha256 {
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
                None => native::matching_processes(&path),
            }
        })
        .await
        .map_err(|e| CoreError::other(format!("computer identity task: {e}")))?
    }

    async fn registry(&self) -> Result<Arc<McpRegistry>> {
        let mut instance = self.instance.lock().await;
        if let Some(registry) = instance
            .as_ref()
            .and_then(|instance| instance.registry.as_ref())
        {
            return Ok(registry.clone());
        }
        let host = self.current()?;
        let state_root = host.state_root.clone();
        let grant = self.grant.clone();
        let binary = self.binary.clone();
        let session = self.session.clone();
        let run = self.run.clone();
        let (files, config) = tokio::task::spawn_blocking(move || {
            std::fs::create_dir_all(&state_root).map_err(|e| CoreError::other(format!("computer state directory: {e}")))?;
            let files = tempfile::Builder::new().prefix("control-").tempdir_in(&state_root)
                .map_err(|e| CoreError::other(format!("computer instance directory: {e}")))?;
            let ttl = ((grant.expires_at - now_ms()) / 1000).clamp(1, 8*60*60);
            let mut tools = OBSERVE.to_vec(); if grant.control { tools.extend_from_slice(INPUT); }
            let manifest = json!({"version":3,"expires_after":format!("{ttl}s"),"idle_timeout":"5m",
                "allow":{"tools":tools},"resources":{"apps":[{"executable":grant.executable,"windows":"all","launch":false}],"desktop":{"display":false}}});
            let mut rules = Vec::new();
            if grant.control { for tool in INPUT { rules.push(json!({"tool":tool,"constraints":{"delivery_mode":{"optional":true,"allowed":["background"]}}})); } }
            let policy = json!({"allow":{"tools":OBSERVE,"rules":rules}});
            let manifest_path = files.path().join("manifest.json"); let policy_path = files.path().join("policy.yaml");
            std::fs::write(&manifest_path, serde_json::to_vec(&manifest)?).map_err(|e| CoreError::other(format!("computer manifest: {e}")))?;
            // JSON is a YAML subset; upstream's YAML parser is the single policy implementation.
            std::fs::write(&policy_path, serde_json::to_vec(&policy)?).map_err(|e| CoreError::other(format!("computer policy: {e}")))?;
            let cfg: McpServerConfig = serde_json::from_value(json!({"command":binary,"args":["mcp"],"cwd":files.path(),"response_limit_bytes":16*1024*1024,
                "env":{"CUA_DRIVER_RS_HOME":files.path().join("state"),"CUA_DRIVER_PERMISSION_MODE":"bounded",
                    "CUA_DRIVER_CAPABILITY_MANIFEST_FILE":manifest_path,"CUA_DRIVER_CAPABILITY_MANIFEST_APPROVED":"1",
                    "CUA_DRIVER_POLICY_FILE":policy_path,"CUA_DRIVER_RS_UPDATE_CHECK":"0","CUA_DRIVER_RS_TELEMETRY_ENABLED":"0","DO_NOT_TRACK":"1",
                    "DEEPAGENT_CHAT_SESSION":session,"DEEPAGENT_RUN_ID":run}}))?;
            Ok::<_, CoreError>((files,cfg))
        }).await.map_err(|e| CoreError::other(format!("computer instance preparation: {e}")))??;
        self.current()?;
        let name = self.name();
        self.mcp
            .reconcile_owner(&name, [name.clone()].into_iter().collect())
            .await?;
        *instance = Some(Instance {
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
        if let Some(instance) = self.instance.lock().await.take() {
            if let Some(registry) = instance.registry {
                registry.close_all().await?;
            }
            instance
                .files
                .close()
                .map_err(|e| CoreError::other(format!("computer state cleanup: {e}")))?;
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
        if !self.grant.control && call.mutates() {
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
        let registry = self.registry().await?;
        self.current()?;
        let name = call.remote_name()?;
        let remote = registry
            .all_tools()
            .into_iter()
            .find(|tool| tool.local_name == name)
            .ok_or_else(|| {
                CoreError::invalid("required computer tool unavailable in the bounded runtime")
            })?;
        if call.action == "windows" {
            let mut windows = Vec::new();
            for pid in pids {
                let result = registry
                    .invoke_with_context(
                        &remote.namespaced_name,
                        json!({"pid":pid}),
                        context.clone(),
                    )
                    .await?;
                if result.is_error {
                    return Err(CoreError::other("authorized window discovery failed"));
                }
                let rows = result
                    .extra
                    .get("structuredContent")
                    .and_then(|v| v.get("windows"))
                    .and_then(|v| v.as_array())
                    .ok_or_else(|| CoreError::invalid("unexpected Cua window result contract"))?;
                windows.extend(rows.iter().filter(|row| row["pid"] == pid).cloned());
            }
            // Return only authorized structured records, never a frontmost-app warning.
            return Ok(ToolOutput::success(json!({"windows":windows})));
        }
        let args = call.arguments(&remote.input_schema, &self.session, self.images)?;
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
                    if let Some(registry) = instance.registry {
                        registry.close_all().await?;
                    }
                    instance
                        .files
                        .close()
                        .map_err(|e| CoreError::other(format!("computer cleanup: {e}")))?;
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
    // Own the deadline so hardware ownership is retained through process exit.
    fn bounded_by_run_timeout(&self) -> bool {
        false
    }
    fn descriptor(&self) -> ToolDescriptor {
        let mut permissions = PermissionSet::from_iter_perms([Permission::ComputerObserve]);
        if self.0.grant.control {
            permissions = permissions.with(Permission::ComputerControl);
        }
        ToolDescriptor { name: "computer".into(), description: format!("Control only the authorized application {}. First list windows, then observe the exact window; use fresh element/capture references and verify after every action. Visual screenshot and coordinate actions require a per-monitor DPI-aware window with this Driver; on computer_visual_target_unsupported use text observation and element_token actions. Background input only; background_unavailable requires stopping, never a foreground retry. The user must open the application. Use end when finished. Browser, shell and whole-desktop actions are unavailable.", self.0.grant.executable),
            parameters: ComputerCall::schema(self.0.grant.control), risk: RiskLevel::Medium, required_permissions: permissions }
    }
    fn validate_input(&self, arguments: serde_json::Value) -> Result<serde_json::Value> {
        self.0.current()?;
        let call: ComputerCall = serde_json::from_value(arguments.clone())?;
        call.validate()?;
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
        let call: ComputerCall = serde_json::from_value(arguments)?;
        call.validate()?;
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
        if call.action == "end" {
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
            result = self.0.execute(call, context.clone()) => Some(result),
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
