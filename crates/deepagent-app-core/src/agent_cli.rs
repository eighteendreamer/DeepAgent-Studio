//! Host-owned CLI discovery. Reading settings never starts a process.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use async_trait::async_trait;
use deepagent_core::error::{CoreError, Result};
use deepagent_persistence::agent_cli_store::{AgentCliInstallation, AgentCliStore};
use deepagent_persistence::Database;
use serde::{Deserialize, Serialize};

mod discovery;
pub use discovery::LocalCliDiscovery;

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
    pub keywords: Vec<String>,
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
}

#[async_trait]
pub trait AgentCliDiscovery: Send + Sync {
    async fn discover(&self, cancel: Arc<AtomicBool>) -> Result<Vec<AgentCliInstallation>>;
}

#[derive(Default)]
struct DiscoveryState {
    initialized: bool,
    active: bool,
    refreshing: bool,
    generation: u64,
    cancel: Arc<AtomicBool>,
    last_error: Option<String>,
}

pub struct AgentCliService {
    db: Arc<Database>,
    catalog: Vec<AgentCliDefinition>,
    probe: Arc<dyn AgentCliDiscovery>,
    state: Arc<Mutex<DiscoveryState>>,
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
    pub fn new(db: Arc<Database>, probe: Arc<dyn AgentCliDiscovery>) -> Result<Self> {
        Ok(Self {
            db,
            probe,
            catalog: catalog()?,
            state: Arc::new(Mutex::new(DiscoveryState::default())),
        })
    }

    /// The host projects the authoritative plugin state; this is not a second saved switch.
    pub fn set_active(&self, active: bool) {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        state.initialized = true;
        if state.active != active {
            state.cancel.store(true, Ordering::Release);
            state.generation += 1;
            state.active = active;
            state.refreshing = false;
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
        state.active = active;
        true
    }

    pub fn snapshot(&self) -> Result<AgentCliStatus> {
        let saved = AgentCliStore::new(&self.db).snapshot()?;
        let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        Ok(AgentCliStatus {
            plugin_enabled: state.active,
            refreshing: state.refreshing,
            checked_at: saved.checked_at,
            last_error: state.last_error.clone(),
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
            let state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            if !state.active {
                return Err(CoreError::invalid("子代理管理插件未启用"));
            }
            AgentCliStore::new(&self.db).set_enabled(cli_id, enabled)?;
        }
        self.snapshot()
    }

    pub async fn refresh(&self) -> Result<AgentCliStatus> {
        let (generation, cancel) = {
            let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
            if !state.active {
                return Err(CoreError::invalid("子代理管理插件未启用"));
            }
            if state.refreshing {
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
        tokio::task::spawn_blocking(move || {
            let state = state.lock().unwrap_or_else(|p| p.into_inner());
            if !state.active || state.generation != generation || cancel.load(Ordering::Acquire) {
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
