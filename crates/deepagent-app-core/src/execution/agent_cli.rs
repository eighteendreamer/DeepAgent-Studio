#![allow(dead_code, unused_imports)]
//! Host-owned CLI discovery. Reading settings never starts a process.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use deepagent_core::error::{CoreError, Result};
use deepagent_persistence::agent_cli_store::{AgentCliInstallation, AgentCliStore};
use deepagent_persistence::Database;
use serde::{Deserialize, Serialize};

#[path = "agent_cli/discovery.rs"]
mod discovery;
#[path = "agent_cli/execution.rs"]
mod execution;
#[path = "agent_cli/launch.rs"]
mod launch;
#[path = "agent_cli/local_backend.rs"]
mod local_backend;
#[path = "agent_cli/managed.rs"]
mod managed;
#[path = "agent_cli/management.rs"]
mod management;
#[path = "agent_cli/management_tool.rs"]
mod management_tool;
#[cfg(any(windows, test))]
#[path = "agent_cli/protocols.rs"]
mod protocols;
#[path = "agent_cli/query.rs"]
mod query;
#[path = "agent_cli/query_tool.rs"]
mod query_tool;
#[path = "agent_cli/releases.rs"]
mod releases;
pub use discovery::LocalCliDiscovery;
pub use execution::{AgentCliBackend, AgentCliCallbacks, AgentCliExecution};
pub use local_backend::LocalAgentCliBackend;
pub use managed::LocalAgentCliManagementBackend;
pub use management::*;
pub use management_tool::AgentCliManagementTool;
pub use query_tool::AgentCliQueryTool;

pub const PLUGIN_ID: &str = "subagent-manager@builtin";
pub const CHANGED_EVENT: &str = "agent-cli:changed";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentCliDefinition {
    pub id: String,
    pub name: String,
    pub command: String,
    pub description: String,
    pub protocol: String,
    pub website: String,
    #[serde(default = "coding_category")]
    pub category: String,
    #[serde(default = "managed_install")]
    pub install_mode: String,
    #[serde(default = "version_arguments")]
    pub version_args: Vec<String>,
    #[serde(default)]
    pub logo: Option<String>,
    pub keywords: Vec<String>,
    /// Catalog declarations, not proof that a local installation is executable.
    #[serde(default)]
    pub declared_capabilities: Vec<String>,
}

fn coding_category() -> String {
    "coding".into()
}
fn managed_install() -> String {
    "managed".into()
}
fn version_arguments() -> Vec<String> {
    vec!["--version".into()]
}

pub fn catalog() -> Result<Vec<AgentCliDefinition>> {
    serde_json::from_str(include_str!("agent_cli/catalog.json"))
        .map_err(|error| CoreError::other(format!("invalid bundled agent CLI catalog: {error}")))
}

#[derive(Debug, Clone, Serialize)]
pub struct AgentCliEntry {
    #[serde(flatten)]
    pub definition: AgentCliDefinition,
    pub enabled: bool,
    pub installations: Vec<AgentCliInstallation>,
}

impl std::ops::Deref for AgentCliEntry {
    type Target = AgentCliDefinition;
    fn deref(&self) -> &Self::Target {
        &self.definition
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct AgentCliStatus {
    pub plugin_enabled: bool,
    pub refreshing: bool,
    pub checked_at: Option<i64>,
    pub last_error: Option<String>,
    pub entries: Vec<AgentCliEntry>,
    pub management_available: bool,
    pub operations: Vec<AgentCliManagementProgress>,
}

#[async_trait]
pub trait AgentCliDiscovery: Send + Sync {
    async fn discover(&self, cancel: Arc<AtomicBool>) -> Result<Vec<AgentCliInstallation>>;
}

#[derive(Default)]
struct DiscoveryState {
    initialized: bool,
    refreshing: bool,
    generation: u64,
    cancel: Arc<AtomicBool>,
    last_error: Option<String>,
    disabled_generations: std::collections::HashMap<String, u64>,
    running: std::collections::HashMap<String, usize>,
    managing: std::collections::HashMap<String, ToolManagementOperation>,
}

pub struct AgentCliService {
    db: Arc<Database>,
    catalog: Vec<AgentCliDefinition>,
    probe: Arc<dyn AgentCliDiscovery>,
    state: Arc<Mutex<DiscoveryState>>,
    // One activation value, projected by the host. Hot-path reads never wait for DB work.
    active: Arc<AtomicBool>,
    backend: Option<Arc<dyn AgentCliBackend>>,
    changes: tokio::sync::watch::Sender<u64>,
    management: Option<Arc<ManagementState>>,
    idle: Arc<tokio::sync::Notify>,
}

// Dropping a request must not leave a permanently spinning settings page.
struct RefreshGuard(Arc<Mutex<DiscoveryState>>, u64);
impl Drop for RefreshGuard {
    fn drop(&mut self) {
        let mut state = self.0.lock().unwrap_or_else(|p| p.into_inner());
        if state.generation == self.1 {
            state.refreshing = false;
            state.cancel.store(true, Ordering::Release);
        }
    }
}

impl AgentCliService {
    pub(crate) fn is_active(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }

    pub fn new(db: Arc<Database>, probe: Arc<dyn AgentCliDiscovery>) -> Result<Self> {
        Ok(Self {
            db,
            probe,
            catalog: catalog()?,
            state: Arc::new(Mutex::new(DiscoveryState::default())),
            active: Arc::new(AtomicBool::new(false)),
            backend: None,
            changes: tokio::sync::watch::channel(0).0,
            management: None,
            idle: Arc::new(tokio::sync::Notify::new()),
        })
    }

    /// The host projects the authoritative plugin state; this is not a second saved switch.
    pub fn set_active(&self, active: bool) {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        state.initialized = true;
        if self.is_active() != active {
            state.cancel.store(true, Ordering::Release);
            state.generation += 1;
            self.active.store(active, Ordering::Release);
            state.refreshing = false;
            self.changes
                .send_modify(|revision| *revision = revision.wrapping_add(1));
            tracing::info!(active, "agent CLI management plugin state changed");
        }
    }

    /// A slow startup read cannot overwrite a newer user toggle.
    pub fn initialize_active(&self, active: bool) -> bool {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        if state.initialized {
            return false;
        }
        state.initialized = true;
        self.active.store(active, Ordering::Release);
        true
    }

    pub fn snapshot(&self) -> Result<AgentCliStatus> {
        let saved = AgentCliStore::new(&self.db).snapshot()?;
        let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        Ok(AgentCliStatus {
            plugin_enabled: self.is_active(),
            refreshing: state.refreshing,
            checked_at: saved.checked_at,
            last_error: state.last_error.clone(),
            management_available: self.management.is_some(),
            operations: state
                .managing
                .values()
                .map(|op| op.progress.clone())
                .collect(),
            entries: self
                .catalog
                .iter()
                .map(|definition| AgentCliEntry {
                    enabled: saved.enabled.get(&definition.id).copied().unwrap_or(false),
                    installations: saved
                        .installations
                        .iter()
                        .filter(|row| row.cli_id == definition.id)
                        .cloned()
                        .collect(),
                    definition: definition.clone(),
                })
                .collect(),
        })
    }

    pub fn set_enabled(&self, cli_id: &str, enabled: bool) -> Result<AgentCliStatus> {
        if !self.catalog.iter().any(|entry| entry.id == cli_id) {
            return Err(CoreError::invalid("unknown agent CLI"));
        }
        {
            let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            if !self.is_active() {
                return Err(CoreError::invalid("子代理管理插件未启用"));
            }
            AgentCliStore::new(&self.db).set_enabled(cli_id, enabled)?;
            if !enabled {
                let revision = state
                    .disabled_generations
                    .entry(cli_id.to_owned())
                    .or_default();
                *revision = revision.wrapping_add(1);
            }
            self.changes
                .send_modify(|revision| *revision = revision.wrapping_add(1));
        }
        self.snapshot()
    }

    pub async fn refresh(&self) -> Result<AgentCliStatus> {
        let (generation, cancel) = {
            let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            if !self.is_active() {
                return Err(CoreError::invalid("子代理管理插件未启用"));
            }
            if state.refreshing || !state.managing.is_empty() {
                drop(state);
                return self.snapshot();
            }
            state.refreshing = true;
            state.last_error = None;
            state.cancel = Arc::new(AtomicBool::new(false));
            (state.generation, state.cancel.clone())
        };
        let guard = RefreshGuard(self.state.clone(), generation);
        tracing::info!("agent CLI discovery started");
        let result =
            tokio::time::timeout(Duration::from_secs(30), self.probe.discover(cancel.clone()))
                .await;
        let discovered = match result {
            Ok(Ok(rows)) => rows,
            failure => {
                let reason = match failure {
                    Ok(Err(error)) => format!("CLI 环境探测失败：{error}"),
                    _ => "CLI 环境探测超时，已保留上次结果".to_string(),
                };
                let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
                if state.generation == generation {
                    state.last_error = Some(reason.clone());
                }
                return Err(CoreError::other(reason));
            }
        };
        let checked_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| CoreError::other(format!("CLI discovery clock: {error}")))?
            .as_millis() as i64;
        let rows: Vec<_> = discovered
            .into_iter()
            .filter(|row| self.catalog.iter().any(|entry| entry.id == row.cli_id))
            .map(|mut row| {
                row.checked_at = checked_at;
                row
            })
            .collect();
        let db = self.db.clone();
        let state = self.state.clone();
        let active = self.active.clone();
        tokio::task::spawn_blocking(move || {
            let state = state.lock().unwrap_or_else(|p| p.into_inner());
            if !active.load(Ordering::Acquire)
                || state.generation != generation
                || cancel.load(Ordering::Acquire)
            {
                return Err(CoreError::other("CLI discovery cancelled"));
            }
            AgentCliStore::new(&db).replace_discovery(&rows, checked_at)
        })
        .await
        .map_err(|error| CoreError::other(format!("CLI snapshot commit: {error}")))??;
        drop(guard);
        tracing::info!("agent CLI discovery snapshot committed");
        self.snapshot()
    }
}

#[cfg(test)]
mod query_gate_tests {
    use super::*;

    struct NeverDiscovery;
    #[async_trait]
    impl AgentCliDiscovery for NeverDiscovery {
        async fn discover(&self, _: Arc<AtomicBool>) -> Result<Vec<AgentCliInstallation>> {
            panic!("gate reads must not discover")
        }
    }

    #[test]
    fn agent_cli_gate_read_does_not_wait_for_management_or_database_work() {
        let service = Arc::new(
            AgentCliService::new(
                Arc::new(Database::open_in_memory().unwrap()),
                Arc::new(NeverDiscovery),
            )
            .unwrap(),
        );
        service.set_active(true);
        let held = service.state.lock().unwrap();
        let (tx, rx) = std::sync::mpsc::channel();
        let reader = {
            let service = service.clone();
            std::thread::spawn(move || tx.send(service.is_active()).unwrap())
        };
        let result = rx.recv_timeout(Duration::from_secs(1));
        drop(held);
        reader.join().unwrap();
        assert!(
            result.unwrap(),
            "model tool registration must not wait for the management lock"
        );
    }
}
