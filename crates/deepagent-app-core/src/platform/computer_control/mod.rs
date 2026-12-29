//! Host-owned Cua provider. No agent loop, tool registry, or approval store lives here.
use crate::settings::ApprovalPolicy;
use crate::{McpService, PluginService, RuntimeService, SettingsService};
use deepagent_core::{
    clock::{Clock, SystemClock},
    CoreError, Result,
};
use deepagent_runtime::{ApprovalGate, ApprovalRequest};
use deepagent_tools::Tool;
use serde::{Deserialize, Serialize};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, Weak},
    time::Duration,
};

mod capabilities;
mod execution;
mod grants;
mod native;
pub mod resource;
pub use capabilities::ComputerCapabilities;
use capabilities::Platform;
use execution::{ComputerTool, RunLease};
use grants::ResourceGrant;
pub use grants::{BrowserGrant, BrowserProfile};

pub const PLUGIN_ID: &str = "computer-control@builtin";
pub const AUTHORIZE_TOOL: &str = "computer_control_authorize";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComputerGrant {
    pub provider: String,
    pub provider_version: String,
    pub host: String,
    pub executable: String,
    #[serde(default)]
    pub all_applications: bool,
    pub sha256: String,
    pub control: bool,
    /// Allows an explicitly requested foreground action. Background delivery
    /// remains the default for every authorization.
    #[serde(default)]
    pub foreground: bool,
    // Require an explicit null for a permanent grant. A missing field in an
    // older or incomplete record does not grant additional authority.
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub expires_at: Option<i64>,
    pub revision: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComputerStatus {
    pub supported: bool,
    pub capabilities: ComputerCapabilities,
    pub plugin_enabled: bool,
    pub policy_allowed: bool,
    pub driver_verified: bool,
    pub driver_version: String,
    pub grant: Option<ComputerGrant>,
    pub browser_grant: Option<BrowserGrant>,
    pub stopped: bool,
    pub active_runs: Vec<String>,
    pub error: Option<String>,
}

#[derive(Default)]
struct State {
    plugin_enabled: bool,
    policy_allowed: bool,
    driver: Option<PathBuf>,
    // Some means the system accessibility provider is ready. The bit enables foreground input.
    system: Option<bool>,
    grant: Option<ComputerGrant>,
    browser_grant: Option<BrowserGrant>,
    stopped: bool,
    error: Option<String>,
    runs: Vec<Weak<RunLease>>,
    generation: u64,
}

pub struct ComputerControlService {
    settings: Arc<SettingsService>,
    plugins: Arc<PluginService>,
    runtime: Arc<RuntimeService>,
    mcp: Arc<McpService>,
    state_root: PathBuf,
    state: Mutex<State>,
    // One host hardware scheduler. Run/input ownership stays in the Kernel.
    serial: tokio::sync::Mutex<()>,
    #[cfg(windows)]
    foreground: Arc<tokio::sync::Mutex<()>>,
    #[cfg(windows)]
    emergency: Mutex<Weak<native::EmergencyStop>>,
    authorization: tokio::sync::Mutex<()>,
    changes: tokio::sync::watch::Sender<u64>,
}

pub(crate) fn now_ms() -> i64 {
    SystemClock.now().as_millis()
}

pub(crate) fn file_hash(path: &Path) -> Result<String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path)
        .map_err(|e| CoreError::other(format!("computer file identity: {e}")))?;
    let mut hash = Sha256::new();
    let mut buffer = [0u8; 65536];
    loop {
        let n = file
            .read(&mut buffer)
            .map_err(|e| CoreError::other(format!("computer file identity: {e}")))?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
    }
    Ok(format!("{:x}", hash.finalize()))
}

impl ComputerControlService {
    fn host_identity(&self) -> String {
        format!(
            "{:x}",
            Sha256::digest(
                format!(
                    "{}:{}:{}",
                    std::env::consts::OS,
                    std::env::var("COMPUTERNAME").unwrap_or_default(),
                    self.state_root.display()
                )
                .as_bytes()
            )
        )
    }
    pub fn new(
        settings: Arc<SettingsService>,
        plugins: Arc<PluginService>,
        runtime: Arc<RuntimeService>,
        mcp: Arc<McpService>,
        state_root: PathBuf,
    ) -> Arc<Self> {
        let service = Arc::new(Self {
            settings,
            plugins,
            runtime,
            mcp,
            state_root,
            state: Mutex::new(State::default()),
            serial: tokio::sync::Mutex::new(()),
            #[cfg(windows)]
            foreground: Default::default(),
            #[cfg(windows)]
            emergency: Mutex::new(Weak::new()),
            authorization: tokio::sync::Mutex::new(()),
            changes: tokio::sync::watch::channel(0).0,
        });
        let weak = Arc::downgrade(&service);
        let mut settings = service.settings.subscribe_access_changes();
        let mut plugins = service.plugins.subscribe_access_changes();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    result = settings.changed() => if result.is_err() { break; },
                    result = plugins.changed() => if result.is_err() { break; },
                }
                let Some(service) = weak.upgrade() else {
                    break;
                };
                let worker = service.clone();
                let projection = tokio::task::spawn_blocking(move || {
                    Ok::<_, CoreError>((
                        worker.settings.computer_grant()?,
                        worker.settings.browser_grant()?,
                        worker
                            .settings
                            .effective_permission_profile()?
                            .approval_policy
                            .is_automatic(),
                        worker.plugins.computer_provider_enabled()?,
                    ))
                })
                .await;
                match projection {
                    Ok(Ok((grant, browser, allowed, enabled))) => {
                        let mut state = service.state.lock().unwrap_or_else(|p| p.into_inner());
                        state.grant = grant;
                        state.browser_grant = browser;
                        state.policy_allowed = allowed;
                        state.plugin_enabled = enabled;
                    }
                    error => {
                        tracing::warn!(?error, "computer access projection failed");
                        let mut state = service.state.lock().unwrap_or_else(|p| p.into_inner());
                        state.policy_allowed = false;
                    }
                }
                service.changed();
            }
        });
        service
    }

    pub fn status(&self) -> ComputerStatus {
        let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        let platform = Platform::current();
        let capabilities = platform.capabilities(&state);
        ComputerStatus {
            supported: capabilities.supported,
            capabilities,
            plugin_enabled: state.plugin_enabled,
            policy_allowed: state.policy_allowed,
            driver_verified: state.driver.is_some() || state.system.is_some(),
            driver_version: platform.version().into(),
            grant: state.grant.clone(),
            browser_grant: state.browser_grant.clone(),
            stopped: state.stopped,
            active_runs: state
                .runs
                .iter()
                .filter_map(Weak::upgrade)
                .filter(|run| run.started() && !run.cancel.is_cancelled())
                .map(|run| run.run.clone())
                .collect(),
            error: state.error.clone(),
        }
    }

    pub fn subscribe_changes(&self) -> tokio::sync::watch::Receiver<u64> {
        self.changes.subscribe()
    }
    fn changed(&self) {
        self.changes
            .send_modify(|revision| *revision = revision.wrapping_add(1));
    }

    /// Startup/manual/resource-change verification only, never called by assembly.
    pub async fn refresh(self: &Arc<Self>) -> Result<ComputerStatus> {
        let service = self.clone();
        let result = tokio::task::spawn_blocking(move || {
            let enabled = service.plugins.computer_provider_enabled()?;
            let driver = if Platform::current().system() {
                None
            } else {
                service
                    .runtime
                    .installed_executable(resource::ID)
                    .map(|path| resource::verify(&path).map(|()| path))
                    .transpose()?
            };
            let grant = service.settings.computer_grant()?;
            let browser = service.settings.browser_grant()?;
            let policy = service
                .settings
                .effective_permission_profile()?
                .approval_policy
                .is_automatic();
            Ok::<_, CoreError>((enabled, driver, grant, browser, policy))
        })
        .await
        .map_err(|e| CoreError::other(format!("computer verification task: {e}")))?;
        let (enabled, driver, grant, browser, policy) = match result {
            Ok(result) => result,
            Err(error) => {
                let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
                state.driver = None;
                state.system = None;
                state.error = Some(error.to_string());
                drop(state);
                self.changed();
                return Err(error);
            }
        };
        let platform = Platform::current();
        let probe = if enabled && platform.system() && platform != Platform::Unsupported {
            Some(native::system::probe().await)
        } else {
            None
        };
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        state.system = probe.as_ref().and_then(|v| v.as_ref().ok().copied());
        state.plugin_enabled = enabled;
        state.driver = driver;
        state.grant = grant;
        state.browser_grant = browser;
        state.error = probe.and_then(|v| v.err()).map(|e| e.to_string());
        state.policy_allowed = policy;
        drop(state);
        self.changed();
        Ok(self.status())
    }

    /// Caller uses the existing ChannelApprovalGate and PendingApprovals.
    /// The exact target identity, scope and lifetime are fixed before approval.
    pub async fn authorize(
        self: &Arc<Self>,
        executable: String,
        control: bool,
        gate: &dyn ApprovalGate,
    ) -> Result<ComputerStatus> {
        self.authorize_resource(executable, control, false, None, false, gate)
            .await?;
        self.refresh().await
    }

    /// Authorize a desktop application with an optional foreground
    /// collaboration capability. Existing callers keep the background-only
    /// behavior through [`Self::authorize`].
    pub async fn authorize_with_foreground(
        self: &Arc<Self>,
        executable: String,
        control: bool,
        foreground: bool,
        gate: &dyn ApprovalGate,
    ) -> Result<ComputerStatus> {
        self.authorize_resource(executable, control, foreground, None, false, gate)
            .await?;
        self.refresh().await
    }

    pub async fn authorize_all_applications(
        self: &Arc<Self>,
        control: bool,
        gate: &dyn ApprovalGate,
    ) -> Result<ComputerStatus> {
        self.authorize_resource(String::new(), control, false, None, true, gate)
            .await?;
        self.refresh().await
    }

    pub async fn authorize_foreground_all_applications(
        self: &Arc<Self>,
        gate: &dyn ApprovalGate,
    ) -> Result<ComputerStatus> {
        self.authorize_resource(String::new(), true, true, None, true, gate)
            .await?;
        self.refresh().await
    }

    pub async fn authorize_browser(
        self: &Arc<Self>,
        executable: String,
        origins: Vec<String>,
        control: bool,
        gate: &dyn ApprovalGate,
    ) -> Result<BrowserGrant> {
        let origins = grants::exact_origins(origins)?;
        match self
            .authorize_resource(executable, control, false, Some(origins), false, gate)
            .await?
        {
            ResourceGrant::Browser(grant) => {
                self.refresh().await?;
                Ok(grant)
            }
            ResourceGrant::Desktop(_) => {
                unreachable!("browser authorization selects browser grant")
            }
        }
    }

    async fn authorize_resource(
        self: &Arc<Self>,
        executable: String,
        control: bool,
        foreground: bool,
        origins: Option<Vec<String>>,
        all_applications: bool,
        gate: &dyn ApprovalGate,
    ) -> Result<ResourceGrant> {
        let _authorization = self.authorization.lock().await;
        if foreground && (!control || origins.is_some()) {
            return Err(CoreError::invalid(
                "foreground input requires desktop control",
            ));
        }
        let platform = Platform::current();
        if platform == Platform::Unsupported
            || (platform.system() && (!all_applications || origins.is_some()))
        {
            return Err(CoreError::invalid(
                "this desktop provider does not support the requested scope",
            ));
        }
        if platform.system() {
            let available = native::system::probe().await?;
            if foreground && (!available || platform == Platform::Wayland) {
                return Err(CoreError::invalid(
                    "foreground unavailable for this session",
                ));
            }
        }
        let control = platform != Platform::Wayland && (origins.is_none() || control);
        let generation = self
            .state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .generation;
        let service = self.clone();
        let grant = tokio::task::spawn_blocking(move || {
            if !service.plugins.computer_provider_enabled()? {
                return Err(CoreError::invalid(
                    "enable the built-in Computer Control plugin first",
                ));
            }
            if !service
                .settings
                .effective_permission_profile()?
                .approval_policy
                .is_automatic()
            {
                return Err(CoreError::invalid(
                    "computer control is disabled in request-approval mode",
                ));
            }
            let path = if all_applications {
                None
            } else {
                Some(
                    PathBuf::from(executable)
                        .canonicalize()
                        .map_err(|e| CoreError::invalid(format!("application executable: {e}")))?,
                )
            };
            if let Some(path) = &path {
                if origins.is_some() {
                    native::validate_browser_application(path)?;
                } else {
                    native::validate_application(path)?;
                }
            }
            let identity = ComputerGrant {
                provider: platform.provider().into(),
                provider_version: platform.version().into(),
                host: service.host_identity(),
                sha256: path
                    .as_deref()
                    .map(file_hash)
                    .transpose()?
                    .unwrap_or_default(),
                executable: path
                    .map(|path| path.display().to_string())
                    .unwrap_or_default(),
                all_applications,
                control,
                foreground,
                expires_at: if origins.is_some() {
                    Some(now_ms() + 8 * 60 * 60 * 1000)
                } else {
                    None
                },
                revision: deepagent_core::id::EventId::new().to_string(),
            };
            Ok::<_, CoreError>(match origins {
                Some(origins) => ResourceGrant::Browser(BrowserGrant {
                    application: identity,
                    profile: BrowserProfile::IsolatedNew,
                    origins,
                }),
                None => ResourceGrant::Desktop(identity),
            })
        })
        .await
        .map_err(|e| CoreError::other(format!("computer authorization task: {e}")))??;
        let mut settings_changes = self.settings.subscribe_access_changes();
        let mut plugin_changes = self.plugins.subscribe_access_changes();
        let approved = tokio::select! {
            _ = settings_changes.changed() => false,
            _ = plugin_changes.changed() => false,
            result = tokio::time::timeout(Duration::from_secs(180), gate.request(ApprovalRequest {
                call_id: deepagent_core::id::EventId::new().to_string(), tool: AUTHORIZE_TOOL.into(), risk: "high".into(),
                reason: if platform == Platform::Wayland {
                    "Authorize read-only AT-SPI observation of local application windows until revoked. Their contents may be sent to the configured model."
                } else if platform.system() && foreground {
                    "Authorize background and foreground input for local applications until revoked. Real keyboard and pointer events may be sent. Stop and revoke in Computer Control settings. Window contents may be sent to the configured model."
                } else if grant.browser().is_some() { "Authorize a new disposable isolated browser and these exact origins for 8 hours. Page content may be sent to the configured model. Existing profiles and desktop foreground input are excluded." } else if grant.identity().foreground { "Authorize foreground and background control for the listed scope until revoked. The selected window can take focus and receive real pointer and keyboard input. Press Ctrl+Alt+Shift+F10 to stop all control and revoke access during foreground collaboration. Window contents may be sent to the configured model." } else if grant.identity().all_applications { "Authorize all local application windows until revoked, subject to the active permission policy. Background input only; software/OS restrictions may refuse an action. Window content may be sent to the configured model." } else { "Authorize this application until revoked. Background input only; window contents may be sent to the configured model." }.into(),
                arguments: grant.arguments()?,
            })) => result.is_ok_and(|decision| decision.is_allowed())
        };
        if !approved {
            return Err(CoreError::invalid(
                "computer resource authorization declined, expired or invalidated",
            ));
        }
        if self
            .state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .generation
            != generation
            || settings_changes.has_changed().unwrap_or(true)
            || plugin_changes.has_changed().unwrap_or(true)
        {
            return Err(CoreError::invalid(
                "computer authorization invalidated during approval",
            ));
        }
        self.stop_all().await?;
        let service = self.clone();
        let saved = grant.clone();
        tokio::task::spawn_blocking(move || {
            if !service.plugins.computer_provider_enabled()?
                || !service
                    .settings
                    .effective_permission_profile()?
                    .approval_policy
                    .is_automatic()
            {
                return Err(CoreError::invalid("computer authorization changed"));
            }
            if !saved.identity().all_applications
                && file_hash(Path::new(&saved.identity().executable))? != saved.identity().sha256
            {
                return Err(CoreError::invalid("application changed during approval"));
            }
            saved.save(&service.settings, true)
        })
        .await
        .map_err(|e| CoreError::other(format!("computer grant commit: {e}")))??;
        let unchanged = {
            let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            if state.generation != generation.wrapping_add(1) {
                false
            } else {
                grant.clone().publish(&mut state);
                state.stopped = false;
                true
            }
        };
        if !unchanged {
            let service = self.clone();
            tokio::task::spawn_blocking(move || grant.save(&service.settings, false))
                .await
                .map_err(|e| CoreError::other(format!("computer authorization rollback: {e}")))??;
            return Err(CoreError::invalid(
                "computer control stopped during authorization; authorize again",
            ));
        }
        Ok(grant)
    }

    pub async fn revoke(self: &Arc<Self>) -> Result<ComputerStatus> {
        self.revoke_scope(None).await
    }

    pub async fn revoke_browser(self: &Arc<Self>) -> Result<ComputerStatus> {
        self.revoke_scope(Some(true)).await
    }

    pub async fn revoke_desktop(self: &Arc<Self>) -> Result<ComputerStatus> {
        self.revoke_scope(Some(false)).await
    }

    async fn revoke_scope(self: &Arc<Self>, browser: Option<bool>) -> Result<ComputerStatus> {
        self.stop_all().await?;
        let service = self.clone();
        tokio::task::spawn_blocking(move || {
            if browser != Some(true) {
                service.settings.save_computer_grant(None)?;
            }
            if browser != Some(false) {
                service.settings.save_browser_grant(None)?;
            }
            Ok::<_, CoreError>(())
        })
        .await
        .map_err(|e| CoreError::other(format!("computer revoke: {e}")))??;
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if browser != Some(true) {
            state.grant = None;
        }
        if browser != Some(false) {
            state.browser_grant = None;
        }
        // Existing leases were cancelled. A remaining separately authorized
        // scope can be used on a fresh run without silently reauthorizing it.
        state.stopped = browser.is_none();
        drop(state);
        self.changed();
        Ok(self.status())
    }

    pub async fn stop_all(&self) -> Result<ComputerStatus> {
        let runs = {
            let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            state.stopped = true;
            state.generation = state.generation.wrapping_add(1);
            let runs: Vec<_> = state.runs.iter().filter_map(Weak::upgrade).collect();
            for run in &runs {
                run.cancel.cancel();
            }
            state.runs.clear();
            runs
        };
        let mut failed = None;
        for run in runs {
            if let Err(error) = run.close().await {
                tracing::error!(%error,"computer stop cleanup failed");
                let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
                state.runs.push(Arc::downgrade(&run));
                state.error = Some(error.to_string());
                failed = Some(error);
            }
        }
        self.changed();
        if let Some(error) = failed {
            return Err(error);
        }
        Ok(self.status())
    }

    /// Reads only this service's published state. No disk, probes or handshake.
    pub fn tools_for_run(
        self: &Arc<Self>,
        session: &str,
        run: &str,
        policy: ApprovalPolicy,
        local: bool,
        accepts_images: bool,
    ) -> Vec<Arc<dyn Tool>> {
        [
            self.tool_for_run(session, run, policy, local, accepts_images),
            self.browser_tool_for_run(session, run, policy, local),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    /// Single native-application tool; retained for existing host integrations.
    pub fn tool_for_run(
        self: &Arc<Self>,
        session: &str,
        run: &str,
        policy: ApprovalPolicy,
        local: bool,
        accepts_images: bool,
    ) -> Option<Arc<dyn Tool>> {
        self.scoped_tool_for_run(session, run, policy, local, accepts_images, false)
    }

    /// Cached-only assembly, with a separate immutable browser grant and runtime.
    pub fn browser_tool_for_run(
        self: &Arc<Self>,
        session: &str,
        run: &str,
        policy: ApprovalPolicy,
        local: bool,
    ) -> Option<Arc<dyn Tool>> {
        self.scoped_tool_for_run(session, run, policy, local, false, true)
    }

    fn scoped_tool_for_run(
        self: &Arc<Self>,
        session: &str,
        run: &str,
        policy: ApprovalPolicy,
        local: bool,
        images: bool,
        browser: bool,
    ) -> Option<Arc<dyn Tool>> {
        let platform = Platform::current();
        if !local
            || !policy.is_automatic()
            || platform == Platform::Unsupported
            || (browser && platform.system())
        {
            return None;
        }
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        let scope = if browser {
            ResourceGrant::Browser(state.browser_grant.as_ref()?.clone())
        } else {
            ResourceGrant::Desktop(state.grant.as_ref()?.clone())
        };
        let identity = scope.identity();
        if !state.plugin_enabled
            || !state.policy_allowed
            || state.stopped
            || identity.provider != platform.provider()
            || identity.provider_version != platform.version()
            || identity.host != self.host_identity()
            || identity
                .expires_at
                .is_some_and(|expires_at| expires_at <= now_ms())
        {
            return None;
        }
        if let Some(grant) = scope.browser() {
            if grant.application.all_applications || grant.application.foreground {
                return None;
            }
            if grants::exact_origins(grant.origins.clone()).ok().as_ref() != Some(&grant.origins) {
                return None;
            }
        }
        let lease = match scope {
            ResourceGrant::Desktop(grant) if platform.system() => {
                let foreground = state.system?;
                if !grant.all_applications
                    || (grant.foreground && (!foreground || !grant.control))
                    || (platform == Platform::Wayland && grant.control)
                {
                    return None;
                }
                RunLease::new(self, session, run, grant, None, false)
            }
            ResourceGrant::Desktop(grant) => RunLease::new(
                self,
                session,
                run,
                grant,
                Some(state.driver.clone()?),
                images,
            ),
            ResourceGrant::Browser(grant) => {
                RunLease::new_browser(self, session, run, grant, state.driver.clone()?)
            }
        };
        state.runs.retain(|run| run.strong_count() > 0);
        state.runs.push(Arc::downgrade(&lease));
        Some(Arc::new(ComputerTool(lease)))
    }
}
