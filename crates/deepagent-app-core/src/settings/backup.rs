//! Local recovery points. Only the index is a normal document. Payloads are
//! held by the existing device-bound secret store, never in tool arguments.
use super::*;
use crate::McpService;
use deepagent_persistence::{
    bounded_read::MAX_HISTORY_BYTES,
    document_store::{DocumentBodyChange, DocumentBodyDelete},
    harness_registry::HarnessChatSelection,
};
use serde_json::{json, Value};
use uuid::Uuid;

const INDEX: &str = "recovery_points_v1";
const MAX_BYTES: usize = 8 * 1024 * 1024;
const PREFERENCES: &[&str] = &[
    "language",
    "output_style",
    "welcome_name",
    "composer",
    "tool_search_mode",
    "tool_search_auto_threshold_chars",
    "skill_catalog_enabled",
    "skill_catalog_char_budget",
    "context_headroom_tokens",
    "autocompact_reserve_tokens",
    "terminal_shell",
];

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Index {
    version: u8,
    id: String,
    owner: String,
    created: i64,
    automatic: bool,
}

impl Index {
    fn public(&self) -> Value {
        json!({"backup_id":self.id,"createdAt":self.created,"automatic":self.automatic,
            "scope":if self.owner == McpService::GLOBAL_BACKUP_KEY {"global"} else {"project"}})
    }
}

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
struct Snapshot {
    index: Index,
    preferences: Option<Value>,
    selection: Option<HarnessChatSelection>,
    mcp: Option<String>,
    inventory: Value,
}

#[derive(PartialEq)]
struct Current {
    settings: Option<String>,
    selection: Option<String>,
    mcp: Option<String>,
}

pub(crate) struct Restore {
    snapshot: Snapshot,
    before: Current,
}

fn invalid() -> CoreError {
    CoreError::invalid("backup missing, corrupt or incompatible with this scope")
}
fn key(id: &str) -> String {
    format!("recovery_point_v1:{id}")
}
fn preferences(body: Option<&str>) -> Result<Value> {
    let settings = match body {
        Some(body) => persistence::decode(body)?.1,
        None => AppSettings::default(),
    };
    let mut value = serde_json::to_value(settings)?;
    value
        .as_object_mut()
        .ok_or_else(invalid)?
        .retain(|k, _| PREFERENCES.contains(&k.as_str()));
    Ok(value)
}

impl SettingsService {
    /// Desktop settings uses the same recovery-point implementation as the
    /// self-management tools. The UI only supplies an explicit button
    /// confirmation and never receives the encrypted payload.
    pub fn desktop_recovery_points(&self, mcp: &McpService) -> Result<Value> {
        self.recovery_points(mcp)
    }

    /// Create a local recovery point for the desktop settings page.
    pub fn desktop_create_recovery_point(
        &self,
        mcp: &McpService,
        inventory: Value,
    ) -> Result<Value> {
        self.create_point(mcp, inventory)
    }

    /// Validate a recovery point before the desktop restore confirmation.
    pub fn desktop_validate_recovery_point(&self, mcp: &McpService, id: &str) -> Result<Value> {
        self.validate_point(mcp, id)
    }

    /// Restore a recovery point after the user confirms in the desktop UI.
    /// The same stale-state and atomicity checks used by the agent tool remain
    /// active. The encrypted snapshot never crosses the Tauri boundary.
    pub fn desktop_restore_recovery_point(
        &self,
        mcp: &Arc<McpService>,
        id: &str,
        inventory: Value,
    ) -> Result<Value> {
        let plan = self.plan_restore(mcp, id)?;
        self.restore_point(
            mcp,
            plan,
            inventory,
            &deepagent_tools::ToolExecutionContext::default(),
        )
    }

    fn current(&self, mcp: &McpService) -> Result<Current> {
        let store = DocumentStore::new(&self.db);
        let read = |collection, id| {
            if mcp.backup_key() == McpService::GLOBAL_BACKUP_KEY {
                store.get_body_bounded(collection, id, MAX_HISTORY_BYTES)
            } else {
                Ok(None)
            }
        };
        Ok(Current {
            settings: read(SETTINGS_COLLECTION, SETTINGS_ID)?,
            selection: read("harness_selection", "chat")?,
            mcp: mcp.backup_body()?,
        })
    }

    pub(crate) fn recovery_points(&self, mcp: &McpService) -> Result<Value> {
        mcp.check_management_access()?;
        let mut entries = DocumentStore::new(&self.db)
            .list(INDEX)?
            .into_iter()
            .filter_map(|doc| {
                serde_json::from_str::<Index>(&doc.body).ok().filter(|v| {
                    v.version == 1
                        && v.owner == mcp.backup_key()
                        && v.id == doc.id
                        && Uuid::parse_str(&v.id).is_ok()
                })
            })
            .collect::<Vec<_>>();
        entries.sort_by_key(|entry| std::cmp::Reverse(entry.created));
        Ok(
            json!({"total":entries.len(),"backups":entries.iter().take(50).map(Index::public).collect::<Vec<_>>()}),
        )
    }

    fn read_point(&self, mcp: &McpService, id: &str) -> Result<Snapshot> {
        mcp.check_management_access()?;
        Uuid::parse_str(id).map_err(|_| invalid())?;
        let index = DocumentStore::new(&self.db)
            .get_body_bounded(INDEX, id, 1024)?
            .ok_or_else(invalid)?;
        let index: Index = serde_json::from_str(&index).map_err(|_| invalid())?;
        if index.id != id || index.version != 1 || index.owner != mcp.backup_key() {
            return Err(invalid());
        }
        let raw = self
            .secrets
            .get(&key(id))?
            .filter(|s| s.len() <= MAX_BYTES)
            .ok_or_else(invalid)?;
        let snapshot: Snapshot = serde_json::from_str(&raw).map_err(|_| invalid())?;
        if snapshot.index != index
            || snapshot.preferences.is_some() != (index.owner == McpService::GLOBAL_BACKUP_KEY)
        {
            return Err(invalid());
        }
        if let Some(saved) = &snapshot.preferences {
            if preferences(Some(&saved.to_string()))? != *saved {
                return Err(invalid());
            }
        }
        self.validate_selection(&snapshot)?;
        McpService::validate_backup(snapshot.mcp.clone())?;
        Ok(snapshot)
    }

    fn validate_selection(&self, snapshot: &Snapshot) -> Result<()> {
        if let Some(route) = &snapshot.selection {
            if snapshot.index.owner != McpService::GLOBAL_BACKUP_KEY
                || route
                    .reasoning_effort
                    .as_ref()
                    .is_some_and(|v| v.trim().is_empty())
                || !self
                    .db
                    .harness_model_route(&route.provider_id, &route.model_name)?
                    .is_some_and(|(provider, model)| provider.enabled && model.active)
            {
                return Err(CoreError::invalid(
                    "saved chat model unavailable; restore the provider and model first",
                ));
            }
        }
        Ok(())
    }

    pub(crate) fn validate_point(&self, mcp: &McpService, id: &str) -> Result<Value> {
        let snapshot = self.read_point(mcp, id)?;
        let counts: Value = ["skills", "plugins", "resources", "models"]
            .into_iter()
            .map(|k| {
                (
                    k.to_owned(),
                    json!(snapshot.inventory[k].as_array().map(Vec::len)),
                )
            })
            .collect();
        Ok(
            json!({"state":"valid","backup":snapshot.index.public(),"mcpCount":McpService::validate_backup(snapshot.mcp)?,
            "modelSelected":snapshot.selection.is_some(),"inventoryOnly":counts,"connectionsTested":false}),
        )
    }

    pub(crate) fn plan_restore(&self, mcp: &McpService, id: &str) -> Result<Restore> {
        Ok(Restore {
            snapshot: self.read_point(mcp, id)?,
            before: self.current(mcp)?,
        })
    }

    // Saving the encrypted payload precedes publication. A failed read-back
    // (including a read-only environment store) cannot create a usable index.
    fn seal(
        &self,
        mcp: &McpService,
        current: &Current,
        inventory: Value,
        automatic: bool,
    ) -> Result<Index> {
        let snapshot = Snapshot {
            index: Index {
                version: 1,
                id: Uuid::new_v4().to_string(),
                owner: mcp.backup_key().to_owned(),
                created: now_ms(),
                automatic,
            },
            preferences: (mcp.backup_key() == McpService::GLOBAL_BACKUP_KEY)
                .then(|| preferences(current.settings.as_deref()))
                .transpose()?,
            selection: current
                .selection
                .as_deref()
                .map(serde_json::from_str)
                .transpose()
                .map_err(|_| invalid())?,
            mcp: current.mcp.clone(),
            inventory,
        };
        // A rollback point must itself be usable before replacing any data.
        self.validate_selection(&snapshot)?;
        let body = serde_json::to_string(&snapshot)?;
        if body.len() > MAX_BYTES {
            return Err(CoreError::invalid("backup exceeds 8 MiB"));
        }
        let name = key(&snapshot.index.id);
        self.secrets.set(&name, &body)?;
        if !matches!(self.secrets.get(&name),Ok(Some(saved)) if saved == body) {
            let _ = self.secrets.delete(&name);
            return Err(CoreError::other("secure backup storage unavailable"));
        }
        Ok(snapshot.index)
    }

    pub(crate) fn create_point(&self, mcp: &McpService, inventory: Value) -> Result<Value> {
        let current = self.current(mcp)?;
        let entry = self.seal(mcp, &current, inventory, false)?;
        let result = (|| {
            if self.current(mcp)? != current
                || !DocumentStore::new(&self.db).insert_if_absent(
                    INDEX,
                    &entry.id,
                    &serde_json::to_string(&entry)?,
                    Timestamp::from_millis(entry.created),
                )?
            {
                return Err(CoreError::invalid(
                    "configuration changed during backup; retry",
                ));
            }
            Ok(json!({"state":"created","backup":entry.public(),"storage":"local_secret_store"}))
        })();
        if result.is_err() {
            let _ = self.secrets.delete(&key(&entry.id));
        }
        result
    }

    pub(crate) fn restore_point(
        &self,
        mcp: &Arc<McpService>,
        plan: Restore,
        inventory: Value,
        ctx: &deepagent_tools::ToolExecutionContext,
    ) -> Result<Value> {
        let Restore { snapshot, before } = plan;
        if self.read_point(mcp, &snapshot.index.id)? != snapshot || self.current(mcp)? != before {
            return Err(CoreError::invalid(
                "configuration or backup changed; request approval again",
            ));
        }
        let undo = self.seal(mcp, &before, inventory, true)?;
        let result = (|| {
            let body = serde_json::to_string(&undo)?;
            let mut changes = vec![DocumentBodyChange {
                collection: INDEX,
                id: &undo.id,
                expected: None,
                body: &body,
            }];
            let mut deletes = Vec::new();
            let settings_body;
            let selection_body;
            if let Some(mut saved) = snapshot.preferences {
                let (mut document, settings, _) =
                    persistence::decode(before.settings.as_deref().unwrap_or("{}"))?;
                saved["composer"]["revision"] = json!(settings
                    .composer
                    .revision
                    .checked_add(1)
                    .ok_or_else(invalid)?);
                document
                    .as_object_mut()
                    .ok_or_else(invalid)?
                    .extend(saved.as_object().ok_or_else(invalid)?.clone());
                settings_body = serde_json::to_string(&document)?;
                persistence::decode(&settings_body)?;
                changes.push(DocumentBodyChange {
                    collection: SETTINGS_COLLECTION,
                    id: SETTINGS_ID,
                    expected: before.settings.as_deref(),
                    body: &settings_body,
                });
                if let Some(route) = snapshot.selection {
                    selection_body = serde_json::to_string(&route)?;
                    changes.push(DocumentBodyChange {
                        collection: "harness_selection",
                        id: "chat",
                        expected: before.selection.as_deref(),
                        body: &selection_body,
                    });
                } else if let Some(expected) = &before.selection {
                    deletes.push(DocumentBodyDelete {
                        collection: "harness_selection",
                        id: "chat",
                        expected,
                    });
                }
            }
            if ctx.is_cancelled() {
                return Err(CoreError::other("restore cancelled"));
            }
            let disabled = mcp.restore_backup(before.mcp, snapshot.mcp, &changes, &deletes)?;
            Ok(
                json!({"state":"restored","rollback_id":undo.id,"mcpHeldDisabled":disabled,"currentRunUnchanged":true,
                "inventoryReinstalled":false,"permissionsChanged":false}),
            )
        })();
        if result.is_err() {
            let _ = self.secrets.delete(&key(&undo.id));
        }
        result
    }
}
