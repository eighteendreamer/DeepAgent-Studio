//! Last checked settings status, persisted only after startup/manual checks.
//! Conversation assembly continues to consume the existing ready registry.
use super::*;
use sha2::{Digest, Sha256};
use std::sync::Mutex;

const COLLECTION: &str = "mcp_status";
const DOCUMENT: &str = "latest_v1";

#[derive(Clone, Serialize, Deserialize)]
struct SavedStatus {
    identity: String,
    status: String,
    tool_count: usize,
    checked_at: i64,
}

pub(super) struct StatusFeed {
    saved: Mutex<BTreeMap<String, SavedStatus>>,
    checked: Mutex<BTreeMap<String, McpConnectionStatusDto>>,
    changes: tokio::sync::watch::Sender<u64>,
}

impl StatusFeed {
    pub(super) fn load(db: &Database) -> Self {
        let saved = match DocumentStore::new(db).get(COLLECTION, DOCUMENT) {
            Ok(Some(doc)) => match serde_json::from_str(&doc.body) {
                Ok(saved) => saved,
                Err(error) => {
                    tracing::warn!(%error,"invalid saved MCP status");
                    BTreeMap::new()
                }
            },
            Ok(None) => BTreeMap::new(),
            Err(error) => {
                tracing::warn!(%error,"could not load saved MCP status");
                BTreeMap::new()
            }
        };
        let (changes, _) = tokio::sync::watch::channel(0);
        Self {
            saved: Mutex::new(saved),
            checked: Mutex::new(BTreeMap::new()),
            changes,
        }
    }
}

fn identity(config: &McpServerConfig) -> String {
    format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(config).expect("serializable MCP config"))
    )
}

impl McpService {
    /// A completion notification, not a periodic online-state subscription.
    pub fn subscribe_status_changes(&self) -> tokio::sync::watch::Receiver<u64> {
        self.status_feed.changes.subscribe()
    }

    pub(super) async fn status_identity(
        &self,
        name: &str,
        config: &McpServerConfig,
    ) -> Result<String> {
        let db = self.db.clone();
        let name = name.to_owned();
        let fallback = identity(config);
        tokio::task::spawn_blocking(move || {
            let document = DocumentStore::new(&db).get(MCP_COLLECTION, MCP_ID)?;
            let state = match document {
                Some(doc) => serde_json::from_str::<McpState>(&doc.body)?,
                None => McpState::default(),
            };
            Ok(state
                .config
                .servers
                .get(&name)
                .map(identity)
                .unwrap_or(fallback))
        })
        .await
        .map_err(|e| CoreError::other(format!("MCP status identity task: {e}")))?
    }

    pub(super) fn displayed_status(&self, entry: &EffectiveMcpServer) -> McpConnectionStatusDto {
        let mut status = self.cached_status(&entry.dto.name);
        let saved = self
            .status_feed
            .saved
            .lock()
            .unwrap_or_else(|p| p.into_inner());
        if saved
            .get(&entry.dto.name)
            .is_some_and(|previous| previous.identity != identity(&entry.config))
        {
            return McpConnectionStatusDto {
                name: entry.dto.name.clone(),
                status: "preparing".into(),
                error: None,
                tools: Vec::new(),
                lifecycle: Default::default(),
            };
        }
        if let Some(previous) = saved
            .get(&entry.dto.name)
            .filter(|previous| previous.identity == identity(&entry.config))
        {
            let current = self
                .status_feed
                .checked
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .get(&entry.dto.name)
                .cloned();
            let checked = current.is_some();
            if let Some(current) = current {
                status = current;
            }
            status.lifecycle.checked_at = Some(previous.checked_at);
            status.lifecycle.last_status = Some(previous.status.clone());
            status.lifecycle.tool_count = previous.tool_count;
            status.lifecycle.stale = !checked;
            if checked {
                status.status = previous.status.clone();
                status.lifecycle.phase = previous.status.clone();
                if status.status != "connected" {
                    status.tools.clear();
                }
            } else {
                status.status = "preparing".into();
                status.tools.clear();
            }
        }
        status
    }

    pub(super) async fn save_checked_status(
        &self,
        identity: String,
        status: McpConnectionStatusDto,
    ) -> Result<()> {
        if status.status == "preparing" {
            return Ok(());
        }
        let db = self.db.clone();
        let feed = self.status_feed.clone();
        tokio::task::spawn_blocking(move || {
            if let Some(doc) = DocumentStore::new(&db).get(MCP_COLLECTION, MCP_ID)? {
                let state: McpState = serde_json::from_str(&doc.body)?;
                if state
                    .config
                    .servers
                    .get(&status.name)
                    .is_some_and(|config| self::identity(config) != identity)
                {
                    return Ok(());
                }
            }
            let mut saved = feed.saved.lock().unwrap_or_else(|p| p.into_inner());
            saved.insert(
                status.name.clone(),
                SavedStatus {
                    identity,
                    status: status.status.clone(),
                    tool_count: status.tools.len(),
                    checked_at: SystemClock.now().as_millis(),
                },
            );
            // No raw errors, env, config, tool descriptions or credentials enter this record.
            DocumentStore::new(&db).put(
                COLLECTION,
                DOCUMENT,
                &serde_json::to_string(&*saved)?,
                None,
                SystemClock.now(),
            )?;
            feed.checked
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .insert(status.name.clone(), status);
            drop(saved);
            feed.changes
                .send_modify(|revision| *revision = revision.wrapping_add(1));
            Ok(())
        })
        .await
        .map_err(|e| CoreError::other(format!("MCP status save task: {e}")))?
    }

    /// Explicit settings action: share existing startup ownership, then ping.
    /// It neither creates a second client nor adds work to model requests.
    pub async fn refresh_connection_status_with_plugin_overlay(
        &self,
        overlay: McpConfig,
        sources: &BTreeMap<String, PluginMcpServerSource>,
    ) -> Result<Vec<McpConnectionStatusDto>> {
        let entries = self.effective_entries_with_plugin_overlay(overlay, sources)?;
        futures::future::join_all(entries.iter().map(|entry| async move {
            let id = self.status_identity(&entry.dto.name, &entry.config).await?;
            if !entry.dto.enabled || entry.dto.conflict.is_some() {
                let status = McpConnectionStatusDto {
                    name: entry.dto.name.clone(),
                    status: "disabled".into(),
                    error: entry.dto.conflict.clone(),
                    tools: Vec::new(),
                    lifecycle: Default::default(),
                };
                return self.save_checked_status(id, status).await;
            }
            let registry = self
                .prepare_server_with_cancel(&entry.dto.name, entry.config.clone(), None, true)
                .await;
            let error = match registry {
                Ok(registry) => match tokio::time::timeout(
                    Duration::from_secs(5),
                    registry.ping_server(&entry.dto.name),
                )
                .await
                {
                    Ok(Ok(())) => None,
                    Ok(Err(CoreError::Other(message)))
                        if message.starts_with("MCP error -32601 on ping:") =>
                    {
                        // An explicit method-not-found response proves the peer
                        // replied. Timeouts and malformed replies never do.
                        None
                    }
                    Ok(Err(error)) => Some(error.to_string()),
                    Err(_) => Some("MCP health check timed out after 5 seconds".into()),
                },
                Err(error) => Some(error.to_string()),
            };
            let mut status = self.cached_status(&entry.dto.name);
            if let Some(error) = error {
                status.status = "failed".into();
                status.error = Some(error);
                status.tools.clear();
            }
            self.save_checked_status(id, status).await
        }))
        .await
        .into_iter()
        .collect::<Result<Vec<_>>>()?;
        self.connection_status_for_entries(entries).await
    }
}
