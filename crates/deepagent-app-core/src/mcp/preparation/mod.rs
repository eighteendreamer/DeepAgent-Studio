//! Host-owned MCP startup. Request readers never join startup jobs.
use super::*;
use futures::stream::{FuturesUnordered, StreamExt};
use notify::{Config, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, RwLock};
use std::time::Duration;
use tokio::sync::Semaphore;

#[path = "server_startup.rs"]
mod server_startup;
use server_startup::ServerSlot;

/// A successful handshake owned by the edit until publication. Dropping an
/// uncommitted edit retires only its private process, never the live server.
pub(super) struct StagedServer {
    name: String,
    fingerprint: String,
    slot: Arc<ServerSlot>,
    registry: Arc<McpRegistry>,
}

#[cfg(test)]
#[path = "tests/h47_tests.rs"]
mod h47_tests;

#[cfg(test)]
#[path = "tests/h48_tests.rs"]
mod h48_tests;

#[cfg(test)]
#[path = "tests/h137_tests.rs"]
mod h137_tests;

struct ReadyFingerprints {
    configs: BTreeMap<String, String>,
    project_names: BTreeSet<String>,
    /// Opaque publication identity, independent of secret/environment values.
    generation: String,
}

impl ReadyFingerprints {
    fn reserve_project_names(&mut self, state: &McpState) {
        self.project_names = state
            .config
            .servers
            .keys()
            .filter(|name| state.enabled.get(*name).copied().unwrap_or(true))
            .cloned()
            .collect();
    }

    fn advance(&mut self) {
        self.generation = deepagent_core::id::EventId::new().to_string();
    }
}

pub(super) struct McpPreparation {
    slots: Mutex<BTreeMap<String, Arc<ServerSlot>>>,
    owners: Mutex<BTreeMap<String, BTreeSet<String>>>,
    ready: RwLock<Arc<McpRegistry>>,
    ready_fingerprints: RwLock<ReadyFingerprints>,
    active_fingerprint: Mutex<Option<String>>,
    generation: AtomicU64,
    cancelled: Mutex<deepagent_runtime::CancellationTree>,
    local: Arc<Semaphore>,
    remote: Arc<Semaphore>,
    started: std::sync::atomic::AtomicBool,
    payload_verified: std::sync::atomic::AtomicBool,
    payload_change_generation: AtomicU64,
    payload_lock: AsyncMutex<()>,
    watcher: Mutex<Option<RecommendedWatcher>>,
    #[cfg(test)]
    startup_attempts: Arc<std::sync::atomic::AtomicUsize>,
}

impl Default for McpPreparation {
    fn default() -> Self {
        Self {
            slots: Mutex::new(BTreeMap::new()),
            owners: Mutex::new(BTreeMap::new()),
            ready: RwLock::new(Arc::new(McpRegistry::new())),
            ready_fingerprints: RwLock::new(ReadyFingerprints {
                configs: BTreeMap::new(),
                project_names: BTreeSet::new(),
                generation: deepagent_core::id::EventId::new().to_string(),
            }),
            active_fingerprint: Mutex::new(None),
            generation: AtomicU64::new(0),
            cancelled: Mutex::new(Default::default()),
            local: Arc::new(Semaphore::new(2)),
            remote: Arc::new(Semaphore::new(4)),
            started: Default::default(),
            payload_verified: std::sync::atomic::AtomicBool::new(false),
            payload_change_generation: AtomicU64::new(0),
            payload_lock: AsyncMutex::new(()),
            watcher: Mutex::new(None),
            #[cfg(test)]
            startup_attempts: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        }
    }
}

impl McpPreparation {
    pub(super) fn reserve_project_names(&mut self, state: &McpState) {
        self.ready_fingerprints
            .get_mut()
            .unwrap_or_else(|p| p.into_inner())
            .reserve_project_names(state);
    }
}

pub(crate) struct HostSnapshot {
    pub(crate) registry: Arc<McpRegistry>,
    pub(crate) configs: BTreeMap<String, McpServerConfig>,
    pub(crate) generation: String,
    pub(crate) project_names: BTreeSet<String>,
}

impl McpService {
    pub(super) async fn stage_server(
        &self,
        name: &str,
        cfg: McpServerConfig,
    ) -> Result<(StagedServer, usize)> {
        let mut config = self
            .prepare_runtime_config(McpConfig {
                servers: BTreeMap::from([(name.to_owned(), cfg)]),
            })
            .await?;
        let cfg = config
            .servers
            .remove(name)
            .ok_or_else(|| CoreError::invalid("missing MCP server"))?;
        let fingerprint = serde_json::to_string(&cfg)?;
        let slot = self.new_server_slot(name, cfg, fingerprint.clone(), false);
        let registry = slot.wait(None).await?;
        let count = registry.all_tools().len();
        if count == 0 {
            return Err(CoreError::invalid("MCP server returned no usable tools"));
        }
        Ok((
            StagedServer {
                name: name.into(),
                fingerprint,
                slot,
                registry,
            },
            count,
        ))
    }

    /// Persist configuration and withdraw changed capabilities before returning.
    /// Serialize with host preparation so an older job cannot republish them.
    /// Already-admitted runs retain their own frozen client Arcs.
    pub(super) fn publish_state(
        &self,
        state: &McpState,
        expected: &management::Revision,
        staged: Option<StagedServer>,
    ) -> Result<()> {
        self.publish_state_with(state, expected, staged, &[], &[])
    }

    // Restore must commit the rollback index and preferences in the same
    // transaction as MCP, before withdrawing the old live capabilities.
    pub(super) fn publish_state_with(
        &self,
        state: &McpState,
        expected: &management::Revision,
        staged: Option<StagedServer>,
        changes: &[deepagent_persistence::document_store::DocumentBodyChange<'_>],
        deletes: &[deepagent_persistence::document_store::DocumentBodyDelete<'_>],
    ) -> Result<()> {
        let mut active = self
            .preparation
            .active_fingerprint
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        let previous = expected.state()?;
        let mut changed = previous
            .config
            .servers
            .keys()
            .chain(state.config.servers.keys())
            .filter(|name| {
                previous.config.servers.get(*name) != state.config.servers.get(*name)
                    || previous.enabled.get(*name).copied().unwrap_or(true)
                        != state.enabled.get(*name).copied().unwrap_or(true)
            })
            .cloned()
            .collect::<BTreeSet<_>>();
        if let Some(candidate) = &staged {
            changed.insert(candidate.name.clone());
        }
        let mut ready = (*self.live_ready_registry()).clone();
        ready.retain_servers(|name| !changed.contains(name));
        if let Some(candidate) = &staged {
            ready.extend_ready(&candidate.registry)?;
        }
        let body = serde_json::to_string(state)?;
        let store = DocumentStore::new(&self.db);
        let mut batch = changes.to_vec();
        batch.push(deepagent_persistence::document_store::DocumentBodyChange {
            collection: MCP_COLLECTION,
            id: &self.document_id,
            expected: expected.body.as_deref(),
            body: &body,
        });
        if !store.compare_exchange_bodies_and_delete(&batch, deletes, SystemClock.now())? {
            return Err(CoreError::invalid(
                "MCP configuration changed; reload before saving",
            ));
        }
        if changed.is_empty() {
            return Ok(());
        }
        // Invalidate the host view even when a plugin still owns its slot.
        // Cancelling this waiter never retires that shared server instance.
        self.preparation.generation.fetch_add(1, Ordering::AcqRel);
        self.preparation
            .cancelled
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .cancel();
        let mut enabled_names = state
            .config
            .servers
            .keys()
            .filter(|name| state.enabled.get(*name).copied().unwrap_or(true))
            .cloned()
            .collect::<BTreeSet<_>>();
        // Bundled servers are also host-owned. A user-config edit must not
        // retire their in-flight startup or read their payload configuration.
        if let Some(host) = self
            .preparation
            .owners
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get("host")
        {
            enabled_names.extend(
                host.iter()
                    .filter(|name| {
                        !previous.config.servers.contains_key(*name)
                            && !state.config.servers.contains_key(*name)
                    })
                    .cloned(),
            );
        }
        // Reconcile the synchronous host owner now. A plugin sharing a running
        // server keeps its slot; host run snapshots independently filter through
        // enabled config below. Unowned servers retire at this boundary.
        self.reconcile_owner_now("host", enabled_names);
        let mut fingerprints = self
            .preparation
            .ready_fingerprints
            .write()
            .unwrap_or_else(|p| p.into_inner());
        *active = None;
        if self.project_root.is_some() {
            fingerprints.reserve_project_names(state);
        }
        fingerprints
            .configs
            .retain(|name, _| !changed.contains(name));
        if let Some(candidate) = staged {
            let previous = self
                .preparation
                .slots
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .insert(candidate.name.clone(), candidate.slot);
            if let Some(previous) = previous {
                previous.retire();
            }
            fingerprints
                .configs
                .insert(candidate.name, candidate.fingerprint);
        }
        fingerprints.advance();
        *self
            .preparation
            .ready
            .write()
            .unwrap_or_else(|p| p.into_inner()) = Arc::new(ready);
        Ok(())
    }

    async fn refresh_builtin_payload_after_change(self: &Arc<Self>) {
        let user_names = match self.load_state() {
            Ok(state) => state
                .config
                .servers
                .keys()
                .cloned()
                .collect::<BTreeSet<_>>(),
            Err(error) => {
                tracing::error!(%error, "could not reload MCP config after bundled payload change");
                return;
            }
        };
        let builtin_names = match self.builtin_config() {
            Ok(config) => config
                .servers
                .keys()
                .filter(|name| !user_names.contains(*name))
                .cloned()
                .collect::<BTreeSet<_>>(),
            Err(error) => {
                tracing::error!(%error, "could not reload bundled MCP config after payload change");
                return;
            }
        };

        for name in &builtin_names {
            if let Err(error) = self.retire_server(name).await {
                tracing::warn!(%error, server = name, "could not retire MCP server after bundled payload change");
            }
        }
        let mut fingerprints = self
            .preparation
            .ready_fingerprints
            .write()
            .unwrap_or_else(|p| p.into_inner());
        let mut ready = (*self.live_ready_registry()).clone();
        ready.retain_servers(|name| !builtin_names.contains(name));
        fingerprints
            .configs
            .retain(|name, _| !builtin_names.contains(name));
        fingerprints.advance();
        *self
            .preparation
            .ready
            .write()
            .unwrap_or_else(|p| p.into_inner()) = Arc::new(ready);
        drop(fingerprints);
        *self
            .preparation
            .active_fingerprint
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = None;
        self.start_preparation();
    }

    fn schedule_builtin_payload_refresh(self: &Arc<Self>, runtime: Option<tokio::runtime::Handle>) {
        self.preparation
            .payload_verified
            .store(false, Ordering::Release);
        let generation = self
            .preparation
            .payload_change_generation
            .fetch_add(1, Ordering::AcqRel)
            + 1;
        let Some(runtime) = runtime else {
            *self
                .preparation
                .active_fingerprint
                .lock()
                .unwrap_or_else(|p| p.into_inner()) = None;
            return;
        };
        let weak = Arc::downgrade(self);
        runtime.spawn(async move {
            tokio::time::sleep(Duration::from_millis(250)).await;
            let Some(service) = weak.upgrade() else {
                return;
            };
            if service
                .preparation
                .payload_change_generation
                .load(Ordering::Acquire)
                == generation
            {
                service.refresh_builtin_payload_after_change().await;
            }
        });
    }

    pub fn ready_registry(&self) -> Arc<McpRegistry> {
        Arc::new(self.live_ready_registry().catalog_snapshot())
    }

    fn preparation_is_current(&self, name: &str, fingerprint: &str) -> bool {
        self.preparation
            .slots
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(name)
            .is_some_and(|slot| slot.matches(fingerprint))
    }

    fn live_ready_registry(&self) -> Arc<McpRegistry> {
        self.preparation
            .ready
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .clone()
    }

    /// The configuration identities and callable clients form one generation.
    /// Writers retain fingerprints through registry publication in this lock
    /// order. Never project a new config beside an older callable registry.
    pub(crate) fn ready_runtime_snapshot(&self) -> Result<HostSnapshot> {
        let fingerprints = self
            .preparation
            .ready_fingerprints
            .read()
            .unwrap_or_else(|p| p.into_inner());
        let registry = self
            .preparation
            .ready
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .clone();
        let registry = Arc::new(registry.catalog_snapshot());
        let configs = fingerprints
            .configs
            .iter()
            .map(|(name, fingerprint)| Ok((name.clone(), serde_json::from_str(fingerprint)?)))
            .collect::<Result<BTreeMap<_, _>>>()?;
        Ok(HostSnapshot {
            registry,
            configs,
            generation: fingerprints.generation.clone(),
            project_names: fingerprints.project_names.clone(),
        })
    }

    pub(super) fn cached_status(&self, name: &str) -> McpConnectionStatusDto {
        let slot = self
            .preparation
            .slots
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(name)
            .cloned();
        let mut result = McpConnectionStatusDto {
            lifecycle: Default::default(),
            name: name.to_owned(),
            status: "preparing".into(),
            error: None,
            tools: Vec::new(),
        };
        if let Some(slot) = slot {
            result.lifecycle.phase = slot.phase();
            match slot.result() {
                Some(Err(error)) => {
                    result.status = "failed".into();
                    result.error = Some(error.to_string());
                }
                Some(Ok(registry)) => {
                    let registry = registry.catalog_snapshot();
                    if let Some(error) = registry.server_catalog_error(name) {
                        result.status = "failed".into();
                        result.error = Some(error);
                        return result;
                    }
                    match registry.server_status(name) {
                        Some(deepagent_mcp::McpConnectionStatus::Unavailable {
                            reason, ..
                        }) => {
                            result.status = "failed".into();
                            result.error = Some(reason);
                            return result;
                        }
                        Some(deepagent_mcp::McpConnectionStatus::Closed) => {
                            result.status = "failed".into();
                            result.error = Some("MCP transport is closed".into());
                            return result;
                        }
                        Some(deepagent_mcp::McpConnectionStatus::Recovering) => {
                            result.status = "preparing".into();
                            result.lifecycle.phase = "recovering".into();
                        }
                        _ => result.status = "connected".into(),
                    }
                    result.tools = registry
                        .all_tools()
                        .into_iter()
                        .map(|tool| McpToolInfoDto {
                            name: tool.local_name,
                            description: tool.description,
                        })
                        .collect();
                }
                None => {}
            }
        }
        if result.status != "preparing" {
            result.lifecycle.phase = result.status.clone();
        }
        result.lifecycle.tool_count = result.tools.len();
        result
    }

    pub(crate) async fn retire_server(&self, name: &str) -> Result<()> {
        let mut owners = self
            .preparation
            .owners
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        owners.values_mut().for_each(|names| {
            names.remove(name);
        });
        let slot = self
            .preparation
            .slots
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(name);
        drop(owners);
        if let Some(slot) = slot {
            // Cancel only pending work. Borrowed ready client Arcs remain valid.
            slot.retire();
        }
        Ok(())
    }

    /// Private managed providers must revoke borrowed clients as well as slots.
    pub(crate) async fn close_managed_server(&self, name: &str) -> Result<()> {
        let slot = self
            .preparation
            .slots
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(name)
            .cloned();
        if let Some(slot) = &slot {
            slot.close_managed().await?;
        }
        let registry = slot
            .and_then(|slot| slot.result())
            .and_then(std::result::Result::ok);
        self.retire_server(name).await?;
        if let Some(registry) = registry {
            registry.close_all().await?;
        }
        Ok(())
    }

    pub(crate) async fn reconcile_owner(&self, owner: &str, names: BTreeSet<String>) -> Result<()> {
        self.reconcile_owner_now(owner, names);
        Ok(())
    }

    fn reconcile_owner_now(&self, owner: &str, names: BTreeSet<String>) {
        let retired = {
            let mut owners = self
                .preparation
                .owners
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            let previous = owners.insert(owner.to_owned(), names).unwrap_or_default();
            let mut slots = self
                .preparation
                .slots
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            previous
                .into_iter()
                .filter(|name| !owners.values().any(|set| set.contains(name)))
                .filter_map(|name| slots.remove(&name))
                .collect::<Vec<_>>()
        };
        for slot in retired {
            slot.retire();
        }
    }

    /// Initialize one identity at most once; simultaneous host callers share
    /// its slot. Neither the snapshot lock nor the slot map spans an await.
    pub(crate) async fn prepare_server_with_cancel(
        &self,
        name: &str,
        cfg: McpServerConfig,
        cancellation: Option<deepagent_runtime::CancellationTree>,
        retry_failed: bool,
    ) -> Result<Arc<McpRegistry>> {
        self.prepare_server_slot(name, cfg, cancellation, retry_failed, false)
            .await
    }

    pub(crate) async fn prepare_managed_server(
        &self,
        name: &str,
        cfg: McpServerConfig,
        cancellation: deepagent_runtime::CancellationTree,
    ) -> Result<Arc<McpRegistry>> {
        self.prepare_server_slot(name, cfg, Some(cancellation), false, true)
            .await
    }

    async fn prepare_server_slot(
        &self,
        name: &str,
        cfg: McpServerConfig,
        cancellation: Option<deepagent_runtime::CancellationTree>,
        retry_failed: bool,
        managed: bool,
    ) -> Result<Arc<McpRegistry>> {
        let status_identity = if managed || self.project_root.is_some() {
            None
        } else {
            Some(self.status_identity(name, &cfg).await?)
        };
        let mut config = McpConfig {
            servers: BTreeMap::from([(name.to_owned(), cfg)]),
        };
        if !managed {
            config = self.prepare_runtime_config(config).await?;
        }
        let cfg = config
            .servers
            .remove(name)
            .ok_or_else(|| CoreError::invalid("missing MCP config"))?;
        let fingerprint = serde_json::to_string(&cfg)?;
        let slot = {
            let mut slots = self
                .preparation
                .slots
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            // Check under the same map lock as identity replacement: a stale
            // view must not recreate a retired identity after cancellation.
            if cancellation
                .as_ref()
                .is_some_and(|cancel| cancel.is_cancelled())
            {
                return Err(CoreError::other("MCP preparation cancelled"));
            }
            if let Some(slot) = slots
                .get(name)
                .filter(|slot| slot.reusable(&fingerprint, retry_failed))
            {
                slot.clone()
            } else {
                if let Some(previous) = slots.remove(name) {
                    previous.retire();
                }
                let slot = self.new_server_slot(name, cfg, fingerprint, managed);
                slots.insert(name.to_owned(), slot.clone());
                slot
            }
        };
        let result = slot.wait(cancellation).await;
        let current = self
            .preparation
            .slots
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .get(name)
            .is_some_and(|current| Arc::ptr_eq(current, &slot));
        if let Some(status_identity) =
            status_identity.filter(|_| current && (result.is_ok() || !slot.is_cancelled()))
        {
            if let Err(error) = self
                .save_checked_status(status_identity, self.cached_status(name))
                .await
            {
                tracing::warn!(%error,"could not persist MCP startup result");
            }
        }
        result
    }

    fn new_server_slot(
        &self,
        name: &str,
        cfg: McpServerConfig,
        fingerprint: String,
        managed: bool,
    ) -> Arc<ServerSlot> {
        let semaphore = if matches!(cfg.effective_type(), Ok(TransportType::Stdio)) {
            self.preparation.local.clone()
        } else {
            self.preparation.remote.clone()
        };
        ServerSlot::start(
            name.to_owned(),
            cfg,
            fingerprint,
            semaphore,
            managed,
            #[cfg(test)]
            self.preparation.startup_attempts.clone(),
        )
    }

    fn cache_preparation_failure(&self, name: &str, fingerprint: &str, error: String) {
        let slots = self
            .preparation
            .slots
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if let Some(slot) = slots.get(name).filter(|slot| slot.matches(fingerprint)) {
            slot.fail(error);
        }
    }
    async fn ensure_builtin_payload(
        &self,
        cancel: &deepagent_runtime::CancellationTree,
    ) -> Result<()> {
        let (Some(root), Some(data)) = (&self.builtin_mcp_root, &self.builtin_mcp_data) else {
            return Ok(());
        };
        if self.preparation.payload_verified.load(Ordering::Acquire) {
            return Ok(());
        }
        let _guard = tokio::select! {
            _ = cancel.cancelled() => return Err(CoreError::other("MCP preparation cancelled")),
            guard = self.preparation.payload_lock.lock() => guard,
        };
        if self.preparation.payload_verified.load(Ordering::Acquire) {
            return Ok(());
        }
        let root = root.clone();
        let data = data.clone();
        let cancellation = cancel.clone();
        tokio::task::spawn_blocking(move || {
            crate::runtime_payload::prepare_runtime_payload_with_cancel(&root, &data, &cancellation)
        })
        .await
        .map_err(|error| CoreError::other(error.to_string()))??;
        self.preparation
            .payload_verified
            .store(true, Ordering::Release);
        Ok(())
    }

    fn watch_builtin_payload(self: &Arc<Self>) {
        if self
            .preparation
            .watcher
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .is_some()
        {
            return;
        }
        let Some(root) = self.builtin_mcp_root.clone() else {
            return;
        };
        let data = self.builtin_mcp_data.clone();
        let watched_root = root.clone();
        let watched_data = data.clone();
        let weak = Arc::downgrade(self);
        let runtime = tokio::runtime::Handle::try_current().ok();
        let watcher = RecommendedWatcher::new(
            move |event: notify::Result<notify::Event>| {
                let Some(service) = weak.upgrade() else {
                    return;
                };
                match event {
                    Ok(event)
                        if matches!(
                            event.kind,
                            EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_)
                        ) =>
                    {
                        let touches_payload = event.paths.iter().any(|path| {
                            path.starts_with(&watched_root)
                                || watched_data
                                    .as_ref()
                                    .is_some_and(|data| path.starts_with(data))
                        });
                        if touches_payload {
                            service.schedule_builtin_payload_refresh(runtime.clone());
                        }
                    }
                    Err(error) => {
                        tracing::error!(%error, "built-in MCP payload watcher failed; next host preparation will reverify");
                        service.schedule_builtin_payload_refresh(runtime.clone());
                    }
                    _ => {}
                }
            },
            Config::default(),
        );
        match watcher {
            Ok(mut watcher) => {
                let mut watched = watcher.watch(&root, RecursiveMode::Recursive).is_ok();
                if let Some(data) = data {
                    watched |= watcher.watch(&data, RecursiveMode::Recursive).is_ok();
                }
                if watched {
                    *self
                        .preparation
                        .watcher
                        .lock()
                        .unwrap_or_else(|p| p.into_inner()) = Some(watcher);
                } else {
                    tracing::warn!(
                        "could not watch built-in MCP payload; will reverify on preparation"
                    );
                }
            }
            Err(error) => {
                tracing::warn!(%error, "could not watch built-in MCP payload; will reverify on preparation")
            }
        }
    }

    /// Start one host or project preparation on first demand. Explicit refresh
    /// and configuration changes still use start_preparation to reconcile.
    pub fn ensure_preparation(self: &Arc<Self>) {
        if tokio::runtime::Handle::try_current().is_ok()
            && !self.preparation.started.swap(true, Ordering::AcqRel)
        {
            self.start_preparation();
        }
    }

    /// Start configured user servers independently of the bundled payload.
    /// Slow bundle verification cannot delay other servers or conversation.
    pub fn start_preparation(self: &Arc<Self>) {
        self.preparation.started.store(true, Ordering::Release);
        let service = self.clone();
        tokio::spawn(async move {
            // Serialize configuration I/O off both the caller and async workers.
            let handle = tokio::runtime::Handle::current();
            if let Err(error) = tokio::task::spawn_blocking(move || {
                let _entered = handle.enter();
                service.start_preparation_blocking(&handle);
            })
            .await
            {
                tracing::error!(%error, "MCP host preparation task failed");
            }
        });
    }

    fn start_preparation_blocking(self: &Arc<Self>, handle: &tokio::runtime::Handle) {
        // Serialize the config read and owner reconciliation. Older background
        // views may not retire owners registered by a newer configuration.
        let mut active = self
            .preparation
            .active_fingerprint
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        // Resolve and fingerprint the effective host config before scheduling
        // work. Repeated callers with the same environment/config share the
        // current preparation instead of cancelling and restarting it.
        if self.check_management_access().is_err() {
            return;
        }
        let state = match self.load_state() {
            Ok(state) => state,
            Err(error) => {
                tracing::error!(%error, "MCP configuration preparation failed");
                return;
            }
        };
        if self.project_root.is_some() && state.config.servers.is_empty() {
            return;
        }
        let mut config = McpConfig {
            servers: state
                .config
                .servers
                .into_iter()
                .filter(|(name, _)| state.enabled.get(name).copied().unwrap_or(true))
                .collect(),
        };
        let user_names: BTreeSet<_> = config.servers.keys().cloned().collect();
        let builtin = match self.builtin_config() {
            Ok(config) => config,
            Err(error) => {
                tracing::warn!(%error, "built-in MCP configuration unavailable; user MCP servers continue");
                McpConfig {
                    servers: BTreeMap::new(),
                }
            }
        };
        for (name, server) in builtin.servers {
            if config.servers.contains_key(&name) {
                tracing::warn!(
                    server = name.as_str(),
                    "skipping built-in MCP because a user MCP server has the same name"
                );
                continue;
            }
            config.servers.insert(name, server);
        }
        config = match handle.block_on(self.prepare_runtime_config(config)) {
            Ok(config) => config,
            Err(error) => {
                tracing::error!(%error,"MCP runtime preparation failed");
                return;
            }
        };
        let config_fingerprint = match serde_json::to_string(&config) {
            Ok(fingerprint) => fingerprint,
            Err(error) => {
                tracing::error!(%error, "could not fingerprint MCP configuration");
                return;
            }
        };
        if active.as_deref() == Some(config_fingerprint.as_str()) {
            return;
        }
        *active = Some(config_fingerprint);

        let cancel = deepagent_runtime::CancellationTree::new();
        {
            let mut active_cancel = self
                .preparation
                .cancelled
                .lock()
                .unwrap_or_else(|p| p.into_inner());
            active_cancel.cancel();
            *active_cancel = cancel.clone();
        }
        let generation = self.preparation.generation.fetch_add(1, Ordering::AcqRel) + 1;
        self.reconcile_owner_now("host", config.servers.keys().cloned().collect());

        let desired_fingerprints = config
            .servers
            .iter()
            .map(|(name, config)| {
                (
                    name.clone(),
                    serde_json::to_string(config).unwrap_or_default(),
                )
            })
            .collect::<BTreeMap<_, _>>();
        let mut ready_fingerprints = self
            .preparation
            .ready_fingerprints
            .write()
            .unwrap_or_else(|p| p.into_inner());
        let mut ready = (*self.live_ready_registry()).clone();
        ready.retain_servers(|name| {
            desired_fingerprints.get(name).is_some_and(|fingerprint| {
                ready_fingerprints.configs.get(name) == Some(fingerprint)
            })
        });
        ready_fingerprints
            .configs
            .retain(|name, fingerprint| desired_fingerprints.get(name) == Some(fingerprint));
        ready_fingerprints.advance();
        *self
            .preparation
            .ready
            .write()
            .unwrap_or_else(|p| p.into_inner()) = Arc::new(ready.clone());
        drop(ready_fingerprints);

        let service = self.clone();
        service.watch_builtin_payload();
        tokio::spawn(async move {
            let mut jobs = FuturesUnordered::new();
            for (name, cfg) in config.servers {
                let worker = service.clone();
                let cancelled = cancel.clone();
                let prepare_payload =
                    !user_names.contains(&name) && worker.builtin_mcp_root.is_some();
                let fingerprint = serde_json::to_string(&cfg).unwrap_or_default();
                jobs.push(async move {
                    if prepare_payload {
                        worker.ensure_builtin_payload(&cancelled).await?;
                    }
                    worker
                        .prepare_server_with_cancel(&name, cfg, Some(cancelled.clone()), false)
                        .await
                        .map(|registry| (name, fingerprint, registry))
                });
            }
            while let Some(result) = jobs.next().await {
                // Configuration persistence and publication must be atomic
                // with respect to each other, including shared plugin slots.
                let _active = service
                    .preparation
                    .active_fingerprint
                    .lock()
                    .unwrap_or_else(|p| p.into_inner());
                if service.preparation.generation.load(Ordering::Acquire) != generation {
                    return;
                }
                match result {
                    Ok((name, fingerprint, registry)) => {
                        if !service.preparation_is_current(&name, &fingerprint) {
                            continue;
                        }
                        if ready.server_names().iter().any(|server| server == &name) {
                            continue;
                        }
                        if let Err(error) = ready.extend_ready(&registry) {
                            tracing::error!(server = name.as_str(), %error, "MCP snapshot conflict; excluding server from ready capabilities");
                            service.cache_preparation_failure(
                                &name,
                                &fingerprint,
                                error.to_string(),
                            );
                            continue;
                        }
                        let mut fingerprints = service
                            .preparation
                            .ready_fingerprints
                            .write()
                            .unwrap_or_else(|p| p.into_inner());
                        if service.preparation.generation.load(Ordering::Acquire) != generation {
                            return;
                        }
                        fingerprints.configs.insert(name, fingerprint);
                        fingerprints.advance();
                        *service
                            .preparation
                            .ready
                            .write()
                            .unwrap_or_else(|p| p.into_inner()) = Arc::new(ready.clone());
                        drop(fingerprints);
                    }
                    Err(error) => {
                        tracing::warn!(%error, "MCP preparation failed; excluded from requests")
                    }
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deepagent_persistence::Database;

    fn missing_stdio_config() -> McpServerConfig {
        McpServerConfig {
            response_limit_bytes: None,
            transport: None,
            command: Some("deepagent-missing-mcp-test-binary".into()),
            args: Vec::new(),
            env: BTreeMap::new(),
            cwd: None,
            url: None,
            headers: BTreeMap::new(),
        }
    }

    #[test]
    fn config_update_preserves_unrelated_bundled_and_plugin_owners() {
        let service = McpService::new(Arc::new(Database::open_in_memory().unwrap()));
        let config = missing_stdio_config();
        service
            .upsert(McpServerDto::from_config("user", &config, true))
            .unwrap();
        service.reconcile_owner_now("host", BTreeSet::from(["user".into(), "bundled".into()]));
        service.reconcile_owner_now("plugin:test", BTreeSet::from(["user".into()]));
        let generation = service.preparation.generation.load(Ordering::Acquire);
        let cancelled = deepagent_runtime::CancellationTree::new();
        *service.preparation.cancelled.lock().unwrap() = cancelled.clone();
        service
            .publish_state(
                &service.load_state().unwrap(),
                &service.revision().unwrap(),
                None,
            )
            .unwrap();
        assert_eq!(
            service.preparation.generation.load(Ordering::Acquire),
            generation
        );
        assert!(
            !cancelled.is_cancelled(),
            "unchanged config preserves host preparation"
        );
        service.set_enabled("user", false).unwrap();
        assert_ne!(
            service.preparation.generation.load(Ordering::Acquire),
            generation
        );
        assert!(
            cancelled.is_cancelled(),
            "old host view cannot publish a plugin-owned slot"
        );
        let owners = service.preparation.owners.lock().unwrap();
        assert_eq!(
            owners.get("host"),
            Some(&BTreeSet::from(["bundled".into()]))
        );
        assert_eq!(
            owners.get("plugin:test"),
            Some(&BTreeSet::from(["user".into()]))
        );
        drop(owners);
        service.remove("user").unwrap();
        assert_eq!(
            service.preparation.owners.lock().unwrap().get("host"),
            Some(&BTreeSet::from(["bundled".into()]))
        );
    }

    #[tokio::test]
    async fn h159_host_refresh_and_deferred_search_exclude_invalid_schemas() {
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("schema-server.cjs");
        std::fs::write(&script, r#"
const invalid = process.argv[2] === 'invalid';
require('node:readline').createInterface({input:process.stdin}).on('line', line => {
  const msg = JSON.parse(line);
  if (!('id' in msg)) return;
  const reply = result => process.stdout.write(JSON.stringify({jsonrpc:'2.0',id:msg.id,result})+'\n');
  if (msg.method === 'initialize') reply({protocolVersion:msg.params.protocolVersion,
    capabilities:{tools:{}},serverInfo:{name:'schema-fixture',version:'1'}});
  else if (msg.method === 'tools/list') reply({tools:[
    {name:'healthy',inputSchema:{type:'object'}},
    {name:'changing',inputSchema:invalid ? 'invalid schema' : {type:'object'}},
    ...(invalid ? [{name:'missing'},{name:'array',inputSchema:[]},
      {name:'uncompilable',inputSchema:{type:'invalid-type'}}] : [])
  ]});
  else reply({content:[{type:'text',text:'ok'}]});
});
"#).unwrap();
        let service = Arc::new(McpService::new(Arc::new(
            Database::open_in_memory().unwrap(),
        )));
        let config = |mode: &str| McpServerConfig {
            response_limit_bytes: None,
            transport: None,
            command: Some("node".into()),
            args: vec![script.to_string_lossy().into_owned(), mode.into()],
            env: BTreeMap::new(),
            cwd: None,
            url: None,
            headers: BTreeMap::new(),
        };
        service
            .upsert(McpServerDto::from_config("schema", &config("valid"), true))
            .unwrap();
        service.start_preparation();
        tokio::time::timeout(Duration::from_secs(10), async {
            while service.ready_registry().all_tools().len() != 2 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("first host snapshot must publish valid tools");
        let original = service.ready_registry();

        service
            .upsert(McpServerDto::from_config(
                "schema",
                &config("invalid"),
                true,
            ))
            .unwrap();
        service.start_preparation();
        tokio::time::timeout(Duration::from_secs(10), async {
            while service.ready_registry().all_tools().len() != 1 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("refreshed host snapshot must exclude only invalid capabilities");
        let refreshed = service.ready_registry();
        assert_eq!(refreshed.all_tools()[0].local_name, "healthy");
        assert_eq!(
            original.all_tools().len(),
            2,
            "in-flight snapshots stay immutable"
        );

        let mut registry = deepagent_tools::ToolRegistry::new();
        crate::mcp_runtime::attach_mcp_tools(&mut registry, Some(&service), None, None, None)
            .unwrap();
        let discovered: crate::tool_manifest::ActiveTools = Arc::default();
        let manifest = crate::tool_manifest::prepare_tool_manifest(
            &mut registry,
            deepagent_builtins::ToolSearchMode::Enabled,
            discovered.clone(),
            0,
            &deepagent_tools::PermissionSet::developer(),
        )
        .unwrap();
        assert_eq!(manifest.deferred_tool_names, ["mcp__schema__healthy"]);
        assert_eq!(manifest.tools.len(), 1);
        assert_eq!(manifest.tools[0].function.name, "tool_search");
        let search = registry
            .invoke(
                "tool_search",
                serde_json::json!({"query":"select:mcp__schema__healthy,mcp__schema__changing"}),
                &deepagent_tools::PermissionSet::developer(),
                true,
            )
            .await
            .unwrap();
        assert!(search.ok);
        let tools = crate::tool_manifest::build_visible_tool_schemas(
            &registry,
            &deepagent_tools::PermissionSet::developer(),
            deepagent_builtins::ToolSearchMode::Enabled,
            &discovered,
        );
        assert_eq!(tools.len(), 2);
        assert!(tools
            .iter()
            .any(|tool| tool.function.name == "mcp__schema__healthy"));
        assert!(!tools
            .iter()
            .any(|tool| tool.function.name == "mcp__schema__changing"));
        original.close_all().await.unwrap();
        refreshed.close_all().await.unwrap();
    }

    #[tokio::test]
    async fn audit_unrelated_config_change_preserves_pending_startup() {
        let mut observations = Vec::new();
        for add_unrelated in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let script = dir.path().join("gated-mcp.cjs");
            std::fs::write(
                &script,
                r#"
const fs = require('node:fs');
const [attempts, entered, gate] = process.argv.slice(2);
fs.appendFileSync(attempts, 'start\n');
require('node:readline').createInterface({ input: process.stdin }).on('line', line => {
  const msg = JSON.parse(line);
  const reply = result => process.stdout.write(JSON.stringify({ jsonrpc: '2.0', id: msg.id, result }) + '\n');
  if (msg.method === 'initialize') {
    fs.writeFileSync(entered, 'initialize received');
    const timer = setInterval(() => {
      if (!fs.existsSync(gate)) return;
      clearInterval(timer);
      reply({ protocolVersion: msg.params.protocolVersion, capabilities: { tools: {} },
        serverInfo: { name: 'gated-audit', version: '1' } });
    }, 10);
  } else if (msg.method === 'tools/list') {
    reply({ tools: [{ name: 'echo', description: 'audit', inputSchema: { type: 'object' } }] });
  } else { reply({}); }
});
"#,
            )
            .unwrap();
            let config_for = |name: &str| McpServerConfig {
                response_limit_bytes: None,
                transport: None,
                command: Some("node".into()),
                args: vec![
                    script.to_string_lossy().into_owned(),
                    dir.path()
                        .join(format!("{name}.attempts"))
                        .to_string_lossy()
                        .into_owned(),
                    dir.path()
                        .join(format!("{name}.entered"))
                        .to_string_lossy()
                        .into_owned(),
                    dir.path()
                        .join(format!("{name}.gate"))
                        .to_string_lossy()
                        .into_owned(),
                ],
                env: BTreeMap::new(),
                cwd: None,
                url: None,
                headers: BTreeMap::new(),
            };
            let service = Arc::new(McpService::new(Arc::new(
                Database::open_in_memory().unwrap(),
            )));
            let a_config = config_for("a");
            service
                .upsert(McpServerDto::from_config("a", &a_config, true))
                .unwrap();
            let original_a = service.get("a").unwrap().unwrap().to_config().unwrap();
            service.start_preparation();
            tokio::time::timeout(Duration::from_secs(3), async {
                while !dir.path().join("a.entered").exists() {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .expect("A must receive initialize before changing unrelated config");
            if add_unrelated {
                std::fs::write(dir.path().join("b.gate"), "open").unwrap();
                service
                    .upsert(McpServerDto::from_config("b", &config_for("b"), true))
                    .unwrap();
                service.start_preparation();
                tokio::time::timeout(Duration::from_secs(3), async {
                    while service.ready_registry().find_tool("mcp__b__echo").is_none() {
                        tokio::time::sleep(Duration::from_millis(10)).await;
                    }
                })
                .await
                .expect("the new generation must publish B without joining pending A");
                assert_eq!(service.cached_status("a").status, "preparing");
            }
            std::fs::write(dir.path().join("a.gate"), "open").unwrap();
            tokio::time::timeout(Duration::from_secs(3), async {
                while service.cached_status("a").status == "preparing" {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                if service.cached_status("a").status == "connected" {
                    while service.ready_registry().find_tool("mcp__a__echo").is_none() {
                        tokio::time::sleep(Duration::from_millis(10)).await;
                    }
                }
            })
            .await
            .expect("A startup must settle after releasing its fixture gate");
            let generation = service.preparation.generation.load(Ordering::Acquire);
            service.start_preparation();
            let status = service.cached_status("a");
            let ready = service.ready_registry();
            let a_unchanged = service.get("a").unwrap().unwrap().to_config().unwrap() == original_a;
            assert!(
                a_unchanged,
                "the effective persisted config for A must remain unchanged"
            );
            observations.push(serde_json::json!({
                "add_unrelated": add_unrelated,
                "a_status": status.status,
                "a_error": status.error,
                "a_config_unchanged": a_unchanged,
                "a_process_starts": std::fs::read_to_string(dir.path().join("a.attempts")).unwrap().lines().count(),
                "ready_servers": ready.server_names(),
                "ready_tools": ready.all_tools().iter().map(|tool| tool.namespaced_name.clone()).collect::<Vec<_>>(),
                "same_config_preparation_noop": generation == service.preparation.generation.load(Ordering::Acquire),
            }));
            ready.close_all().await.unwrap();
        }
        eprintln!("{}", serde_json::to_string_pretty(&observations).unwrap());
        assert!(
            observations.iter().all(|o| o["a_status"] == "connected"),
            "adding B must not poison the unchanged startup slot for A"
        );
    }

    #[tokio::test]
    async fn concurrent_preparation_shares_a_server_startup() {
        let service = McpService::new(Arc::new(Database::open_in_memory().unwrap()));
        let config = missing_stdio_config();
        let (first, second) = tokio::join!(
            service.prepare_server_with_cancel("ghost", config.clone(), None, false),
            service.prepare_server_with_cancel("ghost", config.clone(), None, false),
        );

        assert!(first.is_err());
        assert!(second.is_err());
        assert_eq!(
            service.preparation.startup_attempts.load(Ordering::Acquire),
            1,
            "concurrent callers must share one failed startup result"
        );

        // A caller that explicitly requests retry is allowed to start again.
        assert!(service
            .prepare_server_with_cancel("ghost", config, None, true)
            .await
            .is_err());
        assert_eq!(
            service.preparation.startup_attempts.load(Ordering::Acquire),
            2
        );
    }

    #[tokio::test]
    async fn repeated_host_preparation_with_same_config_is_a_noop() {
        let service = Arc::new(McpService::new(Arc::new(
            Database::open_in_memory().unwrap(),
        )));

        assert!(!service.preparation.started.load(Ordering::Acquire));
        service.ensure_preparation();
        service.ensure_preparation();
        assert!(service.preparation.started.load(Ordering::Acquire));
        tokio::time::timeout(Duration::from_secs(5), async {
            while service.preparation.generation.load(Ordering::Acquire) == 0 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("background host preparation must publish its generation");
        let generation = service.preparation.generation.load(Ordering::Acquire);
        service.start_preparation();
        // Await the configuration task itself, so the no-op assertion cannot
        // pass merely because a newly queued task has not run yet.
        let worker = service.clone();
        let handle = tokio::runtime::Handle::current();
        tokio::task::spawn_blocking(move || {
            let _entered = handle.enter();
            worker.start_preparation_blocking(&handle);
        })
        .await
        .unwrap();

        assert_eq!(generation, 1);
        assert_eq!(
            service.preparation.generation.load(Ordering::Acquire),
            generation,
            "same config must keep the in-progress or published preparation"
        );
    }
}
